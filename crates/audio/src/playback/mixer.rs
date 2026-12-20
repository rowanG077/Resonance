use super::{Clock, NativeFrame, Speed, clock::duration};
use anyhow::{Result, ensure};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{
            AtomicU8, AtomicU64,
            Ordering::{Acquire, Relaxed, Release},
        },
        mpsc::{self, Receiver, SyncSender},
    },
    time::Duration,
};

type Source = Box<dyn super::Source>;
type Factory = Box<dyn FnOnce() -> Result<Source> + Send>;

/// Output polling, source handles and new requests observe the same worker
/// failure. Only the first observer can take ownership of the original error.
struct Failure {
    original: Mutex<Option<anyhow::Error>>,
    report: String,
}

pub(super) struct Transport {
    pub(super) clock: Arc<Clock>,
    rendered: AtomicU64,
    next_epoch: AtomicU64,
    failure: OnceLock<Failure>,
}
impl Transport {
    pub(super) fn fail(&self, error: anyhow::Error) {
        let _ = self.failure.set(Failure {
            report: format!(
                "audio mixer failed: {error:#}\n\nOriginating audio worker backtrace:\n{:#}",
                error.backtrace()
            ),
            original: Mutex::new(Some(error)),
        });
    }

    pub(super) fn check(&self) -> Result<()> {
        let Some(fault) = self.failure.get() else {
            return Ok(());
        };
        let mut original = fault.original.lock().expect("audio fault lock poisoned");
        match original.take() {
            Some(error) => Err(error.context("audio mixer failed")),
            None => anyhow::bail!("{}", fault.report),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Priming,
    Playing,
    Paused,
    Draining,
    Stopped,
    Ended,
    Failed,
}
#[derive(Clone, Copy)]
struct Span {
    start: u64,
    // Source positions and rate use tenths of a source frame. Device positions
    // remain whole mix frames, including across pauses and speed changes.
    source: u64,
    source_end: u64,
    rate: u64,
}
// Even if playback changes rate every block, retain the span covering the
// audible cursor and every later span the output worker can have rendered.
const TIMELINE_SPANS: usize = super::output::HISTORY_FRAMES.div_ceil(super::SOURCE_BLOCK) + 1;
// Source and transport pauses are independent. Snapshot all reasons a source
// cannot run with a single load, including the two terminal conditions.
const PAUSED: u8 = 1;
const SUSPENDED: u8 = 2;
const STOPPED: u8 = 4;
const ENDED: u8 = 8;
struct Shared {
    transport: Arc<Transport>,
    at: u64,
    flags: AtomicU8,
    rate: AtomicU64,
    rendered_units: AtomicU64,
    timeline: Mutex<VecDeque<Span>>,
}
#[derive(Clone)]
pub struct Handle {
    shared: Arc<Shared>,
    pub epoch: u64,
}
impl Handle {
    /// Change playback rate without changing the source's own pause state.
    pub fn set_transport(&self, paused: bool, speed: Speed) {
        self.shared.set(SUSPENDED, paused);
        self.shared.rate.store(speed.tenths(), Release);
    }
    pub fn pause(&self) {
        self.shared.set(PAUSED, true);
    }
    pub fn play(&self) {
        self.shared.set(PAUSED, false);
    }
    pub fn stop(&self) {
        self.shared.set(STOPPED, true);
    }
    pub fn is_paused(&self) -> bool {
        self.shared.has(PAUSED | SUSPENDED)
    }
    pub fn position(&self) -> Duration {
        duration(self.audible_frames())
    }
    pub fn rendered_frames(&self) -> u64 {
        self.shared.rendered_units.load(Acquire) / 10
    }
    pub fn audible_frames(&self) -> u64 {
        let audible = self.shared.transport.clock.audible().0;
        let spans = self.shared.spans();
        let Some(span) = spans.iter().rev().find(|s| s.start <= audible) else {
            return 0;
        };
        let advance = (audible - span.start).saturating_mul(span.rate);
        span.source.saturating_add(advance).min(span.source_end) / 10
    }
    pub fn empty(&self) -> bool {
        self.shared.has(STOPPED)
            || (self.shared.has(ENDED) && self.audible_frames() >= self.rendered_frames())
    }
    pub fn state(&self) -> State {
        if self.shared.transport.failure.get().is_some() {
            return State::Failed;
        }
        if self.shared.has(STOPPED) {
            State::Stopped
        } else if self.empty() {
            State::Ended
        } else if self.is_paused() {
            State::Paused
        } else if self.shared.has(ENDED) {
            State::Draining
        } else if self.rendered_frames() == 0 {
            State::Priming
        } else {
            State::Playing
        }
    }
}
type Pending = (Factory, Arc<Shared>);
struct Playing {
    source: Source,
    state: Arc<Shared>,
    held: Option<[f32; 2]>,
    phase: u64,
}

impl Playing {
    fn read(&mut self) -> Result<Option<[f32; 2]>> {
        let Some([left, right]) = self.source.next() else {
            return Ok(None);
        };
        ensure!(
            left.is_finite() && right.is_finite(),
            "nonfinite source PCM"
        );
        Ok(Some([left, right]))
    }

    fn sample(&mut self, rate: u64) -> Result<([f32; 2], u64)> {
        // Whole-frame speeds preserve the original add/divide arithmetic.
        // Fractional speeds integrate tenths, carrying a held frame across
        // speed changes and arbitrary output block boundaries.
        let units = if self.phase == 0 && rate >= 10 { 1 } else { 10 };
        let target = rate * units / 10;
        let mut samples = [0.; 2];
        let mut read = 0;
        while read < target {
            if self.held.is_none() {
                self.held = self.read()?;
            }
            let Some(next) = self.held else { break };
            let amount = (units - self.phase).min(target - read);
            samples[0] += next[0] * amount as f32;
            samples[1] += next[1] * amount as f32;
            read += amount;
            self.phase += amount;
            if self.phase == units {
                self.phase = 0;
                self.held = None;
            }
        }
        if read > 0 {
            samples = samples.map(|v| v / read as f32);
        }
        Ok((samples, read * 10 / units))
    }
}
#[derive(Clone)]
pub struct Control {
    send: SyncSender<Pending>,
    transport: Arc<Transport>,
}
impl Control {
    /// Schedule at an absolute native mix frame; late requests use the earliest
    /// unwritten frame. An epoch owns all pause, stop and completion state.
    pub fn schedule(
        &self,
        at: NativeFrame,
        paused: bool,
        factory: impl FnOnce() -> Result<Source> + Send + 'static,
    ) -> Result<Handle> {
        self.transport.check()?;
        let handle = Handle {
            epoch: self.transport.next_epoch.fetch_add(1, Relaxed),
            shared: Arc::new(Shared {
                transport: self.transport.clone(),
                at: at.0,
                flags: AtomicU8::new(if paused { PAUSED } else { 0 }),
                rate: AtomicU64::new(Speed::Normal.tenths()),
                rendered_units: AtomicU64::new(0),
                timeline: Mutex::new(VecDeque::with_capacity(TIMELINE_SPANS)),
            }),
        };
        self.send
            .try_send((Box::new(factory), handle.shared.clone()))
            .map_err(|_| anyhow::anyhow!("audio source queue is full or stopped"))?;
        Ok(handle)
    }
    /// Initialize decoders on the mixer worker, including scene previews.
    pub fn attach(
        &self,
        paused: bool,
        asset: impl super::Decodable + Send + 'static,
    ) -> Result<Handle> {
        self.play(paused, move || {
            use super::Source as _;
            let source = asset.decoder();
            ensure!(
                source.sample_rate().get() == super::SOURCE_RATE,
                "source must be cooked to the native stereo mix rate"
            );
            Ok(Box::new(source))
        })
    }

    pub fn play(
        &self,
        paused: bool,
        factory: impl FnOnce() -> Result<Source> + Send + 'static,
    ) -> Result<Handle> {
        self.schedule(self.rendered(), paused, factory)
    }
    pub fn rendered(&self) -> NativeFrame {
        NativeFrame(self.transport.rendered.load(Acquire))
    }
}
/// The same mixer is driven by a live worker or explicitly by the recorder.
pub struct Mixer {
    receive: Receiver<Pending>,
    playing: Vec<Playing>,
    pub(super) transport: Arc<Transport>,
    pub(crate) frame: u64,
}
impl Mixer {
    pub fn new(clock: Arc<Clock>) -> (Control, Self) {
        let (send, receive) = mpsc::sync_channel(128);
        let transport = Arc::new(Transport {
            clock,
            rendered: AtomicU64::new(0),
            next_epoch: AtomicU64::new(1),
            failure: OnceLock::new(),
        });
        let control = Control {
            send,
            transport: transport.clone(),
        };
        let mixer = Self {
            receive,
            playing: Vec::with_capacity(16),
            transport,
            frame: 0,
        };
        (control, mixer)
    }
    pub fn render(&mut self, output: &mut [[f32; 2]]) -> Result<()> {
        for (factory, state) in self.receive.try_iter() {
            if state.has(STOPPED) {
                continue;
            }
            ensure!(self.playing.len() < 128, "audio source limit exceeded");
            self.playing.push(Playing {
                source: factory()?,
                state,
                held: None,
                phase: 0,
            });
        }
        output.fill([0.; 2]);
        for playing in &mut self.playing {
            let state = &playing.state;
            if state.flags.load(Acquire) != 0 {
                continue;
            }
            let start = state.at.max(self.frame);
            let offset = (start - self.frame).min(output.len() as u64) as usize;
            let rate = state.rate.load(Acquire);
            let mut consumed = 0;
            let mut ended = false;
            for frame in &mut output[offset..] {
                let (samples, read) = playing.sample(rate)?;
                frame[0] += samples[0];
                frame[1] += samples[1];
                consumed += read;
                if read < rate {
                    ended = !playing.source.is_pending();
                    break;
                }
            }
            if consumed != 0 {
                playing.state.publish(start, rate, consumed);
            }
            // An observer of ENDED must also see the final source endpoint.
            if ended {
                playing.state.set(ENDED, true);
            }
        }
        // All source destruction happens here, never in the device callback.
        self.playing.retain(|p| !p.state.has(STOPPED | ENDED));
        self.frame += output.len() as u64;
        self.transport.rendered.store(self.frame, Release);
        Ok(())
    }
}

impl Shared {
    fn has(&self, mask: u8) -> bool {
        self.flags.load(Acquire) & mask != 0
    }

    fn set(&self, flag: u8, value: bool) {
        if value {
            self.flags.fetch_or(flag, Release);
        } else {
            self.flags.fetch_and(!flag, Release);
        }
    }

    fn spans(&self) -> std::sync::MutexGuard<'_, VecDeque<Span>> {
        self.timeline.lock().expect("audio timeline poisoned")
    }

    fn publish(&self, start: u64, rate: u64, consumed: u64) {
        let source = self.rendered_units.load(Relaxed);
        let source_end = source + consumed;
        let mut spans = self.spans();
        // The committed source endpoint already accounts for fractional frames.
        // Merge only if extending the old rate to this start lands exactly there.
        if let Some(last) = spans.back_mut()
            && last.rate == rate
            && last.source_end == source
            && source - last.source == (start - last.start).saturating_mul(rate)
        {
            last.source_end = source_end;
        } else {
            if spans.len() == TIMELINE_SPANS {
                spans.pop_front();
            }
            spans.push_back(Span {
                start,
                rate,
                source,
                source_end,
            });
        }
        self.rendered_units.store(source_end, Release);
    }
}
pub struct Offline {
    mixer: Mixer,
    right: Option<f32>,
}
impl Offline {
    pub fn new() -> (Control, Self) {
        let clock = Arc::new(Clock::new(super::SOURCE_RATE));
        clock.manual(NativeFrame(0));
        let (control, mixer) = Mixer::new(clock);
        (control, Self { mixer, right: None })
    }
}
impl Iterator for Offline {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            self.mixer
                .transport
                .clock
                .manual(NativeFrame(self.mixer.frame));
            return Some(right);
        }
        let mut frame = [[0.; 2]];
        self.mixer
            .render(&mut frame)
            .expect("offline audio render failed");
        self.right = Some(frame[0][1]);
        Some(frame[0][0])
    }
}
