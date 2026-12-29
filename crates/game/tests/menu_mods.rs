//! Exercise the published mods through the normal layer resolver, menu input
//! and script display lists. No graphics device or user save is needed.
mod common;
#[path = "common/menu_fixture.rs"]
mod fixture;

use anyhow::Result;
use resonance_content::{
    diagnostics::Diagnostics, library::Library, preparation, prepared::Files,
    session::MAX_FORMATION_SIZE,
};
use resonance_events::{
    SavedProgress,
    input::Button::{self, *},
    party::Party,
};
use resonance_game::{
    Checkpoint,
    field::{FieldCheckpoint, FieldInput},
    menu::{Menu as GameMenu, Page, VISIBLE_PARTY, script::Draw},
};
use std::path::{Path, PathBuf};
use symphonia_constants::{GlobalId, StoryFlag};
use symphonia_script::scenario::known_global_address;

fn open(files: Files, page: Page) -> Result<GameMenu> {
    let resources = common::menu_resources(files)?;
    let mut party = Party::new(&resources.session, Default::default())?;
    party.formation = party
        .members
        .iter()
        .take(MAX_FORMATION_SIZE)
        .map(|member| member.character.clone())
        .collect();
    let checkpoint = Checkpoint::Field(FieldCheckpoint {
        allow_incomplete_scripts: false,
        new_game_plus: false,
        field: resources.session.initial.start_field.clone(),
        position: [0.; 3],
        heading: 0.,
        camera: None,
        played_ticks: 0,
        progress: SavedProgress::new(party),
    });
    let mut menu = GameMenu::new(page, Some(checkpoint), true);
    menu.resources = Some(resources);
    menu.begin_opening();
    menu.prime_page()?;
    wait(&mut menu, 12);
    Ok(menu)
}

#[track_caller]
fn tick(menu: &mut GameMenu, input: FieldInput) {
    menu.step(input);
    if let Some(error) = menu.take_failure() {
        panic!("tick {} on {:?}: {error:#}", menu.tick, menu.page());
    }
    assert!(!menu.closed, "{:?}", menu.notice);
    assert!(menu.command().is_none(), "unexpected save operation");
}

fn wait(menu: &mut GameMenu, ticks: usize) {
    for _ in 0..ticks {
        tick(menu, FieldInput::default());
    }
}

fn press(menu: &mut GameMenu, button: Button) {
    tick(
        menu,
        FieldInput {
            pressed_buttons: [button].into(),
            held_buttons: [button].into(),
            ..Default::default()
        },
    );
    // Let panels read the state committed on the previous tick.
    wait(menu, 1);
}

#[track_caller]
fn screen(menu: &GameMenu, key: &str) {
    assert_eq!(
        menu.script_key().map(|k| k.as_str()),
        Some(key),
        "{:?}",
        menu.notice
    );
}

fn text(draws: &[Draw]) -> Vec<&str> {
    draws
        .iter()
        .filter_map(|draw| match draw {
            Draw::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
#[ignore = "requires imported Steam library (RESONANCE_TEST_ASSETS)"]
fn journal_composes_with_animated_party_in_either_order() -> Result<()> {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let journal = examples.join("journal");
    let animated = examples.join("animated-party");
    for layers in [
        vec![journal.clone()],
        vec![animated.clone(), journal.clone()],
        vec![journal, animated],
    ] {
        let library = Library::open_paths(&common::asset_root(), &layers)?;
        let mut menu = open(common::gameplay(&library, true)?, Page::Main)?;
        let root = menu.script_instance();
        let row = menu.main_entry_index("menus/journal").unwrap();
        for _ in 0..row {
            press(&mut menu, Right);
        }
        let before = serde_json::to_value(&menu.checkpoint)?;
        press(&mut menu, Accept);
        screen(&menu, "menus/journal");
        let frame = menu.script_frame().unwrap();
        assert_eq!(text(&frame.commands), ["Synopsis", "Sidequests"]);
        assert_eq!(frame.panel.is_some(), layers.len() == 2);
        if let Some(panel) = &frame.panel {
            let party = &menu.party().formation[..VISIBLE_PARTY];
            assert!(panel.iter().any(|draw| matches!(draw,
                Draw::Scene(scene) if scene.members.iter().map(|actor| &actor.who).eq(party)
            )));
        }
        // Without any records, Synopsis is disabled. Up wraps back to Sidequests.
        for button in [Up, Accept, Up] {
            press(&mut menu, button);
            screen(&menu, "menus/journal");
        }
        check_progress(&menu)?;
        for button in [Accept, Down, Accept] {
            press(&mut menu, button);
        }
        let instance = menu.script_instance();
        for reply in [Cancel, Accept] {
            press(&mut menu, Start);
            screen(&menu, "menus/journal/pin");
            assert!(text(&menu.script_frame().unwrap().commands).contains(&"Rebuilding Luin"));
            press(&mut menu, reply);
            assert_eq!(menu.script_instance(), instance);
            let lines = text(&menu.script_frame().unwrap().commands);
            assert!(lines.contains(&"Field notes"));
            assert_eq!(lines.contains(&"Pinned"), reply == Accept);
        }
        press(&mut menu, Cancel);
        press(&mut menu, Accept);
        assert!(text(&menu.script_frame().unwrap().commands).contains(&"Pinned"));
        press(&mut menu, Cancel);
        press(&mut menu, Cancel);
        assert_eq!(menu.script_instance(), root);
        assert_eq!(before, serde_json::to_value(&menu.checkpoint)?);
    }
    Ok(())
}

fn check_progress(chooser: &GameMenu) -> Result<()> {
    use StoryFlag::{
        FirstSwordDancerDefeated, SecondSwordDancerDefeated, ThirdSwordDancerDefeated,
    };
    for (victories, flag) in [
        (0, None),
        (1, Some(FirstSwordDancerDefeated)),
        (2, Some(SecondSwordDancerDefeated)),
        (3, Some(ThirdSwordDancerDefeated)),
    ] {
        let mut menu = chooser.clone();
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        if let Some(flag) = flag {
            progress.event_flags.insert(flag.raw());
        }
        let index = |id| usize::from(known_global_address(id) / 4);
        progress.script_globals[index(GlobalId::LuinRebuilding)] = 2_000;
        progress.script_globals[index(GlobalId::LuinDonationProgress)] = 5_000;
        if victories == 3 {
            progress
                .party
                .travel
                .named_flags
                .insert("martel-chamber/lock".into());
        }
        let before = serde_json::to_value(&menu.checkpoint)?;
        press(&mut menu, Accept);
        screen(&menu, "menus/journal/sidequests");
        let lines = text(&menu.script_frame().unwrap().commands);
        assert_eq!(lines.contains(&"The Glass Choir"), victories == 3);
        assert!(lines.contains(&format!("Victories: {victories}/3").as_str()));
        press(&mut menu, Down);
        let lines = text(&menu.script_frame().unwrap().commands);
        assert!(lines.contains(&"Donated: 5000 Gald"));
        assert!(
            lines
                .iter()
                .any(|s| s.contains("17000") && s.contains("12000"))
        );
        assert_eq!(before, serde_json::to_value(&menu.checkpoint)?);
    }
    Ok(())
}

fn menu_files(root: &Path, layers: &[PathBuf]) -> Result<Files> {
    let library = Library::open_paths(root, layers)?;
    let metadata = fixture::files(&library)?;
    let mut snapshot = library.snapshot_with(&metadata)?;
    preparation::scripts(&mut snapshot, &|| false)?;
    Files::from_snapshot(snapshot, || false, Diagnostics::new(false))
}

#[test]
#[ignore = "requires imported Steam library (RESONANCE_TEST_ASSETS)"]
fn aster_assigns_a_teammates_arte_on_two_independent_controllers() -> Result<()> {
    use resonance_content::input::{InputChord, PhysicalInput};
    use resonance_game::menu::script::Pose;

    let aster = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/aster");
    let library = Library::open_paths(&common::asset_root(), &[aster])?;
    let mut menu = open(common::gameplay(&library, true)?, Page::Tech)?;
    let session = &menu.resources.as_ref().unwrap().session;
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    for member in &mut party.members[..2] {
        member.techniques.extend(
            session.characters[&member.character]
                .allowed_techniques
                .iter()
                .take(1)
                .cloned(),
        );
    }
    wait(&mut menu, 1);
    screen(&menu, "menus/tech");

    let chord = InputChord(vec![PhysicalInput::Key("F11".into())]);
    let record = |menu: &mut GameMenu| {
        press(menu, Accept);
        assert!(menu.capture_physical(&Default::default()));
        assert!(menu.capture_physical(&[chord.0[0].clone()].into()));
        assert!(menu.capture_physical(&Default::default()));
        wait(menu, 1);
    };
    let target = |menu: &GameMenu, owner| menu.party().arte_binding_target(owner, &chord);
    record(&mut menu);
    let own = target(&menu, 0).unwrap();
    assert_eq!(own.character, menu.party().members[0].character);
    let preview = |menu: &GameMenu| match menu.script_frame().unwrap().panel.as_deref() {
        Some([Draw::Scene(scene)]) if let Pose::Arte { tick, .. } = scene.members[0].pose => {
            (scene.rect[2], tick)
        }
        _ => panic!("missing arte preview"),
    };
    wait(&mut menu, 140);
    let (small, start) = preview(&menu);
    let mut growing = small;
    for elapsed in 1..=41 {
        wait(&mut menu, 1);
        let (width, tick) = preview(&menu);
        assert_eq!(tick, start + elapsed);
        if elapsed == 21 {
            growing = width;
        }
    }
    let (full, _) = preview(&menu);
    assert!(small < growing && growing < full && full >= 640.);
    // The full-screen preview must intercept Clear and keep the editor open.
    press(&mut menu, Start);
    assert_eq!(target(&menu, 0).as_ref(), Some(&own));
    wait(&mut menu, 181);
    assert_eq!(preview(&menu).0, small);
    press(&mut menu, Right);
    record(&mut menu);
    let resonance_game::menu::techniques::Recording::Conflict(pending) =
        &menu.drafts().arte_binding
    else {
        panic!("missing binding conflict");
    };
    assert_eq!(pending.previous, own);
    assert_eq!(target(&menu, 0).as_ref(), Some(&own));
    press(&mut menu, Right);
    press(&mut menu, Accept);
    let command = target(&menu, 0).unwrap();
    assert_eq!(command.character, menu.party().members[1].character);
    assert_ne!(command.technique, own.technique);

    // The teammate can bind that same arte to the same key on their own controls.
    press(&mut menu, NextPage);
    record(&mut menu);
    assert_eq!(target(&menu, 1).as_ref(), Some(&command));
    press(&mut menu, Start);
    assert_eq!(target(&menu, 1), None);
    assert_eq!(target(&menu, 0), Some(command));
    Ok(())
}

#[test]
fn mod_picker_can_await_editors_by_formation_slot() -> Result<()> {
    let (base, _) = fixture::library_with(|_| Ok(()))?;
    let stock = common::published_menus()?;
    let replacement = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/arte-bindings");
    let layer = common::temporary_mod()?;
    common::write_mod(
        layer.path(),
        "menus/picker/screen.jsonc",
        &serde_json::json!({
            "module": "picker",
            "entries": {"menus/main": {"label": "Picker", "order": 0}}
        }),
    )?;
    std::fs::create_dir(layer.path().join("scripts"))?;
    std::fs::write(
        layer.path().join("scripts/picker.sym"),
        r#"
        script menu;
        use game::ui;
        use menu::editor::Request;
        use menu::editor::Result;
        use menu::screens;
        instance returned: i32 = 0;
        pub task run() {
            if game::cooking::selected().chef != -1 { return; }
            let bad = await ui::push(screens::Equip, Request::Member(99));
            match bad {
                Result::Unavailable => {},
                Result::Closed(slot) => { return; },
            }
            let editors = [screens::Tech, screens::Equip, screens::Items, screens::Cooking];
            for index in 0 .. 4 {
                await ui::next_tick();
                let reply = await ui::push(editors[index], Request::Member(1));
                match reply {
                    Result::Unavailable => { return; },
                    Result::Closed(slot) => { returned = slot; },
                }
            }
            await ui::next_tick();
        }"#,
    )?;
    // A bad override may be shadowed by a later mod, but can never fall back
    // to the old controller if it wins.
    let broken = common::temporary_mod()?;
    common::write_mod(
        broken.path(),
        "menus/picker/screen.jsonc",
        &serde_json::json!({"module":"missing"}),
    )?;
    let mut layers = [
        stock.path().into(),
        replacement,
        layer.path().into(),
        broken.path().into(),
    ];
    let error = resonance_game::menu::script::Catalog::prepare(&menu_files(base.path(), &layers)?)
        .unwrap_err();
    assert!(format!("{error:#}").contains("menus/picker/screen.jsonc from missing"));
    layers.swap(2, 3);
    let mut menu = open(menu_files(base.path(), &layers)?, Page::Main)?;
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    party.formation.swap(0, 1);
    party.cooking.chef = party.members[MAX_FORMATION_SIZE].character.clone();
    party.items.insert(fixture::item(2), 1);
    menu.ui.set("menu::items_state::category", 2);
    press(&mut menu, NextPage);
    assert_eq!(menu.character, VISIBLE_PARTY);
    press(&mut menu, Accept);
    screen(&menu, "menus/picker");
    let picker = menu.script_instance();
    for (page, expected) in [
        (Page::Tech, 1),
        (Page::Equip, 1),
        (Page::Items, 2),
        (Page::Cooking, 2),
    ] {
        wait(&mut menu, 1);
        screen(&menu, page.screen());
        assert_eq!((menu.character, menu.member_index()), (1, 0));
        if page == Page::Tech {
            assert_eq!(menu.ui.value("menu::tech_state::columns"), Some(1));
        } else if matches!(page, Page::Items | Page::Cooking) {
            wait(&mut menu, 20);
            if page == Page::Cooking {
                assert_eq!(menu.party().cooking.chef, menu.party().formation[0]);
            }
            press(&mut menu, Accept);
            wait(&mut menu, 12);
            if page == Page::Cooking {
                press(&mut menu, Right);
                press(&mut menu, Accept);
            } else {
                press(&mut menu, Down);
            }
        }
        for _ in 0..96 {
            if menu.script_instance() == picker {
                break;
            }
            tick(
                &mut menu,
                FieldInput {
                    pressed_buttons: [Cancel].into(),
                    ..Default::default()
                },
            );
        }
        assert_eq!(menu.script_instance(), picker);
        assert_eq!(menu.character, VISIBLE_PARTY);
        wait(&mut menu, 1);
        assert_eq!(
            menu.ui.value("picker::returned"),
            Some(expected),
            "{page:?}"
        );
    }
    Ok(())
}
