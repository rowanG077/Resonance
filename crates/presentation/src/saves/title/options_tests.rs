use super::*;
use crate::{
    new_game::tests::scenarios::{Install, observe, scenarios, write_layer},
    test_support::installed_assets,
};
use resonance_content::{
    diagnostics::Diagnostics,
    options::{self, Document},
    prepared::Files,
};
use resonance_events::input::Button::{self, Accept, Cancel, Down, Left, NextPage, Right};
use resonance_game::{field::FieldInput, menu::Command};
use std::{fs, sync::Arc};
use symphonia_constants::ServiceCue::{self, Cancel as Decline, Error, Navigate, Page as TurnPage};

/// Observe every tick, including the opening and closing animation frames.
fn tick(menu: &mut Menu, action: Option<(Button, ServiceCue)>) -> Result<()> {
    let before = menu.tick;
    let actual = menu.step(FieldInput {
        pressed_buttons: action.map(|(button, _)| button).into_iter().collect(),
        ..default()
    });
    if let Some(error) = menu.take_failure() {
        return Err(error);
    }
    assert_eq!(actual, action.map(|(_, cue)| cue.raw()), "{action:?}");
    observe!(menu.tick => before + 1, menu.command() => None);
    if !menu.closed {
        let frame = menu.script_frame().context("missing title menu layout")?;
        observe!(menu.script_key().unwrap().as_str() => menu.page().screen(), frame.managed, frame.themed());
    }
    Ok(())
}

fn title_world() -> Result<World> {
    let library = Library::open(&installed_assets()?, &[])?;
    let title = crate::title_field::prepare(&library, false, Diagnostics::new(true))?;
    let mut world = World::new();
    world.insert_resource(crate::session_screen::Title {
        files: Some(title.files),
        events: None,
        audio: None,
        menu_scripts: title.menu_scripts,
    });
    world.init_resource::<Preferences>();
    Ok(world)
}

fn open(world: &World, action: TitleAction) -> Result<Menu> {
    let mut menu = TitleMenu::open(world, action)?.0;
    observe!(menu.resources.is_none(), menu.checkpoint.is_none());
    if action == TitleAction::Load {
        observe!(menu.take_command() => Some(Command::ReadSlots), menu.slots.is_none());
        menu.slots = Some(default());
        menu.finish(None);
    }
    for _ in 0..12 {
        tick(&mut menu, None)?;
    }
    Ok(menu)
}

scenarios! {
    "requires installed title assets, no graphics or audio device";

    title_menu_scripts_drive_load_and_customize(world = title_world()?) {
        { let mut load = open(world, TitleAction::Load)?; } => [
            load.page() => Page::Slots(Mode::Load),
            load.script_frame().unwrap().value("menu::slots_state::row") => Some(0),
        ];
        { tick(&mut load, Some((Accept, Error)))?; } => [
            load.script_frame().unwrap().value("menu::slots_state::answer") => Some(-1),
        ];
        {
            for (button, cue, row, first) in [
                (Right, TurnPage, 6, 6), (Down, Navigate, 7, 6),
                (NextPage, TurnPage, 13, 12), (Left, TurnPage, 7, 6),
            ] {
                tick(&mut load, Some((button, cue)))?;
                observe!(
                    load.ui.get("menu::slots_state::first", 0) => first,
                    load.ui.get("menu::slots_state::row", 0) => row,
                );
            }
            tick(&mut load, Some((Cancel, Decline)))?;
        } => [load.closed];
        {
            let mut menu = open(world, TitleAction::Customize)?;
            let mut settings = world.resource::<Preferences>().settings.clone();
        } => [menu.page() => Page::Customize, menu.customize.draft => settings];
        {
            tick(&mut menu, Some((Right, Navigate)))?;
            settings.message_speed += 1;
        } => [menu.customize.draft => settings];
        { tick(&mut menu, Some((Down, Navigate)))?; } => [menu.ui.get("menu::customize_state::row", 0) => 1];
        { tick(&mut menu, Some((Cancel, Decline)))?; } => [menu.ui.get("menu::customize_state::closing", 0) => 1];
        {
            for _ in 0..11 {
                assert!(!menu.closed);
                tick(&mut menu, None)?;
            }
        } => [menu.closed, menu.customize.draft => settings];
    }

    title_options_use_active_mod_layers_and_preserve_user_config(i = Install::new()?) {
        {
            use resonance_content::{menu_data::COMBINED_BATTLES_OPTION, preparation::JSON_LIMIT};
            let mut doc: Document = i.base.snapshot().json(options::PATH, JSON_LIMIT)?;
            doc.options.get_mut("combined_battles").unwrap().name = "Nearby Battles".into();
            doc.defaults.window = "gold".into();
            doc.confirmations.insert("forget_arte_paths".into(), "Forget the other path?".into());
            resonance_content::library::init_mod(i.work.path())?;
            write_layer(i.work.path(), options::PATH, serde_json::to_vec_pretty(&doc)?)?;
            let library = i.open(&[i.work.path().to_owned()])?;
            let mut snapshot = library.snapshot();
            snapshot.read(options::PATH, JSON_LIMIT)?;
            let files = Arc::new(Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?);
            let resident = crate::loading::Resident::default();
            *resident.files.write().unwrap() = Some(files.clone());
            let mut preferences = CustomizeSettings::default();
            preferences.message_speed = 7;
            preferences.battle_rank = 2;
            preferences.volumes.music = 42;
            let title = TitleMenu::customize(&preferences, &resident.library(&i.root)?)?;
            let field = options::load(&files)?;
            let data = title.0.customize_data()?;
            let document = &data.document;
        } => [
            Arc::ptr_eq(document, &field.document), data.defaults => field.defaults,
            document.option_name(COMBINED_BATTLES_OPTION) => "Nearby Battles",
            document.confirmation("forget_arte_paths")? => "Forget the other path?",
            data.defaults.window => 2, title.0.customize.draft => preferences,
        ];
        {
            let config = i.path("config.toml");
            fs::write(&config, toml::to_string_pretty(&preferences)?)?;
            let loaded = Preferences::load(config)?;
        } => [
            loaded.settings => preferences, TitleMenu::load(&loaded.settings).0.preferences() => Some(&preferences),
            TitleMenu::customize(&loaded.settings, &library)?.0.customize.draft => preferences,
        ];
    }
}
