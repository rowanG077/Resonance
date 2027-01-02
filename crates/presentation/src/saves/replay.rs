//! Native scenarios: wait for a game event, hold input, and capture.
mod events;
mod frame;
pub(crate) use frame::screenshot_held;
mod input;
mod observation;
mod scene;
use super::*;
use crate::prelude::*;
use crate::screenshot::{Delivery, Writes};
use crate::{Clock, diagnostics::policy};
use bevy::time::TimeUpdateStrategy;
pub(crate) use events::Event;
use events::{dialogue_ready, menu_state};
pub use input::Key;
pub(super) use input::send_input;
pub(crate) use input::{ScenarioInput, install_benchmark_replay, scenario_consumed};
use input::{install_cursor, settle_cursor};
use observation::observe;
use resonance_game::menu::Page as MenuPage;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

pub(crate) use scene::diagnostic as recording_scene;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointReplay {
    pub version: u32,
    steps: Arc<Vec<Step>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Step {
    Hold {
        keys: Vec<Key>,
        updates: u32,
    },
    Wait {
        until: Event,
        #[serde(default)]
        keys: Vec<Key>,
        /// Send a fresh one-update key press at this interval while waiting.
        tap_every: Option<u32>,
        max_updates: u32,
    },
    /// Acknowledge revealed, finished speech through ordinary field input.
    AdvanceDialogue {
        until: Event,
        max_updates: u32,
    },
    Capture {
        name: String,
    },
    /// Request a field transition, entering at the game's own destination
    /// point; for fields no save starts in.
    Travel {
        map: u32,
    },
}

impl Step {
    fn keys(&self) -> &[Key] {
        match self {
            Self::Hold { keys, .. } | Self::Wait { keys, .. } => keys,
            Self::AdvanceDialogue { .. } => &[Key::Interact],
            Self::Capture { .. } | Self::Travel { .. } => &[],
        }
    }

    /// None advances immediately. Some(&[]) holds the boundary without a
    /// press, e.g. while waiting for an earlier travel request or a capture.
    fn input(&self, world: &mut World, elapsed: u32) -> Result<Option<&[Key]>> {
        let (until, limit) = match self {
            Self::Hold { updates, .. } => return Ok((elapsed < *updates).then(|| self.keys())),
            Self::Wait {
                until, max_updates, ..
            }
            | Self::AdvanceDialogue { until, max_updates } => (until, *max_updates),
            Self::Capture { .. } => return Ok(Some(&[])),
            Self::Travel { map } => {
                if world.contains_resource::<new_game::Request>() {
                    return Ok(Some(&[]));
                }
                let mut session = world
                    .get_resource_mut::<new_game::Session>()
                    .context("scenario travel requires a session")?;
                // A second travel step cannot replace a destination before
                // the transition schedule has had a chance to accept it.
                if session.events.world.field_transition.is_some()
                    || session.events.world.world_transition.is_some()
                {
                    return Ok(Some(&[]));
                }
                let field = session.data().namespace.native_key(*map)?;
                let events = &mut session.events;
                let resources = events.resources().clone();
                events
                    .world
                    .request_destination(
                        resonance_events::SceneDestination::Field {
                            field,
                            position: [-100., -100., 0.],
                            heading: 0.,
                        },
                        &resources,
                    )
                    .map_err(anyhow::Error::msg)?;
                return Ok(None);
            }
        };
        // The event can become true on the last permitted update.
        if until.matches(world)? {
            return Ok(None);
        }
        if elapsed >= limit {
            let menu = match self {
                Self::Wait { .. } => menu_state(world),
                _ => String::new(),
            };
            anyhow::bail!(
                "did not reach {until:?} within {limit} updates; scene: {:?}{menu}",
                recording_scene(world)
            );
        }
        let press = match self {
            Self::AdvanceDialogue { .. } => {
                elapsed.is_multiple_of(2)
                    && scene::phase(world)? == scene::Phase::Field
                    && dialogue_ready(world)
            }
            Self::Wait {
                tap_every: Some(period),
                ..
            } => elapsed.is_multiple_of(*period),
            _ => true,
        };
        Ok(Some(if press { self.keys() } else { &[] }))
    }

    pub(crate) fn wait(until: Event, max_updates: u32) -> Self {
        Self::Wait {
            until,
            keys: Vec::new(),
            tap_every: None,
            max_updates,
        }
    }
    pub(crate) fn select(until: Event, key: Key) -> Self {
        Self::Wait {
            until,
            keys: vec![key],
            tap_every: Some(2),
            max_updates: 120,
        }
    }
    pub(crate) fn capture(name: impl Into<String>) -> Self {
        Self::Capture { name: name.into() }
    }
    pub(crate) fn hold(keys: impl Into<Vec<Key>>, updates: u32) -> Self {
        Self::Hold {
            keys: keys.into(),
            updates,
        }
    }

    pub(crate) fn tap(key: Key) -> [Self; 2] {
        [Self::hold([key], 1), Self::hold([], 1)]
    }
}

impl CheckpointReplay {
    pub(crate) fn new(steps: Vec<Step>) -> Self {
        Self {
            version: 2,
            steps: Arc::new(steps),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.prepare(false).map(|_| ())
    }

    /// Validate the scenario once and retain the expected number of captures
    /// for the final write check.
    pub(crate) fn prepare(&self, gamepad: bool) -> Result<Recording<'_>> {
        (self.version == 2 && !self.steps.is_empty())
            .require("invalid native replay version or empty scenario")?;
        let mut budget = 0u32;
        let mut names = BTreeSet::new();
        for step in self.steps.iter() {
            let updates = match step {
                Step::Capture { name } => {
                    let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
                    ((1..=64).contains(&name.len())
                        && name.bytes().all(allowed)
                        && names.insert(name))
                    .require("invalid or duplicate capture name")?;
                    continue;
                }
                Step::Travel { .. } => continue,
                Step::Hold { updates, .. } => *updates,
                Step::Wait {
                    until, max_updates, ..
                }
                | Step::AdvanceDialogue { until, max_updates } => {
                    if let Step::Wait {
                        tap_every: Some(period),
                        ..
                    } = step
                    {
                        (2..=*max_updates)
                            .contains(period)
                            .require("invalid replay key repeat interval")?;
                    }
                    if let Event::Dialogue { contains } = until {
                        (!contains.is_empty()).require("dialogue condition needs text")?;
                    }
                    *max_updates
                }
            };
            let keys = step.keys();
            ((1..=36_000).contains(&updates)
                && keys.len() <= 10
                && keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k)))
            .require("invalid replay duration or duplicate keys")?;
            (!gamepad || keys.iter().all(|key| key.button().is_some()))
                .require("scenario uses a key without a controller binding")?;
            budget = budget
                .checked_add(updates)
                .context("replay duration overflow")?;
        }
        (
            // Voiced story sequences can span several battles without a
            // saveable field checkpoint. Keep each wait bounded separately.
            budget <= 180_000 && (1..=512).contains(&names.len())
        )
        .require("replay exceeds recording limits")?;
        Ok(Recording {
            spec: self,
            capture_count: names.len(),
            gamepad,
        })
    }
}

/// Recording policy is shared with the live application's diagnostic session.
#[derive(Default)]
pub struct CheckpointRecordingOptions {
    pub assets: PathBuf,
    pub output: PathBuf,
    pub saves: SaveOptions,
    pub resolution: crate::Resolution,
    /// Explicit content layers, in the same order as the game command line.
    pub mods: Vec<PathBuf>,
    /// Record the same lighting path as the player's `--classic-lighting` option.
    pub classic_lighting: bool,
    pub paranoid: bool,
    pub window: bool,
    /// Send raw controller events through the ordinary input system.
    pub gamepad: bool,
    /// Start a fixture encounter through ordinary battle preparation and ownership.
    pub encounter: Option<resonance_events::battle::Setup>,
}

impl CheckpointRecordingOptions {
    fn app(&self) -> Result<App> {
        let output = &self.output;
        (!output.exists()).require("probe output must be a fresh directory")?;
        fs::create_dir_all(output)?;
        let mut saves = self.saves.clone();
        saves.directory.get_or_insert_with(|| output.join("slots"));
        let options = crate::RunOptions {
            mods: self.mods.clone(),
            classic_lighting: self.classic_lighting,
            paranoid: self.paranoid,
            ..crate::RunOptions::scenario(
                &self.assets,
                saves,
                (!self.window).then(|| output.join("unused.png")),
            )
        };
        let (mut app, _) = crate::build_app_with_display(options, self.resolution)?;
        if !self.window {
            bevy::app::ScheduleRunnerPlugin::run_loop(Duration::ZERO).build(&mut app);
        }
        Ok(app)
    }

    pub fn record(self, spec: &CheckpointReplay) -> Result<()> {
        let recording = spec.prepare(self.gamepad)?;
        if self.window {
            (!self.gamepad).require("window replay currently uses keyboard input")?;
            (self.encounter.is_none() && self.saves.load.is_some())
                .require("window replay needs a checkpoint")?;
            return record_window(self.app()?, self.output, spec);
        }
        let mut app = self.app()?;
        if let Some(setup) = self.encounter {
            encounter(&mut app, setup, None);
        }
        recording.run(app, Destination::Recording(&self.output))
    }
}

/// Menu and travel probes use strict device-free checkpoint recordings.
pub(super) fn probe(
    root: &Path,
    output: &Path,
    save: Option<&Path>,
    save_directory: Option<&Path>,
) -> Result<App> {
    CheckpointRecordingOptions {
        assets: root.to_owned(),
        output: output.to_owned(),
        saves: SaveOptions {
            directory: save_directory.map(Path::to_owned),
            load: save.map(Path::to_owned),
        },
        paranoid: true,
        ..default()
    }
    .app()
}

/// Both benchmark and fixture encounters start once the field has control.
/// Benchmark replays start immediately, ordinary entry has a field baseline.
pub(crate) fn encounter(
    app: &mut App,
    setup: resonance_events::battle::Setup,
    baseline: Option<u64>,
) {
    let mut ready_since = None;
    let mut requested = false;
    app.add_systems(Update, move |world: &mut World| {
        if requested
            || !new_game::scene_ready(world)
            || !world.contains_resource::<crate::field_audio::Control>()
        {
            return;
        }
        let Some(mut session) = world.get_resource_mut::<new_game::Session>() else {
            return;
        };
        if !session.is_field() || !session.field().player_has_control() {
            return;
        }
        let elapsed = ready_since.get_or_insert_with(Instant::now).elapsed();
        if elapsed.as_secs() < baseline.unwrap_or(0) {
            return;
        }
        requested = true;
        let result = session.events.world.request_battle(setup.clone());
        if baseline.is_some() {
            result.expect("benchmark encounter");
        } else if let Err(error) = result {
            error!("Battle fixture failed: {error}");
            world.write_message(AppExit::error());
        }
    });
}

fn unprepared(world: &World) -> u64 {
    world
        .resource::<loading::Resident>()
        .unprepared_reads
        .load(Ordering::Relaxed)
}

/// Publish the final scene report before signalling completion. Benchmarks
/// also require a clean run. The live window probe records validity separately.
fn finish_live(
    world: &mut World,
    updates: u32,
    output: &Path,
    completed: &AtomicBool,
    requested: Option<u32>,
) -> Result<()> {
    let reads = unprepared(world);
    let diagnostics = policy(world).entries();
    let valid = reads == 0 && diagnostics.is_empty();
    let mut report = json!({
        "complete":true, "valid":valid,
        "updates":updates,
        "unprepared_reads":reads, "diagnostics":diagnostics,
    });
    if let Some(count) = requested {
        report["source"] = "live_window".into();
        report["silent"] = true.into();
        report["captures"] = count.into();
    } else {
        report["source"] = "wall_clock_benchmark".into();
        report["captures"] = "markers_only".into();
    }
    fs::write(
        output.join("recording.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    (requested.is_some() || valid)
        .require("benchmark replay reported diagnostics or unprepared reads")?;
    completed.store(true, Ordering::Release);
    world.write_message(AppExit::Success);
    Ok(())
}

/// Record ordinary input through the player's window loop and wall clock.
fn record_window(mut app: App, output: PathBuf, spec: &CheckpointReplay) -> Result<()> {
    use bevy::render::view::screenshot::Screenshot;
    install_cursor(&mut app, spec.steps.clone(), None)?;
    let started = Instant::now();
    let writes = Arc::new(Writes::default());
    let finished = Arc::new(AtomicBool::new(false));
    let completed = finished.clone();
    let mut requested = 0;
    app.add_systems(
        Last,
        input::observe_live("Window", move |world, cursor| {
            (started.elapsed().as_secs() < 180).require("window replay timed out")?;
            (!cursor.failed).require("window replay input failed")?;
            if let Some(name) = cursor.capture() {
                fs::write(
                    output.join(format!("{name}.json")),
                    serde_json::to_vec_pretty(&recording_scene(world)?)?,
                )?;
                let path = output.join(format!("{name}.png"));
                world
                    .spawn(Screenshot::primary_window())
                    .observe(Delivery::Window(writes.clone()).to(path));
                cursor.index += 1;
                requested += 1;
            } else if cursor.complete() && writes.written.load(Ordering::Acquire) == requested {
                finish_live(world, cursor.updates, &output, &completed, Some(requested))?;
            }
            Ok(())
        }),
    );
    (app.run() == AppExit::Success && finished.load(Ordering::Acquire))
        .require("window replay did not complete")
}

pub(crate) struct Recording<'a> {
    spec: &'a CheckpointReplay,
    capture_count: usize,
    gamepad: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Destination<'a> {
    Recording(&'a Path),
    Image(&'a Path),
}

fn tick_app(app: &mut App, duration: Duration) -> Result<()> {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(duration));
    app.update();
    crate::playthrough::check_exit(app)
}

impl Recording<'_> {
    pub(crate) fn run(self, mut app: App, output: Destination<'_>) -> Result<()> {
        let Self {
            spec,
            capture_count,
            gamepad,
        } = self;
        if let Destination::Image(_) = output {
            (capture_count == 1).require("single-image scenario requires one capture")?;
        }
        let app = &mut app;
        let pad = gamepad.then(|| app.world_mut().spawn(Gamepad::default()).id());
        install_cursor(app, spec.steps.clone(), pad)?;
        match output {
            Destination::Recording(directory) => {
                let replay = directory.join("replay.json");
                (!replay.exists()).require("replay output already exists")?;
                fs::create_dir_all(directory)?;
                fs::write(replay, serde_json::to_vec_pretty(spec)?)?;
            }
            Destination::Image(path) => {
                (!path.exists() && !path.with_extension("json").exists())
                    .require("capture output already exists")?;
                if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    fs::create_dir_all(parent)?;
                }
            }
        }
        let mut offline = Offline::start(app)?;
        let diagnostics = policy(app.world());
        // This snapshot was taken at load publication, before the Restore entry
        // was queued. Save eligibility is gameplay state, not a loading fence.
        let session = app.world().get_resource::<new_game::Session>();
        let initial = session.and_then(|session| session.restored_checkpoint.clone());
        // Record the namespace admitted at the start. Travel or a return to
        // the title during the replay can replace or retire this session.
        let identity = session
            .map(|session| &session.data().namespace)
            .or_else(|| {
                app.world()
                    .get_resource::<crate::loading::Resident>()?
                    .library
                    .as_ref()
            })
            .map(|library| {
                json!({
                    "descriptor": library.descriptor(),
                    "text": library.language(), "audio": library.audio_language(),
                    "mods": library.manifests().collect::<Vec<_>>(),
                })
            });
        let mut wave = match output {
            Destination::Recording(directory) => Some(hound::WavWriter::create(
                directory.join("audio.partial.wav"),
                crate::field_audio::PCM_SPEC,
            )?),
            Destination::Image(_) => None,
        };
        let writes = Arc::new(Writes::default());
        let mut captures = Vec::new();
        let began = Instant::now();
        loop {
            settle_cursor(app.world_mut());
            let cursor = app.world().resource::<ScenarioInput>();
            if cursor.complete() || cursor.failed {
                break;
            }
            if let Some(name) = cursor.capture().map(str::to_owned) {
                wait_ready(app, &mut offline.timed_out)?;
                let result = screenshot_held(
                    app,
                    match output {
                        Destination::Recording(directory) => directory.join(format!("{name}.png")),
                        Destination::Image(path) => path.to_owned(),
                    },
                    &writes,
                    None,
                );
                if writes.failed.load(Ordering::Acquire) {
                    result?;
                    anyhow::bail!("checkpoint capture write failed");
                }
                let sample = diagnostics.attempt("checkpoint capture", result)?;
                let updates = app.world().resource::<ScenarioInput>().updates;
                if let Some(capture) = diagnostics.attempt(
                    "checkpoint observation",
                    observe(app.world_mut(), &name, updates, offline.frames, sample),
                )? {
                    captures.push(capture);
                }
                app.world_mut()
                    .resource_mut::<crate::movie::Playback>()
                    .release_capture();
                app.world_mut().resource_mut::<ScenarioInput>().index += 1;
                continue;
            }
            if began.elapsed().as_secs() >= 600 {
                diagnostics.report("checkpoint replay", anyhow::anyhow!("scenario timed out"))?;
                break;
            }
            offline.advance(app, wave.as_mut())?;
        }
        let cursor = app.world().resource::<ScenarioInput>();
        let updates = cursor.updates;
        let completed_steps = cursor.index;
        (!writes.failed.load(Ordering::Acquire)).require("checkpoint capture write failed")?;
        if writes.written.load(Ordering::Acquire) as usize != capture_count {
            diagnostics.report(
                "checkpoint captures",
                anyhow::anyhow!("scenario did not write every capture"),
            )?;
        }
        let unprepared = unprepared(app.world());
        let resolution = app.world().resource::<crate::display::Display>().0;
        let final_scene =
            diagnostics.attempt("checkpoint final scene", recording_scene(app.world()))?;
        if let (Destination::Recording(directory), Some(wave)) = (output, wave) {
            finish_recording(
                directory,
                &diagnostics,
                wave,
                unprepared,
                json!({
                    "complete":completed_steps == spec.steps.len(), "completed_steps":completed_steps,
                    "updates":updates, "audio_frames":offline.frames, "audio_device":false, "keyboard_input":!gamepad, "gamepad_input":gamepad,
                    "width":resolution.width, "height":resolution.height, "unprepared_reads":unprepared,
                    "output_stage":app.world().resource::<crate::display::OutputStage>(),
                    "identity":identity, "initial":initial, "captures":captures, "final_scene":final_scene,
                    "save_version":resonance_formats::save::VERSION,
                    "audio_commands":app.world().resource::<crate::field_audio::Trace>().0,
                }),
            )?;
        } else if let Destination::Image(path) = output {
            report_unprepared(&diagnostics, unprepared)?;
            let sidecar = path.with_extension("json");
            let mut metadata = match fs::read(&sidecar) {
                Ok(bytes) => serde_json::from_slice(&bytes)?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
                Err(error) => return Err(error.into()),
            };
            metadata["complete"] = json!(completed_steps == spec.steps.len());
            metadata["completed_steps"] = json!(completed_steps);
            publish_metadata(&sidecar, &diagnostics, metadata)?;
        }
        Ok(())
    }
}

/// Run silent probes and recordings on a common native clock. The offline
/// mixer still consumes each audible frame when no waveform is requested.
pub(super) struct Offline {
    mixer: resonance_audio::playback::Control,
    audio: resonance_audio::playback::Offline,
    timed_out: bool,
    updates: u32,
    frames: u64,
}

impl Offline {
    pub(super) fn start(app: &mut App) -> Result<Self> {
        crate::finish_plugins(app, 60, "scenario renderer setup timed out", |_| {})?;
        // Startup creates the live scene owners. This is the only unconditional
        // zero-time update; preparation waits pump only while genuinely unready.
        tick_app(app, Duration::ZERO)?;
        let (mixer, audio) = resonance_audio::playback::Offline::new();
        let diagnostics = policy(app.world());
        crate::audio::validate_startup(app, true, true)?;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.init_resource::<crate::field_audio::Trace>();
        let mut timed_out = false;
        wait_ready(app, &mut timed_out)?;
        diagnostics.attempt(
            "checkpoint audio attachment",
            crate::audio_output::attach_players(app.world_mut(), &mixer),
        )?;
        Ok(Self {
            mixer,
            audio,
            timed_out,
            updates: 0,
            frames: 0,
        })
    }

    pub(super) fn advance(
        &mut self,
        app: &mut App,
        mut wave: Option<&mut hound::WavWriter<std::io::BufWriter<fs::File>>>,
    ) -> Result<()> {
        let before = app.world().resource::<Clock>().0.tick();
        tick_app(app, resonance_game::clock::UPDATE_STEP)?;
        wait_ready(app, &mut self.timed_out)?;
        let diagnostics = policy(app.world());
        diagnostics.attempt(
            "checkpoint audio attachment",
            crate::audio_output::attach_players(app.world_mut(), &self.mixer),
        )?;
        let world = app.world();
        self.updates = match world.get_resource::<ScenarioInput>() {
            Some(input) => input.updates,
            None => self.updates + u32::from(before != world.resource::<Clock>().0.tick()),
        };
        let end = u64::from(self.updates)
            * u64::from(crate::field_audio::PCM_SPEC.sample_rate)
            * resonance_game::clock::UPDATE_RATE_DENOMINATOR
            / resonance_game::clock::UPDATE_RATE_NUMERATOR;
        diagnostics.attempt(
            "replay movie audio",
            world
                .resource::<crate::movie::Playback>()
                .wait_for_audio(end - self.frames),
        )?;
        for _ in self.frames..end {
            for _ in 0..2 {
                let sample = self
                    .audio
                    .next()
                    .context("checkpoint audio stopped")
                    .and_then(|sample| {
                        sample.is_finite().require("nonfinite checkpoint audio")?;
                        Ok(sample)
                    });
                let sample = diagnostics
                    .attempt("checkpoint audio", sample)?
                    .unwrap_or(0.);
                if let Some(wave) = wave.as_mut() {
                    wave.write_sample((sample * 32768.).round().clamp(-32768., 32767.) as i16)?;
                }
            }
        }
        if let Some(control) = world.get_resource::<crate::field_audio::Control>() {
            diagnostics.attempt("checkpoint audio", control.check())?;
        }
        self.frames = end;
        Ok(())
    }
}

fn report_unprepared(diagnostics: &Diagnostics, unprepared_reads: u64) -> Result<()> {
    if unprepared_reads != 0 {
        diagnostics.report(
            "checkpoint unprepared reads",
            anyhow::anyhow!("checkpoint replay read an unprepared asset"),
        )?;
    }
    Ok(())
}

fn finish_recording<W: std::io::Write + std::io::Seek>(
    output: &Path,
    diagnostics: &Diagnostics,
    wave: hound::WavWriter<W>,
    unprepared_reads: u64,
    metadata: Value,
) -> Result<()> {
    wave.finalize()?;
    fs::rename(output.join("audio.partial.wav"), output.join("audio.wav"))?;
    report_unprepared(diagnostics, unprepared_reads)?;
    publish_metadata(&output.join("recording.json"), diagnostics, metadata)
}

fn publish_metadata(path: &Path, diagnostics: &Diagnostics, mut metadata: Value) -> Result<()> {
    metadata["mode"] = json!(if diagnostics.paranoid() {
        "paranoid"
    } else {
        "tolerant"
    });
    metadata["paranoid"] = json!(diagnostics.paranoid());
    let valid = metadata["complete"] == true && !diagnostics.has_errors();
    metadata["valid"] = json!(valid);
    metadata["diagnostics"] = serde_json::to_value(diagnostics.entries())?;
    fs::write(path, serde_json::to_vec_pretty(&metadata)?)?;
    valid.require_with(|| {
        format!(
            "scenario validation failed; diagnostics: {}",
            path.display()
        )
    })
}

pub(crate) fn assert_checkpoint(
    actual: &FieldCheckpoint,
    expected: &FieldCheckpoint,
) -> Result<()> {
    (actual.progress.tick >= expected.progress.tick)
        .require("save/load moved the event clock backwards")?;
    // Compare the published load before ordinary gameplay. Field construction
    // advances the event clock; every other saved value must survive exactly.
    let mut actual = actual.clone();
    actual.progress.tick = expected.progress.tick;
    (serde_json::to_value(actual)? == serde_json::to_value(expected)?)
        .require("save/load changed checkpoint state")
}

pub(super) fn wait_ready(app: &mut App, timed_out: &mut bool) -> Result<()> {
    let diagnostics = policy(app.world());
    let preparation_error = |message: &'static str| {
        diagnostics.report("checkpoint preparation", anyhow::anyhow!(message))
    };
    let began = Instant::now();
    loop {
        let world = app.world_mut();
        let Some(phase) = diagnostics.attempt("checkpoint scene owner", scene::phase(world))?
        else {
            return Ok(());
        };
        if scene::ready(world, phase) {
            *timed_out = false;
            return Ok(());
        }
        // A timed-out scene can still receive ordinary updates and diagnostics.
        // Retry the bounded preparation wait only after readiness has recovered.
        if *timed_out {
            return Ok(());
        }
        let battle = world.get_resource::<crate::battle::Owner>();
        if battle.is_some_and(|battle| battle.failed()) {
            preparation_error("battle preparation failed during checkpoint replay")?;
            return Ok(());
        }
        let battle_clock = battle.and_then(|battle| battle.capture_clock());
        let presentation_tick = world.resource::<Clock>().0.tick();
        let field_tick = (phase == scene::Phase::Field).then(|| {
            let field = world.resource::<new_game::Session>().field();
            (field.field.clone(), field.events.tick())
        });
        let timeout = if battle.is_some() { 120 } else { 60 };
        if began.elapsed().as_secs() >= timeout {
            preparation_error("checkpoint scene preparation timed out")?;
            *timed_out = true;
            return Ok(());
        }
        // Rendering the same frozen scene competes with CPU preparation,
        // especially on software GPUs. Resume updates when the worker finishes
        // so normal installation, error handling and GPU warmup still run.
        if scene::preparing(app.world()) {
            thread::sleep(Duration::from_millis(1));
            continue;
        }
        tick_app(app, Duration::ZERO)?;
        let world = app.world_mut();
        if world.resource::<Clock>().0.tick() != presentation_tick {
            preparation_error("presentation advanced during checkpoint preparation")?;
        }
        if let Some((map, tick)) = field_tick
            && let Some(session) = world.get_resource::<new_game::Session>()
            && session.is_field()
            && session.field_key() == Some(&map)
            && session.field().events.tick() != tick
        {
            preparation_error("field advanced during checkpoint preparation")?;
        }
        if let Some(clock) = battle_clock
            && world
                .get_resource::<crate::battle::Owner>()
                .and_then(|battle| battle.capture_clock())
                != Some(clock)
        {
            preparation_error("battle advanced during checkpoint preparation")?;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

#[cfg(test)]
mod tests;
