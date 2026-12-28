use super::scenario::Scenario;
use super::*;
use resonance_content::library::init_mod;

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a native GPU; run serially"]
fn first_menu_open_reuses_startup_pipelines_and_canvases() -> Result<()> {
    use bevy::{
        render::{Render, RenderApp, RenderSystems, render_resource::PipelineCache},
        time::TimeUpdateStrategy,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    use resonance_events::input::Button;

    fn press(scenario: &mut Scenario, button: Button) -> Result<()> {
        let mut session = scenario
            .app
            .world_mut()
            .resource_mut::<crate::new_game::Session>();
        let field = session.field_mut();
        field.step(resonance_game::field::FieldInput {
            pressed_buttons: [button].into(),
            ..default()
        })
    }

    let pipelines = Arc::new(AtomicUsize::new(0));
    let observed = pipelines.clone();
    let assets = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
    let mut options = crate::test_support::run_options(std::path::PathBuf::from(assets));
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
    scenario.wait("startup never released playback", |app| {
        app.world().resource::<crate::timing::Ready>().0
    })?;
    let resident = scenario.app.world().resource::<Resident>().clone();
    for layer in resident.0.lock().unwrap().menus.values() {
        assert_eq!(
            scenario.app.world().get::<Visibility>(layer.entity),
            Some(&Visibility::Hidden)
        );
    }
    scenario.enter(332)?;
    scenario
        .app
        .insert_resource(TimeUpdateStrategy::ManualDuration(
            resonance_game::clock::UPDATE_STEP,
        ));
    scenario.wait("field did not release control", |app| {
        app.world()
            .resource::<crate::new_game::Session>()
            .field()
            .player_has_control()
    })?;
    let entities: std::collections::HashSet<_> = resident.entities().into_iter().collect();
    // Keep the production fractional clock on the offscreen graphics fixture.
    let mut options = scenario.app.world_mut().resource_mut::<crate::RunOptions>();
    options.capture = None;
    options.speculative = true;
    scenario
        .app
        .insert_resource(TimeUpdateStrategy::ManualDuration(
            resonance_game::clock::UPDATE_STEP / 3,
        ));
    for _ in 0..2 {
        press(&mut scenario, Button::Menu)?;
        let mut previous = None;
        let mut moved = false;
        scenario.wait("menu did not finish opening", |app| {
            let world = app.world();
            let menu = world.resource::<crate::new_game::Session>().menu().unwrap();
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
                assert!(
                    draws
                        .0
                        .lock()
                        .unwrap()
                        .pipelines
                        .iter()
                        .all(|id| id.id() < startup),
                    "menu compiled a pipeline after startup"
                );
            }
            !menu.main_animating() && artwork.ready(world.resource::<Assets<Image>>())
        })?;
        assert!(moved, "menu did not move between fixed ticks");
        {
            let report = scenario
                .app
                .world()
                .resource::<MenuDraws>()
                .0
                .lock()
                .unwrap();
            assert!(
                !report.expected.is_empty() && !report.pipelines.is_empty(),
                "menu fence observed no draws"
            );
        }
        press(&mut scenario, Button::Cancel)?;
        scenario.wait("menu did not finish closing", |app| {
            app.world()
                .resource::<crate::new_game::Session>()
                .menu()
                .is_none()
        })?;
        scenario.update()?;
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a GPU; checks pause font, animation and resolution scaling"]
fn pause_feedback_animates_while_game_time_is_stopped_at_two_resolutions() -> Result<()> {
    use resonance_content::input::{PhysicalInput, StandardAction};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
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
        scenario
            .app
            .world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .keymap
            .assign(StandardAction::Pause, PhysicalInput::Key("F2".into()));
        scenario
            .app
            .world_mut()
            .resource_mut::<crate::testing::Controls>()
            .paused = true;
        scenario
            .app
            .world_mut()
            .resource_mut::<Time<Virtual>>()
            .pause();
        let paused_at = scenario.app.world().resource::<Time<Virtual>>().elapsed();
        let target = scenario
            .app
            .world_mut()
            .query_filtered::<&bevy::camera::RenderTarget, With<super::super::pause::PauseCamera>>()
            .single(scenario.app.world())?
            .clone();
        let bevy::camera::RenderTarget::Image(target) = target else {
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
            scenario
                .app
                .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                    resonance_game::clock::UPDATE_STEP,
                ));
            // Stay away from blink boundaries while settling the initial or resized view.
            for _ in 0..12 {
                scenario.update()?;
            }
            let mut cameras = scenario
                .app
                .world_mut()
                .query_filtered::<&Camera, With<super::super::pause::PauseCamera>>();
            assert_eq!(
                cameras.single(scenario.app.world())?.physical_target_size(),
                Some(UVec2::new(size.width, size.height))
            );
            assert_eq!(
                scenario
                    .app
                    .world()
                    .resource::<Assets<Image>>()
                    .get(&target.handle)
                    .unwrap()
                    .size(),
                UVec2::new(size.width, size.height)
            );
            let mut captures = Vec::new();
            for frame in 0..2 {
                if frame != 0 {
                    scenario
                        .app
                        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                            resonance_game::clock::UPDATE_STEP,
                        ));
                    for _ in 0..20 {
                        scenario.update()?;
                    }
                }
                let path = output.join(format!(
                    "pause-{width}x{height}-render-{}x{}-{frame}.png",
                    size.width, size.height
                ));
                let failed = Arc::new(AtomicBool::new(false));
                let written = Arc::new(AtomicU32::new(0));
                crate::new_game_capture::screenshot_held(
                    &mut scenario.app,
                    path,
                    failed.clone(),
                    written.clone(),
                )?;
                assert!(!failed.load(Ordering::Acquire));
                assert_eq!(written.load(Ordering::Acquire), 1);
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
        assert_eq!(
            scenario.app.world().resource::<Time<Virtual>>().elapsed(),
            paused_at
        );
        scenario
            .app
            .world_mut()
            .resource_mut::<crate::testing::Controls>()
            .paused = false;
        scenario.update()?;
        let mut cameras = scenario
            .app
            .world_mut()
            .query_filtered::<&Camera, With<super::super::pause::PauseCamera>>();
        assert!(!cameras.single(scenario.app.world())?.is_active);
        let output = scenario.app.world_mut().query_filtered::<&MeshMaterial2d<crate::materials::TitleOutput>, With<crate::display::OutputQuad>>()
            .single(scenario.app.world())?.0.clone();
        assert!(
            scenario
                .app
                .world()
                .resource::<Assets<crate::materials::TitleOutput>>()
                .get(&output)
                .unwrap()
                .overlay
                .is_none()
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires installed assets and RESONANCE_TEST_LOAD_WORLD/FIELD save copies; run serially"]
fn save_installation_renders_overworld_and_field_replacements() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let assets = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
    let field = std::env::var_os("RESONANCE_TEST_LOAD_FIELD").context("field save required")?;
    let overworld = std::env::var_os("RESONANCE_TEST_LOAD_WORLD").context("world save required")?;
    let mut options = crate::test_support::run_options(std::path::PathBuf::from(assets));
    options.saves.load = Some(overworld.clone().into());
    let directory = tempfile::tempdir()?;
    options.saves.directory = Some(directory.path().to_owned());
    let captures = std::env::var_os("RESONANCE_SAVE_SEQUENCE_CAPTURE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| directory.path().join("frames"));
    if let Some(mods) = std::env::var_os("RESONANCE_TEST_MOD_ASSETS") {
        options.mods.push(mods.into());
    }
    let mut scenario = Scenario::boot_with_options(options, Default::default(), |_| {})?;
    scenario
        .app
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            resonance_game::clock::UPDATE_STEP,
        ));
    scenario.wait("initial world save did not render", |app| {
        super::scenario::scene_ready(app)
            && !app
                .world()
                .contains_resource::<crate::new_game::scene_fade::Fade>()
    })?;
    for (index, path) in [&field, &overworld, &field, &field].into_iter().enumerate() {
        let options = scenario.app.world().resource::<crate::RunOptions>();
        let pending = crate::loading::Pending::start(
            options.assets.clone(),
            Some(std::fs::read(path)?),
            None,
            scenario.app.world().resource::<crate::loading::Resident>(),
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
            if super::scenario::scene_ready(&mut scenario.app)
                && !scenario
                    .app
                    .world()
                    .contains_resource::<crate::new_game::scene_fade::Fade>()
            {
                break;
            }
            if since.elapsed().as_secs() >= 15 {
                let world = scenario.app.world_mut();
                let ready = crate::new_game::scene_ready(world);
                let active = world
                    .resource::<crate::loading::Resident>()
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
        scenario
            .app
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::ZERO,
            ));
        let pixels = Arc::new(AtomicUsize::new(usize::MAX));
        let result = pixels.clone();
        let path = captures.join(format!("{index}.png"));
        let framebuffer = scenario
            .app
            .world()
            .resource::<crate::Framebuffer>()
            .0
            .clone();
        scenario
            .app
            .world_mut()
            .spawn(bevy::render::view::screenshot::Screenshot(framebuffer))
            .observe(
                move |event: On<bevy::render::view::screenshot::ScreenshotCaptured>| {
                    let image = event.image.clone().try_into_dynamic().unwrap().to_rgb8();
                    crate::screenshot::write(&event.image, &path, None).unwrap();
                    result.store(
                        image
                            .pixels()
                            .filter(|pixel| pixel.0.iter().any(|&channel| channel > 16))
                            .count(),
                        Ordering::Release,
                    );
                },
            );
        scenario.wait("save image readback timed out", |_| {
            pixels.load(Ordering::Acquire) != usize::MAX
        })?;
        assert!(
            pixels.load(Ordering::Acquire) > 1000,
            "save replacement {index} rendered black"
        );
        scenario
            .app
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                resonance_game::clock::UPDATE_STEP,
            ));
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a GPU; run serially"]
fn save_loading_and_cached_world_entry_reveal_only_ready_scenes() -> Result<()> {
    use bevy::time::TimeUpdateStrategy::ManualDuration;
    use resonance_game::clock::UPDATE_STEP;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::Duration;

    let mut scenario = Scenario::boot(Default::default(), |_| {})?;
    // Exercise a visible field, including a return to already-resident world graphics.
    let output = std::env::var_os("RESONANCE_WORLD_FADE_CAPTURE").map(std::path::PathBuf::from);
    if let Some(path) = &output {
        std::fs::create_dir_all(path)?;
    }
    let capture = |app: &mut App, name: &str| -> Result<()> {
        let Some(output) = &output else { return Ok(()) };
        let failed = Arc::new(AtomicBool::new(false));
        let written = Arc::new(AtomicU32::new(0));
        crate::new_game_capture::screenshot_held(
            app,
            output.join(name),
            failed.clone(),
            written.clone(),
        )?;
        anyhow::ensure!(
            !failed.load(Ordering::Acquire) && written.load(Ordering::Acquire) == 1,
            "fade readback failed"
        );
        Ok(())
    };
    let brightness = |app: &App| {
        app.world()
            .resource::<Assets<crate::materials::TitleOutput>>()
            .iter()
            .next()
            .unwrap()
            .1
            .brightness
            .x
    };
    scenario.request_scene(332)?;
    scenario.wait(
        "saved field did not become ready",
        super::scenario::scene_ready,
    )?;
    assert!(
        scenario
            .app
            .world()
            .contains_resource::<crate::new_game::scene_fade::Fade>()
    );
    scenario.wait("save fade did not begin", |app| brightness(app) > 0.)?;
    for _ in 0..6 {
        scenario.update()?;
    }
    assert!(
        brightness(&scenario.app) < 1.,
        "loading a save skipped its fade in"
    );
    capture(&mut scenario.app, "load-fade-in.png")?;
    let mut options = scenario.app.world_mut().resource_mut::<crate::RunOptions>();
    options.capture = None;
    options.speculative = true;
    // Depart during the saved field's fade in as well as after a cached return.
    for visit in 0..2 {
        let events = scenario
            .app
            .world_mut()
            .resource_mut::<crate::new_game::Session>()
            .into_inner()
            .events_mut();
        events.world.fade = Some(resonance_events::Fade {
            start_tick: events.tick(),
            duration: 0,
            from: 0.,
            to: 0.,
            white: false,
        });
        scenario.app.insert_resource(ManualDuration(UPDATE_STEP));
        scenario.update()?;
        scenario.app.insert_resource(ManualDuration(Duration::ZERO));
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
        for _ in 0..6 {
            scenario.update()?;
        }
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
            scenario
                .app
                .world()
                .resource::<crate::new_game::Session>()
                .is_field(),
            "cached destination skipped the outgoing fade"
        );
        assert!((brightness(&scenario.app) - initial_brightness * 8. / 15.).abs() < 0.001);
        capture(&mut scenario.app, &format!("{visit}-fade-out.png"))?;
        scenario.wait("world artwork did not become ready", |app| {
            app.world()
                .resource::<crate::new_game::Session>()
                .overworld()
                .is_some()
                && super::scenario::scene_ready(app)
        })?;
        scenario.wait("world fade did not begin", |app| brightness(app) > 0.)?;
        for _ in 0..6 {
            scenario.update()?;
        }
        assert!(
            brightness(&scenario.app) < 1.,
            "ready destination skipped its incoming fade"
        );
        capture(&mut scenario.app, &format!("{visit}-fade-in.png"))?;
        scenario.wait("world fade did not finish", |app| {
            !app.world()
                .contains_resource::<crate::new_game::scene_fade::Fade>()
        })?;
        assert_eq!(brightness(&scenario.app), 1.);
        capture(&mut scenario.app, &format!("{visit}-world.png"))?;
        if visit == 0 {
            scenario.enter(332)?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a native GPU; run serially"]
fn failed_world_ui_image_reports_selected_error_without_hanging() -> Result<()> {
    let root = std::path::PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?,
    );
    let overlay = tempfile::tempdir()?;
    init_mod(overlay.path())?;
    let image = "ui/menu/sylvarant-map.ktx2";
    std::fs::create_dir_all(overlay.path().join("ui/menu"))?;
    std::fs::write(overlay.path().join(image), b"invalid unused map image")?;
    let mut options = crate::test_support::run_options(root);
    options.mods.push(overlay.path().to_owned());
    options.paranoid = false;
    let mut scenario = Scenario::boot_with_options(options, Default::default(), |_| {})?;
    scenario.enter(332)?;
    scenario.request_world()?;
    // A failed destination leaves the field open for retry.
    scenario.wait("failed world UI must not stay loading", |app| {
        app.world()
            .contains_resource::<crate::new_game::TransitionFailure>()
    })?;
    let report = crate::diagnostics::crash_context();
    assert!(
        report.contains(image),
        "original loader error lost: {report}"
    );
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a GPU; run serially"]
fn unused_battle_gpu_failure_does_not_block_world_admission() -> Result<()> {
    let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
    let work = tempfile::tempdir()?;
    let overlay = work.path().join("mod");
    init_mod(&overlay)?;
    let image = resonance_content::model_preview::document::TOON_RAMP;
    let path = overlay.join(image);
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, b"invalid unused battle toon texture")?;
    let mut options = crate::test_support::run_options(std::path::PathBuf::from(root));
    options.mods.push(overlay);
    options.paranoid = false;
    let save = work.path().join("world.json");
    crate::saves::prepare_overworld_test_fixture(&options.assets, &options.mods, &save)?;
    options.saves.load = Some(save);
    options.saves.directory = Some(work.path().join("saves"));
    let mut strict = crate::test_support::run_options(options.assets.clone());
    strict.mods = options.mods.clone();
    strict.saves.load = options.saves.load.clone();
    strict.saves.directory = options.saves.directory.clone();
    let mut scenario = Scenario::boot_with_options(options, Default::default(), |_| {})?;
    scenario.wait(
        "healthy world did not become ready",
        super::scenario::scene_ready,
    )?;
    let world = scenario.app.world();
    assert!(
        world
            .resource::<crate::new_game::Session>()
            .overworld()
            .is_some()
    );
    assert_eq!(
        world.resource::<crate::battle_view::ResidentModels>().len(),
        0
    );
    assert_eq!(
        world
            .resource::<crate::battle_view::ResidentBindings>()
            .len(),
        0
    );
    assert!(
        world
            .resource::<crate::diagnostics::Diagnostics>()
            .0
            .entries()
            .iter()
            .any(|entry| entry.scope == "startup battle graphics" && entry.message.contains(image))
    );
    drop(scenario);
    let error = Scenario::boot_with_options(strict, Default::default(), |_| {})
        .err()
        .context("strict startup must preserve the image error")?;
    assert!(format!("{error:#}").contains(image), "{error:#}");
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS and a native GPU; run serially"]
fn unused_world_gpu_failure_does_not_block_field_admission() -> Result<()> {
    let root = std::path::PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?,
    );
    let image = "world/models/skies/normal/textures/part-0-texture-0.ktx2";
    assert!(
        root.join(image).is_file(),
        "missing installed sky texture {image}"
    );
    let overlay = tempfile::tempdir()?;
    init_mod(overlay.path())?;
    let path = overlay.path().join(image);
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, b"invalid unused world texture")?;
    let mut options = crate::test_support::run_options(root);
    options.mods.push(overlay.path().to_owned());
    options.paranoid = false;
    let mut scenario = Scenario::boot_with_options(options, Default::default(), |_| {})?;
    // CPU capture succeeded; only GPU preparation rejected this texture.
    assert!(
        scenario
            .app
            .world()
            .resource::<crate::loading::Resident>()
            .common
            .get()
            .unwrap()
            .world
            .is_some()
    );
    assert!(
        scenario
            .app
            .world()
            .resource::<crate::diagnostics::Diagnostics>()
            .0
            .entries()
            .iter()
            .any(|entry| entry.scope == "startup world" && entry.message.contains(image))
    );
    scenario.enter(332)?;
    scenario.request_world()?;
    scenario.wait("selected sky texture did not fail world entry", |app| {
        app.world()
            .contains_resource::<crate::new_game::TransitionFailure>()
    })?;
    let diagnostic = crate::diagnostics::crash_context();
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
    let root = std::path::PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?,
    );
    let overlay = tempfile::tempdir()?;
    init_mod(overlay.path())?;
    let exclusive = sound::Key::new("audio/sounds/residency-cinematic-only")?;
    let wave = format!("{exclusive}/sound.flac");
    std::fs::create_dir_all(overlay.path().join(exclusive.as_str()))?;
    std::fs::write(
        overlay.path().join(&wave),
        resonance_asset_writer::flac::encode(1, 32000, &[0, 1024, -1024, 0], None)?,
    )?;
    std::fs::write(
        overlay.path().join(exclusive.entry_path()),
        serde_json::to_vec(&sound::Definition::Effect { file: wave.clone() })?,
    )?;
    {
        let library = Library::open(&root, &[])?;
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
    let mut options = crate::test_support::run_options(root);
    options.mods.push(overlay.path().into());
    let mut scenario = Scenario::boot_with_options(options, Default::default(), |_| {})?;
    let resident = scenario.app.world().resource::<Resident>().clone();
    let common = scenario
        .app
        .world()
        .resource::<crate::loading::Resident>()
        .common
        .get()
        .unwrap()
        .clone();
    let battle = common.battle.as_ref().context("startup battle missing")?;
    let shared_effects: Vec<_> = scenario
        .app
        .world()
        .resource::<crate::field_effects::Shared>()
        .bindings()
        .map(|(mesh, material)| (mesh.id(), material.id()))
        .collect();
    let shared_shadow = scenario
        .app
        .world()
        .resource::<crate::field_view::SharedShadows>()
        .binding();
    let entities: std::collections::HashSet<_> = resident.entities().into_iter().collect();
    assert!(!entities.is_empty());
    assert_eq!(
        entities.len(),
        resident.entities().len(),
        "UI canvases alias"
    );
    let subtitle = resident
        .0
        .lock()
        .unwrap()
        .field
        .as_ref()
        .unwrap()
        .subtitle_layer
        .as_ref()
        .unwrap()
        .entity;
    assert_eq!(
        scenario
            .app
            .world()
            .get::<bevy::camera::visibility::RenderLayers>(subtitle),
        Some(&bevy::camera::visibility::RenderLayers::layer(3))
    );
    let check = |app: &App| -> Result<()> {
        resident.check(app.world())?;
        crate::loading::graphics::check(app.world())?;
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
            for reload in [false, true] {
                if reload {
                    let world = scenario.app.world_mut();
                    let package = world
                        .resource::<crate::new_game::Session>()
                        .field_package()
                        .clone();
                    let saved = crate::test_support::field_checkpoint(&package.files)?;
                    let candidate =
                        crate::new_game::Session::load_prepared(package, Some(saved), None)?;
                    crate::saves::install_loaded(world, candidate);
                } else {
                    scenario.request_scene(map.unwrap())?;
                }
                if reload {
                    scenario.wait("reloaded field did not become visible", |app| {
                        super::scenario::scene_ready(app)
                            && !app
                                .world()
                                .contains_resource::<crate::new_game::scene_fade::Fade>()
                    })?;
                } else {
                    scenario.wait_for_scene(map.unwrap())?;
                }
            }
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
        let session = scenario.app.world().resource::<crate::new_game::Session>();
        let effects = scenario
            .app
            .world()
            .resource::<crate::field_effects::Artwork>();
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
        assert_eq!(
            scenario
                .app
                .world()
                .resource::<crate::field_view::Art>()
                .shadow_binding(),
            Some(shared_shadow.clone())
        );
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
        assert!(
            scenario
                .app
                .world()
                .resource::<Artwork>()
                .common_layers()
                .all(|layer| entities.contains(&layer.entity))
        );
        let art = scenario.app.world().resource::<crate::field_view::Art>();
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
    assert!(
        world_roots.as_ref().unwrap().iter().all(|&root| scenario
            .app
            .world()
            .get_entity(root)
            .is_ok())
    );
    let session = scenario.app.world().resource::<crate::new_game::Session>();
    let cinematic_package = Arc::downgrade(&session.overworld().unwrap().package);
    let cinematic_audio = Arc::downgrade(session.audio_assets());
    let common_audio = scenario
        .app
        .world()
        .resource::<crate::loading::Resident>()
        .common
        .get()
        .unwrap()
        .audio_owners();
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
    let session = scenario.app.world().resource::<crate::new_game::Session>();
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
        world_roots.as_ref().unwrap(),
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
    let default_costume = costumes.target(0)?.clone();
    let alternate_costume = costumes.target(1)?.clone();
    let mut alternate = None;
    for costume in [0, 1] {
        if costume == 1 {
            for selected in [1, 0, 1] {
                let mut session = scenario
                    .app
                    .world_mut()
                    .resource_mut::<crate::new_game::Session>();
                let party = session.events_mut().world.party.as_mut().unwrap();
                let member = party.member_index(&owner).map_err(anyhow::Error::msg)?;
                party.members[member].costume = if selected == 0 {
                    default_costume.clone()
                } else {
                    alternate_costume.clone()
                };
                scenario.update()?;
            }
            // Request battle while the selected costume is still being prepared.
            // Admission must await that job instead of capturing a second body.
            assert!(battle.body(&owner, &alternate_costume).is_none());
        }
        // The battle-requesting update cannot run the ordinary field audio
        // adapter. Its outgoing cues must be admitted at the handoff instead.
        scenario
            .app
            .world_mut()
            .resource_mut::<crate::new_game::Session>()
            .events_mut()
            .world
            .audio_commands
            .push(resonance_events::AudioCommand::StopVoice);
        let request = scenario.battle()?;
        if costume == 1 {
            assert!(crate::loading::party::retains_costume(
                scenario.app.world(),
                &owner,
                &alternate_costume
            ));
            alternate = Some(Arc::downgrade(
                &battle.body(&owner, &alternate_costume).unwrap(),
            ));
        }
        assert!(
            scenario
                .app
                .world()
                .resource::<crate::new_game::Session>()
                .events()
                .world
                .audio_commands
                .is_empty()
        );
        crate::battle_view::check_entry_frame(scenario.app.world_mut())?;
        crate::loading::startup::check_audio_reuse(scenario.app.world())?;
        crate::battle_view::startup::check_reuse(scenario.app.world())?;
        check(&scenario.app)?;
        scenario.return_from_battle(request)?;
        scenario
            .app
            .world()
            .resource::<crate::battle_view::ResidentModels>()
            .check_returned(
                scenario
                    .app
                    .world()
                    .resource::<Assets<crate::materials::TitleSurface>>(),
            )?;
        check(&scenario.app)?;
    }
    {
        let mut session = scenario
            .app
            .world_mut()
            .resource_mut::<crate::new_game::Session>();
        let party = session.events_mut().world.party.as_mut().unwrap();
        let member = party.member_index(&owner).map_err(anyhow::Error::msg)?;
        party.members[member].costume = default_costume;
    }
    scenario.update()?;
    assert!(!crate::loading::party::retains_costume(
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
