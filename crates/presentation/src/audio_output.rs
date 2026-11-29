//! Bevy lifecycle adapter. Source initialization, mixing and destruction run on
//! one worker. Bevy's audio-device plugin is never installed.
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::prelude::*;
use resonance_audio::playback::{Callback, Clock, Decodable, device::Device as Endpoint};
use resonance_audio::playback::{
    Control, Handle as PlaybackHandle, Mixer, Output, Suspended, Worker,
};
use std::{
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

#[derive(Component)]
#[require(PlaybackSettings)]
pub(super) struct Player<T: Asset>(pub bevy::asset::Handle<T>);

#[derive(Component, Clone, Copy, Default)]
pub(super) struct PlaybackSettings {
    pub paused: bool,
}
impl PlaybackSettings {
    pub const ONCE: Self = Self { paused: false };
}

#[derive(Component, Deref)]
pub(super) struct Sink(pub PlaybackHandle);

/// Short-lived sources can play alongside the field or a suspended battle.
/// The live device and offline renderer supply the same mixer interface.
#[derive(Resource)]
pub(super) struct OutputMixer(pub Control);
impl Sink {
    pub fn position(&self) -> Duration {
        self.0.position()
    }
}
impl Drop for Sink {
    fn drop(&mut self) {
        self.0.stop();
    }
}
// CPAL's platform stream need not be Sync. It belongs to Bevy's main thread.
pub(super) struct Device {
    stream: Option<resonance_audio::playback::device::Stream>,
    clocked_sink: Option<Deadline>,
    worker: Option<Worker>,
    suspended: Option<Suspended>,
    pending_device: Option<Endpoint>,
    retry: Instant,
    resume_game: bool,
    recovering: bool,
    pub silent: bool,
    control: Control,
    output: Arc<Output>,
    report: Instant,
}
impl Drop for Device {
    fn drop(&mut self) {
        info!("Audio output final: {:?}", self.output.diagnostics());
    }
}
pub(super) fn install(app: &mut App, silent: bool) -> Result<()> {
    app.insert_non_send(open_device(silent)?);
    app.add_systems(Last, (update, super::movie::pacing::update).chain());
    Ok(())
}

/// Standalone previews use the mixer directly, without movie pacing.
pub(super) fn install_preview(app: &mut App) -> Result<Control> {
    let device = open_device(false)?;
    let control = device.control.clone();
    app.insert_non_send(device);
    app.add_systems(Last, update);
    Ok(control)
}

fn open_device(silent: bool) -> Result<Device> {
    info!("Opening default audio output; silent={silent}");
    let device = Endpoint::default_output().context("selecting default audio device")?;
    info!("Selected audio device: {:?}", device.description);
    let output = device.output();
    let mut device_state = Device::prime(output.clone(), device.description.rate, silent, "audio")?;
    let stream = device
        .start(output.clone(), silent)
        .with_context(|| format!("starting audio stream {:?}", device.description))?;
    info!("Audio output: {:?}; silent={silent}", device.description);
    device_state.stream = Some(stream);
    Ok(device_state)
}

/// Consume the real mixer output at wall-clock cadence without opening a host
/// device. Voice/service completion still follows the playback clock.
pub(super) fn install_offscreen(app: &mut App) -> Result<()> {
    const RATE: u32 = 48_000;
    const PERIOD: usize = 512;
    let output = Output::new(Arc::new(Clock::new(RATE)), PERIOD);
    let mut device = Device::prime(output.clone(), RATE, true, "offscreen audio")?;
    let mut callback = Callback::new(output, true);
    let mut samples = [0_f32; PERIOD * 2];
    let mut frames = 0_u64;
    let mut origin = None;
    device.clocked_sink = Some(Deadline::start(
        "resonance-muted-clock",
        Some(Instant::now()),
        move || {
            // Start the sample clock on the first worker callback. Scheduler
            // delays before launch must never turn into catch-up audio.
            let start = *origin.get_or_insert_with(Instant::now);
            callback.render(&mut samples, 2, Duration::ZERO, |v| v);
            frames += PERIOD as u64;
            Some(start + Duration::from_secs_f64(frames as f64 / f64::from(RATE)))
        },
    )?);
    app.insert_non_send(device);
    app.add_systems(Last, (update, super::movie::pacing::update).chain());
    info!("Offscreen audio uses a clocked muted sink at {RATE} Hz; no host device");
    Ok(())
}

/// A replaceable deadline for the Winit wakeup or a periodic offscreen
/// callback. No stale wakeups accumulate, even when a movie is paused.
pub(crate) struct Deadline {
    clock: Arc<(Mutex<Alarm>, Condvar)>,
    worker: Option<std::thread::JoinHandle<()>>,
}

#[derive(PartialEq)]
enum Alarm {
    At(Option<Instant>),
    Stop,
}
impl Deadline {
    pub(super) fn start(
        name: &str,
        first: Option<Instant>,
        mut fire: impl FnMut() -> Option<Instant> + Send + 'static,
    ) -> Result<Self> {
        let clock = Arc::new((Mutex::new(Alarm::At(first)), Condvar::new()));
        let timer = clock.clone();
        let worker = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let (alarm, changed) = &*timer;
                let mut state = alarm.lock().unwrap();
                while let Alarm::At(next) = *state {
                    let Some(at) = next else {
                        state = changed.wait(state).unwrap();
                        continue;
                    };
                    if let Some(wait) = at.checked_duration_since(Instant::now()) {
                        state = changed.wait_timeout(state, wait).unwrap().0;
                        continue;
                    }
                    *state = Alarm::At(None);
                    drop(state);
                    let next = fire();
                    state = alarm.lock().unwrap();
                    // Respect any replacement or shutdown received during the callback.
                    if *state == Alarm::At(None) {
                        *state = Alarm::At(next);
                    }
                }
            })?;
        Ok(Self {
            clock,
            worker: Some(worker),
        })
    }

    pub(super) fn schedule(&self, at: Option<Instant>) {
        let (alarm, changed) = &*self.clock;
        let next = Alarm::At(at);
        let mut current = alarm.lock().unwrap();
        if *current != next {
            *current = next;
            changed.notify_one();
        }
    }
}
impl Drop for Deadline {
    fn drop(&mut self) {
        *self.clock.0.lock().unwrap() = Alarm::Stop;
        self.clock.1.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(super) fn attach<T: Asset + Decodable + Clone>(
    world: &mut World,
    control: &Control,
) -> Result<()> {
    let pending: Vec<_> = world
        .query_filtered::<(Entity, &Player<T>, &PlaybackSettings), Without<Sink>>()
        .iter(world)
        .map(|(entity, player, settings)| (entity, player.0.clone(), settings.paused))
        .collect();
    for (entity, asset, paused) in pending {
        let asset = world
            .resource::<Assets<T>>()
            .get(&asset)
            .context("audio source asset missing")?
            .clone();
        let handle = control.play(paused, move || {
            use resonance_audio::playback::Source;
            let source = asset.decoder();
            ensure!(
                source.sample_rate().get() == resonance_audio::playback::SOURCE_RATE
                    && source.channels().get() == 2,
                "source must be cooked to the native stereo mix rate"
            );
            Ok(Box::new(source))
        })?;
        world.entity_mut(entity).insert(Sink(handle));
    }
    Ok(())
}
impl Device {
    fn prime(output: Arc<Output>, rate: u32, silent: bool, label: &str) -> Result<Self> {
        let (control, mixer) = Mixer::new(output.clock.clone());
        let converter = resonance_media::output::Resampler::new(rate)?;
        let worker = Worker::start(mixer, Box::new(converter), output.clone())?;
        let start = Instant::now();
        while !output.ready() {
            output.check()?;
            ensure!(
                start.elapsed() < Duration::from_secs(10),
                "{label} priming timed out"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let now = Instant::now();
        Ok(Self {
            stream: None,
            clocked_sink: None,
            worker: Some(worker),
            suspended: None,
            pending_device: None,
            retry: now,
            resume_game: false,
            recovering: false,
            silent,
            control,
            output,
            report: now,
        })
    }

    fn poll(&mut self, world: &mut World) -> Result<()> {
        if self.clocked_sink.is_some() {
            return self.output.check();
        }
        let lost = self.output.diagnostics().device_lost > 0;
        if lost && !self.recovering {
            warn!(
                "Audio device lost; freezing playback and preparing to reconnect: {:?}",
                self.output.diagnostics()
            );
            self.output.clock.freeze();
            self.stream.take();
            self.suspended = Some(
                self.worker
                    .take()
                    .context("audio worker missing")?
                    .suspend()?,
            );
            self.resume_game = !world.resource::<Time<Virtual>>().is_paused();
            world.resource_mut::<Time<Virtual>>().pause();
            self.recovering = true;
            self.retry = Instant::now() - Duration::from_secs(1);
        }
        if !self.recovering {
            return self.output.check();
        }
        if self.suspended.is_some() && self.retry.elapsed() >= Duration::from_secs(1) {
            self.retry = Instant::now();
            let Ok(device) = Endpoint::default_output() else {
                return Ok(());
            };
            let rate = device.description.rate;
            let period = device.description.requested_frames.unwrap_or(2048) as usize;
            let converter = resonance_media::output::Resampler::new(rate)?;
            let suspended = self.suspended.take().unwrap();
            let (worker, output) = suspended.resume(rate, period, Box::new(converter))?;
            self.worker = Some(worker);
            self.output = output;
            self.pending_device = Some(device);
        }
        if self.pending_device.is_none() {
            return Ok(());
        }
        self.output.check()?;
        ensure!(
            self.retry.elapsed() < Duration::from_secs(10),
            "replacement audio device priming timed out"
        );
        if !self.output.ready() {
            return Ok(());
        }
        let device = self.pending_device.take().unwrap();
        match device.start(self.output.clone(), self.silent) {
            Ok(stream) => {
                self.stream = Some(stream);
                self.recovering = false;
                if self.resume_game {
                    world.resource_mut::<Time<Virtual>>().unpause();
                }
                info!("Audio device restored: {:?}", device.description);
            }
            Err(error) => {
                warn!("Audio replacement disappeared: {error:#}");
                self.suspended = Some(self.worker.take().unwrap().suspend()?);
            }
        }
        Ok(())
    }
}
/// Live output and checkpoint replay both drive scenes from these playback clocks.
pub(super) fn attach_players(world: &mut World, control: &Control) -> Result<()> {
    world.get_resource_or_insert_with(|| OutputMixer(control.clone()));
    attach::<super::audio::GameAudio>(world, control)?;
    attach::<super::field_audio::FieldSource>(world, control)?;
    attach::<super::movie::MovieAudio>(world, control)?;
    attach::<super::credits::Audio>(world, control)
}

fn update(world: &mut World) {
    let mut device = world
        .remove_non_send::<Device>()
        .expect("audio output missing");
    let result = (|| -> Result<()> {
        device.poll(world)?;
        attach_players(world, &device.control)?;
        super::testing::audio(world);
        Ok(())
    })();
    if let Err(error) = result {
        let error = error.context(format!(
            "recovering={}; pending device={:?}; output={:?}",
            device.recovering,
            device
                .pending_device
                .as_ref()
                .map(|device| &device.description),
            device.output.diagnostics()
        ));
        super::diagnostics::fatal(world, "audio playback", error);
    }
    if device.report.elapsed() >= Duration::from_secs(30) {
        info!("Audio output: {:?}", device.output.diagnostics());
        device.report = Instant::now();
    }
    world.insert_non_send(device);
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Constant;
    impl Iterator for Constant {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            Some(0.5)
        }
    }
    impl resonance_audio::playback::Source for Constant {
        fn channels(&self) -> resonance_audio::playback::ChannelCount {
            resonance_audio::playback::ChannelCount::new(2).unwrap()
        }
        fn sample_rate(&self) -> resonance_audio::playback::SampleRate {
            resonance_audio::playback::SampleRate::new(resonance_audio::playback::SOURCE_RATE)
                .unwrap()
        }
    }

    #[test]
    fn clocked_muted_output_advances_sources_without_a_host_device() {
        let mut app = App::new();
        install_offscreen(&mut app).unwrap();
        let device = app.world().non_send::<Device>();
        assert!(device.stream.is_none() && device.pending_device.is_none());
        assert!(device.clocked_sink.is_some());
        let handle = device
            .control
            .play(false, || Ok(Box::new(Constant)))
            .unwrap();
        let started = Instant::now();
        while handle.position() < Duration::from_millis(40) {
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "muted playback clock stalled"
            );
            device.output.check().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(device.output.diagnostics().submitted_frames > 0);
        assert_eq!(device.output.diagnostics().device_errors, 0);
    }
    #[test]
    #[ignore = "opens a real output device with mandatory mute; injects a device-loss notification"]
    fn muted_device_loss_reopens_output_without_restarting_sources() {
        let mut app = App::new();
        app.init_resource::<Time<Virtual>>();
        install(&mut app, true).unwrap();
        let mut device = app.world_mut().remove_non_send::<Device>().unwrap();
        let handle = device
            .control
            .play(false, || Ok(Box::new(Constant)))
            .unwrap();
        std::thread::sleep(Duration::from_millis(400));
        device.output.check().unwrap();
        let before = handle.position();
        assert!(before > Duration::ZERO);
        for already_paused in [false, true] {
            if already_paused {
                app.world_mut().resource_mut::<Time<Virtual>>().pause();
            }
            device.output.device_error(false, true);
            let began = Instant::now();
            device.poll(app.world_mut()).unwrap();
            while device.recovering {
                assert!(
                    began.elapsed() < Duration::from_secs(10),
                    "device recovery timed out"
                );
                std::thread::sleep(Duration::from_millis(2));
                device.poll(app.world_mut()).unwrap();
            }
            assert!(device.stream.as_ref().unwrap().silent);
            assert_eq!(
                app.world().resource::<Time<Virtual>>().is_paused(),
                already_paused
            );
            std::thread::sleep(Duration::from_millis(300));
            device.output.check().unwrap();
            assert_eq!(handle.epoch, 1);
            assert!(handle.position() > before);
        }
        eprintln!(
            "Muted device recovery passed: {:?}",
            device.output.diagnostics()
        );
    }
}
