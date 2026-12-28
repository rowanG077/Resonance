//! Title menus share the field menu controller and artwork without a live field.
use super::*;
use crate::{
    PendingInput, audio,
    config::Preferences,
    field_ui::{MenuOverlay, Surface},
};
use resonance_content::library::Library;
use resonance_content::menu_data::CustomizeSettings;
use resonance_game::menu::{Menu, Mode, Page};

#[derive(Resource)]
pub(crate) struct TitleMenu(pub Menu);
impl TitleMenu {
    pub fn load(preferences: &CustomizeSettings) -> Self {
        let mut menu = Menu::new(Page::Slots(Mode::Load), None, false);
        menu.customize.draft = preferences.clone();
        Self(menu)
    }

    pub fn customize(preferences: &CustomizeSettings, library: &Library) -> Result<Self> {
        let document = library.document_arc::<resonance_content::options::Document>(
            resonance_content::options::PATH,
        )?;
        let mut menu = Menu::title_customize(preferences.clone(), document)?;
        menu.customize
            .set_languages(library.languages(), library.audio_languages());
        Ok(Self(menu))
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Preferences>()
        .add_systems(
            FixedUpdate,
            advance
                .before(field_view::advance_live)
                .before(crate::advance),
        )
        .add_systems(Update, (prepare, render).chain().after(crate::layout))
        .add_systems(
            Update,
            preview.after(crate::layout).after(crate::start_audio),
        );
}
fn prepare(world: &mut World) {
    let ui_resident = world
        .get_resource::<crate::field_ui::Resident>()
        .cloned()
        .unwrap_or_default();
    if !world.contains_resource::<TitleMenu>() || world.contains_resource::<MenuOverlay>() {
        return;
    }
    let server = world.resource::<AssetServer>().clone();
    let files = world
        .resource::<crate::loading::Resident>()
        .files
        .read()
        .unwrap()
        .clone();
    let diagnostics = crate::diagnostics::policy(world);
    let result = (|| {
        let files = files.context("title menu needs prepared UI resources")?;
        MenuOverlay::load_with(
            |path| Ok(files.read(path)?.to_vec()),
            files
                .library()
                .context("title menu needs a captured library")?,
            &server,
            &mut world.resource_mut::<Assets<Surface>>(),
            &diagnostics,
            &ui_resident,
        )
    })();
    match result {
        Ok(overlay) => {
            world.insert_resource(overlay);
        }
        Err(error) => unavailable(world, error),
    }
}

#[allow(clippy::too_many_arguments)] // Shared input, artwork readiness, and title preferences.
fn advance(
    mut commands: Commands,
    mut menu: Option<ResMut<TitleMenu>>,
    art: Option<Res<MenuOverlay>>,
    images: Res<Assets<Image>>,
    mut controls: ResMut<field_view::Controls>,
    mut pending: ResMut<PendingInput>,
    sounds: Res<audio::MenuSounds>,
    mut preferences: ResMut<Preferences>,
    game_over: Option<Res<crate::game_over::Active>>,
    battle_audio: Option<Res<crate::battle_audio::Playback>>,
    mut failures: field_view::Failures,
    scenario: Option<ResMut<ScenarioInput>>,
) {
    let Some(menu) = &mut menu else {
        return;
    };
    let input = controls.consume();
    if art.is_none_or(|art| !art.ready(&images)) {
        return;
    }
    if let Some(mut scenario) = scenario {
        scenario.acknowledge_input();
    }
    let closing = menu.0.customize.transition.page_closing;
    let cue = menu.0.step(input);
    if !closing && menu.0.page == Page::Customize && menu.0.customize.transition.page_closing {
        if let Err(error) = preferences.commit(menu.0.customize.draft.clone()) {
            commands.queue(move |world: &mut World| {
                report(
                    world,
                    Err(error.context("Settings applied, but config.toml could not be saved")),
                );
            });
        }
        if let Some(control) = &sounds.control {
            control.settings(
                preferences.settings.volumes.music,
                preferences.settings.volumes.effects,
                preferences.settings.stereo,
            );
        }
    }
    if let Some(cue) = cue {
        if game_over.is_some() {
            if let Some(audio) = &battle_audio {
                let result = u16::try_from(cue)
                    .context("invalid load-menu sound ID")
                    .and_then(|cue| audio.system_cue(cue));
                if let Err(error) = result
                    && !failures.skip("load menu cue", error)
                {
                    return;
                }
            }
        } else if let Some(control) = &sounds.control {
            let name = match cue {
                1 | 38 => "navigate",
                2 => "confirm",
                3 => "back",
                _ => "error",
            };
            if let Err(error) = control.play(name)
                && !failures.skip("load menu cue", error)
            {
                return;
            }
        }
    }
    if menu.0.closed {
        commands.remove_resource::<TitleMenu>();
        *pending = PendingInput {
            held: pending.held,
            ..Default::default()
        };
    }
}
#[allow(clippy::too_many_arguments)] // Menu state, prepared drawing resources, and the presentation clock.
fn render(
    mut commands: Commands,
    mut prediction: ResMut<crate::field_view::Prediction>,
    display: Res<crate::display::Display>,
    menu: Option<Res<TitleMenu>>,
    art: Option<ResMut<MenuOverlay>>,
    images: Res<Assets<Image>>,
    server: Res<AssetServer>,
    clock: Res<crate::Clock>,
    prompt_device: Res<crate::input_icons::DeviceTracker>,
) {
    let Some(mut art) = art else {
        return;
    };
    art.set_prompt_device(prompt_device.device());
    let ready = art
        .render(
            menu.as_ref().map(|m| &m.0),
            clock.0.tick(),
            display.0,
            Some(&mut prediction),
            &mut commands,
        )
        .and_then(|()| art.drawn_images_ready(&images, &server));
    if let Err(error) = ready {
        art.hide(&mut commands);
        commands.queue(move |world: &mut World| unavailable(world, error));
    }
}
fn unavailable(world: &mut World, error: anyhow::Error) {
    retire(world);
    let mut pending = world.resource_mut::<PendingInput>();
    *pending = PendingInput {
        held: pending.held,
        ..Default::default()
    };
    if let Err(error) = crate::diagnostics::policy(world).report("load menu artwork", error) {
        crate::diagnostics::fatal(world, "load menu artwork", error);
    }
}

fn preview(
    menu: Option<Res<TitleMenu>>,
    session: Option<Res<new_game::Session>>,
    preferences: Res<Preferences>,
    sounds: Res<audio::MenuSounds>,
) {
    if session.is_some() {
        return;
    }
    let draft = menu
        .as_ref()
        .and_then(|m| m.0.preferences())
        .unwrap_or(&preferences.settings);
    if let Some(control) = &sounds.control {
        control.settings(
            draft.volumes.music,
            preferences.settings.volumes.effects,
            preferences.settings.stereo,
        );
    }
}
pub(crate) fn retire(world: &mut World) {
    world.remove_resource::<TitleMenu>();
    if let Some(overlay) = world.remove_resource::<MenuOverlay>() {
        overlay.despawn(world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires prepared menu artwork and title audio; no device"]
    fn stopped_audio_preserves_tolerant_load_menu_navigation_and_cancel() -> Result<()> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"),
            PathBuf::from,
        );
        let view = std::cell::RefCell::new(
            resonance_content::library::Library::open(&root, &[])?.snapshot(),
        );
        let library = view.borrow().library().clone();
        for paranoid in [false, true] {
            let diagnostics = resonance_content::diagnostics::Diagnostics::new(paranoid);
            let (source, control) =
                audio::PlaybackAssets::load(&root, diagnostics.clone())?.session(false);
            drop(source);
            let mut app = App::new();
            crate::texture::decoded_files(&mut app, &root);
            app.add_plugins((
                MinimalPlugins,
                AssetPlugin {
                    file_path: root.to_string_lossy().into_owned(),
                    ..Default::default()
                },
            ))
            .register_asset_loader(crate::texture::Loader(
                bevy::image::CompressedImageFormats::NONE,
            ))
            .init_asset::<Image>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<field_view::Controls>()
            .init_resource::<PendingInput>()
            .init_resource::<Preferences>()
            .add_message::<AppExit>()
            .insert_resource(crate::diagnostics::Diagnostics(diagnostics.clone()))
            .insert_resource(audio::MenuSounds {
                control: Some(control),
            })
            .insert_resource(crate::TitleActive)
            .insert_resource(TitleMenu::load(&Default::default()))
            .add_systems(Update, (field_view::gather_controls, advance).chain());
            let mut materials = Assets::<Surface>::default();
            let mut overlay = MenuOverlay::load_with(
                |path| {
                    ensure!(
                        !path.starts_with("game/"),
                        "Load must not admit gameplay definitions"
                    );
                    let bytes = view
                        .borrow_mut()
                        .read(path, resonance_content::preparation::ASSET_LIMIT)?
                        .to_vec();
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
                },
                &library,
                app.world().resource::<AssetServer>(),
                &mut materials,
                &diagnostics,
                &crate::field_ui::Resident::default(),
            )?;
            app.insert_resource(materials);
            app.world_mut().resource_mut::<TitleMenu>().0.take_command();
            app.world_mut().resource_mut::<TitleMenu>().0.finish(None);
            let mut queue = bevy::ecs::world::CommandQueue::default();
            overlay.render(
                Some(&app.world().resource::<TitleMenu>().0),
                0,
                crate::Resolution::default(),
                None,
                &mut Commands::new(&mut queue, app.world()),
            )?;
            queue.apply(app.world_mut());
            // Admit only images used by the actual Load drawing. Other menu
            // textures are still absent when navigation and cancel execute.
            assert!(!overlay.ready(app.world().resource::<Assets<Image>>()));
            for image in overlay.drawn_images() {
                app.world_mut()
                    .resource_mut::<Assets<Image>>()
                    .insert(image.id(), Image::default())?;
            }
            assert!(
                !overlay.ready(app.world().resource::<Assets<Image>>()),
                "decoded images must still await a submitted menu draw"
            );
            app.world()
                .resource::<crate::field_ui::MenuDraws>()
                .0
                .lock()
                .unwrap()
                .completed
                .store(true, std::sync::atomic::Ordering::Release);
            assert!(overlay.ready(app.world().resource::<Assets<Image>>()));
            assert!(
                overlay
                    .images()
                    .any(|image| !app.world().resource::<Assets<Image>>().contains(image.id()))
            );
            app.insert_resource(overlay);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::ArrowRight);
            app.update();
            assert!(diagnostics.entries().iter().any(
                |entry| entry.scope == "title cue request" && entry.message.contains("stopped")
            ));
            assert_eq!(
                app.world().resource::<Messages<AppExit>>().is_empty(),
                !paranoid
            );
            assert!(app.world().contains_resource::<TitleMenu>());
            if paranoid {
                continue;
            }
            assert_eq!(app.world().resource::<TitleMenu>().0.bank, 1);
            let mut pending = app.world_mut().resource_mut::<PendingInput>();
            pending.held.accept = true;
            pending.pressed.accept = true;
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Escape);
            app.update();
            assert!(!app.world().contains_resource::<TitleMenu>());
            assert!(app.world().contains_resource::<crate::TitleActive>());
            let pending = app.world().resource::<PendingInput>();
            assert!(pending.held.accept);
            assert!(!pending.pressed.accept);
            assert!(app.world().resource::<Messages<AppExit>>().is_empty());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires prepared menu artwork"]
    fn missing_and_corrupt_menu_images_retire_load_menu_and_honor_policy() -> Result<()> {
        use std::{fs, time::Duration};

        let root = std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"),
            PathBuf::from,
        );
        let base = resonance_content::library::Library::open(&root, &[])?;
        let dialogue = base.document::<resonance_content::font::DialogueArt>(
            resonance_content::font::DialogueArt::PATH,
        )?;
        let directory = std::env::temp_dir().join(format!(
            "resonance-menu-images-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
        ));
        fs::create_dir(&directory)?;
        resonance_content::library::init_mod(&directory)?;
        let ready = format!(
            "ready.{}",
            std::path::Path::new(&dialogue.textures[0].path)
                .extension()
                .and_then(|value| value.to_str())
                .context("dialogue image has no suffix")?
        );
        fs::copy(
            root.join(&dialogue.textures[0].path),
            directory.join(&ready),
        )?;
        let prompt_path = resonance_content::input_prompts::IMAGE_PATH;
        fs::create_dir_all(directory.join(prompt_path).parent().unwrap())?;
        fs::copy(root.join(prompt_path), directory.join(prompt_path))?;
        fs::write(directory.join("broken.ktx2"), b"not a KTX2 texture")?;
        let mut dialogue = dialogue.clone();
        dialogue.cursor.path = ready.clone();
        let mut font = base
            .catalogue::<resonance_content::font::BitmapFont>()?
            .get(&resonance_content::font::Key::from_entry_path(
                &dialogue.font,
            )?)?
            .clone();
        font.texture = ready.clone();
        for (path, bytes) in [
            (
                resonance_content::font::DialogueArt::PATH,
                serde_json::to_vec(&dialogue)?,
            ),
            (dialogue.font.as_str(), serde_json::to_vec(&font)?),
        ] {
            let path = directory.join(path);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, bytes)?;
        }
        let library = resonance_content::library::Library::open_paths(
            &root,
            std::slice::from_ref(&directory),
        )?;
        let view = std::cell::RefCell::new(library.snapshot());
        let read = |path: &str| -> Result<Vec<u8>> {
            Ok(view
                .borrow_mut()
                .read(path, resonance_content::preparation::ASSET_LIMIT)?
                .to_vec())
        };
        for paranoid in [false, true] {
            for image_path in ["missing.ktx2", "broken.ktx2"] {
                let mut app = App::new();
                let diagnostics = resonance_content::diagnostics::Diagnostics::new(paranoid);
                crate::texture::decoded_files(&mut app, &directory);
                app.add_plugins((
                    MinimalPlugins,
                    AssetPlugin {
                        file_path: directory.to_string_lossy().into_owned(),
                        ..Default::default()
                    },
                ))
                .register_asset_loader(crate::texture::Loader(
                    bevy::image::CompressedImageFormats::NONE,
                ))
                .init_asset::<Image>()
                .init_asset::<Mesh>()
                .init_resource::<crate::display::Display>()
                .init_resource::<crate::field_view::Prediction>()
                .init_resource::<crate::Clock>()
                .init_resource::<crate::input_icons::DeviceTracker>()
                .init_resource::<PendingInput>()
                .init_resource::<Preferences>()
                .add_message::<AppExit>()
                .insert_resource(crate::diagnostics::Diagnostics(diagnostics.clone()))
                .insert_resource(crate::TitleActive)
                .insert_resource(TitleMenu::load(&Default::default()))
                .add_systems(Update, render);
                let server = app.world().resource::<AssetServer>().clone();
                let mut materials = Assets::<Surface>::default();
                let overlay = MenuOverlay::load_with(
                    |path| {
                        if path == ready || path == image_path {
                            return Ok(fs::read(directory.join(path))?);
                        }
                        if path.ends_with(".ktx2") {
                            return read(path);
                        }
                        if path == "ui/menu.jsonc" {
                            let mut menu: resonance_content::menu::document::Definition =
                                serde_json::from_slice(&read(path)?)?;
                            for image in menu.images.values_mut().chain(&mut menu.patterns).chain(
                                menu.windows.values_mut().flat_map(|window| {
                                    std::iter::once(&mut window.fill)
                                        .chain(window.patterns.iter_mut().flatten())
                                        .chain(
                                            window
                                                .frame
                                                .iter_mut()
                                                .flat_map(|frame| frame.values_mut()),
                                        )
                                        .chain(&mut window.heading)
                                        .chain(&mut window.cursor)
                                }),
                            ) {
                                image.image = image_path.into();
                            }
                            return Ok(serde_json::to_vec(&menu)?);
                        }
                        read(path)
                    },
                    &library,
                    &server,
                    &mut materials,
                    &diagnostics,
                    &crate::field_ui::Resident::default(),
                )?;
                app.insert_resource(materials);
                let healthy = server.load::<Image>(ready.clone());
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
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].scope, "load menu artwork");
                // Admission can retire the menu before requesting the broken
                // image from the loader. Its diagnostic must identify the file.
                assert!(entries[0].message.contains(image_path));
                assert!(!app.world().contains_resource::<TitleMenu>());
                assert!(!app.world().contains_resource::<MenuOverlay>());
                assert!(app.world().contains_resource::<crate::TitleActive>());
                assert_eq!(exit_requested, paranoid);
            }
        }
        fs::remove_dir_all(directory)?;
        Ok(())
    }

    #[test]
    fn unavailable_load_menu_returns_to_its_caller_and_honors_error_policy() {
        for paranoid in [false, true] {
            let mut world = World::new();
            let diagnostics = resonance_content::diagnostics::Diagnostics::new(paranoid);
            world.insert_resource(crate::diagnostics::Diagnostics(diagnostics.clone()));
            world.init_resource::<Messages<AppExit>>();
            world.init_resource::<PendingInput>();
            world.resource_mut::<PendingInput>().held.accept = true;
            world.resource_mut::<PendingInput>().pressed.accept = true;
            world.insert_resource(TitleMenu::load(&Default::default()));
            unavailable(&mut world, anyhow::anyhow!("missing menu glyph"));
            assert!(!world.contains_resource::<TitleMenu>());
            assert!(world.resource::<PendingInput>().held.accept);
            assert!(!world.resource::<PendingInput>().pressed.accept);
            assert!(diagnostics.has_errors());
            assert_eq!(world.resource::<Messages<AppExit>>().is_empty(), !paranoid);
        }
    }
}

#[cfg(test)]
mod options_tests {
    use super::*;
    use resonance_content::{
        diagnostics::Diagnostics,
        options::{self, Document},
        prepared::Files,
    };
    use std::{fs, sync::Arc};

    #[test]
    #[ignore = "requires current options library; no media or output devices"]
    fn title_options_use_active_mod_layers_and_preserve_user_config() -> Result<()> {
        let root =
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
        let root = std::path::Path::new(&root);
        let mut doc: Document = Library::open_paths(root, &[])?
            .snapshot()
            .json(options::PATH, resonance_content::preparation::JSON_LIMIT)?;
        doc.options.get_mut("combined_battles").unwrap().name = "Nearby Battles".into();
        doc.defaults.window = "gold".into();
        doc.confirmations
            .insert("forget_arte_paths".into(), "Forget the other path?".into());
        let output = tempfile::tempdir()?;
        resonance_content::library::init_mod(output.path())?;
        let physical = output.path().join(options::PATH);
        fs::create_dir_all(physical.parent().unwrap())?;
        fs::write(physical, serde_json::to_vec_pretty(&doc)?)?;
        let library = Library::open_paths(root, &[output.path().to_owned()])?;
        let mut snapshot = library.snapshot();
        snapshot.read(options::PATH, resonance_content::preparation::JSON_LIMIT)?;
        let files = Arc::new(Files::from_snapshot(
            snapshot,
            || false,
            Diagnostics::new(true),
        )?);
        let resident = crate::loading::Resident::default();
        *resident.files.write().unwrap() = Some(files.clone());
        let preferences = CustomizeSettings {
            message_speed: 7,
            battle_rank: 2,
            volumes: resonance_content::menu_data::Volumes {
                music: 42,
                ..CustomizeSettings::default().volumes
            },
            ..Default::default()
        };
        let title = TitleMenu::customize(&preferences, &resident.library(root)?)?;
        let field = options::load(&files)?;
        assert_eq!(
            serde_json::to_value(&title.0.customize_data()?.document)?,
            serde_json::to_value(&field.document)?
        );
        assert_eq!(title.0.customize_data()?.defaults, field.defaults);
        assert!(Arc::ptr_eq(
            &title.0.customize_data()?.document,
            &field.document
        ));
        assert_eq!(
            title
                .0
                .customize_data()?
                .document
                .option_name(resonance_content::menu_data::COMBINED_BATTLES_OPTION),
            "Nearby Battles"
        );
        assert_eq!(
            title
                .0
                .customize_data()?
                .document
                .confirmation("forget_arte_paths")?,
            "Forget the other path?"
        );
        assert_eq!(title.0.customize_data()?.defaults.window, 2);
        assert_eq!(title.0.customize.draft, preferences);
        let config = output.path().join("config.toml");
        fs::write(&config, toml::to_string_pretty(&preferences)?)?;
        let loaded = Preferences::load(config)?;
        assert_eq!(loaded.settings, preferences);
        assert_eq!(
            TitleMenu::load(&loaded.settings).0.preferences(),
            Some(&preferences)
        );
        assert_eq!(
            TitleMenu::customize(&loaded.settings, &library)?
                .0
                .customize
                .draft,
            preferences
        );
        Ok(())
    }
}
