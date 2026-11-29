//! Native scenarios: wait for a game event, hold input, and capture.
mod events;
mod input;
mod observation;
mod scene;
use super::*;
use crate::{Clock, diagnostics::policy};
use bevy::{app::PluginsState, time::TimeUpdateStrategy};
pub(crate) use events::{Event, MenuPage};
use events::{dialogue_ready, menu_state};
pub use input::Key;
pub(crate) use input::{ScenarioInput, install_benchmark_replay, scenario_consumed};
use input::{install_cursor, settle_cursor};
use observation::observe;
use resonance_content::diagnostics::Diagnostics;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    thread,
};
use std::{sync::Arc, time::Duration};

pub(crate) use scene::diagnostic as recording_scene;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointReplay {
    pub version: u32,
    steps: Vec<Step>,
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

    fn input(&self, world: &World, elapsed: u32) -> Result<Option<&[Key]>> {
        let (until, limit) = match self {
            Self::Hold { updates, .. } => return Ok((elapsed < *updates).then(|| self.keys())),
            Self::Wait {
                until, max_updates, ..
            }
            | Self::AdvanceDialogue { until, max_updates } => (until, *max_updates),
            Self::Capture { .. } | Self::Travel { .. } => return Ok(None),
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
        Self { version: 2, steps }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.prepare(false).map(|_| ())
    }

    /// Validate the scenario once and retain the expected number of captures
    /// for the final write check.
    fn prepare(&self, gamepad: bool) -> Result<Recording<'_>> {
        ensure!(
            self.version == 2 && !self.steps.is_empty(),
            "invalid native replay version or empty scenario"
        );
        let mut budget = 0u32;
        let mut names = BTreeSet::new();
        for step in &self.steps {
            let updates = match step {
                Step::Capture { name } => {
                    let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
                    ensure!(
                        (1..=64).contains(&name.len())
                            && name.bytes().all(allowed)
                            && names.insert(name),
                        "invalid or duplicate capture name"
                    );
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
                        ensure!(
                            (2..=*max_updates).contains(period),
                            "invalid replay key repeat interval"
                        );
                    }
                    if let Event::Dialogue { contains } = until {
                        ensure!(!contains.is_empty(), "dialogue condition needs text");
                    }
                    *max_updates
                }
            };
            let keys = step.keys();
            ensure!(
                (1..=36_000).contains(&updates)
                    && keys.len() <= 10
                    && keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k)),
                "invalid replay duration or duplicate keys"
            );
            budget = budget
                .checked_add(updates)
                .context("replay duration overflow")?;
        }
        ensure!(
            // Voiced story sequences can span several battles without a
            // saveable field checkpoint. Keep each wait bounded separately.
            budget <= 180_000 && (1..=512).contains(&names.len()),
            "replay exceeds recording limits"
        );
        Ok(Recording {
            spec: self,
            capture_count: names.len(),
            gamepad,
        })
    }
}

/// Recording policy is shared with the live application's diagnostic session.
#[derive(Default)]
pub struct CheckpointRecordingOptions<'a> {
    pub resolution: crate::Resolution,
    pub save_directory: Option<&'a Path>,
    /// Explicit content layers, in the same order as the game command line.
    pub mods: &'a [PathBuf],
    pub paranoid: bool,
    /// Send raw controller events through the ordinary input system.
    pub gamepad: bool,
}

impl CheckpointRecordingOptions<'_> {
    fn app(&self, root: &Path, save: Option<&Path>, output: &Path, window: bool) -> Result<App> {
        harness::app_with_target(
            root,
            output,
            SaveOptions {
                directory: Some(
                    self.save_directory
                        .map_or_else(|| output.join("slots"), Path::to_path_buf),
                ),
                load: save.map(Path::to_path_buf),
            },
            self,
            window,
        )
    }
}

pub fn record_new_game(
    root: &Path,
    output: &Path,
    spec: &CheckpointReplay,
    options: CheckpointRecordingOptions<'_>,
) -> Result<()> {
    record(root, None, output, spec, options)
}

pub fn record_checkpoint(
    root: &Path,
    save: &Path,
    output: &Path,
    spec: &CheckpointReplay,
    options: CheckpointRecordingOptions<'_>,
) -> Result<()> {
    record(root, Some(save), output, spec, options)
}

/// Start a fixture encounter through ordinary preparation and battle ownership.
pub fn record_battle(
    root: &Path,
    save: &Path,
    output: &Path,
    setup: resonance_events::battle::Setup,
    spec: &CheckpointReplay,
    options: CheckpointRecordingOptions<'_>,
) -> Result<()> {
    let recording = spec.prepare(options.gamepad)?;
    let mut app = options.app(root, Some(save), output, false)?;
    encounter(&mut app, setup, None);
    run_app(&mut app, Destination::Recording(output), recording)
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
        let result = session.events_mut().world.request_battle(setup.clone());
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
    output: &Path,
    completed: &AtomicBool,
    requested: Option<u32>,
) -> Result<()> {
    let reads = unprepared(world);
    let diagnostics = policy(world).entries();
    let valid = reads == 0 && diagnostics.is_empty();
    let mut report = json!({
        "complete":true, "valid":valid,
        "updates":world.resource::<ScenarioInput>().updates,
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
    ensure!(
        requested.is_some() || valid,
        "benchmark replay reported diagnostics or unprepared reads"
    );
    completed.store(true, Ordering::Release);
    world.write_message(AppExit::Success);
    Ok(())
}

/// Record ordinary input through the player's window loop and wall clock.
pub fn record_checkpoint_window(
    root: &Path,
    save: &Path,
    output: &Path,
    spec: &CheckpointReplay,
    options: CheckpointRecordingOptions<'_>,
) -> Result<()> {
    use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
    spec.validate()?;
    ensure!(
        !options.gamepad,
        "window replay currently uses keyboard input"
    );
    let mut app = options.app(root, Some(save), output, true)?;
    install_cursor(&mut app, spec.steps.clone(), None)?;
    let output = output.to_owned();
    let started = Instant::now();
    let written = Arc::new(AtomicU32::new(0));
    let finished = Arc::new(AtomicBool::new(false));
    let completed = finished.clone();
    let mut requested = 0;
    app.add_systems(Last, move |world: &mut World| {
        let result = (|| -> Result<()> {
            ensure!(started.elapsed().as_secs() < 180, "window replay timed out");
            let cursor = world.resource::<ScenarioInput>();
            ensure!(!cursor.failed, "window replay input failed");
            if let Some(name) = cursor.capture().map(str::to_owned) {
                fs::write(
                    output.join(format!("{name}.json")),
                    serde_json::to_vec_pretty(&recording_scene(world)?)?,
                )?;
                let path = output.join(format!("{name}.png"));
                let written = written.clone();
                world.spawn(Screenshot::primary_window()).observe(
                    move |event: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                        match crate::screenshot::write(&event.image, &path, None) {
                            Ok(()) => {
                                written.fetch_add(1, Ordering::Release);
                            }
                            Err(error) => {
                                error!("Window replay screenshot: {error:#}");
                                exit.write(AppExit::error());
                            }
                        }
                    },
                );
                world.resource_mut::<ScenarioInput>().index += 1;
                requested += 1;
            } else if cursor.complete() && written.load(Ordering::Acquire) == requested {
                finish_live(world, &output, &completed, Some(requested))?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            error!("Window replay: {error:#}");
            world.write_message(AppExit::error());
        }
    });
    ensure!(
        app.run() == AppExit::Success && finished.load(Ordering::Acquire),
        "window replay did not complete"
    );
    Ok(())
}

fn record(
    root: &Path,
    save: Option<&Path>,
    output: &Path,
    spec: &CheckpointReplay,
    options: CheckpointRecordingOptions<'_>,
) -> Result<()> {
    let recording = spec.prepare(options.gamepad)?;
    if options.gamepad {
        ensure!(
            spec.steps
                .iter()
                .flat_map(Step::keys)
                .all(|key| key.button().is_some()),
            "scenario uses a key without a controller binding"
        );
    }
    let mut app = options.app(root, save, output, false)?;
    run_app(&mut app, Destination::Recording(output), recording)
}

pub(crate) fn record_app(
    app: &mut App,
    output: &Path,
    spec: &CheckpointReplay,
    gamepad: bool,
) -> Result<()> {
    run_app(app, Destination::Recording(output), spec.prepare(gamepad)?)
}

pub(crate) fn capture_image(mut app: App, path: &Path, spec: &CheckpointReplay) -> Result<()> {
    let recording = spec.prepare(false)?;
    ensure!(
        recording.capture_count == 1,
        "single-image scenario requires one capture"
    );
    run_app(&mut app, Destination::Image(path), recording)
}

struct Recording<'a> {
    spec: &'a CheckpointReplay,
    capture_count: usize,
    gamepad: bool,
}

#[derive(Clone, Copy)]
enum Destination<'a> {
    Recording(&'a Path),
    Image(&'a Path),
}

fn tick_app(app: &mut App, duration: Duration) -> Result<()> {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(duration));
    app.update();
    crate::playthrough::check_exit(app)
}

fn run_app(app: &mut App, output: Destination<'_>, recording: Recording<'_>) -> Result<()> {
    let pad = recording
        .gamepad
        .then(|| app.world_mut().spawn(Gamepad::default()).id());
    install_cursor(app, recording.spec.steps.clone(), pad)?;
    let began = Instant::now();
    while app.plugins_state() == PluginsState::Adding {
        ensure!(
            began.elapsed().as_secs() < 60,
            "scenario renderer setup timed out"
        );
        bevy::tasks::tick_global_task_pools_on_main_thread();
        thread::sleep(Duration::from_millis(1));
    }
    app.finish();
    app.cleanup();
    // Startup creates the live scene owners. This is the only unconditional
    // zero-time update; preparation waits pump only while genuinely unready.
    tick_app(app, Duration::ZERO)?;
    let (mixer, mut audio) = resonance_audio::playback::Offline::new();
    match output {
        Destination::Recording(directory) => {
            let replay = directory.join("replay.json");
            ensure!(!replay.exists(), "replay output already exists");
            fs::create_dir_all(directory)?;
            fs::write(replay, serde_json::to_vec_pretty(recording.spec)?)?;
        }
        Destination::Image(path) => {
            ensure!(
                !path.exists() && !path.with_extension("json").exists(),
                "capture output already exists"
            );
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)?;
            }
        }
    }
    // Loading gets real preparation, never simulated disc time.
    let Recording {
        spec,
        capture_count,
        gamepad,
    } = recording;
    let diagnostics = policy(app.world());
    crate::audio::validate_startup(app, true, true)?;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.init_resource::<crate::field_audio::Trace>();
    let mut timed_out = false;
    wait_ready(app, &mut timed_out)?;
    // This snapshot was taken at load publication, before the Restore entry
    // was queued. Save eligibility is gameplay state, not a loading fence.
    let initial = app
        .world()
        .get_resource::<new_game::Session>()
        .and_then(|session| session.restored_checkpoint.clone());
    diagnostics.attempt(
        "checkpoint audio attachment",
        crate::audio_output::attach_players(app.world_mut(), &mixer),
    )?;
    let mut wave = match output {
        Destination::Recording(directory) => Some(hound::WavWriter::create(
            directory.join("audio.partial.wav"),
            crate::field_audio::PCM_SPEC,
        )?),
        Destination::Image(_) => None,
    };
    let failure = Arc::new(AtomicBool::new(false));
    let written = Arc::new(AtomicU32::new(0));
    let mut frames = 0u64;
    let mut captures = Vec::new();
    let began = Instant::now();
    loop {
        settle_cursor(app.world_mut());
        let cursor = app.world().resource::<ScenarioInput>();
        if cursor.complete() || cursor.failed {
            break;
        }
        if let Some(name) = cursor.capture().map(str::to_owned) {
            wait_ready(app, &mut timed_out)?;
            let result = crate::new_game_capture::screenshot_held(
                app,
                match output {
                    Destination::Recording(directory) => directory.join(format!("{name}.png")),
                    Destination::Image(path) => path.to_owned(),
                },
                failure.clone(),
                written.clone(),
            );
            if failure.load(Ordering::Acquire) {
                result?;
                anyhow::bail!("checkpoint capture write failed");
            }
            diagnostics.attempt("checkpoint capture", result)?;
            let updates = app.world().resource::<ScenarioInput>().updates;
            if let Some(capture) = diagnostics.attempt(
                "checkpoint observation",
                observe(app.world_mut(), &name, updates, frames),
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
        tick_app(app, resonance_game::clock::UPDATE_STEP)?;
        wait_ready(app, &mut timed_out)?;
        diagnostics.attempt(
            "checkpoint audio attachment",
            crate::audio_output::attach_players(app.world_mut(), &mixer),
        )?;
        frames = record_audio(app.world(), &diagnostics, frames, &mut audio, wave.as_mut())?;
    }
    let cursor = app.world().resource::<ScenarioInput>();
    let updates = cursor.updates;
    let completed_steps = cursor.index;
    ensure!(
        !failure.load(Ordering::Acquire),
        "checkpoint capture write failed"
    );
    if written.load(Ordering::Acquire) as usize != capture_count {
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
                "updates":updates, "audio_frames":frames, "audio_device":false, "keyboard_input":!gamepad, "gamepad_input":gamepad,
                "width":resolution.width, "height":resolution.height, "unprepared_reads":unprepared,
                "output_stage":app.world().resource::<crate::display::OutputStage>(),
                "initial":initial, "captures":captures, "final_scene":final_scene,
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

/// Render up to the exact fixed-update boundary, including silent image captures.
fn record_audio<W: std::io::Write + std::io::Seek>(
    world: &World,
    diagnostics: &Diagnostics,
    frames: u64,
    audio: &mut impl Iterator<Item = f32>,
    mut wave: Option<&mut hound::WavWriter<W>>,
) -> Result<u64> {
    let updates = world.resource::<ScenarioInput>().updates;
    let end = u64::from(updates)
        * u64::from(crate::field_audio::PCM_SPEC.sample_rate)
        * resonance_game::clock::UPDATE_RATE_DENOMINATOR
        / resonance_game::clock::UPDATE_RATE_NUMERATOR;
    diagnostics.attempt(
        "replay movie audio",
        world
            .resource::<crate::movie::Playback>()
            .wait_for_audio(end - frames),
    )?;
    for _ in frames..end {
        for _ in 0..2 {
            let sample = audio
                .next()
                .context("checkpoint audio stopped")
                .and_then(|sample| {
                    ensure!(sample.is_finite(), "nonfinite checkpoint audio");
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
    Ok(end)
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
    ensure!(
        valid,
        "scenario validation failed; diagnostics: {}",
        path.display()
    );
    Ok(())
}

pub(super) fn capture_from<'a>(report: &'a Value, name: &str) -> Result<&'a Value> {
    report["captures"]
        .as_array()
        .and_then(|captures| captures.iter().find(|capture| capture["name"] == name))
        .with_context(|| format!("missing scenario capture {name}"))
}

pub(crate) fn assert_checkpoint(
    actual: &FieldCheckpoint,
    expected: &FieldCheckpoint,
) -> Result<()> {
    ensure!(
        actual.progress.tick >= expected.progress.tick,
        "save/load moved the event clock backwards"
    );
    // Compare the published load before ordinary gameplay. Field construction
    // advances the event clock; every other saved value must survive exactly.
    let mut actual = actual.clone();
    actual.progress.tick = expected.progress.tick;
    ensure!(
        serde_json::to_value(actual)? == serde_json::to_value(expected)?,
        "save/load changed checkpoint state"
    );
    Ok(())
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
