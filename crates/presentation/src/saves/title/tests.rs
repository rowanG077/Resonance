use super::*;
use crate::new_game::tests::scenarios::{observe, write_layer};
use crate::test_support::{asset_root, image_app};
use resonance_content::{diagnostics::Diagnostics, font::DialogueArt, preparation::ASSET_LIMIT};
use std::{fs, path::Path, time::Duration};

fn load_app(root: &Path, diagnostics: &Diagnostics) -> App {
    let mut app = image_app(root);
    app.init_resource::<PendingInput>()
        .init_resource::<Preferences>()
        .add_message::<AppExit>()
        .insert_resource(crate::diagnostics::Diagnostics(diagnostics.clone()))
        .insert_resource(crate::TitleActive)
        .insert_resource(TitleMenu::load(&default()));
    app
}

/// Exercise the real load overlay. Each case changes just the bytes under test.
fn overlay(
    app: &mut App,
    library: &Library,
    read: impl Fn(&str) -> Result<Vec<u8>>,
) -> Result<MenuOverlay> {
    let mut materials = Assets::<Surface>::default();
    let world = app.world();
    let overlay = MenuOverlay::load_with(
        read,
        library,
        world.resource::<AssetServer>(),
        &mut materials,
        &world.resource::<crate::diagnostics::Diagnostics>().0,
        &default(),
    )?;
    app.insert_resource(materials);
    Ok(overlay)
}

fn hold_accept(world: &mut World) {
    let mut pending = world.resource_mut::<PendingInput>();
    pending.held.accept = true;
    pending.pressed.accept = true;
}

fn verify_cancel(world: &World) {
    let pending = world.resource::<PendingInput>();
    observe!(
        !world.contains_resource::<TitleMenu>(),
        pending.held.accept,
        !pending.pressed.accept
    );
}

#[test]
#[ignore = "requires prepared menu artwork and title audio; no device"]
fn stopped_audio_preserves_tolerant_load_menu_navigation_and_cancel() -> Result<()> {
    let root = asset_root();
    let library = Library::open(&root, &[])?;
    let view = std::cell::RefCell::new(library.snapshot());
    for paranoid in [false, true] {
        let diagnostics = Diagnostics::new(paranoid);
        let (source, control) =
            audio::PlaybackAssets::load(&root, diagnostics.clone())?.session(false);
        drop(source);
        let mut app = load_app(&root, &diagnostics);
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<field_view::Controls>()
            .init_resource::<crate::display::Display>()
            .init_resource::<loading::Resident>()
            .insert_resource(audio::MenuSounds {
                control: Some(control),
            })
            .init_resource::<crate::battle::MenuMemory>()
            .insert_resource(selector_tests::revealed(1))
            .add_systems(
                Update,
                (
                    field_view::gather_controls,
                    advance,
                    field_view::advance_live,
                )
                    .chain(),
            );
        let mut overlay = overlay(&mut app, &library, |path| {
            ensure!(
                !path.starts_with("game/"),
                "Load must not admit gameplay definitions"
            );
            let bytes = view.borrow_mut().read(path, ASSET_LIMIT)?.to_vec();
            if path == "ui/menu.jsonc" {
                let mut document: serde_json::Value = serde_json::from_slice(&bytes)?;
                document["sprites"]["rects"]
                    .as_object_mut()
                    .unwrap()
                    .remove("recipes");
                for group in ["names", "number_colors", "bar_colors"] {
                    document["sprites"].as_object_mut().unwrap().remove(group);
                }
                return Ok(serde_json::to_vec(&document)?);
            }
            Ok(bytes)
        })?;
        let world = app.world_mut();
        world.resource_scope(|world, mut menu: Mut<TitleMenu>| {
            menu.0.prime_page()?;
            menu.0.take_command();
            menu.0.slots = Some(Default::default());
            menu.0.finish(None);
            overlay.render(Some(&menu.0), 0, default(), None, &mut world.commands())
        })?;
        world.flush();
        // Admit only the Load drawing, and require a submitted draw too.
        let mut images = world.resource_mut::<Assets<Image>>();
        assert!(!overlay.ready(&images));
        for image in overlay.drawn_images() {
            images.insert(image.id(), Image::default())?;
        }
        assert!(!overlay.ready(&images));
        let completed = world
            .resource::<crate::field_ui::MenuDraws>()
            .0
            .lock()
            .unwrap()
            .completed
            .clone();
        completed.store(true, std::sync::atomic::Ordering::Release);
        let images = world.resource::<Assets<Image>>();
        assert!(overlay.ready(images));
        assert!(overlay.images().any(|image| !images.contains(image.id())));
        app.insert_resource(overlay);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        app.update();
        assert!(
            diagnostics.entries().iter().any(
                |entry| entry.scope == "title cue request" && entry.message.contains("stopped")
            )
        );
        assert_eq!(
            app.world().resource::<Messages<AppExit>>().is_empty(),
            !paranoid
        );
        assert!(app.world().contains_resource::<TitleMenu>());
        if paranoid {
            continue;
        }
        let menu = &app.world().resource::<TitleMenu>().0;
        assert_eq!(menu.ui.get("menu::slots_state::row", 0), 6);
        assert_eq!(menu.ui.get("menu::slots_state::first", 0), 6);
        hold_accept(app.world_mut());
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::Escape);
        // Cancel is pressed and released while the new page awaits its preview.
        completed.store(false, std::sync::atomic::Ordering::Release);
        app.update();
        assert!(app.world().contains_resource::<TitleMenu>());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        completed.store(true, std::sync::atomic::Ordering::Release);
        app.update();
        assert!(!app.world().contains_resource::<TitleMenu>());
        let memory = app.world().resource::<crate::battle::MenuMemory>();
        let selector = app.world().resource::<Selector>();
        for key in ["menu::slots_state::row", "menu::slots_state::first"] {
            assert_eq!(memory.ui.get(key, 0), 6);
            assert_eq!(selector.ui().get(key, 0), 6);
        }
        assert!(app.world().contains_resource::<crate::TitleActive>());
        verify_cancel(app.world());
        assert!(app.world().resource::<Messages<AppExit>>().is_empty());

        // Return to the title and open a modded Customize menu. Tolerant
        // diagnostics allow advance() to continue after the failed layout.
        let output = tempfile::tempdir()?;
        resonance_content::library::init_mod(output.path())?;
        let config = output.path().join("config.toml");
        let preferences = Preferences::load(config.clone())?;
        let original = preferences.settings.clone();
        write_layer(
            output.path(),
            "scripts/menu/customize.sym",
            r#"script menu;
               use game::page;
               use game::paint;
               use game::ui;
               use game::customize;
               use game::customize::Finish;
               pub task run() {
                   let mut saved = false;
                   while true {
                       if page::begin() {
                           let mut settings = customize::draft().settings;
                           settings.message_speed = 7;
                           customize::edit(settings);
                           customize::finish(Finish::Commit);
                           saved = true;
                       } else if saved {
                           paint::frame(0.0, 0.0, -1.0, 32.0, false, false, paint::WindowStyle::Normal);
                       }
                       await ui::next_tick();
                   }
               }"#,
        )?;
        let library = Library::open_paths(&root, &[output.path().to_owned()])?;
        let title = crate::title_field::prepare(&library, false, diagnostics.clone())?;
        let mut menu = TitleMenu::customize(&original, &library)?;
        menu.0.install_scripts(title.menu_scripts)?;
        menu.0.prime_page()?;
        app.insert_resource(preferences)
            .insert_resource(menu)
            .update();
        assert!(diagnostics.entries().iter().any(|entry| {
            entry.scope == "title menu script" && entry.message.contains("menu dimensions")
        }));
        assert!(!app.world().contains_resource::<TitleMenu>());
        assert_eq!(app.world().resource::<Preferences>().settings, original);
        assert!(!config.exists());
    }
    Ok(())
}

#[test]
#[ignore = "requires prepared menu artwork"]
fn missing_and_corrupt_menu_images_retire_load_menu_and_honor_policy() -> Result<()> {
    let root = asset_root();
    let library = Library::open(&root, &[])?;
    let view = std::cell::RefCell::new(library.snapshot());
    let (dialogue, font) = DialogueArt::select(&library, |_| Ok(()))?;
    let temp = tempfile::tempdir()?;
    let directory = temp.path();
    // Keep the cursor, prompt and font healthy alongside the faulty window.
    for path in [
        dialogue.cursor.path.as_str(),
        &font.texture,
        resonance_content::input_prompts::IMAGE_PATH,
    ] {
        let dest = directory.join(path);
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::copy(root.join(path), dest)?;
    }
    fs::write(directory.join("broken.ktx2"), b"not a KTX2 texture")?;
    for paranoid in [false, true] {
        for image_path in ["missing.ktx2", "broken.ktx2"] {
            let diagnostics = Diagnostics::new(paranoid);
            let mut app = load_app(directory, &diagnostics);
            app.init_asset::<Mesh>()
                .init_resource::<crate::display::Display>()
                .init_resource::<crate::field_view::Prediction>()
                .init_resource::<crate::Clock>()
                .init_resource::<crate::input_icons::DeviceTracker>()
                .add_systems(Update, render);
            app.world_mut().resource_mut::<TitleMenu>().0.prime_page()?;
            let overlay = overlay(&mut app, &library, |path| {
                if path == image_path {
                    return Ok(fs::read(directory.join(path))?);
                }
                let bytes = view.borrow_mut().read(path, ASSET_LIMIT)?;
                if path != "ui/menu.jsonc" {
                    return Ok(bytes.to_vec());
                }
                let mut menu: resonance_content::menu::document::Definition =
                    serde_json::from_slice(&bytes)?;
                for image in &mut menu.patterns {
                    image.image = image_path.into();
                }
                for window in menu.windows.values_mut() {
                    window.fill.image = image_path.into();
                    for image in window.patterns.iter_mut().flatten() {
                        image.image = image_path.into();
                    }
                }
                Ok(serde_json::to_vec(&menu)?)
            })?;
            let healthy = app
                .world()
                .resource::<AssetServer>()
                .load::<Image>(font.texture.clone());
            app.insert_resource(overlay);
            let began = Instant::now();
            let mut exit_requested = false;
            while !diagnostics.has_errors()
                || !app
                    .world()
                    .resource::<Assets<Image>>()
                    .contains(healthy.id())
            {
                ensure!(
                    began.elapsed() < Duration::from_secs(5),
                    "menu image failure was not observed"
                );
                app.update();
                // The request is a message, which later updates discard
                // while the healthy image is still loading.
                exit_requested |= !app.world().resource::<Messages<AppExit>>().is_empty();
                std::thread::sleep(Duration::from_millis(1));
            }
            let entries = diagnostics.entries();
            // The bad image may be rejected before the loader requests it.
            observe!(
                entries.len() => 1, entries[0].scope => "load menu artwork",
                entries[0].message.contains(image_path), !app.world().contains_resource::<TitleMenu>(),
                !app.world().contains_resource::<MenuOverlay>(), app.world().contains_resource::<crate::TitleActive>(),
                exit_requested => paranoid,
            );
        }
    }
    Ok(())
}

#[test]
fn unavailable_load_menu_returns_to_its_caller_and_honors_error_policy() {
    for paranoid in [false, true] {
        let mut world = World::new();
        let diagnostics = Diagnostics::new(paranoid);
        world.insert_resource(crate::diagnostics::Diagnostics(diagnostics.clone()));
        world.init_resource::<Messages<AppExit>>();
        world.init_resource::<PendingInput>();
        hold_accept(&mut world);
        world.insert_resource(TitleMenu::load(&Default::default()));
        unavailable(&mut world, anyhow::anyhow!("missing menu glyph"));
        verify_cancel(&world);
        assert!(diagnostics.has_errors());
        assert_eq!(world.resource::<Messages<AppExit>>().is_empty(), !paranoid);
    }
}
