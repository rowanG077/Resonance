use super::super::pause::PauseCamera;
use super::scenario::{Scenario, scene_ready};
use super::*;
use crate::materials::TitleOutput;
use crate::new_game::{Session, scene_fade::Fade};
use crate::test_support::gpu::capture_held;
use crate::{battle_view, field_effects, field_view, loading};
use bevy::camera::{RenderTarget, visibility::RenderLayers};
use bevy::time::TimeUpdateStrategy::ManualDuration;
use resonance_content::library::init_mod;
use resonance_game::clock::UPDATE_STEP;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a native GPU; run serially"]
fn first_menu_open_reuses_startup_pipelines_and_canvases() -> Result<()> {
    use bevy::render::{Render, RenderApp, RenderSystems, render_resource::PipelineCache};

    use resonance_events::input::Button;

    let pipelines = Arc::new(AtomicUsize::new(0));
    let observed = pipelines.clone();
    let mut options = Scenario::options()?;
    if let Some(mods) = std::env::var_os("RESONANCE_TEST_MOD_ASSETS") {
        options.mods.push(mods.into());
    }
    let mut scenario = Scenario::boot_with_options(options, "1920x1080".parse().unwrap(), |app| {
        app.sub_app_mut(RenderApp).add_systems(
            Render,
            (move |cache: Res<PipelineCache>| {
                observed.store(cache.pipelines().count(), Ordering::Release);
            })
            .in_set(RenderSystems::Cleanup),
        );
    })?;
    let startup = pipelines.load(Ordering::Acquire);
    // Loading can finish while playback is still waiting for the renderer.
    scenario.wait_for_playback()?;
    let resident = scenario.app.world().resource::<Resident>().clone();
    for layer in resident.0.lock().unwrap().menus.values() {
        assert_eq!(
            scenario.app.world().get::<Visibility>(layer.entity),
            Some(&Visibility::Hidden)
        );
    }
    scenario.enter_playable_field()?;
    let entities: std::collections::HashSet<_> = resident.entities().into_iter().collect();
    // Keep the production fractional clock on the offscreen graphics fixture.
    scenario.enable_prediction();
    scenario
        .app
        .insert_resource(ManualDuration(UPDATE_STEP / 3));
    for _ in 0..2 {
        scenario.press(Button::Menu)?;
        let mut previous = None;
        let mut moved = false;
        scenario.wait("menu did not finish opening", |app| {
            let world = app.world();
            let menu = world.resource::<Session>().menu().unwrap();
            let artwork = &world.resource::<Artwork>().menu;
            if let Some((shade, _)) = artwork
                .layers
                .get(&(0, menu::DrawRole::Background, menu::MaterialKey::Font))
                .filter(|layer| layer.visible)
                .and_then(|layer| layer.uploaded.as_ref())
            {
                let opacity = shade.colors[0][3];
                moved |= previous.is_some_and(|(tick, alpha)| tick == menu.tick && opacity > alpha);
                previous = Some((menu.tick, opacity));
            }
            assert!(
                artwork
                    .layers
                    .values()
                    .all(|layer| entities.contains(&layer.entity))
            );
            if let Some(draws) = world.get_resource::<MenuDraws>() {
                let report = draws.0.lock().unwrap();
                assert!(
                    report.pipelines.iter().all(|id| id.id() < startup),
                    "menu compiled a pipeline after startup"
                );
            }
            !menu.main_animating() && artwork.ready(world.resource::<Assets<Image>>())
        })?;
        assert!(moved, "menu did not move between fixed ticks");
        {
            let draws = scenario.app.world().resource::<MenuDraws>();
            let report = draws.0.lock().unwrap();
            assert!(
                !report.expected.is_empty() && !report.pipelines.is_empty(),
                "menu fence observed no draws"
            );
        }
        scenario.press(Button::Cancel)?;
        scenario.wait("menu did not finish closing", |app| {
            app.world().resource::<Session>().menu().is_none()
        })?;
        scenario.update()?;
    }
    Ok(())
}

fn boot(options: crate::RunOptions) -> Result<Scenario> {
    Scenario::boot_with_options(options, Default::default(), |_| {})
}
fn scene_visible(app: &mut App) -> bool {
    scene_ready(app) && !app.world().contains_resource::<Fade>()
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a GPU; checks pause font, animation and resolution scaling"]
fn pause_feedback_animates_while_game_time_is_stopped_at_two_resolutions() -> Result<()> {
    use resonance_content::input::{PhysicalInput, StandardAction};
    let directory = tempfile::tempdir()?;
    let output = std::env::var_os("RESONANCE_PAUSE_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| directory.path().into());
    std::fs::create_dir_all(&output)?;
    for [width, height] in [[640, 480], [1280, 960]] {
        let mut scenario = Scenario::boot(crate::Resolution { width, height }, |_| {})?;
        let samples = Arc::new(std::sync::Mutex::new(None));
        let feedback = samples.clone();
        scenario.app.add_observer(
            move |shot: On<bevy::render::view::screenshot::ScreenshotCaptured>| {
                let pixels = shot.image.clone().try_into_dynamic().unwrap().to_rgba8();
                *feedback.lock().unwrap() = Some(pixels);
            },
        );
        let world = scenario.app.world_mut();
        let mut preferences = world.resource_mut::<crate::config::Preferences>();
        preferences
            .settings
            .keymap
            .assign(StandardAction::Pause, PhysicalInput::Key("F2".into()));
        world.resource_mut::<crate::testing::Controls>().paused = true;
        let mut time = world.resource_mut::<Time<Virtual>>();
        time.pause();
        let paused_at = time.elapsed();
        let mut cameras = world.query_filtered::<(&Camera, &RenderTarget), With<PauseCamera>>();
        let target = cameras.single(world)?.1.clone();
        let RenderTarget::Image(target) = target else {
            panic!("pause UI must render offscreen")
        };
        let initial = crate::Resolution { width, height };
        let resized = if width == 640 {
            crate::Resolution {
                width: 1280,
                height: 960,
            }
        } else {
            crate::Resolution::default()
        };
        for size in [initial, resized] {
            scenario
                .app
                .world_mut()
                .resource_mut::<crate::display::Display>()
                .0 = size;
            // Stay away from blink boundaries while settling each render size.
            scenario.tick(12)?;
            let world = scenario.app.world();
            let expected = UVec2::new(size.width, size.height);
            let image = world
                .resource::<Assets<Image>>()
                .get(&target.handle)
                .unwrap();
            assert_eq!(
                cameras.single(world)?.0.physical_target_size(),
                Some(expected)
            );
            assert_eq!(image.size(), expected);
            let mut captures = Vec::new();
            for frame in 0..2 {
                if frame != 0 {
                    scenario.tick(20)?;
                }
                let path = output.join(format!(
                    "pause-{width}x{height}-render-{}x{}-{frame}.png",
                    size.width, size.height
                ));
                capture_held(&mut scenario.app, path)?;
                let pixels = samples
                    .lock()
                    .unwrap()
                    .take()
                    .context("pause capture missing")?;
                assert_eq!(pixels.dimensions(), (width, height));
                // The title is held black. Its translucent card must keep the
                // encoded UI colors without accumulating opacity.
                let pixel = pixels.get_pixel(180 * width / 640, 180 * height / 480).0;
                assert!(
                    pixel
                        .iter()
                        .zip([7, 12, 21, 255])
                        .all(|(&actual, expected)| actual.abs_diff(expected) <= 1),
                    "pause card: {pixel:?}"
                );
                captures.push(pixels);
            }
            // Compare animation at one render resolution, including after a resize.
            // Only the prompt may change; resizing or unrelated pixels cannot pass this check.
            let mut animated = false;
            for (x, y, before) in captures[0].enumerate_pixels() {
                if before != captures[1].get_pixel(x, y) {
                    assert!(
                        (152 * width / 640..488 * width / 640).contains(&x)
                            && (240 * height / 480..284 * height / 480).contains(&y),
                        "pause artwork changed outside the prompt at ({x}, {y})"
                    );
                    animated = true;
                }
            }
            assert!(animated, "pause feedback did not animate at {size:?}");
        }
        let world = scenario.app.world_mut();
        assert_eq!(world.resource::<Time<Virtual>>().elapsed(), paused_at);
        world.resource_mut::<crate::testing::Controls>().paused = false;
        scenario.update()?;
        let world = scenario.app.world_mut();
        assert!(!cameras.single(world)?.0.is_active);
        let mut outputs = world
            .query_filtered::<&MeshMaterial2d<TitleOutput>, With<crate::display::OutputQuad>>();
        let output = outputs.single(world)?;
        let material = world
            .resource::<Assets<TitleOutput>>()
            .get(&output.0)
            .unwrap();
        assert!(material.overlay.is_none());
    }
    Ok(())
}

#[test]
#[ignore = "requires installed assets and RESONANCE_TEST_LOAD_WORLD/FIELD save copies; run serially"]
fn save_installation_renders_overworld_and_field_replacements() -> Result<()> {
    let field = std::env::var_os("RESONANCE_TEST_LOAD_FIELD").context("field save required")?;
    let overworld = std::env::var_os("RESONANCE_TEST_LOAD_WORLD").context("world save required")?;
    let mut options = Scenario::options()?;
    options.saves.load = Some(overworld.clone().into());
    let directory = tempfile::tempdir()?;
    options.saves.directory = Some(directory.path().to_owned());
    let captures = std::env::var_os("RESONANCE_SAVE_SEQUENCE_CAPTURE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| directory.path().join("frames"));
    if let Some(mods) = std::env::var_os("RESONANCE_TEST_MOD_ASSETS") {
        options.mods.push(mods.into());
    }
    let mut scenario = boot(options)?;
    scenario.app.insert_resource(ManualDuration(UPDATE_STEP));
    scenario.wait("initial world save did not render", scene_visible)?;
    for (index, path) in [&field, &overworld, &field, &field].into_iter().enumerate() {
        let options = scenario.app.world().resource::<crate::RunOptions>();
        let pending = loading::Pending::start(
            options.assets.clone(),
            Some(std::fs::read(path)?),
            None,
            scenario.app.world().resource::<loading::Resident>(),
        )?;
        let candidate = loop {
            if let Some(candidate) = pending.poll()? {
                break candidate?;
            }
            scenario.update()?;
        };
        crate::saves::install_loaded(scenario.app.world_mut(), candidate);
        let since = std::time::Instant::now();
        loop {
            scenario.update()?;
            if scene_visible(&mut scenario.app) {
                break;
            }
            if since.elapsed().as_secs() >= 15 {
                let world = scenario.app.world_mut();
                let ready = crate::new_game::scene_ready(world);
                let active = world
                    .resource::<loading::Resident>()
                    .active
                    .load(std::sync::atomic::Ordering::Acquire);
                let cameras: Vec<_> = world
                    .query::<(Entity, &Camera)>()
                    .iter(world)
                    .map(|(id, c)| (id, c.is_active))
                    .collect();
                anyhow::bail!(
                    "save replacement stuck: scene_ready={ready}, resident={active}, cameras={cameras:?}"
                );
            }
        }
        scenario.app.insert_resource(ManualDuration(Duration::ZERO));
        let receive = scenario.request_screenshot();
        let image = scenario.read_screenshot(receive)?;
        crate::screenshot::write(&image, &captures.join(format!("{index}.png")), None)?;
        let pixels = image.try_into_dynamic()?.to_rgb8();
        assert!(
            pixels
                .pixels()
                .filter(|pixel| pixel.0.iter().any(|&channel| channel > 16))
                .count()
                > 1000,
            "save replacement {index} rendered black"
        );
        scenario.app.insert_resource(ManualDuration(UPDATE_STEP));
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a GPU; run serially"]
fn save_loading_and_cached_world_entry_reveal_only_ready_scenes() -> Result<()> {
    let mut scenario = Scenario::boot(Default::default(), |_| {})?;
    // Exercise a visible field, including a return to already-resident world graphics.
    let output = std::env::var_os("RESONANCE_WORLD_FADE_CAPTURE").map(std::path::PathBuf::from);
    if let Some(path) = &output {
        std::fs::create_dir_all(path)?;
    }
    let capture = |app: &mut App, name: &str| -> Result<()> {
        let Some(output) = &output else { return Ok(()) };
        capture_held(app, output.join(name))
    };
    let brightness = |app: &App| {
        app.world()
            .resource::<Assets<TitleOutput>>()
            .iter()
            .next()
            .unwrap()
            .1
            .brightness
            .x
    };
    scenario.request_scene(332)?;
    scenario.wait("saved field did not become ready", scene_ready)?;
    assert!(scenario.app.world().contains_resource::<Fade>());
    scenario.wait("save fade did not begin", |app| brightness(app) > 0.)?;
    scenario.advance(6)?;
    assert!(
        brightness(&scenario.app) < 1.,
        "loading a save skipped its fade in"
    );
    capture(&mut scenario.app, "load-fade-in.png")?;
    scenario.enable_prediction();
    // Depart during the saved field's fade in as well as after a cached return.
    for visit in 0..2 {
        let events = scenario.session_mut().events_mut();
        events.world.fade = Some(resonance_events::Fade {
            start_tick: events.tick(),
            duration: 0,
            from: 0.,
            to: 0.,
            white: false,
        });
        scenario.tick(1)?;
        capture(&mut scenario.app, &format!("{visit}-field.png"))?;
        let previous_brightness = brightness(&scenario.app);
        scenario.request_world()?;
        scenario.update()?;
        let initial_brightness = brightness(&scenario.app);
        assert!(
            (initial_brightness - previous_brightness).abs() <= 1. / 15. + 0.001,
            "replacing the load fade caused a brightness jump"
        );
        assert!(crate::new_game::scene_fade::outgoing(scenario.app.world()));
        scenario.advance(6)?;
        let half = UPDATE_STEP / 2;
        for (elapsed, paused, remaining) in [
            (half, false, 8.5),
            (Duration::ZERO, true, 9.),
            (Duration::ZERO, false, 8.5),
        ] {
            scenario.app.insert_resource(ManualDuration(elapsed));
            scenario
                .app
                .world_mut()
                .resource_mut::<crate::testing::Controls>()
                .paused = paused;
            scenario.app.update();
            assert!(
                (brightness(&scenario.app) - initial_brightness * remaining / 15.).abs() < 0.001
            );
        }
        scenario
            .app
            .insert_resource(ManualDuration(UPDATE_STEP - half));
        scenario.update()?;
        scenario.app.insert_resource(ManualDuration(Duration::ZERO));
        assert!(
            scenario.session().is_field(),
            "cached destination skipped the outgoing fade"
        );
        assert!((brightness(&scenario.app) - initial_brightness * 8. / 15.).abs() < 0.001);
        capture(&mut scenario.app, &format!("{visit}-fade-out.png"))?;
        scenario.wait("world artwork did not become ready", |app| {
            app.world().resource::<Session>().overworld().is_some() && scene_ready(app)
        })?;
        scenario.wait("world fade did not begin", |app| brightness(app) > 0.)?;
        scenario.advance(6)?;
        assert!(
            brightness(&scenario.app) < 1.,
            "ready destination skipped its incoming fade"
        );
        capture(&mut scenario.app, &format!("{visit}-fade-in.png"))?;
        scenario.wait("world fade did not finish", |app| {
            !app.world().contains_resource::<Fade>()
        })?;
        assert_eq!(brightness(&scenario.app), 1.);
        capture(&mut scenario.app, &format!("{visit}-world.png"))?;
        if visit == 0 {
            scenario.enter(332)?;
        }
    }
    Ok(())
}

// Invalid bytes fail in the real image loader, independently of the selected scene.
fn broken_image(work: &std::path::Path, image: &str) -> Result<crate::RunOptions> {
    let overlay = work.join("mod");
    init_mod(&overlay)?;
    let path = overlay.join(image);
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, b"invalid image")?;
    let mut options = Scenario::options()?;
    options.mods.push(overlay);
    options.paranoid = false;
    Ok(options)
}

fn check_asset_failure(world: &World, scope: &str, image: &str) {
    let log = &world.resource::<crate::diagnostics::Diagnostics>().0;
    assert!(
        log.entries()
            .iter()
            .any(|entry| entry.scope == scope && entry.message.contains(image)),
        "missing {scope} diagnostic for {image}"
    );
}

fn failed_world_entry(scenario: &mut Scenario) -> Result<String> {
    scenario.enter(332)?;
    scenario.request_world()?;
    // A failed destination leaves the field open for retry.
    scenario.wait("failed world entry must not stay loading", |app| {
        app.world()
            .contains_resource::<crate::new_game::TransitionFailure>()
    })?;
    Ok(crate::diagnostics::crash_context())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a native GPU; run serially"]
fn failed_world_ui_image_reports_selected_error_without_hanging() -> Result<()> {
    let work = tempfile::tempdir()?;
    let image = "ui/menu/sylvarant-map.ktx2";
    let options = broken_image(work.path(), image)?;
    let mut scenario = boot(options)?;
    let report = failed_world_entry(&mut scenario)?;
    assert!(
        report.contains(image),
        "original loader error lost: {report}"
    );
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a GPU; run serially"]
fn unused_battle_gpu_failure_does_not_block_world_admission() -> Result<()> {
    let work = tempfile::tempdir()?;
    let image = resonance_content::model_preview::document::TOON_RAMP;
    let mut options = broken_image(work.path(), image)?;
    let save = work.path().join("world.json");
    crate::saves::prepare_overworld_test_fixture(&options.assets, &options.mods, &save)?;
    options.saves.load = Some(save);
    options.saves.directory = Some(work.path().join("saves"));
    let mut strict = options.clone();
    strict.paranoid = true;
    let mut scenario = boot(options)?;
    scenario.wait("healthy world did not become ready", scene_ready)?;
    let world = scenario.app.world();
    assert!(world.resource::<Session>().overworld().is_some());
    assert_eq!(world.resource::<battle_view::ResidentModels>().len(), 0);
    assert_eq!(world.resource::<battle_view::ResidentBindings>().len(), 0);
    check_asset_failure(world, "startup battle graphics", image);
    drop(scenario);
    let error = boot(strict)
        .err()
        .context("strict startup must preserve the image error")?;
    assert!(format!("{error:#}").contains(image), "{error:#}");
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a native GPU; run serially"]
fn unused_world_gpu_failure_does_not_block_field_admission() -> Result<()> {
    let work = tempfile::tempdir()?;
    let image = "world/models/skies/normal/textures/part-0-texture-0.ktx2";
    let options = broken_image(work.path(), image)?;
    assert!(
        options.assets.join(image).is_file(),
        "missing installed sky texture {image}"
    );
    let mut scenario = boot(options)?;
    // CPU capture succeeded; only GPU preparation rejected this texture.
    assert!(scenario.common().world.is_some());
    check_asset_failure(scenario.app.world(), "startup world", image);
    let diagnostic = failed_world_entry(&mut scenario)?;
    assert!(
        diagnostic
            .lines()
            .any(|line| line.contains("area transition") && line.contains(image)),
        "world transition did not report its selected sky texture: {diagnostic}"
    );
    Ok(())
}

#[test]
fn common_images_share_identity_and_retirement_keeps_only_resident_entities() {
    let resident = Resident::default();
    let mut images = Assets::<Image>::default();
    let first = resident.images(&mut images);
    assert_eq!(first, resident.images(&mut images));
    assert_eq!(images.len(), 2);
    let weak = resident.downgrade();
    let mut world = World::new();
    let common = world.spawn((Canvas, Visibility::Visible)).id();
    let transient = world.spawn(Visibility::Visible).id();
    let dialogue = DialogueOverlay {
        images: Vec::new(),
        surfaces: Vec::new(),
        layers: [common, transient]
            .into_iter()
            .enumerate()
            .map(|(index, entity)| {
                (
                    (0, index),
                    Layer {
                        entity,
                        geometry: UiGeometry::default(),
                        material: Handle::default(),
                        populated: false,
                        uploaded: None,
                        visible: true,
                    },
                )
            })
            .collect(),
        head_heights: Default::default(),
        choice_trail: Default::default(),
    };
    dialogue.despawn(&mut world);
    assert_eq!(world.get::<Visibility>(common), Some(&Visibility::Hidden));
    assert!(world.get_entity(transient).is_err());
    drop(resident);
    assert!(weak.upgrade().is_none());
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a native GPU; run serially"]
fn boot_and_field_reentry_reuse_uploaded_ui() -> Result<()> {
    use resonance_content::{
        field::document as field_document, library::Library, overworld::document::cinematics, sound,
    };

    // Native 513 otherwise uses sources also selected by ordinary travel.
    let mut options = Scenario::options()?;
    let overlay = tempfile::tempdir()?;
    init_mod(overlay.path())?;
    let exclusive = sound::Key::new("audio/sounds/residency-cinematic-only")?;
    let wave = format!("{exclusive}/sound.flac");
    std::fs::create_dir_all(overlay.path().join(exclusive.as_str()))?;
    std::fs::write(
        overlay.path().join(&wave),
        resonance_formats::flac::encode(1, 32000, &[0, 1024, -1024, 0], None)?,
    )?;
    std::fs::write(
        overlay.path().join(exclusive.entry_path()),
        serde_json::to_vec(&sound::Definition::Effect { file: wave.clone() })?,
    )?;
    {
        let library = Library::open(&options.assets, &[])?;
        let key = library.native_key::<cinematics::Presentation>(513)?;
        let mut scene = library
            .catalogue::<cinematics::Presentation>()?
            .get(&key)?
            .clone();
        scene.presentation.initial_audio.push(
            resonance_content::overworld::CinematicAudio::Sound {
                sound: exclusive.clone(),
                pan: 64,
                volume: 127,
                slot: None,
                repeat: false,
            },
        );
        let path = overlay.path().join(key.entry_path());
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, serde_json::to_vec(&scene)?)?;
        let key = library.native_key::<field_document::Definition>(332)?;
        let mut field = library
            .catalogue::<field_document::Definition>()?
            .get(&key)?
            .clone();
        field.entry = Some(field_document::EntryTask {
            module: "residency::entry".into(),
            task: "run".into(),
            arguments: Vec::new(),
            on: field_document::EntryWhen::Entry,
        });
        let path = overlay.path().join(key.entry_path());
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, serde_json::to_vec(&field)?)?;
        let path = overlay.path().join("scripts/residency/entry.sym");
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(
            path,
            "script field; state entered: i32 = 0; pub task run() { entered = 1; }",
        )?;
    }
    options.mods.push(overlay.path().into());
    let mut scenario = boot(options)?;
    let resident = scenario.app.world().resource::<Resident>().clone();
    let common = scenario.common();
    let world = scenario.app.world();
    let battle = common.battle.as_ref().context("startup battle missing")?;
    let shared_effects: Vec<_> = world
        .resource::<field_effects::Shared>()
        .bindings()
        .map(|(mesh, material)| (mesh.id(), material.id()))
        .collect();
    let shared_shadow = world.resource::<field_view::SharedShadows>().binding();
    let entities: std::collections::HashSet<_> = resident.entities().into_iter().collect();
    assert!(!entities.is_empty());
    assert_eq!(
        entities.len(),
        resident.entities().len(),
        "UI canvases alias"
    );
    {
        let inventory = resident.0.lock().unwrap();
        let subtitle = &inventory
            .field
            .as_ref()
            .unwrap()
            .hud
            .as_ref()
            .unwrap()
            .subtitle;
        assert_eq!(
            world.get::<RenderLayers>(subtitle.entity),
            Some(&RenderLayers::layer(3))
        );
    }
    let check = |app: &App| -> Result<()> {
        resident.check(app.world())?;
        loading::graphics::check(app.world())?;
        assert_eq!(entities, resident.entities().into_iter().collect());
        Ok(())
    };
    check(&scenario.app)?;

    // One route checks field and world reentry through production admission.
    let mut fields = BTreeMap::new();
    let mut world_roots = None;
    let mut reentered = false;
    let first = scenario.native_field(332)?;
    for map in [
        Some(332),
        Some(340),
        Some(520),
        Some(332),
        Some(520),
        None,
        Some(332),
        None,
    ] {
        if map == Some(332) && fields.contains_key(&first) && !reentered {
            // Field reentry and same-map save reloads both create fresh bindings.
            scenario.enter(332)?;
            let package = scenario.session().field_package().clone();
            let saved = crate::test_support::field_checkpoint(&package.files)?;
            let candidate = Session::load_prepared(package, Some(saved), None)?;
            crate::saves::install_loaded(scenario.app.world_mut(), candidate);
            scenario.wait("reloaded field did not become visible", scene_visible)?;
            reentered = true;
        } else {
            match map {
                Some(map) => scenario.enter(map)?,
                None => scenario.enter_world()?,
            }
        }
        check(&scenario.app)?;
        if map.is_none() {
            let roots = crate::overworld::residency_roots(scenario.app.world_mut());
            assert!(!roots.is_empty());
            assert_eq!(world_roots.get_or_insert_with(|| roots.clone()), &roots);
            continue;
        }
        let session = scenario.session();
        let world = scenario.app.world();
        let effects = world.resource::<field_effects::Artwork>();
        let art = world.resource::<field_view::Art>();
        let bindings: std::collections::HashSet<_> = effects
            .prepared_bindings()
            .map(|(mesh, material)| (mesh.id(), material.id()))
            .collect();
        assert!(
            shared_effects
                .iter()
                .all(|binding| bindings.contains(binding)),
            "field entry rebuilt default effect bindings"
        );
        assert_eq!(art.shadow_binding(), Some(shared_shadow.clone()));
        let slot = Arc::downgrade(&session.field_package().graphics);
        if let Some(previous) = fields.insert(session.field_key().unwrap().clone(), slot) {
            assert!(
                previous.upgrade().is_none(),
                "a departed field kept its graphics owner"
            );
        }
        if map == Some(332) {
            let package = session.field_package();
            let checkpoint = crate::test_support::field_checkpoint(&package.files)?;
            let (mut field, _) =
                package.restore(&checkpoint, package.files.catalogue()?.clone())?;
            for _ in 0..8 {
                field.step(Default::default())?;
            }
            assert_eq!(
                field
                    .events
                    .world
                    .script_state
                    .get("residency::entry::entered"),
                Some(&1.into())
            );
        }
        for layer in world.resource::<Artwork>().common_layers() {
            assert!(entities.contains(&layer.entity));
        }
        for part in art.models.values().flatten() {
            let motions = part
                .spec
                .prepared_motion_snapshot()
                .context("field motions missing")?;
            assert_eq!(motions.len(), part.motions.len());
            assert!(
                motions
                    .iter()
                    .zip(&part.motions)
                    .all(|(a, b)| Arc::ptr_eq(a, b))
            );
        }
    }

    // A cinematic uses its own graph while the ordinary world stays resident.
    scenario.enter(332)?;
    scenario.native_cinematic(513)?;
    scenario.wait_for_world()?;
    let roots = world_roots.unwrap();
    for &root in &roots {
        assert!(scenario.app.world().get_entity(root).is_ok());
    }
    let session = scenario.session();
    let cinematic_package = Arc::downgrade(&session.overworld().unwrap().package);
    let cinematic_audio = Arc::downgrade(session.audio_assets());
    let common_audio = scenario.common().audio_owners();
    let selected_sources = session.audio_assets().owners();
    let exclusive_source = &selected_sources
        .iter()
        .find(|(key, _)| key == exclusive.as_str())
        .context("cinematic-only source was not prepared")?
        .1;
    assert!(
        !common_audio
            .iter()
            .any(|shared| exclusive_source.ptr_eq(shared))
    );
    assert!(common.world.iter().all(|world| {
        world
            .audio
            .owners()
            .iter()
            .all(|(key, _)| key != exclusive.as_str())
    }));
    assert!(!common.files.contains_key(&wave));
    let exclusive_bytes = Arc::downgrade(&session.files().read(&wave)?);
    scenario.enter(332)?;
    assert!(
        cinematic_package.upgrade().is_none(),
        "departed cinematic retained its package"
    );
    assert!(
        cinematic_audio.upgrade().is_none(),
        "departed cinematic retained its audio bank"
    );
    let session = scenario.session();
    let destination_sources = session.audio_assets().owners();
    assert!(
        !destination_sources
            .iter()
            .any(|(key, _)| key == exclusive.as_str())
    );
    assert!(!session.files().contains_key(&wave));
    assert!(
        exclusive_source.upgrade().is_none(),
        "cinematic-only source retained"
    );
    assert!(
        exclusive_bytes.upgrade().is_none(),
        "cinematic-only FLAC retained"
    );
    for (key, source) in selected_sources {
        assert!(
            source.upgrade().is_none()
                || common_audio.iter().any(|shared| source.ptr_eq(shared))
                || destination_sources
                    .iter()
                    .any(|(_, shared)| source.ptr_eq(shared)),
            "departed cinematic retained {key} without a live common or destination owner"
        );
    }
    scenario.enter_world()?;
    assert_eq!(
        &roots,
        &crate::overworld::residency_roots(scenario.app.world_mut())
    );

    // Reenter battle with a different costume; materials and effects still reuse
    // their fixed owners, while the selected alternate retires when deselected.
    let namespace = common
        .files
        .library()
        .context("startup namespace missing")?;
    let owner = namespace.native_key::<resonance_content::characters::Entry>(1)?;
    let costumes = namespace.document::<BTreeMap<
        resonance_content::characters::Key,
        resonance_content::resources::NativeBindings<resonance_content::costumes::Entry>,
    >>("bindings/costumes.jsonc")?;
    let costumes = costumes
        .get(&owner)
        .context("native character costumes missing")?;
    let alternate_costume = costumes.target(1)?.clone();
    let select_costume = |scenario: &mut Scenario, index| -> Result<()> {
        let party = scenario
            .session_mut()
            .events_mut()
            .world
            .party
            .as_mut()
            .unwrap();
        let member = party.member_index(&owner).map_err(anyhow::Error::msg)?;
        party.members[member].costume = costumes.target(index)?.clone();
        scenario.update()
    };
    let mut alternate = None;
    for costume in [0, 1] {
        if costume == 1 {
            for selected in [1, 0, 1] {
                select_costume(&mut scenario, selected)?;
            }
            // Request battle while the selected costume is still being prepared.
            // Admission must await that job instead of capturing a second body.
            assert!(battle.body(&owner, &alternate_costume).is_none());
        }
        // The battle-requesting update cannot run the ordinary field audio
        // adapter. Its outgoing cues must be admitted at the handoff instead.
        scenario
            .session_mut()
            .events_mut()
            .world
            .audio_commands
            .push(resonance_events::AudioCommand::StopVoice);
        let request = scenario.battle()?;
        if costume == 1 {
            assert!(loading::party::retains_costume(
                scenario.app.world(),
                &owner,
                &alternate_costume
            ));
            alternate = Some(Arc::downgrade(
                &battle.body(&owner, &alternate_costume).unwrap(),
            ));
        }
        assert!(scenario.session().events().world.audio_commands.is_empty());
        battle_view::check_entry_frame(scenario.app.world_mut())?;
        loading::startup::check_audio_reuse(scenario.app.world())?;
        battle_view::startup::check_reuse(scenario.app.world())?;
        check(&scenario.app)?;
        scenario.return_from_battle(request)?;
        let world = scenario.app.world();
        world
            .resource::<battle_view::ResidentModels>()
            .check_returned(world.resource())?;
        check(&scenario.app)?;
    }
    select_costume(&mut scenario, 0)?;
    assert!(!loading::party::retains_costume(
        scenario.app.world(),
        &owner,
        &alternate_costume
    ));
    assert!(alternate.unwrap().upgrade().is_none());

    let weak = resident.downgrade();
    drop((resident, scenario));
    assert!(weak.upgrade().is_none(), "UI ownership cycle");
    Ok(())
}
