//! Title menus share the field menu controller and artwork without a live field.
use super::*;
use crate::{
    PendingInput, audio,
    config::Preferences,
    field_ui::{MenuOverlay, Surface},
};
use resonance_content::library::Library;
use resonance_content::menu_data::CustomizeSettings;
use resonance_game::TitleAction;
use resonance_game::menu::{Command as MenuCommand, Menu, Mode, Page};
mod artwork;
mod selector;
pub(crate) use artwork::Artwork;
pub(crate) use selector::Selector;
#[cfg(test)]
pub(crate) mod selector_tests;

#[derive(Resource)]
pub(crate) struct TitleMenu(pub Menu);
impl TitleMenu {
    /// The title and both game-over paths share the same retained menu code.
    /// No player checkpoint or gameplay definitions are required.
    pub(crate) fn open(world: &World, action: TitleAction) -> Result<Self> {
        let settings = &world.resource::<Preferences>().settings;
        let title = world
            .get_resource::<crate::session_screen::Title>()
            .context("missing title content")?;
        let mut menu = match action {
            TitleAction::Load => Self::load(settings),
            TitleAction::Customize => {
                let library = title
                    .files
                    .as_ref()
                    .and_then(|files| files.library())
                    .context("missing title menu namespace")?;
                Self::customize(settings, library)?
            }
            TitleAction::NewGame => anyhow::bail!("New Game is not a title submenu"),
        };
        menu.0.ui = crate::battle::MenuMemory::retained(world);
        menu.0.install_scripts(title.menu_scripts.clone())?;
        menu.0.prime_page()?;
        Ok(menu)
    }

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
    if world.contains_resource::<MenuOverlay>()
        || !world.contains_resource::<TitleMenu>()
            && !world
                .get_resource::<Selector>()
                .is_some_and(Selector::draws)
    {
        return;
    }
    let result = world.resource_scope(|world, mut materials: Mut<Assets<Surface>>| {
        let resident = world.resource::<loading::Resident>();
        let files = resident
            .files
            .read()
            .unwrap()
            .clone()
            .context("title menu needs prepared UI resources")?;
        let ui = world
            .get_resource::<crate::field_ui::Resident>()
            .cloned()
            .unwrap_or_default();
        MenuOverlay::load_with(
            |path| Ok(files.read(path)?.to_vec()),
            files
                .library()
                .context("title menu needs a captured library")?,
            world.resource(),
            &mut materials,
            &crate::diagnostics::policy(world),
            &ui,
        )
    });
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
    menu: Option<ResMut<TitleMenu>>,
    memory: Option<ResMut<crate::battle::MenuMemory>>,
    selector: Option<ResMut<Selector>>,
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
    let Some(mut menu) = menu else {
        return;
    };
    if art.is_none_or(|art| !art.ready(&images)) {
        controls.wait_for_menu(Some(&menu.0));
        return;
    }
    let input = controls.consume();
    if let Some(mut scenario) = scenario {
        scenario.acknowledge_input();
    }
    let menu = &mut menu.0;
    let committed = menu.customize.committed;
    let cue = menu.step(input);
    if let Some(error) = menu.take_failure()
        && !failures.skip("title menu script", error)
    {
        return;
    }
    if !committed && menu.page() == Page::Customize && menu.customize.committed {
        if let Err(error) = preferences.commit(menu.customize.draft.clone()) {
            commands.queue(move |world: &mut World| {
                report(
                    world,
                    Err(error.context("Settings applied, but config.toml could not be saved")),
                );
            });
        }
        apply_audio(
            &sounds,
            &preferences.settings,
            preferences.settings.volumes.music,
        );
    }
    if let Some(cue) = cue {
        let result = if game_over.is_some() {
            battle_audio.map(|audio| {
                u16::try_from(cue)
                    .context("invalid load-menu sound ID")
                    .and_then(|cue| audio.system_cue(cue))
            })
        } else {
            sounds
                .control
                .as_ref()
                .map(|control| control.play(cue_name(cue)))
        };
        if let Some(Err(error)) = result
            && !failures.skip("load menu cue", error)
        {
            return;
        }
    }
    // A successful load replaces the title directly, without a closing tick.
    if (menu.closed || matches!(menu.command(), Some(MenuCommand::Load(_))))
        && let Some(mut memory) = memory
    {
        memory.ui = menu.ui.retained();
    }
    if menu.closed {
        if let Some(mut selector) = selector {
            selector.merge_retained(&menu.ui);
        }
        commands.remove_resource::<TitleMenu>();
        reset_edges(&mut pending);
    }
}
pub(crate) fn cue_name(cue: i16) -> &'static str {
    match cue {
        1 | 38 => "navigate",
        2 => "confirm",
        3 => "back",
        _ => "error",
    }
}

#[allow(clippy::too_many_arguments)] // Menu state, prepared drawing resources, and the presentation clock.
fn render(
    mut commands: Commands,
    mut prediction: ResMut<crate::field_view::Prediction>,
    display: Res<crate::display::Display>,
    menu: Option<Res<TitleMenu>>,
    selector: Option<Res<Selector>>,
    movie: Option<Res<crate::movie::Playback>>,
    boot: Option<Res<crate::boot::Playback>>,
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
    let drawing = if let Some(menu) = menu {
        art.render(
            Some(&menu.0),
            clock.0.tick(),
            display.0,
            Some(&mut prediction),
            &mut commands,
        )
    } else {
        let hidden = movie.is_some_and(|m| m.active) || boot.is_some_and(|b| b.active());
        let frame = selector
            .as_ref()
            .filter(|_| !hidden)
            .and_then(|s| s.frame());
        art.render_script(frame, clock.0.tick(), display.0, &mut commands)
    };
    let ready = drawing.and_then(|()| art.drawn_images_ready(&images, &server));
    if let Err(error) = ready {
        art.hide(&mut commands);
        commands.queue(move |world: &mut World| unavailable(world, error));
    }
}
fn reset_edges(pending: &mut PendingInput) {
    *pending = PendingInput {
        held: pending.held,
        ..default()
    };
}

fn unavailable(world: &mut World, error: anyhow::Error) {
    if !world.contains_resource::<TitleMenu>() {
        // A broken root selector has no parent screen to return to.
        crate::diagnostics::fatal(world, "title menu artwork", error);
        return;
    }
    let scope = "load menu artwork";
    retire(world);
    reset_edges(&mut world.resource_mut::<PendingInput>());
    if let Err(error) = crate::diagnostics::policy(world).report(scope, error) {
        crate::diagnostics::fatal(world, scope, error);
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
    apply_audio(&sounds, &preferences.settings, draft.volumes.music);
}

// Only the music level previews an uncommitted edit.
fn apply_audio(sounds: &audio::MenuSounds, settings: &CustomizeSettings, music: u8) {
    if let Some(control) = &sounds.control {
        control.settings(music, settings.volumes.effects, settings.stereo);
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
    use crate::test_support::{asset_root, image_app};
    use resonance_content::{
        diagnostics::Diagnostics, font::DialogueArt, preparation::ASSET_LIMIT,
    };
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
            let mut materials = Assets::<Surface>::default();
            let mut overlay = MenuOverlay::load_with(
                |path| {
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
                },
                &library,
                app.world().resource::<AssetServer>(),
                &mut materials,
                &diagnostics,
                &crate::field_ui::Resident::default(),
            )?;
            app.insert_resource(materials);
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
            let menu = &app.world().resource::<TitleMenu>().0;
            assert_eq!(menu.ui.get("menu::slots_state::row", 0), 6);
            assert_eq!(menu.ui.get("menu::slots_state::first", 0), 6);
            let mut pending = app.world_mut().resource_mut::<PendingInput>();
            pending.held.accept = true;
            pending.pressed.accept = true;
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
            let pending = app.world().resource::<PendingInput>();
            assert!(pending.held.accept);
            assert!(!pending.pressed.accept);
            assert!(app.world().resource::<Messages<AppExit>>().is_empty());

            // Return to the title and open a modded Customize menu. Tolerant
            // diagnostics allow advance() to continue after the failed layout.
            let output = tempfile::tempdir()?;
            resonance_content::library::init_mod(output.path())?;
            let config = output.path().join("config.toml");
            let preferences = Preferences::load(config.clone())?;
            let original = preferences.settings.clone();
            let controller = output.path().join("scripts/menu/customize.sym");
            std::fs::create_dir_all(controller.parent().unwrap())?;
            std::fs::write(
                controller,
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
                let server = app.world().resource::<AssetServer>();
                let mut materials = Assets::<Surface>::default();
                let overlay = MenuOverlay::load_with(
                    |path| {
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
                    },
                    &library,
                    server,
                    &mut materials,
                    &diagnostics,
                    &default(),
                )?;
                let healthy = server.load::<Image>(font.texture.clone());
                app.insert_resource(materials).insert_resource(overlay);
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
            let mut pending = world.resource_mut::<PendingInput>();
            pending.held.accept = true;
            pending.pressed.accept = true;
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
    #[ignore = "requires installed title assets, no graphics or audio device"]
    fn title_menu_scripts_drive_load_and_customize() -> Result<()> {
        use resonance_events::input::Button::{self, Accept, Cancel, Down, Left, NextPage, Right};
        use resonance_game::{field::FieldInput, menu::Command};
        use symphonia_constants::ServiceCue;

        fn tick(menu: &mut Menu, button: Option<Button>, cue: Option<ServiceCue>) -> Result<()> {
            let before = menu.tick;
            let actual = menu.step(FieldInput {
                pressed_buttons: button.into_iter().collect(),
                ..Default::default()
            });
            if let Some(error) = menu.take_failure() {
                return Err(error);
            }
            assert_eq!(menu.tick, before + 1);
            assert_eq!(actual, cue.map(ServiceCue::raw), "{button:?}");
            assert_eq!(menu.command(), None);
            if !menu.closed {
                assert_eq!(menu.script_key().unwrap().as_str(), menu.page().screen());
                let frame = menu.script_frame().context("missing title menu layout")?;
                assert!(frame.managed && frame.themed());
            }
            Ok(())
        }

        let root = crate::test_support::installed_assets()?;
        let library = Library::open(&root, &[])?;
        let title = crate::title_field::prepare(&library, false, Diagnostics::new(true))?;
        let mut world = World::new();
        world.insert_resource(crate::session_screen::Title {
            files: Some(title.files),
            events: None,
            audio: None,
            menu_scripts: title.menu_scripts,
        });
        world.init_resource::<Preferences>();
        let open = |action| -> Result<Menu> {
            let mut menu = TitleMenu::open(&world, action)?.0;
            assert!(menu.resources.is_none() && menu.checkpoint.is_none());
            if action == TitleAction::Load {
                assert_eq!(menu.take_command(), Some(Command::ReadSlots));
                assert!(menu.slots.is_none());
                menu.slots = Some(Default::default());
                menu.finish(None);
            }
            for _ in 0..12 {
                tick(&mut menu, None, None)?;
            }
            Ok(menu)
        };

        let mut load = open(TitleAction::Load)?;
        assert_eq!(load.page(), Page::Slots(Mode::Load));
        assert_eq!(
            load.script_frame().unwrap().value("menu::slots_state::row"),
            Some(0)
        );
        // Confirm on an empty row should immediately report an unavailable file.
        tick(&mut load, Some(Accept), Some(ServiceCue::Error))?;
        assert_eq!(
            load.script_frame()
                .unwrap()
                .value("menu::slots_state::answer"),
            Some(-1)
        );
        for (button, cue, row, first) in [
            (Right, ServiceCue::Page, 6, 6),
            (Down, ServiceCue::Navigate, 7, 6),
            (NextPage, ServiceCue::Page, 13, 12),
            (Left, ServiceCue::Page, 7, 6),
        ] {
            tick(&mut load, Some(button), Some(cue))?;
            assert_eq!(load.ui.get("menu::slots_state::first", 0), first);
            assert_eq!(load.ui.get("menu::slots_state::row", 0), row);
        }
        tick(&mut load, Some(Cancel), Some(ServiceCue::Cancel))?;
        assert!(load.closed);

        let mut customize = open(TitleAction::Customize)?;
        let mut settings = world.resource::<Preferences>().settings.clone();
        assert_eq!(customize.page(), Page::Customize);
        assert_eq!(customize.customize.draft, settings);
        tick(&mut customize, Some(Right), Some(ServiceCue::Navigate))?;
        settings.message_speed += 1;
        assert_eq!(customize.customize.draft, settings);
        tick(&mut customize, Some(Down), Some(ServiceCue::Navigate))?;
        assert_eq!(customize.ui.get("menu::customize_state::row", 0), 1);
        tick(&mut customize, Some(Cancel), Some(ServiceCue::Cancel))?;
        assert_eq!(customize.ui.get("menu::customize_state::closing", 0), 1);
        for _ in 0..11 {
            assert!(!customize.closed);
            tick(&mut customize, None, None)?;
        }
        assert!(customize.closed);
        assert_eq!(customize.customize.draft, settings);
        Ok(())
    }

    #[test]
    #[ignore = "requires current options library; no media or output devices"]
    fn title_options_use_active_mod_layers_and_preserve_user_config() -> Result<()> {
        let root = &crate::test_support::installed_assets()?;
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
        let data = title.0.customize_data()?;
        let document = &data.document;
        assert!(Arc::ptr_eq(document, &field.document));
        assert_eq!(data.defaults, field.defaults);
        assert_eq!(
            document.option_name(resonance_content::menu_data::COMBINED_BATTLES_OPTION),
            "Nearby Battles"
        );
        assert_eq!(
            document.confirmation("forget_arte_paths")?,
            "Forget the other path?"
        );
        assert_eq!(data.defaults.window, 2);
        assert_eq!(title.0.customize.draft, preferences);
        let config = output.path().join("config.toml");
        fs::write(&config, toml::to_string_pretty(&preferences)?)?;
        let loaded = Preferences::load(config)?;
        assert_eq!(loaded.settings, preferences);
        assert_eq!(
            TitleMenu::load(&loaded.settings).0.preferences(),
            Some(&preferences)
        );
        let customize = TitleMenu::customize(&loaded.settings, &library)?;
        assert_eq!(customize.0.customize.draft, preferences);
        Ok(())
    }
}
