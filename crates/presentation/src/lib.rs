//! Desktop presentation for the high-level title controller.

use crate::native::DistanceFog;
/// Time a scope for `RESONANCE_PREPARATION_TRACE`. Expands to nothing outside
/// trace-enabled test builds. A named span ends at `profile_span!(end name)`.
macro_rules! profile_span {
    ($name:ident = $label:literal) => {
        #[cfg(all(test, feature = "preparation-trace"))]
        let $name = crate::preparation_profile::Span::new($label);
    };
    (end $name:ident) => {
        #[cfg(all(test, feature = "preparation-trace"))]
        drop($name);
    };
    ($label:expr) => {
        #[cfg(all(test, feature = "preparation-trace"))]
        let _profile = crate::preparation_profile::Span::new($label);
    };
}

mod diagnostics;
pub use diagnostics::{crash_context, write_crash_context_to};
#[cfg(test)]
#[path = "../../game/tests/common/field_menu.rs"]
mod menu_fixture;
#[cfg(test)]
mod test_support;
#[global_allocator]
static ALLOCATOR: resonance_game::simulation_memory::Allocator =
    resonance_game::simulation_memory::Allocator;

use anyhow::{Context as ContextExt, Result};
#[cfg(test)]
use bevy::render::render_resource::TextureFormat;
use bevy::{
    camera::RenderTarget, prelude::*, render::render_resource::TextureUsages, window::ExitCondition,
};
use resonance_content::{HEIGHT, TitleAssets, WIDTH};
use resonance_game::clock::PresentationClock;
use resonance_game::{DirectionRepeat, MenuInput, TitleSession};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
mod audio;
mod audio_output;
mod battle;
mod battle_view;
pub use battle_view::preview::preview_effect;
mod boot;
pub use audio::{CueEvent, record_title_music};
pub mod anti_aliasing;
mod camera;
mod config;
mod debug_font;
mod display;
mod field_warm;
mod gpu_prepare;
mod input;
mod input_icons;
mod language;
mod loading;
mod model_asset;
#[cfg(all(test, feature = "preparation-trace"))]
mod preparation_profile;
mod renderer;
mod transition_metrics;
pub use native::{MeshMaterial2d, MeshMaterial3d, set_display_targets};
pub use renderer::render_plugins;
mod testing;
pub use display::Resolution;
mod choice_cursor;
mod draw_order;
mod field_ambient;
mod field_animation;
mod field_audio;
#[cfg(test)]
mod field_regressions;
#[cfg(test)]
mod field_test;
pub(crate) use field_audio::battle as battle_audio;
mod sparse_animation;
pub use field_audio::record_field_audio;
mod field_audit;
mod field_events;
pub use field_events::check_field_events;
mod field_dissolve;
mod field_effects;
mod field_model_particles;
mod field_pose;
mod field_probe;
mod field_refraction;
mod field_rumble;
mod field_ui;
pub use field_ui::preview_skit;
mod field_weapons;
mod weapon_geometry;
use field_ui::{credits, session_screen};
mod field_resources;
mod field_view;
mod game_over;
pub(crate) mod glow;
mod materials;
mod texture;
pub use materials::{
    TitleOutput, TitleSurface, TitleText, install_output_materials, install_surface_material,
};
mod menu_backdrop;
mod menu_scene;
mod model_preview;
mod movie;
mod native;
mod new_game;
mod overworld;
pub use overworld::{Probe as OverworldProbe, capture_overworld};
mod saves;
pub use saves::{
    CheckpointRecordingOptions, CheckpointReplay, SaveOptions, prepare_checkpoint_fixture,
    prepare_overworld_test_fixture, run_menu_probe, run_overworld_field_probe,
    run_title_load_probe,
};
mod new_game_capture;
mod performance;
mod secondary_motion;
pub use performance::{PerformanceOptions, PerformanceProbe, run_movie_probe};
mod playthrough;
mod scene;
mod screenshot;
pub use field_probe::ClassroomProbe;
pub use field_view::{
    CaptureMoment, FieldControls, FieldScene, FieldSequence, FieldSequenceRenderer,
    capture_classroom, capture_classroom_probe, capture_dialogue,
    capture_field_sequence as capture_effect_sequence, capture_setup,
};

pub use field_probe::{FieldCapture, capture_field, capture_field_sequence};
mod timing;
mod title_field;
use audio::{GameAudio, PlaybackAssets};
use audio_output::Player as AudioPlayer;
use scene::{FieldAssets, animate_field, prepare_field, update_materials};
#[derive(Resource)]
struct PendingAudio(Option<PlaybackAssets>);

#[derive(Resource, Clone, Default)]
pub struct RunOptions {
    /// Force next-tick smoothing on, overriding the saved preference.
    /// Deterministic captures always disable it.
    pub speculative: bool,
    pub saves: SaveOptions,
    pub assets: PathBuf,
    /// Enabled mod directories in ascending priority.
    pub mods: Vec<PathBuf>,
    pub capture_at: Option<CaptureAt>,
    pub presentation_start: Option<u32>,
    pub replay: Option<PathBuf>,
    pub capture: Option<PathBuf>,
    pub reveal: bool,
    pub silent: bool,
    /// Stop at recoverable content/runtime errors instead of logging and continuing.
    pub paranoid: bool,
    pub skip_intro: bool,
    /// Temporary exploration: resolve field and world battles as victories.
    pub skip_battles: bool,
    /// Permit unsupported field scripts only in the disposable overworld playground.
    pub allow_incomplete_scripts: bool,
    pub record_playthrough: Option<PathBuf>,
    pub record_title_ticks: u32,
}
impl RunOptions {
    /// Device-free audio and strict content checks shared by diagnostic runs.
    fn probe(root: &std::path::Path) -> Self {
        Self {
            assets: root.into(),
            silent: true,
            paranoid: true,
            record_title_ticks: 1000,
            ..default()
        }
    }

    fn scenario(root: &std::path::Path, saves: SaveOptions, capture: Option<PathBuf>) -> Self {
        Self {
            reveal: saves.load.is_none(),
            saves,
            capture,
            skip_intro: true,
            record_title_ticks: 0,
            ..Self::probe(root)
        }
    }

    fn headless(&self) -> bool {
        self.capture.is_some() || self.record_playthrough.is_some()
    }
}
/// A CLI checkpoint translated into the shared scenario runner.
#[derive(Clone, Copy, Debug)]
pub enum CaptureAt {
    TitleTick(u32),
    MovieFrame(u32),
    BootTick(u32),
    LoadedScene,
}
#[derive(Resource)]
struct Replay(Option<resonance_game::replay::TitleReplay>);
#[derive(Resource)]
struct Menu(TitleSession);
#[derive(Resource, Default)]
struct Clock(PresentationClock);
#[derive(Resource)]
struct TitleActive;
#[derive(Resource)]
struct Events(resonance_events::EventRuntime);

/// Immutable slot order from the authored artwork. The paint program and the
/// render entities reference this same table even after language replacement.
#[derive(Resource, Default)]
struct Art {
    slots: Vec<resonance_game::menu::script::paint::query::TitleSlot>,
    images: Vec<Handle<Image>>,
}
#[derive(Component)]
struct TitleQuad(usize);

impl Art {
    fn new(manifest: &TitleAssets, images: Vec<Handle<Image>>) -> Self {
        use resonance_game::menu::script::paint::query::TitleSlot;
        let mut index = 0;
        let mut slots = Vec::with_capacity(manifest.len());
        for art in manifest {
            let selected = index + i32::from(art.selected_image.is_some());
            slots.push(TitleSlot {
                count: manifest.len() as i32,
                row: art.choice.map_or(-1, |choice| choice.row() as i32),
                top: art.top,
                images: [index, selected],
                sizes: [
                    &art.image,
                    art.selected_image.as_ref().unwrap_or(&art.image),
                ]
                .map(|texture| [texture.width as f32, texture.height as f32]),
            });
            index = selected + 1;
        }
        Self { slots, images }
    }

    fn quads(
        &self,
        mesh: Handle<Mesh>,
        text: &mut Assets<TitleText>,
    ) -> Vec<(Mesh2d, MeshMaterial2d<TitleText>, Transform, TitleQuad)> {
        self.slots
            .iter()
            .enumerate()
            .map(|(index, slot)| {
                (
                    Mesh2d(mesh.clone()),
                    MeshMaterial2d(text.add(TitleText {
                        source: self.images[slot.images[0] as usize].clone(),
                        opacity_pulse: Vec4::ZERO,
                    })),
                    Transform::from_xyz(0., 0., 1.),
                    TitleQuad(index),
                )
            })
            .collect()
    }
}

#[derive(Resource, Default, Clone)]
struct RenderReady(Arc<AtomicBool>);
#[derive(Resource)]
struct Framebuffer(RenderTarget);
#[derive(Component)]
// Keep the view's pipeline key stable when a field starts or finishes fog.
#[require(DistanceFog)]
struct FieldCamera;
#[derive(Component)]
struct FieldOverlayCamera;
type FieldCameraFilter = Or<(With<FieldCamera>, With<FieldOverlayCamera>)>;
#[derive(Resource, Default, Clone)]
struct PendingInput {
    held: MenuInput,
    pressed: MenuInput,
    up_repeat: DirectionRepeat,
    down_repeat: DirectionRepeat,
}

impl PendingInput {
    fn reset_edges(&mut self) {
        *self = Self {
            held: self.held,
            ..default()
        };
    }

    /// Hardware may pulse between two fixed ticks. A replay specifies only
    /// held states and replaces the previous sample on each tick.
    fn sample(&mut self, held: MenuInput, edges: MenuInput) {
        let previous = std::mem::replace(&mut self.held, held);
        let pressed = &mut self.pressed;
        pressed.up |= edges.up || held.up && !previous.up;
        pressed.down |= edges.down || held.down && !previous.down;
        pressed.accept |= edges.accept || held.accept && !previous.accept;
        pressed.reveal |= pressed.up || pressed.down || pressed.accept;
    }

    fn consume(&mut self, clock: PresentationClock) -> MenuInput {
        let pressed = std::mem::take(&mut self.pressed);
        MenuInput {
            up: self.up_repeat.step(self.held.up, pressed.up, clock.tick()),
            down: self
                .down_repeat
                .step(self.held.down, pressed.down, clock.tick()),
            reveal: pressed.reveal,
            accept: pressed.accept,
        }
    }
}

pub fn run(
    options: RunOptions,
    performance: PerformanceOptions,
    resolution: Option<Resolution>,
) -> Result<()> {
    let checkpoint = options
        .capture_at
        .or_else(|| options.saves.load.as_ref().map(|_| CaptureAt::LoadedScene))
        .zip(options.capture.clone());
    let headless = options.headless();
    info!(
        "Starting presentation; headless={headless}, checkpoint={checkpoint:?}, resolution={resolution:?}"
    );
    anyhow::ensure!(
        !headless || resolution.unwrap_or_default() == Resolution::default(),
        "oracle recordings require native resolution"
    );
    let (mut app, recording) = build_app(options, DisplaySource::Player(resolution))
        .context("initializing game presentation")?;
    performance::install(&mut app, performance, headless)
        .context("initializing performance diagnostics")?;
    let failures = app.world().resource::<diagnostics::FatalErrors>().clone();
    let result = if let Some((at, output)) = checkpoint {
        playthrough::capture(app, at, &output)
    } else if let Some(output) = recording {
        playthrough::record(app, output)
    } else {
        match app.run() {
            AppExit::Success => Ok(()),
            exit => Err(anyhow::anyhow!(
                "Resonance exited with {exit:?}; see game context and logs"
            )),
        }
    };
    failures.finish(result)
}

/// Drive asynchronous plugin initialization before starting a manual frame loop.
fn finish_plugins(
    app: &mut App,
    seconds: u64,
    timeout: &str,
    configure: impl FnOnce(&mut App),
) -> Result<()> {
    let began = Instant::now();
    while app.plugins_state() == bevy::app::PluginsState::Adding {
        anyhow::ensure!(began.elapsed().as_secs() < seconds, "{timeout}");
        bevy::tasks::tick_global_task_pools_on_main_thread();
        std::thread::sleep(Duration::from_millis(1));
    }
    configure(app);
    app.finish();
    app.cleanup();
    Ok(())
}

#[derive(Clone, Copy)]
enum DisplaySource {
    Player(Option<Resolution>),
    Fixed(Resolution),
    /// Live gameplay rendered to a private image, independent of oracle capture.
    Offscreen(Resolution),
}

fn build_app_with_display(
    options: RunOptions,
    resolution: Resolution,
) -> Result<(App, Option<PathBuf>)> {
    build_app(options, DisplaySource::Fixed(resolution))
}

fn build_app(
    mut options: RunOptions,
    display_source: DisplaySource,
) -> Result<(App, Option<PathBuf>)> {
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(options.paranoid);
    anyhow::ensure!(
        options.capture_at.is_none() || options.capture.is_some(),
        "capture target requires an output path"
    );
    options.skip_intro |= options.saves.load.is_some()
        || options.replay.is_some()
        || matches!(options.capture_at, Some(CaptureAt::TitleTick(_)));
    let assets = fs::canonicalize(&options.assets).with_context(|| {
        format!(
            "Missing cooked assets at {}. Run resonance-import steam <STEAM_DIRECTORY> first.",
            options.assets.display()
        )
    })?;
    let mut app = App::new();
    diagnostics::install(&mut app);
    let interactive_display = matches!(display_source, DisplaySource::Player(_))
        && !options.headless()
        && options.replay.is_none();
    saves::install(&mut app, &options.saves, interactive_display)
        .context("initializing saves and preferences")?;
    app.insert_resource(crate::diagnostics::Diagnostics(diagnostics));
    loading::install(&mut app, None);
    let replay = options
        .replay
        .as_ref()
        .map(|p| -> Result<resonance_game::replay::TitleReplay> {
            let replay: resonance_game::replay::TitleReplay =
                serde_json::from_slice(&fs::read(p)?)?;
            replay.validate()?;
            Ok(replay)
        })
        .transpose()?;
    let initial_clock = PresentationClock::new(options.presentation_start.unwrap_or(0));
    let offscreen = matches!(display_source, DisplaySource::Offscreen(_));
    app.insert_resource(Menu(TitleSession {
        has_saves: saves::has_saves(app.world()),
        replay: replay.is_some(),
        reveal_requested: options.reveal,
        ..default()
    }));
    loading::startup::begin(&mut app, &assets, &options, interactive_display)?;
    let resolution = match display_source {
        DisplaySource::Fixed(size) | DisplaySource::Offscreen(size) => size,
        DisplaySource::Player(override_size) if !interactive_display => {
            override_size.unwrap_or_default()
        }
        DisplaySource::Player(override_size) => {
            let mut preferences = app.world_mut().resource_mut::<config::Preferences>();
            let size = override_size.unwrap_or_else(|| preferences.settings.resolution.into());
            preferences.settings.resolution = [size.width, size.height];
            preferences
                .settings
                .validate()
                .context("invalid startup display settings")?;
            let aa = preferences.settings.anti_aliasing;
            app.insert_resource(anti_aliasing::AntiAliasingSettings(aa));
            app.insert_resource(display::InteractiveDisplay::default());
            size
        }
    };
    let recording = options.record_playthrough.clone();
    let silent = options.silent || options.headless();
    let capture_only = options.headless();
    let no_window = capture_only || offscreen;
    let render_plugin = renderer::plugin(&mut app, interactive_display);
    info!(
        "Installing rendering and window plugins; interactive={interactive_display}, capture={capture_only}, resolution={resolution:?}"
    );
    let mut plugins = renderer::render_plugins(render_plugin)
        .set(AssetPlugin {
            file_path: assets.to_string_lossy().into_owned(),
            ..default()
        })
        .set(WindowPlugin {
            primary_window: (!no_window).then(|| display::window(resolution)),
            exit_condition: if no_window {
                ExitCondition::DontExit
            } else {
                ExitCondition::OnAllClosed
            },
            ..default()
        });
    if bevy::log::tracing::dispatcher::has_been_set() {
        plugins = plugins.disable::<bevy::log::LogPlugin>();
    }
    if no_window {
        // File captures have neither a window/event loop nor an audio device.
        plugins = plugins
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>();
    }
    app.insert_resource(display::Display(resolution))
        .insert_resource(if no_window {
            display::OutputStage::Framebuffer
        } else {
            display::OutputStage::Scanout
        })
        .insert_resource(bevy::winit::WinitSettings::continuous())
        .init_resource::<movie::Playback>()
        .init_resource::<boot::Playback>()
        .insert_resource(options)
        .insert_resource(Clock(initial_clock))
        .insert_resource(Replay(replay))
        .init_resource::<PendingInput>()
        .init_resource::<FieldAssets>()
        .init_resource::<scene::SampledImages>()
        .init_resource::<timing::Ready>()
        .insert_resource(Time::<Fixed>::from_duration(
            resonance_game::clock::UPDATE_STEP,
        ))
        .insert_resource(ClearColor(Color::BLACK))
        .add_plugins(plugins)
        .add_plugins(materials::install_output_materials)
        .add_plugins(materials::install_surface_material)
        .add_plugins(glow::install)
        .add_plugins(field_view::FieldPlugin)
        .add_plugins(overworld::OverworldPlugin)
        .init_asset::<GameAudio>()
        .init_asset::<field_audio::FieldSource>()
        .init_resource::<audio::MenuSounds>()
        .init_asset::<movie::MovieAudio>()
        .add_systems(
            PreUpdate,
            (
                gather_input
                    .run_if(|state: loading::Transitions| !state.loading_assets())
                    .run_if(not(resource_exists::<saves::ScenarioInput>)),
                field_audio::acknowledge,
            )
                .after(bevy::input::InputSystems),
        )
        .add_systems(
            FixedPreUpdate,
            gather_input
                .after(bevy::input::InputSystems)
                .run_if(resource_exists::<saves::ScenarioInput>),
        )
        .add_systems(
            FixedPostUpdate,
            movie::controls
                .before(saves::scenario_consumed)
                .run_if(resource_exists::<saves::ScenarioInput>),
        )
        .add_systems(
            PostUpdate,
            (loading::black_hold, new_game::scene_fade::update).chain(),
        )
        .add_systems(Update, audio::check)
        .add_systems(
            FixedUpdate,
            (
                timing::advance_clock,
                boot::advance,
                advance
                    .before(field_view::advance_live)
                    .run_if(not(resource_exists::<new_game::Request>)),
                new_game::advance.run_if(battle::field_running),
            )
                .chain()
                .run_if(resource_exists::<title_field::Scene>)
                .run_if(not(resource_exists::<language::Pending>)),
        )
        .add_systems(
            Update,
            (
                saves::update,
                new_game::enter,
                new_game::skip_test_battles,
                (
                    new_game::transition.run_if(battle::field_running),
                    session_screen::update,
                )
                    .chain(),
                prepare_field,
                update_materials,
                animate_field,
                skin_bounds,
                field_camera,
                glow::update,
                timing::prepare,
                boot::update,
                movie::controls.run_if(not(resource_exists::<saves::ScenarioInput>)),
                movie::update,
                new_game::movie_handoff,
                start_audio,
                field_audio::update.run_if(battle::field_running),
                layout,
            )
                .chain()
                .run_if(resource_exists::<title_field::Scene>),
        );
    let title = (setup_title, glow::setup, display::initialize).chain();
    if interactive_display {
        loading::screen::install(&mut app);
        app.add_systems(Startup, (setup, display::initialize).chain());
        app.add_systems(
            First,
            (
                loading::startup::receive,
                title.run_if(resource_added::<title_field::Scene>),
            )
                .chain(),
        );
    } else {
        app.add_systems(Startup, (setup, title).chain());
    }
    app.add_systems(
        Update,
        field_ui::transition_failure.after(new_game::transition),
    );
    if app.world().resource::<RunOptions>().speculative && !capture_only {
        app.world_mut()
            .resource_mut::<field_view::Prediction>()
            .reserve()?;
    }
    session_screen::install(&mut app);
    credits::install(&mut app);
    input::install(&mut app);
    display::install(&mut app);
    testing::install(&mut app);
    if offscreen {
        audio_output::install_offscreen(&mut app).context("initializing offscreen audio clock")?;
    } else if !capture_only {
        audio_output::install(&mut app, silent).context("initializing audio output")?;
    }
    if no_window {
        app.add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(if capture_only {
            resonance_game::clock::UPDATE_STEP
        } else {
            // `RESONANCE_OFFSCREEN_FPS` paces offscreen runs, such as
            // same-frame audits, that do not need every frame the GPU can draw.
            std::env::var("RESONANCE_OFFSCREEN_FPS")
                .ok()
                .and_then(|fps| fps.parse::<f64>().ok())
                .filter(|fps| *fps > 0.)
                .map_or(Duration::ZERO, |fps| Duration::from_secs_f64(1. / fps))
        }));
    }
    audio::validate_startup(&app, silent, capture_only)?;
    let render_diagnostics = app.world().resource::<diagnostics::Diagnostics>().clone();
    app.get_sub_app_mut(bevy::render::RenderApp)
        .context("render application unavailable")?
        .insert_resource(render_diagnostics);
    field_warm::install(&mut app);
    battle::install(&mut app);
    game_over::install(&mut app)?;
    renderer::configure(&mut app);
    loading::startup::install(&mut app);
    transition_metrics::install(&mut app);
    diagnostics::record(app.world(), true);
    info!("Presentation initialized");
    Ok((app, recording))
}

fn check_pipelines(
    cache: Res<bevy::render::render_resource::PipelineCache>,
    ready: Res<RenderReady>,
) {
    use bevy::render::render_resource::CachedPipelineState;
    let complete = cache.pipelines().next().is_some()
        && cache.waiting_pipelines().next().is_none()
        && cache
            .pipelines()
            .all(|p| matches!(p.state, CachedPipelineState::Ok(_)));
    ready.0.store(complete, Ordering::Relaxed);
}

#[allow(clippy::too_many_arguments)] // Window and render-target resources.
fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut outputs: ResMut<Assets<TitleOutput>>,
    stage: Res<display::OutputStage>,
    mut display: ResMut<display::Display>,
    device: Res<bevy::render::renderer::RenderDevice>,
    mut exit: crate::diagnostics::Fatal,
) {
    if let Err(error) = display.0.validate(device.limits().max_texture_dimension_2d) {
        exit.fail("render resolution", error);
        // Keep subsequent setup safe while AppExit is handled.
        display.0 = Resolution::default();
    }
    let targets = display::Targets::new(
        &mut images,
        display.0,
        matches!(*stage, display::OutputStage::Framebuffer),
    );
    let (quad, camera) = targets.spawn_output(
        &mut commands,
        &mut meshes,
        &mut outputs,
        Some(Camera {
            order: -1,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        }),
    );
    commands.entity(quad).insert(display::OutputQuad);
    commands.entity(camera).insert(display::OutputCamera);
    commands.insert_resource(targets);
}

#[allow(clippy::too_many_arguments)] // Title assets and their rendering resources.
fn setup_title(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut scene: ResMut<title_field::Scene>,
    events: Res<Events>,
    mut images: ResMut<Assets<Image>>,
    mut field: ResMut<FieldAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut text: ResMut<Assets<TitleText>>,
    mut movie: ResMut<movie::Playback>,
    mut boot: ResMut<boot::Playback>,
    targets: Res<display::Targets>,
    display: Res<display::Display>,
) {
    let source = targets.source.clone();
    let size = display.0;
    targets.spawn_overlay(&mut commands, -3);
    let quad = meshes.add(Rectangle::new(1., 1.));
    let mut artwork = |source, opacity_pulse| {
        (
            Mesh2d(quad.clone()),
            MeshMaterial2d(text.add(TitleText {
                source,
                opacity_pulse,
            })),
        )
    };
    let (image, scale) = movie.surface(&mut images, size);
    targets.intro(
        &mut commands,
        3,
        false,
        (movie::MovieSurface, artwork(image, Vec4::X), scale),
        movie::MovieCamera,
    );
    if let Some(image) = boot.load(&server) {
        targets.intro(
            &mut commands,
            4,
            true,
            (boot::LogoQuad, artwork(image, Vec4::ZERO)),
            boot::BootCamera,
        );
    }
    let manifest = std::mem::take(&mut scene.art);
    let handles = manifest
        .iter()
        .flat_map(|art| art.images())
        .map(|path| server.load(path.to_owned()))
        .collect();
    let art = Art::new(&manifest, handles);
    commands.spawn((
        Camera3d {
            depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::TEXTURE_BINDING)
                .into(),
            ..default()
        },
        Msaa::Off,
        Camera {
            order: -4,
            ..default()
        },
        RenderTarget::Image(source.into()),
        title_field::projection(size.aspect()),
        FieldCamera,
    ));
    field.load(&scene.assets, &events.0, &server, &mut commands);
    commands.spawn_batch(art.quads(quad, &mut text));
    commands.insert_resource(art);
}

#[allow(clippy::too_many_arguments)] // Readiness, movie handoff, and audio asset ownership.
fn start_audio(
    options: Res<RunOptions>,
    mut commands: Commands,
    mut music: ResMut<PendingAudio>,
    mut assets: ResMut<Assets<GameAudio>>,
    mut sounds: ResMut<audio::MenuSounds>,
    ready: Res<timing::Ready>,
    movie: Res<movie::Playback>,
    boot: Res<boot::Playback>,
    new_game: Option<Res<new_game::Session>>,
    game_over: Option<Res<session_screen::GameOver>>,
) {
    if new_game.is_some() || game_over.is_some() || movie.active || boot.active() || !ready.0 {
        return;
    }
    if let Some(music) = music.0.take() {
        let (source, control) = music.session(!options.skip_intro);
        sounds.control = Some(control);
        commands.spawn(AudioPlayer(assets.add(source)));
    }
}

fn skin_bounds(
    mut commands: Commands,
    meshes: Query<
        Entity,
        (
            With<bevy::mesh::skinning::SkinnedMesh>,
            Without<bevy::camera::visibility::NoFrustumCulling>,
        ),
    >,
) {
    // Bind-pose bounds do not cover the title's widely separated foliage joints.
    // This small scene does not need per-frame skinned-bounds computation.
    for mesh in &meshes {
        commands
            .entity(mesh)
            .insert(bevy::camera::visibility::NoFrustumCulling);
    }
}

fn field_camera(
    scene: Res<title_field::Scene>,
    events: Option<Res<Events>>,
    prediction: Option<Res<field_view::Prediction>>,
    mut cameras: Query<&mut Transform, With<FieldCamera>>,
) {
    let Some(camera) = events
        .as_ref()
        .and_then(|events| events.0.world.camera.as_ref())
    else {
        return;
    };
    let track = &scene.assets.camera_tracks[&camera.resource];
    // Present the preceding real camera visit, including native seeks and rate changes.
    let Ok(key) = camera.sample_previous(track) else {
        return;
    };
    let mut pose = Transform::from_translation(Vec3::from_array(key.position))
        .with_rotation(Quat::from_array(key.orientation));
    if let Some(p) = prediction
        && let Some((_, next)) = p.title()
        && let Some(next) = &next.world.camera
        && next.resource == camera.resource
        && next.start_tick == camera.start_tick
        && let Ok(key) = next.sample_previous(track)
    {
        pose.translation = pose
            .translation
            .lerp(Vec3::from_array(key.position), p.alpha);
        pose.rotation = pose
            .rotation
            .slerp(Quat::from_array(key.orientation), p.alpha);
    }
    for mut camera in &mut cameras {
        *camera = pose;
    }
}

fn gather_input(
    input: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mut pending: ResMut<PendingInput>,
    replay: Option<Res<Replay>>,
    preferences: Option<Res<config::Preferences>>,
) {
    if replay.is_some_and(|r| r.0.is_some()) {
        return;
    }
    // Preserve presses across render frames with no fixed update; consume them
    // only once if the next render frame contains several fixed updates.
    use input::PhysicalState;
    use resonance_content::input::StandardAction::*;
    let map = input::active_keymap(None, None, preferences.as_deref());
    let physical = PhysicalState::devices(&input, &gamepads);
    let sample = |test: fn(&PhysicalState, &_, _) -> bool| {
        let active = |a, b| test(&physical, map, a) || test(&physical, map, b);
        let up = active(MoveUp, OrderUp);
        let down = active(MoveDown, OrderCancel);
        let accept = active(Confirm, Start);
        MenuInput {
            up,
            down,
            accept,
            reveal: up || down || accept,
        }
    };
    pending.sample(sample(PhysicalState::down), sample(PhysicalState::edge));
}

#[derive(bevy::ecs::system::SystemParam)]
struct TitleContext<'w> {
    session: Option<Res<'w, new_game::Session>>,
    menu: Option<Res<'w, saves::title::TitleMenu>>,
    resident: Option<Res<'w, loading::Resident>>,
    preferences: Option<Res<'w, config::Preferences>>,
}

#[derive(bevy::ecs::system::SystemParam)]
struct SelectorContext<'w> {
    selector: Option<ResMut<'w, saves::title::Selector>>,
    memory: Option<ResMut<'w, battle::MenuMemory>>,
    controls: Option<ResMut<'w, field_view::Controls>>,
    overlay: Option<Res<'w, field_ui::MenuOverlay>>,
    images: Option<Res<'w, Assets<Image>>>,
}

impl SelectorContext<'_> {
    fn waiting_for_artwork(&self) -> bool {
        self.selector
            .as_deref()
            .is_some_and(saves::title::Selector::draws)
            && self
                .overlay
                .as_ref()
                .zip(self.images.as_ref())
                .is_none_or(|(overlay, images)| !overlay.ready(images))
    }
}

impl TitleContext<'_> {
    fn at_title(&self) -> bool {
        self.session.is_none() && self.menu.is_none()
    }

    // Customize can close while gameplay is warming. The title waits for
    // the selected languages even before the worker is allowed to start.
    fn waiting_for_language(&self) -> bool {
        let Some(library) = self.resident.as_ref().and_then(|r| r.library.as_ref()) else {
            return false;
        };
        self.at_title()
            && self.preferences.as_ref().is_some_and(|preferences| {
                language::requested_change(library, &preferences.settings).is_some()
            })
    }
}

#[allow(clippy::too_many_arguments)] // Input, clock, readiness, and cue playback resources.
fn advance(
    mut commands: Commands,
    mut exit: crate::diagnostics::Fatal,
    mut menu: ResMut<Menu>,
    replay: Option<Res<Replay>>,
    clock: Res<Clock>,
    mut events: Option<ResMut<Events>>,
    mut pending: ResMut<PendingInput>,
    ready: Res<timing::Ready>,
    sounds: Res<audio::MenuSounds>,
    movie: Res<movie::Playback>,
    boot: Res<boot::Playback>,
    title: TitleContext,
    mut script: SelectorContext,
    loading: Option<Res<loading::Pending>>,
    game_over: Option<Res<game_over::Active>>,
    scenario: Option<ResMut<saves::ScenarioInput>>,
) {
    if game_over.is_some()
        || !title.at_title()
        || script.waiting_for_artwork()
        || loading.is_some()
        || movie.active
        || boot.active()
        || !ready.0
    {
        return;
    }
    let Some(selector) = script.selector.as_deref_mut() else {
        return;
    };
    if let Some(events) = &mut events
        && let Err(error) = events.0.step()
    {
        exit.fail("title script", error);
        return;
    }
    // Authored tasks must finish before the language worker can start.
    if title.waiting_for_language() {
        return;
    }
    if let Some(replay) = replay.as_ref().and_then(|replay| replay.0.as_ref()) {
        pending.pressed = default();
        pending.sample(replay.held(menu.0.tick + 1), default());
    }
    let pressed = pending.pressed;
    let input = pending.consume(clock.0);
    if let Some(mut scenario) = scenario {
        scenario.acknowledge_input();
    }
    let controls = script
        .controls
        .as_deref_mut()
        .filter(|_| replay.as_ref().is_none_or(|r| r.0.is_none()))
        .map(field_view::Controls::consume)
        .unwrap_or_default();
    let (destination, cue) =
        match selector.step(&mut menu.0, input, pressed, pending.held, controls) {
            Ok(step) => step,
            Err(error) => {
                exit.fail("title menu script", error);
                return;
            }
        };
    if destination.is_some()
        && let Some(mut memory) = script.memory
    {
        memory.ui = selector.ui().retained();
    }
    match destination {
        Some(resonance_game::TitleAction::NewGame) => {
            commands.insert_resource(new_game::Request(None));
        }
        Some(
            action @ (resonance_game::TitleAction::Load | resonance_game::TitleAction::Customize),
        ) => {
            commands.queue(move |world: &mut World| {
                match saves::title::TitleMenu::open(world, action) {
                    Ok(menu) => {
                        world.insert_resource(menu);
                    }
                    Err(error) => {
                        saves::report(world, Err(error.context("Title menu is unavailable")))
                    }
                }
            });
            // Preserve both sounds for a simultaneous move and confirmation.
            if cue.is_none_or(|id| id == symphonia_constants::ServiceCue::Navigate.raw())
                && let Some(control) = &sounds.control
                && let Err(error) = control.play("confirm")
            {
                error!("could not play confirmation cue: {error:#}");
            }
        }
        None => {}
    }
    if let Some(id) = cue
        && let Some(control) = &sounds.control
        && let Err(error) = control.play(saves::title::cue_name(id))
    {
        error!("could not play scripted title cue: {error:#}");
    }
}

#[allow(clippy::too_many_arguments)] // Scene layout and output material resources.
fn layout(
    events: Option<Res<Events>>,
    mut artwork: saves::title::Artwork,
    mut outputs: ResMut<Assets<TitleOutput>>,
    movie: Res<movie::Playback>,
    boot: Res<boot::Playback>,
    title_menu: Option<Res<saves::title::TitleMenu>>,
    mut exit: crate::diagnostics::Fatal,
    prediction: Option<Res<field_view::Prediction>>,
) {
    let next = prediction
        .as_ref()
        .and_then(|p| p.title().map(|(s, e)| (s, e, p.alpha)));
    TitleOutput::update(&mut outputs, |b| {
        b.x = if movie.active || boot.active() || title_menu.is_some() {
            1.
        } else {
            events.as_ref().map_or(1., |e| {
                let v = e.0.world.brightness();
                next.map_or(v, |(_, n, a)| v + (n.world.brightness() - v) * a)
            })
        };
    });
    if let Err(error) = artwork.paint(next.map(|(frame, _, alpha)| (frame, alpha))) {
        exit.fail("title layout", error);
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;

    #[test]
    fn quick_tap_survives_frames_without_a_fixed_update() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<PendingInput>()
            .add_systems(Update, gather_input);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ArrowDown);
        keys.release(KeyCode::ArrowDown);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.update();
        let mut pending = app.world_mut().resource_mut::<PendingInput>();
        assert!(!pending.held.down);
        let pressed = std::mem::take(&mut pending.pressed);
        assert!(pressed.down && pressed.reveal);
        assert!(pending.down_repeat.step(false, pressed.down, 100));
        let consumed = pending.pressed.down;
        assert!(!pending.down_repeat.step(false, consumed, 101));
    }
}

#[cfg(test)]
mod title_art_tests;
