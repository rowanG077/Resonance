//! Optional wall-clock diagnostics. No game-clock changes or GPU synchronization.
pub(crate) mod affinity;
mod movie_probe;
mod overlay;
pub use movie_probe::run_movie_probe;
mod gpu_profile;
mod render_profile;
pub(crate) mod smoothing_profile;
mod stats;
mod thread_cpu;
mod window_probe;
pub use window_probe::PerformanceProbe;

use crate::prelude::*;
use anyhow::{Context as ContextExt, Result};
use bevy::prelude::*;
use serde::Serialize;
use serde_json::json;
use stats::{History, Sample};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufWriter, Write},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub struct PerformanceOptions {
    /// Initially show the live overlay. Its Controls binding defaults to F3.
    pub overlay: bool,
    /// Continuously record frame samples and periodic rolling summaries as JSONL.
    pub dump: Option<PathBuf>,
}

#[derive(Resource)]
struct Monitor {
    started: Instant,
    frame_started: Option<Instant>,
    app_ms: f64,
    cpu_started: Option<u64>,
    app_cpu_ms: Option<f64>,
    frame: u64,
    history: History,
    shown: bool,
    file: Option<BufWriter<File>>,
    dump_directory: PathBuf,
    last_flush: Instant,
    notice: &'static str,
    notice_until: Option<Instant>,
}

fn metadata(headless: bool) -> serde_json::Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    json!({
        "kind":"metadata", "version":1, "unix_seconds":now.as_secs(),
        "headless":headless, "window_seconds":stats::WINDOW_SECONDS,
        "frame_time":"Wall time between main-loop starts; includes pacing, vsync and stalls. \
                      Not GPU presentation timestamps.",
        "app_time":"Previous main-app First-to-Last schedule duration; excludes separate \
                    render-app/GPU work. Not GPU frame time.",
        "low_fps":"1000 / nearest-rank p99 or p99.9 frame time in milliseconds; not a mean of \
                   the slowest subset. Warm-up: 1000 samples.",
    })
}

pub(crate) fn elapsed_seconds(world: &World) -> Option<f64> {
    world
        .get_resource::<Monitor>()
        .map(|monitor| monitor.started.elapsed().as_secs_f64())
}

fn create_file(path: &Path) -> Result<BufWriter<File>> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    Ok(BufWriter::new(
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .with_context(|| {
                format!(
                    "create performance dump {} (existing files are preserved)",
                    path.display()
                )
            })?,
    ))
}

fn line(writer: &mut impl Write, value: &impl Serialize) -> Result<()> {
    serde_json::to_writer(&mut *writer, value)?;
    writer.write_all(b"\n")?;
    Ok(())
}

fn install_probe(app: &mut App, output: &Path, offscreen: bool) -> Result<()> {
    install(
        app,
        PerformanceOptions {
            overlay: false,
            dump: Some(output.join("frames.jsonl")),
        },
        offscreen,
    )
}

pub(super) fn install(app: &mut App, options: PerformanceOptions, headless: bool) -> Result<()> {
    let now = Instant::now();
    if let Some(gpu) = app.world().get_resource::<gpu_profile::Shared>() {
        gpu.set_origin(now);
    }
    let mut file = options.dump.as_deref().map(create_file).transpose()?;
    if let Some(writer) = &mut file {
        line(writer, &metadata(headless))?;
        writer.flush()?;
    }
    app.insert_resource(Monitor {
        started: now,
        frame_started: None,
        app_ms: 0.,
        cpu_started: None,
        app_cpu_ms: None,
        frame: 0,
        history: History::default(),
        // `RESONANCE_PERFORMANCE_OVERLAY=1` starts with the panel shown, as F3.
        shown: (options.overlay
            || std::env::var_os("RESONANCE_PERFORMANCE_OVERLAY").is_some_and(|v| v != "0"))
            && !headless,
        file,
        dump_directory: options
            .dump
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("local/performance"))
            .to_owned(),
        last_flush: now,
        notice: "",
        notice_until: None,
    })
    .add_systems(First, begin_frame)
    .add_systems(
        Last,
        end_frame
            .after(crate::materials::SurfacePublication)
            .after(crate::native::Compile),
    );
    if !headless {
        app.add_systems(Startup, overlay::setup)
            .add_systems(PreUpdate, controls.in_set(crate::input::HostActions))
            .add_systems(Update, overlay::update);
    }
    Ok(())
}

#[derive(bevy::ecs::system::SystemParam)]
struct FrameMetrics<'w> {
    sampled: Option<Res<'w, crate::scene::SampledImages>>,
    images: Option<Res<'w, Assets<Image>>>,
    meshes: Option<Res<'w, Assets<Mesh>>>,
    surfaces: Option<Res<'w, Assets<crate::materials::TitleSurface>>>,
    world_surfaces: Option<Res<'w, Assets<crate::materials::WorldSurface>>>,
    movie: Option<Res<'w, crate::movie::Playback>>,
    profile: Option<Res<'w, render_profile::Shared>>,
    gpu_profile: Option<Res<'w, gpu_profile::Shared>>,
    prediction: Option<Res<'w, crate::field_view::Prediction>>,
    testing: Option<Res<'w, crate::testing::Controls>>,
    native: Option<Res<'w, crate::native::Stats>>,
    diagnostics: Option<Res<'w, bevy::diagnostic::DiagnosticsStore>>,
    transforms: Option<Res<'w, crate::renderer::TransformStats>>,
    world_residency: Option<Res<'w, crate::overworld::ResidencyStats>>,
}

type ProfileCamera = Or<(
    With<crate::FieldCamera>,
    With<crate::FieldOverlayCamera>,
    With<Camera3d>,
)>;

#[allow(clippy::too_many_arguments)]
fn begin_frame(
    (_, mut monitor): (bevy::ecs::system::NonSendMarker, ResMut<Monitor>),
    display: Option<Res<crate::display::Display>>,
    window: Option<Single<&Window, With<bevy::window::PrimaryWindow>>>,
    session: Option<Res<crate::new_game::Session>>,
    battle: Option<Res<crate::battle::Owner>>,
    pending: Option<Res<crate::new_game::Request>>,
    resident: Option<Res<crate::loading::Resident>>,
    metrics: FrameMetrics,
    field_cameras: Query<(&Camera, &Msaa), ProfileCamera>,
) {
    let now = Instant::now();
    monitor.cpu_started = if metrics.profile.is_some() {
        thread_cpu::now()
    } else {
        None
    };
    let previous = monitor.frame_started.replace(now);
    let Some(previous) = previous else {
        return;
    };
    monitor.frame += 1;
    let sample = Sample {
        frame: monitor.frame,
        elapsed_seconds: now.duration_since(monitor.started).as_secs_f64(),
        frame_ms: now.duration_since(previous).as_secs_f64() * 1000.,
        app_ms: monitor.app_ms,
    };
    monitor.history.push(sample);
    let flush = now.duration_since(monitor.last_flush).as_secs_f64() >= 1.;
    // Sort at most once per second for the stream; never sort once per frame.
    let summary = (flush && monitor.file.is_some()).then(|| monitor.history.summary());
    let app_cpu_ms = monitor.app_cpu_ms;
    monitor.write(|writer| {
        use std::{
            collections::BTreeMap,
            sync::atomic::Ordering::{Acquire, Relaxed},
        };
        let profile = metrics.profile.as_deref();
        let battle = battle.as_deref();
        let resident = resident.as_deref();
        let session = session.as_deref();
        let cameras: Vec<_> = field_cameras
            .iter()
            .filter(|(camera, _)| camera.is_active)
            .map(|(_, msaa)| msaa.samples())
            .collect();
        let loading = pending.is_some_and(|r| r.starting())
            || session.is_some() && resident.is_some_and(|r| !r.active.load(Acquire));
        let phase = match battle {
            Some(owner) if owner.view_ready() => "battle",
            Some(_) => "battle_preparation",
            None if loading => "field_preparation",
            None if metrics.movie.is_some_and(|m| m.active) => "movie",
            None if session.is_some() => "field",
            None => "title",
        };
        let diagnostics = profile.and(metrics.diagnostics.as_deref()).map(|store| {
            store
                .iter()
                .filter_map(|v| Some((v.path().as_str(), v.value()?)))
                .collect::<BTreeMap<_, _>>()
        });
        let sampler = metrics.sampled.map(|images| images.stats());
        let world_surfaces = metrics.world_surfaces.map(|assets| assets.len());
        let frame = json!({
            "kind": "frame", "sample": sample,
            "app_thread_cpu_ms": app_cpu_ms,
            "render_profile": profile.map(|p| p.snapshot()),
            "gpu_render_profile": metrics.gpu_profile.map(|p| p.take()),
            "smoothing_ns": smoothing_profile::take(),
            "prediction_built_reused": metrics.prediction.map(|p| p.counts()),
            "transform_work": profile.and(metrics.transforms.as_deref()),
            "world_residency": profile.and(metrics.world_residency.as_deref()),
            "game_speed": metrics.testing.map_or(1., |t| t.speed.factor()),
            "render_diagnostics": diagnostics,
            "resolution": display.map(|d| d.0),
            "window_resolution": window.map(|w| crate::Resolution {
                width: w.physical_width(), height: w.physical_height()
            }),
            "active_scene_cameras": cameras.len(), "scene_camera_msaa_samples": cameras,
            "native_frames": metrics.native.map(|n| json!({
                "rendered": n.frames, "native": n.native_frames,
                "scene_sampling": n.particle_frames, "draws": n.draws,
            })),
            "model_particles": battle.and_then(|owner| owner.model_particle_stats()),
            "battle_workload": battle.and_then(|owner| owner.benchmark_counts()),
            "overworld": session.and_then(|s| s.overworld()).map(|s| s.session.travel.state()),
            "phase": phase,
            "field": session.and_then(|s| s.field_key()),
            "tick": session.map(|s| s.events.tick()),
            "resources": {
                "images": metrics.images.map(|a| a.len()),
                "meshes": metrics.meshes.map(|a| a.len()),
                "surfaces": metrics.surfaces.map(|a| a.len() + world_surfaces.unwrap_or_default()),
                "world_surfaces": world_surfaces,
                "sampler_hits": sampler.map(|(hits, _)| hits),
                "sampler_misses": sampler.map(|(_, misses)| misses),
                "memory_reads": resident.map(|r| r.memory_reads.load(Relaxed)),
                "late_reads": resident.map(|r| r.unprepared_reads.load(Relaxed)),
            }
        });
        line(writer, &frame)?;
        if let Some(summary) = summary {
            let elapsed = sample.elapsed_seconds;
            line(
                writer,
                &json!({"kind":"summary", "elapsed_seconds":elapsed, "summary":summary}),
            )?;
            writer.flush()?;
        }
        Ok(())
    });
    if flush {
        monitor.last_flush = now;
    }
}

fn end_frame(
    _: bevy::ecs::system::NonSendMarker,
    mut monitor: ResMut<Monitor>,
    mut exit: MessageReader<AppExit>,
) {
    if let Some(start) = monitor.frame_started {
        monitor.app_ms = start.elapsed().as_secs_f64() * 1000.;
    }
    monitor.app_cpu_ms = monitor.cpu_started.and_then(|start| {
        thread_cpu::now().map(|end| thread_cpu::elapsed_ms(Some(start), Some(end)))
    });
    if exit.read().next().is_some() {
        let summary = monitor.history.summary();
        monitor.write(|writer| {
            line(
                writer,
                &json!({"kind":"summary", "final":true, "summary":summary}),
            )?;
            Ok(writer.flush()?)
        });
    }
}
impl Monitor {
    fn write(&mut self, write: impl FnOnce(&mut BufWriter<File>) -> Result<()>) {
        let Some(writer) = &mut self.file else {
            return;
        };
        let Err(error) = write(writer) else {
            return;
        };
        error!("Performance recording stopped: {error:#}");
        self.file = None;
        self.notice = "DUMP ERROR - SEE LOG";
        self.notice_until = Some(Instant::now() + std::time::Duration::from_secs(10));
    }

    fn snapshot(&self) -> Result<PathBuf> {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path = self
            .dump_directory
            .join(format!("performance-{stamp}-{}.json", std::process::id()));
        let mut writer = create_file(&path)?;
        serde_json::to_writer_pretty(
            &mut writer,
            &json!({
                "metadata":metadata(false),
                "summary":self.history.summary(),
                "frames":self.history.0,
            }),
        )?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        Ok(path)
    }
}

pub(crate) fn show(world: &mut World) {
    if let Some(mut monitor) = world.get_resource_mut::<Monitor>() {
        monitor.shown = true;
    }
}

fn controls(input: Res<crate::input::HostInput>, mut monitor: ResMut<Monitor>) {
    use resonance_content::input::StandardAction as A;
    if input.pressed(A::PerformanceOverlay) {
        monitor.shown = !monitor.shown;
    }
    if input.pressed(A::PerformanceSnapshot) {
        match monitor.snapshot() {
            Ok(path) => {
                info!("Performance snapshot saved: {}", path.display());
                monitor.notice = "SNAPSHOT SAVED";
            }
            Err(error) => {
                error!("Performance snapshot failed: {error:#}");
                monitor.notice = "SAVE ERROR - SEE LOG";
            }
        }
        monitor.notice_until = Some(Instant::now() + std::time::Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestApp;
    use crate::{config::Preferences, input::fixture};
    use KeyCode::{F3, F4, KeyP};
    use bevy::input::ButtonState::{Pressed, Released};

    fn overlay_host() -> (App, Entity) {
        let (mut app, window) = fixture::host(default());
        app.init_resource::<Assets<Image>>();
        install(&mut app, PerformanceOptions::default(), false).unwrap();
        (app, window)
    }

    #[test]
    fn performance_controls_follow_remaps_and_explicit_unbindings() {
        use resonance_content::input::{PhysicalInput, StandardAction as A};
        let (mut app, window) = overlay_host();
        app.edit_resource::<Preferences>()
            .settings
            .keymap
            .assign(A::PerformanceOverlay, PhysicalInput::Key("KeyP".into()));
        fixture::key(&mut app, window, F3, Pressed, false);
        assert!(!app.read_resource::<Monitor>().shown);
        fixture::key(&mut app, window, KeyP, Pressed, false);
        assert!(app.read_resource::<Monitor>().shown);
        app.edit_resource::<Preferences>()
            .settings
            .keymap
            .clear(A::PerformanceOverlay)
            .unwrap();
        fixture::key(&mut app, window, KeyP, Released, false);
        fixture::key(&mut app, window, KeyP, Pressed, false);
        assert!(app.read_resource::<Monitor>().shown);
    }

    #[test]
    fn hotkeys_toggle_the_overlay_and_save_a_readable_snapshot_without_devices() {
        let work = tempfile::tempdir().unwrap();
        let directory = work.path();
        let (mut app, window) = overlay_host();
        app.edit_resource::<Monitor>().dump_directory = directory.into();
        app.update();
        assert!(!app.read_resource::<Monitor>().shown);
        fixture::key(&mut app, window, F3, Pressed, false);
        assert!(app.read_resource::<Monitor>().shown);
        fixture::key(&mut app, window, F4, Pressed, false);
        let path = fs::read_dir(directory)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let snapshot: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(snapshot["metadata"]["version"], 1);
        assert_eq!(snapshot["summary"]["samples"], 2);
        assert_eq!(snapshot["frames"].as_array().unwrap().len(), 2);
        assert!(
            app.read_resource::<Monitor>().shown,
            "saving must not toggle visibility"
        );
        app.world_mut()
            .write_message(bevy::input::keyboard::KeyboardInput {
                logical_key: bevy::input::keyboard::Key::F3,
                ..fixture::event(window, F3, Released)
            });
        fixture::key(&mut app, window, F3, Pressed, false);
        assert!(!app.read_resource::<Monitor>().shown);
        fs::remove_file(path).unwrap();
        work.close().unwrap();
    }

    #[test]
    fn continuous_dump_has_metadata_frames_and_final_summary_without_devices() {
        let work = tempfile::tempdir().unwrap();
        let path = work.path().join("frames.jsonl");
        let mut app = App::new();
        install(
            &mut app,
            PerformanceOptions {
                overlay: false,
                dump: Some(path.clone()),
            },
            true,
        )
        .unwrap();
        assert!(create_file(&path).is_err(), "must not overwrite recordings");
        app.update();
        app.update();
        app.world_mut().write_message(AppExit::Success);
        app.update();
        let text = fs::read_to_string(&path).unwrap();
        let rows: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(rows[0]["kind"], "metadata");
        assert_eq!(rows[0]["headless"], true);
        assert_eq!(rows[1]["kind"], "frame");
        assert!(rows[1]["sample"]["frame_ms"].as_f64().unwrap() > 0.);
        assert_eq!(rows.last().unwrap()["final"], true);
        assert_eq!(rows.last().unwrap()["summary"]["samples"], 2);
        fs::remove_file(path).unwrap();
    }
}
