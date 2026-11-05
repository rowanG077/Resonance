//! Native scenarios: wait for a game event, hold input, and capture.
mod events;
mod input;
mod observation;
mod scene;
use super::*;
use crate::Clock;
use bevy::{app::PluginsState, time::TimeUpdateStrategy};
pub(crate) use events::{Event, MenuPage};
use events::{dialogue_ready, menu_state};
pub use input::Key;
pub(crate) use input::{ScenarioInput, install_benchmark_replay, scenario_consumed};
use input::{install_cursor, settle_cursor};
use observation::observe;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    thread,
};

pub(crate) fn recording_scene(world: &World) -> Result<serde_json::Value> {
    scene::diagnostic(world)
}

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
    /// Shared input semantics for offline recording and the live window probe.
    fn input(&self, world: &World, elapsed: u32) -> Result<Option<&[Key]>> {
        let (until, limit) = match self {
            Self::Hold { keys, updates } => {
                return Ok((elapsed < *updates).then_some(keys.as_slice()));
            }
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
            let menu = if matches!(self, Self::Wait { .. }) {
                menu_state(world)
            } else {
                String::new()
            };
            anyhow::bail!(
                "did not reach {until:?} within {limit} updates; scene: {:?}{menu}",
                recording_scene(world)
            );
        }
        if let Self::Wait {
            keys, tap_every, ..
        } = self
        {
            let press = tap_every.is_none_or(|period| elapsed.is_multiple_of(period));
            return Ok(Some(if press { keys } else { &[] }));
        }
        let ready = elapsed.is_multiple_of(2)
            && scene::phase(world)? == scene::Phase::Field
            && dialogue_ready(world);
        Ok(Some(if ready { &[Key::Interact] } else { &[] }))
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
            let (keys, updates): (&[Key], u32) = match step {
                Step::Hold { keys, updates } => (keys, *updates),
                Step::Wait {
                    keys,
                    tap_every,
                    max_updates,
                    until,
                } => {
                    ensure!(
                        tap_every.is_none_or(|period| period >= 2 && period <= *max_updates),
                        "invalid replay key repeat interval"
                    );
                    if let Event::Dialogue { contains } = until {
                        ensure!(!contains.is_empty(), "dialogue condition needs text");
                    }
                    (keys, *max_updates)
                }
                Step::AdvanceDialogue { until, max_updates } => {
                    if let Event::Dialogue { contains } = until {
                        ensure!(!contains.is_empty(), "dialogue condition needs text");
                    }
                    (&[], *max_updates)
                }
                Step::Capture { name } => {
                    ensure!(
                        !name.is_empty()
                            && name.len() <= 64
                            && name
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                            && names.insert(name),
                        "invalid or duplicate capture name"
                    );
                    continue;
                }
                Step::Travel { .. } => continue,
            };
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
    let mut requested = false;
    app.add_systems(Update, move |world: &mut World| {
        if requested
            || !new_game::scene_ready(world)
            || !world.contains_resource::<crate::field_audio::Control>()
        {
            return;
        }
        if let Some(mut session) = world.get_resource_mut::<new_game::Session>()
            && session.is_field()
            && session.field().player_has_control()
        {
            let result = session.events_mut().world.request_battle(setup.clone());
            requested = true;
            if let Err(error) = result {
                error!("Battle fixture failed: {error}");
                world.write_message(AppExit::error());
            }
        }
    });
    run_app(&mut app, Destination::Recording(output), recording)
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
    use std::sync::Arc;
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
                let unprepared = world
                    .resource::<loading::Resident>()
                    .unprepared_reads
                    .load(Ordering::Relaxed);
                let diagnostics = world
                    .resource::<crate::diagnostics::Diagnostics>()
                    .0
                    .entries();
                fs::write(
                    output.join("recording.json"),
                    serde_json::to_vec_pretty(&serde_json::json!({
                        "source": "live_window", "silent": true, "complete": true,
                        "valid": unprepared == 0 && diagnostics.is_empty(),
                        "updates": cursor.updates, "captures": requested,
                        "unprepared_reads": unprepared, "diagnostics": diagnostics,
                    }))?,
                )?;
                completed.store(true, Ordering::Release);
                world.write_message(AppExit::Success);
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
        for step in &spec.steps {
            if let Step::Hold { keys, .. } | Step::Wait { keys, .. } = step {
                ensure!(
                    keys.iter().all(|key| key.button().is_some()),
                    "scenario uses a key without a controller binding"
                );
            }
        }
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
        thread::sleep(std::time::Duration::from_millis(1));
    }
    app.finish();
    app.cleanup();
    // Startup creates the live scene owners. This is the only unconditional
    // zero-time update; preparation waits pump only while genuinely unready.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::ZERO,
    ));
    app.update();
    crate::playthrough::check_exit(app)?;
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
    record_live(app, output, recording, &mixer, &mut audio)
}

/// Continue an initialized application. Loading gets real preparation, never simulated disc time.
fn record_live(
    app: &mut App,
    output: Destination<'_>,
    Recording {
        spec,
        capture_count,
        gamepad,
    }: Recording<'_>,
    mixer: &resonance_audio::playback::Control,
    audio: &mut impl Iterator<Item = f32>,
) -> Result<()> {
    let diagnostics = app
        .world()
        .resource::<crate::diagnostics::Diagnostics>()
        .0
        .clone();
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
    diagnostics.attempt("checkpoint audio attachment", attach(app, mixer))?;
    let mut wave = match output {
        Destination::Recording(directory) => Some(hound::WavWriter::create(
            directory.join("audio.partial.wav"),
            crate::field_audio::PCM_SPEC,
        )?),
        Destination::Image(_) => None,
    };
    let failure = std::sync::Arc::new(AtomicBool::new(false));
    let written = std::sync::Arc::new(AtomicU32::new(0));
    let mut frames = 0u64;
    let mut captures = Vec::new();
    let began = Instant::now();
    loop {
        let _ = settle_cursor(app.world_mut());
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
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            resonance_game::clock::UPDATE_STEP,
        ));
        app.update();
        crate::playthrough::check_exit(app)?;
        wait_ready(app, &mut timed_out)?;
        diagnostics.attempt("checkpoint audio attachment", attach(app, mixer))?;
        frames = record_audio(app.world(), &diagnostics, frames, audio, wave.as_mut())?;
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
    let unprepared = app
        .world()
        .resource::<loading::Resident>()
        .unprepared_reads
        .load(Ordering::Relaxed);
    let resolution = app.world().resource::<crate::display::Display>().0;
    let final_scene =
        diagnostics.attempt("checkpoint final scene", recording_scene(app.world()))?;
    if let (Destination::Recording(directory), Some(wave)) = (output, wave) {
        finish_recording(
            directory,
            &diagnostics,
            wave,
            unprepared,
            serde_json::json!({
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
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
            Err(error) => return Err(error.into()),
        };
        metadata["complete"] = serde_json::json!(completed_steps == spec.steps.len());
        metadata["completed_steps"] = serde_json::json!(completed_steps);
        publish_metadata(&sidecar, &diagnostics, metadata)?;
    }
    Ok(())
}

/// Render up to the exact fixed-update boundary, including silent image captures.
fn record_audio<W: std::io::Write + std::io::Seek>(
    world: &World,
    diagnostics: &resonance_content::diagnostics::Diagnostics,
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

fn report_unprepared(
    diagnostics: &resonance_content::diagnostics::Diagnostics,
    unprepared_reads: u64,
) -> Result<()> {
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
    diagnostics: &resonance_content::diagnostics::Diagnostics,
    wave: hound::WavWriter<W>,
    unprepared_reads: u64,
    metadata: serde_json::Value,
) -> Result<()> {
    wave.finalize()?;
    fs::rename(output.join("audio.partial.wav"), output.join("audio.wav"))?;
    report_unprepared(diagnostics, unprepared_reads)?;
    publish_metadata(&output.join("recording.json"), diagnostics, metadata)
}

fn publish_metadata(
    path: &Path,
    diagnostics: &resonance_content::diagnostics::Diagnostics,
    mut metadata: serde_json::Value,
) -> Result<()> {
    metadata["mode"] = serde_json::json!(if diagnostics.paranoid() {
        "paranoid"
    } else {
        "tolerant"
    });
    metadata["paranoid"] = serde_json::json!(diagnostics.paranoid());
    let valid = metadata["complete"] == true && !diagnostics.has_errors();
    metadata["valid"] = serde_json::json!(valid);
    metadata["diagnostics"] = serde_json::to_value(diagnostics.entries())?;
    fs::write(path, serde_json::to_vec_pretty(&metadata)?)?;
    ensure!(
        valid,
        "scenario validation failed; diagnostics: {}",
        path.display()
    );
    Ok(())
}

pub(super) fn capture_from<'a>(
    report: &'a serde_json::Value,
    name: &str,
) -> Result<&'a serde_json::Value> {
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

fn attach(app: &mut App, mixer: &resonance_audio::playback::Control) -> Result<()> {
    crate::audio_output::attach_players(app.world_mut(), mixer)
}
pub(super) fn wait_ready(app: &mut App, timed_out: &mut bool) -> Result<()> {
    let diagnostics = app
        .world()
        .resource::<crate::diagnostics::Diagnostics>()
        .0
        .clone();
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
            diagnostics.report(
                "checkpoint preparation",
                anyhow::anyhow!("battle preparation failed during checkpoint replay"),
            )?;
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
            diagnostics.report(
                "checkpoint preparation",
                anyhow::anyhow!("checkpoint scene preparation timed out"),
            )?;
            *timed_out = true;
            return Ok(());
        }
        // Rendering the same frozen scene competes with CPU preparation,
        // especially on software GPUs. Resume updates when the worker finishes
        // so normal installation, error handling and GPU warmup still run.
        if scene::preparing(app.world()) {
            thread::sleep(std::time::Duration::from_millis(1));
            continue;
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            std::time::Duration::ZERO,
        ));
        app.update();
        crate::playthrough::check_exit(app)?;
        let world = app.world_mut();
        if world.resource::<Clock>().0.tick() != presentation_tick {
            diagnostics.report(
                "checkpoint preparation",
                anyhow::anyhow!("presentation advanced during checkpoint preparation"),
            )?;
        }
        if let Some((map, tick)) = field_tick
            && let Some(session) = world.get_resource::<new_game::Session>()
            && session.is_field()
            && session.field_key() == Some(&map)
            && session.field().events.tick() != tick
        {
            diagnostics.report(
                "checkpoint preparation",
                anyhow::anyhow!("field advanced during checkpoint preparation"),
            )?;
        }
        if let Some(clock) = battle_clock
            && world
                .get_resource::<crate::battle::Owner>()
                .and_then(|battle| battle.capture_clock())
                != Some(clock)
        {
            diagnostics.report(
                "checkpoint preparation",
                anyhow::anyhow!("battle advanced during checkpoint preparation"),
            )?;
        }
        thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[cfg(test)]
mod tests;
