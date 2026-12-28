//! Render a documented world observer using the production package and renderer.
use super::*;
use bevy::{
    camera::RenderTarget,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
    window::ExitCondition,
};
use resonance_events::input::Button;
use std::path::Path;
use symphonia_constants::GlobalId;
use symphonia_script::scenario::known_global_address;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub state: resonance_content::overworld::TravelState,
    pub story: i32,
    #[serde(default)]
    pub resolution: crate::Resolution,
    #[serde(default)]
    pub mods: Vec<std::path::PathBuf>,
    #[serde(default)]
    pub angel_progress: i32,
    #[serde(default)]
    pub event_flags: std::collections::BTreeSet<u16>,
    /// Settle the camera without stepping scripts, travel, or audio.
    #[serde(default = "camera_ticks")]
    pub camera_ticks: u16,
    /// Observe the shared failed-transition notice after artwork becomes ready.
    #[serde(default)]
    pub transition_failure: bool,
    #[serde(default)]
    pub menu: bool,
    /// Run stationary gameplay before capturing, for observing enemy symbols.
    #[serde(default)]
    pub simulation_ticks: u16,
    /// Confirm on specific simulation updates (for dialogue/choice observers).
    #[serde(default)]
    pub confirm_ticks: Vec<u16>,
    /// Party order, including the four visible Rheaird riders.
    #[serde(default)]
    pub formation: Option<Vec<u8>>,
    /// Active Holy/Dark Bottle effect for travel-particle captures.
    #[serde(default)]
    pub encounter_modifier: Option<resonance_events::party::EncounterModifier>,
    /// Drive the prepared scene, observing vehicle effects at gameplay cadence.
    #[serde(default)]
    pub throttle_ticks: u16,
    #[serde(default)]
    pub stick: [f32; 2],
    #[serde(default)]
    pub cinematic: Option<u16>,
    /// Continuous presentation phase before the requested gameplay updates.
    #[serde(default)]
    pub presentation_start: u32,
    /// Observe a prepared skit's dialogue through the world UI.
    #[serde(default)]
    pub skit: Option<u16>,
    /// Advance gameplay after artwork is ready, including prompt animation.
    #[serde(default)]
    pub settle_simulation_ticks: u16,
}
fn camera_ticks() -> u16 {
    300
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a graphics adapter; runs the headless production world renderer"]
fn named_world_renderer_uses_only_captured_resources() -> Result<()> {
    let root = std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(std::path::PathBuf::from)
        .context("set RESONANCE_TEST_ASSETS to the installed named library")?;
    let work = tempfile::tempdir()?;
    let output = std::env::var_os("RESONANCE_WORLD_CAPTURE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| work.path().join("capture.png"));
    let probe: Probe = serde_json::from_value(serde_json::json!({
        "state": {
            "world": "sylvarant", "position": [9770.0, 24160.0, 0.0],
            "heading": 0.0, "camera_yaw": 0.0, "alternate_perspective": false,
            "map_display": "small", "mount": "foot", "altitude": 0.0
        },
        "story": 14000000
    }))?;
    capture_overworld(&root, &output, &probe)?;
    let state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(output.with_extension("json"))?)?;
    assert_eq!(state["late_asset_reads"], 0);
    assert!(state["instances"].as_u64().unwrap() > 100);
    assert!(std::fs::metadata(&output)?.len() > 1024);
    // The first portrait may be requested after boot and change again during fixed updates.
    // Completing this draw requires the original conversation's scoped images.
    let skit = Probe {
        skit: Some(600),
        simulation_ticks: 90,
        settle_simulation_ticks: 20,
        ..probe
    };
    let skit_output = work.path().join("skit.png");
    capture_overworld(&root, &skit_output, &skit)?;
    let skit_state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(skit_output.with_extension("json"))?)?;
    assert_eq!(skit_state["late_asset_reads"], 0);
    assert!(
        std::fs::read(&output)? != std::fs::read(skit_output)?,
        "the selected skit was absent from the rendered frame"
    );
    println!("Named world capture: {}", output.display());
    Ok(())
}
#[derive(Resource)]
pub(super) struct Scene(pub super::Scene);
#[derive(Resource)]
struct Capture {
    path: std::path::PathBuf,
    start: std::time::Instant,
    settled: u32,
    requested: bool,
    transition_failure: bool,
    simulation_ticks: u16,
    _skit_scope: Option<crate::loading::LoadTasks>,
}

pub fn capture_overworld(root: &Path, output: &Path, probe: &Probe) -> Result<()> {
    let mut clock = resonance_game::clock::PresentationClock::new(probe.presentation_start);
    let root = root.canonicalize()?;
    let library = resonance_content::library::Library::open_paths(&root, &probe.mods)?;
    let cinematic = probe
        .cinematic
        .map(|id| {
            library.native_key::<resonance_content::overworld::document::cinematics::Presentation>(
                u32::from(id),
            )
        })
        .transpose()?;
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    let mut selected = library.snapshot();
    resonance_content::preparation::gameplay(&mut selected, &diagnostics, &|| false)?;
    let selected =
        resonance_content::prepared::Files::from_snapshot(selected, || false, diagnostics.clone())?;
    let data = resonance_content::session::SessionData::load(&selected)?;
    let mut party = resonance_events::party::Party::new(&data, Default::default())?;
    if let Some(formation) = &probe.formation {
        anyhow::ensure!(!formation.is_empty(), "capture needs a party leader");
        party.formation = formation
            .iter()
            .map(|id| library.native_key::<resonance_content::characters::Entry>(u32::from(*id)))
            .collect::<Result<_>>()?;
        party.field_leader = party.formation.first().cloned();
    }
    party.validate(&data)?;
    let models = super::Package::required_models(&library, &party, &[])?;
    let prepared = super::Package::capture_for(
        &library,
        &mut Default::default(),
        cinematic.as_ref(),
        &[],
        &models,
        || false,
        diagnostics,
    )?;
    let audio = prepared.audio.clone();
    let mut skit_files = None;
    let package = prepared.world;
    let mut persistent = resonance_events::PersistentState {
        event_flags: probe.event_flags.clone(),
        party: Some(party),
        ..Default::default()
    };
    persistent.party.as_mut().unwrap().encounter_modifier = probe.encounter_modifier.clone();
    persistent.memory.write(
        known_global_address(GlobalId::Story),
        symphonia_script::Width::S32,
        probe.story,
    )?;
    persistent.memory.write(
        resonance_content::appearance::ANGEL_PROGRESS,
        symphonia_script::Width::S32,
        probe.angel_progress,
    )?;
    persistent.memory.write(
        0x50,
        symphonia_script::Width::S32,
        probe.state.world.index() as i32,
    )?;
    let mut session = if let Some(id) = probe.cinematic {
        let definition = package
            .definition
            .visuals
            .cinematics
            .get(cinematic.as_ref().unwrap())
            .context("capture cinematic missing")?;
        persistent.party.as_mut().unwrap().travel.overworld = Some(probe.state.clone());
        let mut source = resonance_events::GameWorld::default();
        source.party = persistent.party.clone();
        source
            .request_world_target(
                resonance_events::WorldTarget::Cinematic {
                    key: cinematic.clone().unwrap(),
                    original: Some(id),
                    following: resonance_events::SceneDestination::ResumeWorld,
                },
                &package.resources,
            )
            .map_err(anyhow::Error::msg)?;
        game::Session::play_cinematic(
            &package,
            source.world_transition.as_ref().unwrap(),
            Arc::new(definition.clone()),
            persistent,
            Default::default(),
        )?
    } else {
        game::Session::enter(
            package.assets(probe.state.world, &persistent)?,
            probe.state.clone(),
            persistent,
            Default::default(),
        )?
    };
    for _ in 0..if probe.cinematic.is_none() {
        probe.camera_ticks
    } else {
        0
    } {
        session.update_camera()?;
    }
    if let Some(id) = probe.skit {
        let key =
            library.native_key::<resonance_content::skit::document::Definition>(u32::from(id))?;
        let selected = crate::new_game::PreparedSkit::capture(
            package.files.clone(),
            (*package.resources).clone(),
            key,
            audio.clone(),
            session.events.skit_assets()?,
            || false,
        )?;
        skit_files = Some(selected.files);
        session.active_skit = Some(resonance_game::skit::Playback::start(
            &selected.prepared,
            &mut session.events,
            true,
            true,
            None,
        )?);
    }
    for tick in 0..probe.simulation_ticks {
        session.step(game::Input {
            confirm: probe.confirm_ticks.contains(&tick),
            ..Default::default()
        })?;
        clock.advance();
        if let Some(destination) = session.world_destination() {
            let persistent = session.events.persistent_state()?;
            session = session.change_world(package.assets(destination, &persistent)?)?;
        }
    }
    if probe.menu {
        session.step(game::Input {
            menu: resonance_game::field::FieldInput {
                pressed_buttons: [Button::Menu].into(),
                ..Default::default()
            },
            ..Default::default()
        })?;
        clock.advance();
        for _ in 0..20 {
            session.step(Default::default())?;
            clock.advance();
        }
    }
    let mut scene = super::Scene::new(session, package.clone())?;
    for _ in 0..probe.throttle_ticks {
        scene.step(game::Input {
            travel: game::travel::Input {
                throttle: true,
                stick: probe.stick,
                ..Default::default()
            },
            ..Default::default()
        })?;
        clock.advance();
    }
    let mut app = App::new();
    super::init_renderer_resources(&mut app);
    crate::loading::install(&mut app, package.files.library());
    *app.world()
        .resource::<crate::loading::Resident>()
        .files
        .write()
        .unwrap() = Some(package.files.clone());
    let skit_scope = skit_files.map(|files| {
        app.world()
            .resource::<crate::loading::Resident>()
            .scope(files)
    });
    let render_plugin = crate::renderer::plugin(&mut app, false);
    app.add_plugins(
        crate::renderer::render_plugins(render_plugin)
            .set(AssetPlugin {
                file_path: root.to_string_lossy().into_owned(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>(),
    )
    .add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(
        resonance_game::clock::UPDATE_STEP,
    ))
    .add_plugins((
        crate::materials::install_surface_material,
        crate::materials::install_output_materials,
    ))
    .insert_resource(crate::display::Display(probe.resolution))
    .init_resource::<crate::scene::SampledImages>()
    .insert_resource(Scene(scene))
    .insert_resource(crate::Clock(clock))
    .insert_resource(Capture {
        path: output.into(),
        start: std::time::Instant::now(),
        settled: 0,
        requested: false,
        transition_failure: probe.transition_failure,
        simulation_ticks: probe.settle_simulation_ticks,
        _skit_scope: skit_scope,
    })
    .insert_resource(ClearColor(Color::srgb(0.32, 0.52, 0.68)))
    .add_systems(Startup, setup)
    .add_systems(
        Update,
        (
            load,
            prepare,
            instances,
            bind,
            pose,
            super::residency::sync_hidden,
            camera,
            particles::render,
            ui,
            crate::skin_bounds,
            capture,
        )
            .chain(),
    )
    .add_systems(
        PostUpdate,
        animate.before(bevy::transform::TransformSystems::Propagate),
    );
    app.add_systems(
        Update,
        crate::field_ui::transition_failure
            .after(ui)
            .before(capture),
    );
    crate::field_ui::install(&mut app);
    crate::materials::install(&mut app);
    sparse_animation::affine::install(&mut app);
    crate::renderer::configure(&mut app);
    anyhow::ensure!(app.run() == AppExit::Success, "overworld capture failed");
    Ok(())
}
fn setup(
    mut commands: Commands,
    display: Res<crate::display::Display>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut outputs: ResMut<Assets<TitleOutput>>,
) {
    let (source, _) = crate::display::Targets::capture(
        &mut commands,
        &mut images,
        &mut meshes,
        &mut outputs,
        display.0,
    );
    commands.spawn((
        Camera3d::default(),
        crate::native::DistanceFog::default(),
        Msaa::Off,
        RenderTarget::Image(source.into()),
        crate::FieldCamera,
        Camera {
            order: -1,
            ..default()
        },
        Transform::default(),
    ));
}
#[allow(clippy::too_many_arguments)]
fn capture(
    mut commands: Commands,
    mut capture: ResMut<Capture>,
    mut scene: ResMut<Scene>,
    mut clock: ResMut<crate::Clock>,
    mut art: Option<ResMut<Art>>,
    images: Res<Assets<Image>>,
    server: Res<AssetServer>,
    parts: Query<(Entity, &Instance, &Visibility)>,
    children: Query<&Children>,
    geometry: Query<(&super::super::materials::MaterialSlot, &Visibility)>,
    surfaces: Res<Assets<WorldSurface>>,
    framebuffer: Res<crate::Framebuffer>,
    ready: Res<crate::RenderReady>,
    resident: Res<crate::loading::Resident>,
    cameras: Query<&Projection, With<crate::FieldCamera>>,
    mut exit: crate::diagnostics::Fatal,
) {
    if capture.requested {
        return;
    }
    if capture.start.elapsed().as_secs() > 180 {
        exit.fail("World capture", anyhow::anyhow!("timed out"));
        return;
    }
    let Some(art) = art.as_mut().filter(|art| art.ready) else {
        capture.settled = 0;
        return;
    };
    if parts.is_empty()
        || parts.iter().any(|(_, p, _)| !p.prepared)
        || !resident.active.load(Ordering::Acquire)
        || !ready.0.load(Ordering::Acquire)
    {
        capture.settled = 0;
        return;
    }
    match art.skit_ready(&scene.0.session, &images, &server) {
        Ok(true) => {}
        Ok(false) => {
            capture.settled = 0;
            return;
        }
        Err(error) => {
            exit.fail("World interface failed", error);
            return;
        }
    }
    if capture.settled == 0 && capture.transition_failure {
        commands.insert_resource(crate::new_game::TransitionFailure);
    }
    if capture.simulation_ticks > 0 {
        capture.simulation_ticks -= 1;
        if let Err(error) = scene.0.step(Default::default()) {
            exit.fail("World capture simulation failed", error);
        } else {
            clock.0.advance();
        }
        return;
    }
    capture.settled += 1;
    if capture.settled < 20 {
        return;
    }
    let native_camera = cameras.single().is_ok_and(|projection| {
        matches!(projection, Projection::Custom(p) if p.get::<crate::camera::TitleProjection>().is_some())
    });
    if !native_camera {
        exit.fail(
            "World capture",
            anyhow::anyhow!("native world camera was not configured"),
        );
        return;
    }
    capture.requested = true;
    let path = capture.path.clone();
    let hidden_geometry: Vec<_> = parts
        .iter()
        .filter(|(_, p, _)| p.model == Model::Character(scene.0.leader().clone(), false))
        .map(|(root, p, _)| {
            serde_json::json!({"part": p.part, "model": p.resource, "hidden_materials": children.iter_descendants(root)
            .filter_map(|entity| geometry.get(entity).ok())
            .filter(|(_, visibility)| **visibility == Visibility::Hidden)
            .map(|(slot, _)| slot.0).collect::<Vec<_>>()})
        })
        .collect();
    let enemy_symbols: Vec<_> = (0..game::enemies::SLOTS)
        .filter_map(|slot| {
            scene.0.session.enemies.get(slot).map(|symbol| {
                serde_json::json!({"slot": slot, "variant": symbol.variant,
                    "position": symbol.position,
                    "opacity": scene.0.session.travel.enemy_opacity(symbol.position)})
            })
        })
        .collect();
    let enemy_materials: Vec<_> = parts
        .iter()
        .filter_map(|(_, part, visibility)| {
            part.enemy.map(|slot| {
                serde_json::json!({"slot": slot, "model": format!("{:?}", part.model),
                    "part": part.part, "visible": *visibility != Visibility::Hidden,
                    "surfaces": part.materials.iter()
                        .filter_map(|handle| surfaces.get(handle))
                        .map(|surface| serde_json::json!({"tint": surface.tint.to_array(),
                            "alpha_blend": surface.blend == Some(Blend::Alpha)}))
                        .collect::<Vec<_>>()})
            })
        })
        .collect();
    let state = serde_json::json!({"kind":"overworld-development-observer", "native_camera":native_camera, "presentation_tick": clock.0.tick(), "state": scene.0.session.travel.state(), "camera_angle":scene.0.session.camera.angle(), "cinematic":scene.0.session.cinematic.as_ref().map(|c| serde_json::json!({"key":c.key, "original":c.original, "ticks":c.ticks(), "camera":c.camera()})), "transition_failure": capture.transition_failure, "instances": parts.iter().count(), "hidden_geometry": hidden_geometry, "enemy_symbols": enemy_symbols, "enemy_materials": enemy_materials, "late_asset_reads": resident.unprepared_reads.load(Ordering::Acquire)});
    commands.spawn(Screenshot(framebuffer.0.clone())).observe(
        move |event: On<ScreenshotCaptured>, mut exit: crate::diagnostics::Fatal| {
            match crate::screenshot::write(&event.image, &path, Some(&state)) {
                Ok(()) => {
                    exit.success();
                }
                Err(error) => {
                    exit.fail("World capture failed", error);
                }
            }
        },
    );
}
