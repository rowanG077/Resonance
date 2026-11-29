//! Finite, muted window-loop diagnostics using ordinary keyboard input systems.
use crate::{Resolution, saves::CheckpointReplay};
use anyhow::{Result, ensure};
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
    window::PrimaryWindow,
};
use resonance_content::menu_data::AntiAliasing;
use resonance_events::battle::Setup;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

pub fn run_window_probe(root: &Path, output: &Path, resolution: Resolution) -> Result<()> {
    run(root, output, resolution, Options::default())
}

/// The title screen without a window, for title shots and audits.
pub fn run_offscreen_title(
    root: &Path,
    output: &Path,
    resolution: Resolution,
    anti_aliasing: AntiAliasing,
) -> Result<()> {
    run(
        root,
        output,
        resolution,
        Options {
            offscreen: true,
            anti_aliasing: Some(anti_aliasing),
            ..Options::default()
        },
    )
}

/// A saved gameplay workload for a windowless, wall-clock render benchmark.
pub struct ScenarioBenchmark<'a> {
    pub save: &'a Path,
    pub encounter: Option<Setup>,
    pub replay: &'a CheckpointReplay,
    pub seconds: u64,
    pub profile: bool,
    pub anti_aliasing: AntiAliasing,
}

pub fn run_offscreen_benchmark(
    root: &Path,
    output: &Path,
    resolution: Resolution,
    scenario: ScenarioBenchmark<'_>,
) -> Result<()> {
    run_scenario(root, output, resolution, scenario, true)
}

/// [`run_offscreen_benchmark`] in a window on the desktop, presenting every
/// frame through the swap chain.
pub fn run_window_benchmark(
    root: &Path,
    output: &Path,
    resolution: Resolution,
    scenario: ScenarioBenchmark<'_>,
) -> Result<()> {
    run_scenario(root, output, resolution, scenario, false)
}

fn run_scenario(
    root: &Path,
    output: &Path,
    resolution: Resolution,
    scenario: ScenarioBenchmark<'_>,
    offscreen: bool,
) -> Result<()> {
    ensure!(
        scenario.seconds >= 30,
        "benchmark requires at least 30 seconds"
    );
    run(
        root,
        output,
        resolution,
        Options {
            benchmark: Some((scenario.seconds, scenario.profile)),
            encounter: scenario.encounter.map(|setup| (scenario.save, setup)),
            save: Some(scenario.save),
            replay: Some(scenario.replay),
            offscreen,
            anti_aliasing: Some(scenario.anti_aliasing),
        },
    )
}

#[derive(Default)]
struct Options<'a> {
    benchmark: Option<(u64, bool)>,
    encounter: Option<(&'a Path, Setup)>,
    replay: Option<&'a CheckpointReplay>,
    save: Option<&'a Path>,
    offscreen: bool,
    anti_aliasing: Option<AntiAliasing>,
}

/// Measure a fixed render resolution through the live classroom or an encounter.
/// Record the compositor's physical output size and require it to remain stable.
pub fn run_frame_benchmark(
    root: &Path,
    output: &Path,
    resolution: Resolution,
    seconds: u64,
    profile: bool,
    encounter: Option<(&Path, Setup)>,
    replay: Option<&CheckpointReplay>,
) -> Result<()> {
    ensure!(
        seconds >= 30,
        "benchmark requires at least 30 field seconds"
    );
    run(
        root,
        output,
        resolution,
        Options {
            benchmark: Some((seconds, profile)),
            encounter,
            replay,
            ..Default::default()
        },
    )
}

fn run(root: &Path, output: &Path, resolution: Resolution, options: Options<'_>) -> Result<()> {
    let enabled = |name: &str| std::env::var_os(name).is_some();
    let Options {
        benchmark,
        encounter,
        replay,
        save,
        offscreen,
        anti_aliasing,
    } = options;
    let save = encounter.as_ref().map(|(save, _)| *save).or(save);
    let slots = output.join("slots");
    let config = slots.join("config.toml");
    let probe_path = output.join("probe.json");
    let (seconds, profile) = benchmark.unwrap_or((50, false));
    let diagnostics = !enabled("RESONANCE_PROBE_GPU_ONLY");
    let republish = enabled("RESONANCE_BENCH_REPUBLISH");
    ensure!(
        replay.is_none() || save.is_some(),
        "replay requires a saved scene"
    );
    ensure!(!output.exists(), "window probe output already exists");
    std::fs::create_dir_all(output)?;
    if let Some(anti_aliasing) = anti_aliasing {
        let settings = resonance_content::menu_data::CustomizeSettings {
            anti_aliasing,
            resolution: [resolution.width, resolution.height],
            vsync: false,
            learn_both_arte_paths: true,
            learn_elemental_artes: true,
            flexible_battle_party: true,
            skit_notifications: false,
            ..Default::default()
        };
        std::fs::create_dir_all(&slots)?;
        std::fs::write(&config, toml::to_string_pretty(&settings)?)?;
    }
    let mut metadata = serde_json::json!({
        "resolution":resolution, "field_seconds":seconds,
        "profile":profile, "scheduler":"player", "direct_output":true,
        "pass_diagnostics":profile && diagnostics,
        "pid":std::process::id(), "silent":true, "fixed_render_resolution":true,
        "forced_window_resize":benchmark.is_none(),
        "offscreen":offscreen, "anti_aliasing":anti_aliasing,
        "encounter":encounter.as_ref().map(|(save, setup)| serde_json::json!({"save":save,"setup":format!("{setup:?}")})),
        "republish_each_frame":republish, "replay":replay.is_some(),
    });
    std::fs::write(&probe_path, serde_json::to_vec_pretty(&metadata)?)?;
    let (mut app, _) = crate::build_app(
        crate::RunOptions {
            // `RESONANCE_BENCH_MODS=DIR[:DIR...]` enables mods, as the game's
            // `--mod`, so saves made with them load.
            mods: std::env::var_os("RESONANCE_BENCH_MODS")
                .map(|mods| std::env::split_paths(&mods).collect())
                .unwrap_or_default(),
            saves: crate::saves::SaveOptions {
                load: save.map(Path::to_path_buf),
                directory: Some(slots),
            },
            reveal: true,
            skip_intro: true,
            speculative: enabled("RESONANCE_PROBE_SMOOTHING"),
            ..crate::RunOptions::probe(root)
        },
        if offscreen {
            crate::DisplaySource::Offscreen(resolution)
        } else {
            crate::DisplaySource::Fixed(resolution)
        },
    )?;
    if anti_aliasing.is_some() {
        let preferences = crate::config::Preferences::load(config)?;
        app.insert_resource(crate::anti_aliasing::AntiAliasingSettings(
            preferences.settings.anti_aliasing,
        ));
        app.insert_resource(preferences);
    }
    let setup = move |device: Res<bevy::render::renderer::RenderDevice>,
                      options: Res<crate::RunOptions>,
                      window: Option<Single<&mut Window, With<PrimaryWindow>>>| {
        let limits = device.limits();
        metadata["thread_cpu_clock"] = super::thread_cpu::now().is_some().into();
        metadata["gpu_timestamp_slots"] = super::gpu_profile::SLOTS.into();
        metadata["compute_threads"] = bevy::tasks::ComputeTaskPool::get().thread_num().into();
        metadata["binding_limits"] = serde_json::json!({
            "texture_arrays": device.features().contains(wgpu::Features::TEXTURE_BINDING_ARRAY),
            "array_samplers_per_stage": limits.max_binding_array_sampler_elements_per_shader_stage,
            "array_elements_per_stage": limits.max_binding_array_elements_per_shader_stage,
            "storage_buffers_per_stage": limits.max_storage_buffers_per_shader_stage,
        });
        std::fs::write(&probe_path, serde_json::to_vec_pretty(&metadata).unwrap())
            .expect("record material binding mode");
        if let Some(mut window) = window {
            let smoothing = if options.speculative { "ON" } else { "OFF" };
            window.title = if benchmark.is_some() {
                "Resonance performance probe".into()
            } else {
                format!("Resonance probe — smoothing {smoothing}")
            };
        }
    };
    app.add_systems(Startup, setup);
    let title_capture = enabled("RESONANCE_PROBE_TITLE_CAPTURE");
    let speed_probe = enabled("RESONANCE_PROBE_SPEEDS");
    if title_capture {
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_nanos(4_170_833),
        ));
    }
    // `RESONANCE_PROBE_TITLE_SHOTS` saves the offscreen title every 60 ticks.
    let title_shots = enabled("RESONANCE_PROBE_TITLE_SHOTS");
    if title_capture || title_shots {
        app.add_systems(Update, capture_title.after(crate::layout));
    }
    if profile || enabled("RESONANCE_PROBE_PROFILE") {
        super::smoothing_profile::enable();
        super::render_profile::install(&mut app, diagnostics);
    }
    if benchmark.is_some() && republish {
        app.add_systems(Update, |battle: Option<ResMut<crate::battle::Owner>>| {
            if let Some(mut battle) = battle {
                battle.republish();
            }
        });
    }
    super::install_probe(&mut app, output, offscreen)?;
    let completed = Arc::new(AtomicBool::new(false));
    if let Some(replay) = replay {
        crate::saves::install_benchmark_replay(&mut app, replay, output, completed.clone())?;
    }
    if let Some((_, setup)) = encounter {
        // Effect replays begin at the saved scene, before its field script advances.
        // The ordinary entry benchmark retains its ten-second field baseline.
        crate::saves::encounter(&mut app, setup, Some(if replay.is_some() { 0 } else { 10 }));
    }
    let library = resonance_content::library::Library::open(root, &[])?;
    let entry_field = library.native_key::<resonance_content::field::document::Definition>(
        symphonia_constants::FieldId::NewGameSettings.into(),
    )?;
    app.insert_resource(Probe {
        entry_field,
        started: Instant::now(),
        field: None,
        size: resolution,
        resize: 0,
        source: None,
        output: output.into(),
        screenshots: 0,
        seconds: benchmark.map(|b| b.0),
        checkpoint: save.is_some(),
        offscreen,
        replay: replay.is_some(),
        battle: None,
        measured_window: None,
        completed: completed.clone(),
        title_only: speed_probe || title_capture || title_shots || enabled("RESONANCE_PROBE_TITLE"),
        speed_step: speed_probe.then_some(0),
        atlas_sample: title_capture.then_some(0),
        title_shot: title_shots.then_some(0),
    })
    .add_systems(
        PreUpdate,
        drive
            .after(bevy::input::InputSystems)
            .before(crate::testing::controls)
            .before(crate::gather_input)
            .before(crate::field_view::gather_controls),
    );
    ensure!(app.run() == AppExit::Success, "window probe failed");
    ensure!(
        completed.load(Ordering::Acquire),
        "window probe exited before completing its workload"
    );
    Ok(())
}

fn screenshot(
    commands: &mut Commands,
    target: Screenshot,
    path: PathBuf,
    context: Option<&'static str>,
) {
    commands.spawn(target).observe(
        move |event: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
            let written = crate::screenshot::write(&event.image, &path, None);
            if let Some(message) = context {
                written.expect(message);
            } else if let Err(error) = written {
                error!("Fixed-resolution probe screenshot failed: {error:#}");
                exit.write(AppExit::error());
            }
        },
    );
}

fn capture_title(
    mut commands: Commands,
    mut probe: ResMut<Probe>,
    events: Option<Res<crate::Events>>,
    fixed: Res<Time<Fixed>>,
    framebuffer: Res<crate::Framebuffer>,
) {
    let Some(events) = events else { return };
    let tick = events.0.tick();
    let probe = &mut *probe;
    // Both title lighting atlases change row at tick 617. Capture the interval
    // around that boundary at four render samples per authoritative update.
    if let Some(sample) = &mut probe.atlas_sample
        && (614..=620).contains(&tick)
    {
        let fraction = (fixed.overstep_fraction() * 1000.) as u32;
        let path = probe
            .output
            .join(format!("title-{tick}-{fraction:03}-{sample:03}.png"));
        *sample += 1;
        screenshot(
            &mut commands,
            Screenshot::primary_window(),
            path,
            Some("title diagnostic screenshot"),
        );
    }
    if let Some(last) = &mut probe.title_shot
        && tick != 0
        && tick.is_multiple_of(60)
        && *last != tick
    {
        *last = tick;
        if let bevy::camera::RenderTarget::Image(image) = &framebuffer.0 {
            let path = probe.output.join(format!("shot{tick:04}.png"));
            screenshot(
                &mut commands,
                Screenshot::image(image.handle.clone()),
                path,
                Some("title shot"),
            );
        }
    }
}

#[derive(Resource)]
struct Probe {
    entry_field: resonance_content::field::document::Key,
    started: Instant,
    field: Option<Instant>,
    size: Resolution,
    resize: u8,
    source: Option<AssetId<Image>>,
    output: PathBuf,
    screenshots: u8,
    seconds: Option<u64>,
    checkpoint: bool,
    offscreen: bool,
    replay: bool,
    battle: Option<Instant>,
    measured_window: Option<UVec2>,
    completed: Arc<AtomicBool>,
    title_only: bool,
    speed_step: Option<u8>,
    atlas_sample: Option<u32>,
    title_shot: Option<u32>,
}
#[allow(clippy::too_many_arguments)] // Diagnostic input, field state, window and finite lifetime.
fn drive(
    mut commands: Commands,
    mut probe: ResMut<Probe>,
    mut input: ResMut<ButtonInput<KeyCode>>,
    menu: Res<crate::Menu>,
    session: Option<Res<crate::new_game::Session>>,
    movie: Res<crate::movie::Playback>,
    window: Option<Single<&mut Window, With<PrimaryWindow>>>,
    mut exit: MessageWriter<AppExit>,
    display: Res<crate::display::Display>,
    targets: Res<crate::display::Targets>,
    images: Res<Assets<Image>>,
    projections: Query<(&Projection, &bevy::camera::RenderTarget)>,
    battle: Option<Res<crate::battle::Owner>>,
) {
    let probe = &mut *probe;
    let mut complete = || {
        probe.completed.store(true, Ordering::Release);
        exit.write(AppExit::Success);
    };
    let elapsed = probe.started.elapsed().as_secs();
    let measuring = probe.seconds.is_some();
    let seconds = probe.seconds.unwrap_or(50);
    let size = UVec2::new(probe.size.width, probe.size.height);
    if !probe.replay {
        input.reset_all();
    }
    let source = *probe.source.get_or_insert(targets.source.id());
    let stable = display.0 == probe.size
        && targets.source.id() == source
        && images.get(&targets.source).is_some_and(|image| {
            image.size() == UVec2::new(probe.size.width, probe.size.scene_height())
        })
        && projections
            .iter()
            .filter(|(_, target)| {
                matches!(target, bevy::camera::RenderTarget::Image(image) if image.handle == targets.source)
            })
            .all(|(p, _)| match p {
                Projection::Custom(p) => p
                    .get::<crate::camera::TitleProjection>()
                    .is_none_or(|p| (p.0.aspect_ratio - probe.size.aspect()).abs() < 0.00001),
                _ => true,
            });
    let forced_resize = !measuring && (1..=3).contains(&probe.resize);
    let window_valid = if probe.offscreen {
        window.is_none()
    } else {
        window.as_ref().is_some_and(|window| {
            window.resizable == forced_resize && !window.enabled_buttons.maximize
        })
    };
    let offscreen_valid = !probe.offscreen
        || targets
            .output
            .as_ref()
            .is_some_and(|output| images.get(output).is_some_and(|image| image.size() == size));
    if !stable || !window_valid || !offscreen_valid {
        error!("Fixed startup resolution/window policy changed during the probe");
        exit.write(AppExit::error());
        return;
    }
    if elapsed > probe.seconds.map_or(180, |s| s + 150) {
        error!("Window probe timed out");
        exit.write(AppExit::error());
        return;
    }
    if probe.title_only {
        if let Some(step) = probe.speed_step {
            if step < 4 && elapsed >= 3 + u64::from(step) * 3 {
                input.press(KeyCode::F10);
                probe.speed_step = Some(step + 1);
            }
            if probe.screenshots < 4 && elapsed >= 4 + u64::from(probe.screenshots) * 3 {
                let path = probe
                    .output
                    .join(format!("speed-{}.png", probe.screenshots));
                screenshot(
                    &mut commands,
                    Screenshot::primary_window(),
                    path,
                    Some("speed diagnostic screenshot"),
                );
                probe.screenshots += 1;
            }
        }
        if elapsed >= 20 {
            complete();
        }
        return;
    }
    if movie.active {
        if movie.presented_frame.is_some_and(|frame| frame > 60) {
            input.press(KeyCode::Escape);
        }
        return;
    }
    let window_size = window
        .as_ref()
        .map_or(size, |w| w.resolution.physical_size());
    if probe
        .measured_window
        .is_some_and(|size| size != window_size)
    {
        error!(
            "Benchmark physical window size changed to {}x{}",
            window_size.x, window_size.y
        );
        exit.write(AppExit::error());
        return;
    }
    if probe.replay {
        if session
            .as_ref()
            .is_some_and(|session| session.ready_for_field)
        {
            probe.measured_window.get_or_insert(window_size);
        }
        return;
    }
    if let Some(battle) = battle {
        if battle.presenting() {
            let start = probe.battle.get_or_insert_with(Instant::now);
            if start.elapsed().as_secs() >= seconds {
                complete();
            }
        }
        return;
    }
    let Some(session) = session else {
        if elapsed >= 20 && menu.0.tick.is_multiple_of(30) {
            input.press(KeyCode::Enter);
        }
        return;
    };
    if !session.is_field() {
        return;
    }
    let field = session.field();
    let tick = field.events.tick();
    if session.field_key() == Some(&probe.entry_field) {
        if tick >= 360
            && let Some(choice) = field.events.world.choices.get(&1)
        {
            if choice
                .selection
                .lines()
                .is_some_and(|lines| lines.selected_line == 0)
            {
                input.press(KeyCode::ArrowDown);
            } else if tick >= 390 && tick.is_multiple_of(30) {
                input.press(KeyCode::Enter);
            }
        }
        return;
    }
    if !session.ready_for_field
        || (!probe.checkpoint && movie.presented_frame.is_none())
        || tick <= 30
    {
        return;
    }
    if measuring {
        probe.measured_window.get_or_insert(window_size);
    }
    let start = probe.field.get_or_insert_with(|| {
        info!("Window probe: classroom measurement started");
        Instant::now()
    });
    let elapsed = start.elapsed().as_secs();
    if tick.is_multiple_of(30)
        && field
            .dialogue
            .values()
            .any(|p| !p.closed && !p.persistent && p.fully_revealed() && p.voice_finished())
    {
        input.press(KeyCode::Enter);
    }
    if measuring {
        if !probe.checkpoint && elapsed >= seconds {
            complete();
        }
        return;
    }
    let Some(mut window) = window else { return };
    // Advance the snapshot and resize schedules independently, at most once per frame.
    let shots = [
        (34, "before"),
        (37, "square"),
        (40, "wide"),
        (46, "restored"),
    ];
    if let Some(&(at, name)) = shots.get(probe.screenshots as usize)
        && elapsed >= at
    {
        let path = probe.output.join(format!("{name}.png"));
        screenshot(&mut commands, Screenshot::primary_window(), path, None);
        probe.screenshots += 1;
    }
    match (probe.resize, elapsed) {
        (0, 35..) => {
            // Diagnostic-only: allow the test window to change size to exercise
            // a compositor override. Production never relaxes this policy.
            window.resizable = true;
            window.resize_constraints = default();
            window.resolution.set_physical_resolution(900, 900);
            probe.resize = 1;
            info!("Window probe: imposed 900x900; game targets must stay fixed");
        }
        (1, 38..) => {
            window.resolution.set_physical_resolution(1200, 500);
            probe.resize = 2;
            info!("Window probe: imposed 1200x500; game targets must stay fixed");
        }
        (2, 41..) => {
            window.set_minimized(true);
            probe.resize = 3;
            info!("Window probe: requested minimize");
        }
        (3, 43..) => {
            window.set_minimized(false);
            window.resizable = false;
            window.resize_constraints = crate::display::window(probe.size).resize_constraints;
            window
                .resolution
                .set_physical_resolution(probe.size.width, probe.size.height);
            probe.resize = 4;
            info!("Window probe: requested restore at startup size");
        }
        _ => {}
    }
    if !probe.checkpoint && elapsed >= seconds {
        info!("Window probe complete");
        complete();
    }
}
