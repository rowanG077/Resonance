//! Strategy behavior uses small fixtures; authored masks and names use cooked data.
mod common;
#[path = "common/menu_party.rs"]
mod menu_fixture;
use resonance_content::{menu_data::MenuData, prepared::Files, session::SessionData};
use resonance_events::{SavedProgress, party::Party};
use resonance_game::{
    field::{FieldCheckpoint, FieldInput},
    menu::{
        self, Menu, MenuAction, Resources,
        strategy::{Focus, Input, Strategy},
    },
};
use std::sync::Arc;

fn cooked_fixture() -> (Arc<SessionData>, Arc<MenuData>, Party) {
    let session = Arc::new(common::session());
    let data = Arc::new(common::menu());
    data.validate().unwrap();
    let mut party = Party::new(&session, Default::default()).unwrap();
    party.formation = [1, 2, 3, 4, 5, 7, 8, 9]
        .map(common::original::<resonance_content::characters::Entry>)
        .to_vec();
    (session, data, party)
}
fn fixture() -> (Arc<SessionData>, Arc<MenuData>, Party) {
    let (session, data, party) = menu_fixture::fixture();
    (session, Arc::new(data), party)
}
fn field_menu(session: Arc<SessionData>, data: Arc<MenuData>, party: Party) -> Menu {
    let mut menu = Menu::new(
        menu::Page::Main,
        Some(resonance_game::Checkpoint::Field(FieldCheckpoint {
            allow_incomplete_scripts: false,
            new_game_plus: false,
            field: resonance_content::field::document::Key::new("fields/test").unwrap(),
            position: [0.; 3],
            heading: 0.,
            camera: Some(common::checkpoint_camera()),
            played_ticks: 17,
            progress: SavedProgress {
                script_assets: Default::default(),
                script_state: Default::default(),
                script_globals: vec![0; 256],
                party,
                event_flags: Default::default(),
                event_records: Default::default(),
                random_state: 0,
                gameplay_random: Default::default(),
                tick: 17,
            },
        })),
        false,
    );
    menu.resources = Some(Arc::new(Resources {
        session,
        data,
        files: Arc::new(Files::default()),
    }));
    menu
}

#[test]
fn title_mod_orders_titles_and_uses_the_first_unlock_for_each_costume() -> anyhow::Result<()> {
    use menu::status::{Choice, Focus};
    use resonance_content::{library::Library, titles::Key};
    use serde_json::json;

    let shared = "costumes/test-1";
    let other = "costumes/other";
    let owner = menu_fixture::character(1);
    let first = Key::new("titles/test-1")?;
    let alias = Key::new("titles/mod/a")?;
    let last = Key::new("titles/mod/b")?;
    let (base, _) = menu_fixture::library_with(|root| {
        menu_fixture::write(
            root,
            &first.entry_path(),
            &json!({"character":owner,"order":20,"costume":shared}),
        )
    })?;
    let edits = tempfile::tempdir()?;
    resonance_content::library::init_mod(edits.path())?;
    let patch = edits.path().join(first.as_str());
    std::fs::create_dir_all(&patch)?;
    std::fs::write(
        patch.join("title.patch.sym"),
        r#"script assets;
use assets::Title;
pub fn patch(original: Title) -> Title {
    let mut title = original;
    title.order = -2;
    return title;
}
"#,
    )?;
    menu_fixture::write(
        edits.path(),
        &format!("{other}/costume.jsonc"),
        &json!({"character":owner}),
    )?;
    for (key, costume) in [(&alias, shared), (&last, other)] {
        menu_fixture::write(
            edits.path(),
            &key.entry_path(),
            &json!({"character":owner,"order":4,"costume":costume}),
        )?;
    }
    let library = Library::open_paths(base.path(), &[edits.path().into()])?;
    let files = menu_fixture::files(&library)?;
    let session = Arc::new(SessionData::load(&files)?);
    let mut party = Party::new(&session, Default::default())?;
    party.members[0]
        .titles
        .extend([last.clone(), alias.clone()]);
    party.members[0].costume = resonance_content::costumes::Key::new(shared)?;
    let mut menu = field_menu(session.clone(), session.rules.clone().unwrap(), party);
    assert_eq!(menu.titles(), [first.clone(), alias, last.clone()]);
    menu.status.focus = Focus::Costume;
    assert_eq!(
        menu.status_choices(),
        (
            vec![
                Choice::Default,
                Choice::Title(first.clone()),
                Choice::Title(last)
            ],
            Some(Choice::Title(first))
        )
    );
    Ok(())
}

#[test]
fn strategy_cancel_preserves_settings_and_confirm_reopens_options() {
    let (_, data, mut party) = fixture();
    let before = party.members[0].strategy;
    let mut state = Strategy {
        focus: Focus::Options,
        option: 1,
        ..Default::default()
    };
    state
        .step(Some(MenuAction::Cancel), &mut party, &data)
        .unwrap();
    assert_eq!(state.focus, Focus::Setting);
    assert_eq!(party.members[0].strategy, before);
    state
        .step(Some(MenuAction::Confirm), &mut party, &data)
        .unwrap();
    assert_eq!(state.focus, Focus::Options);
}

#[test]
#[ignore = "requires locally cooked Strategy masks and character names"]
fn borrowed_strategy_page_covers_all_nine_character_masks_and_names() {
    let (_, data, mut party) = cooked_fixture();
    let mut state = Strategy {
        focus: Focus::Setting,
        ..Default::default()
    };
    for member in 0..9 {
        party.formation = vec![party.members[member].character.clone()];
        for group in 0..3 {
            state.group = group;
            let page = state.page(&party, &data);
            let expected: Vec<_> = data.strategy.groups[group]
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    row.characters
                        .contains(&party.members[member].character)
                        .then_some(i)
                })
                .collect();
            assert!(!expected.is_empty());
            assert_eq!(page.options(), expected);
            assert_eq!(page.choices(member), party.members[member].strategy);
            assert_eq!(
                page.character_name(member),
                data.initial_names[&party.members[member].character]
            );
        }
        party.members[member].name = Some(format!("Member{member}"));
        assert_eq!(
            state.page(&party, &data).character_name(member),
            format!("Member{member}")
        );
    }
    for group in 0..3 {
        let mask = |member: usize| {
            data.strategy.groups[group]
                .iter()
                .map(|row| row.characters.contains(&party.members[member].character))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            mask(8),
            mask(5),
            "Kratos retains the original Zelos mask alias"
        );
    }
}

#[test]
fn confirmed_personal_and_named_preset_edits_keep_separate_persistent_authority() {
    let (_, mut data, mut party) = menu_fixture::fixture();
    party.members[0].strategy = [0; 3];
    let mut state = Strategy {
        focus: Focus::Options,
        option: 1,
        transition: menu::Transition::opening(),
        scroll: 1,
        ..Default::default()
    };
    assert!(
        state
            .step(Some(MenuAction::Confirm), &mut party, &data)
            .unwrap()
            .changed
    );
    assert_eq!(party.members[0].strategy[0], 1);
    assert!(
        !state
            .step(Input::default(), &mut party, &data)
            .unwrap()
            .changed
    );
    state
        .step(Some(MenuAction::Cancel), &mut party, &data)
        .unwrap();
    assert_eq!(
        party.members[0].strategy[0], 1,
        "nested cancel cannot undo a confirmed edit"
    );
    state.focus = Focus::PresetOptions;
    state.preset_opacity = 255;
    state.preset = 1;
    state.option = 2;
    state
        .step(Some(MenuAction::Confirm), &mut party, &data)
        .unwrap();
    assert_eq!(
        party.strategy_presets.as_ref().unwrap()[1].members[&party.members[0].character][0],
        2
    );
    assert_eq!(party.members[0].strategy[0], 1);
    state.focus = Focus::Presets;
    state
        .step(Some(MenuAction::Alternate), &mut party, &data)
        .unwrap();
    state
        .step(Some(MenuAction::Confirm), &mut party, &data)
        .unwrap();
    let edited = state.rename.value.clone();
    state
        .step(Some(MenuAction::Cancel), &mut party, &data)
        .unwrap();
    state.step(Some(MenuAction::Up), &mut party, &data).unwrap();
    assert!(
        state
            .step(Some(MenuAction::Confirm), &mut party, &data)
            .unwrap()
            .changed
    );
    // Older saves stored strings even for names matching the authored defaults.
    let legacy = party.preset_name(&data, 0, None).unwrap().into_owned();
    party.preset_mut(&data.strategy, 0).name = Some(legacy.clone());
    let mut saved: Party = serde_json::from_slice(&serde_json::to_vec(&party).unwrap()).unwrap();
    assert_eq!(saved.strategy_presets, party.strategy_presets);
    data.presentation.strategy.as_mut().unwrap().presets =
        Some(["Attaque", "Défense", "Soutien"].map(String::from));
    let presets = state.page(&saved, &data).presets().unwrap();
    assert_eq!(
        presets.map(|p| p.name),
        [legacy.as_str(), &edited, "Soutien"]
    );
    state
        .step(Some(MenuAction::Menu), &mut saved, &data)
        .unwrap();
    let mut expected = data.strategy_presets().unwrap();
    expected[0].name = legacy;
    assert_eq!(state.page(&saved, &data).presets().unwrap(), expected);
    assert!(saved.strategy_presets.unwrap()[1].name.is_none());
    assert_eq!(saved.members[0].strategy[0], 1);
}

#[test]
fn strategy_scroll_keeps_rows_visible_and_preset_cancel_restores_character_focus() {
    let (_, data, mut party) = fixture();
    let mut state = Strategy {
        character: 3,
        ..Default::default()
    };
    state
        .step(Some(MenuAction::Down), &mut party, &data)
        .unwrap();
    assert_eq!((state.character, state.first), (4, 1));
    assert_ne!(state.scroll, 0);
    state
        .step(Some(MenuAction::Down), &mut party, &data)
        .unwrap();
    assert_eq!((state.character, state.first), (5, 2));
    state
        .step(Some(MenuAction::Alternate), &mut party, &data)
        .unwrap();
    assert_eq!(state.focus, Focus::Presets);
    state
        .step(Some(MenuAction::Cancel), &mut party, &data)
        .unwrap();
    assert_eq!(
        state.focus,
        Focus::Character,
        "Cancel is immediate during the preset fade"
    );
    state
        .step(Some(MenuAction::Alternate), &mut party, &data)
        .unwrap();
    assert_eq!(state.focus, Focus::Presets);
    assert!(!state.preset_closing);
    state
        .step(Some(MenuAction::Cancel), &mut party, &data)
        .unwrap();
    for _ in 0..10 {
        state.step(Input::default(), &mut party, &data).unwrap();
    }
    assert_eq!(state.focus, Focus::Character);
    assert_eq!(state.preset_opacity, 0);
    assert_eq!(state.scroll, 0);
}

#[test]
fn equipment_pages_through_reserves_and_accepts_edits_during_transitions() {
    use menu::equipment::{Equipment, Focus as EquipmentFocus, equipment_items_for};
    const SPARE_WEAPON: u16 = 2;
    let (session, data, mut party) = fixture();
    party
        .change_item(&session, &menu_fixture::item(SPARE_WEAPON), 1)
        .unwrap();
    let mut character = 3;
    let mut state = Equipment::opening();
    for (action, expected) in [
        (MenuAction::NextTab, 4),
        (MenuAction::NextTab, 5),
        (MenuAction::NextTab, 6),
        (MenuAction::NextTab, 7),
        (MenuAction::NextTab, 0),
        (MenuAction::PreviousTab, 7),
    ] {
        state
            .step_shared(Some(action), &mut party, &session, &data, &mut character)
            .unwrap();
        assert_eq!(character, expected);
    }
    let member = party.member_index(&party.formation[character]).unwrap();
    let old_weapon = party.members[member].equipment[0].clone();
    state.focus = EquipmentFocus::List;
    state.scroll = 1;
    state.row = equipment_items_for(&party, &session, &data, member, &state)
        .iter()
        .position(|&id| id == SPARE_WEAPON)
        .unwrap();
    let visit = state
        .step_shared(
            Some(MenuAction::Confirm),
            &mut party,
            &session,
            &data,
            &mut character,
        )
        .unwrap();
    assert!(visit.changed);
    assert_eq!(
        party.members[member].equipment[0],
        Some(menu_fixture::item(SPARE_WEAPON))
    );
    assert_ne!(old_weapon, Some(menu_fixture::item(SPARE_WEAPON)));
    let committed = serde_json::to_value(&party).unwrap();
    assert!(
        !state
            .step_shared(
                Input::default(),
                &mut party,
                &session,
                &data,
                &mut character
            )
            .unwrap()
            .changed
    );
    assert_eq!(serde_json::to_value(&party).unwrap(), committed);
    assert_ne!(state.transition.page_fade, 0);
    state
        .step_shared(
            Some(MenuAction::Cancel),
            &mut party,
            &session,
            &data,
            &mut character,
        )
        .unwrap();
    assert_eq!(state.focus, EquipmentFocus::Character);
    state
        .step_shared(
            Some(MenuAction::Cancel),
            &mut party,
            &session,
            &data,
            &mut character,
        )
        .unwrap();
    assert!(state.transition.page_closing);
    for _ in 0..20 {
        if state
            .step_shared(
                Input::default(),
                &mut party,
                &session,
                &data,
                &mut character,
            )
            .unwrap()
            .closed
        {
            assert_eq!(serde_json::to_value(&party).unwrap(), committed);
            return;
        }
    }
    panic!("equipment close animation did not settle");
}

#[test]
fn rename_rejects_empty_names_restores_original_and_cancels_without_saving() {
    let (_, mut data, mut party) = menu_fixture::fixture();
    let captions = data.presentation.strategy.as_mut().unwrap();
    captions.presets.as_mut().unwrap()[0] = "Economie".into();
    let mut state = Strategy {
        focus: Focus::Presets,
        preset_opacity: 255,
        ..Default::default()
    };
    state
        .step(Some(MenuAction::Alternate), &mut party, &data)
        .unwrap();
    for (mode, cue) in [
        (1, None),
        (2, None),
        (0, Some(symphonia_constants::ServiceCue::Navigate)),
    ] {
        assert_eq!(
            state
                .step(Some(MenuAction::Details), &mut party, &data)
                .unwrap()
                .cue,
            cue
        );
        assert_eq!(state.rename.mode, mode);
    }
    assert_eq!(state.rename.value, "Economie");
    state
        .step(Some(MenuAction::NextPosition), &mut party, &data)
        .unwrap();
    assert_eq!(state.rename.position, 1);
    state
        .step(Some(MenuAction::PreviousPosition), &mut party, &data)
        .unwrap();
    assert_eq!(state.rename.position, 0);
    state.rename.position = 6;
    state.rename.column = 10;
    state.rename.row = 3;
    for action in [
        MenuAction::NextPosition,
        MenuAction::NextTab,
        MenuAction::Confirm,
    ] {
        assert_eq!(
            state.step(Some(action), &mut party, &data).unwrap().cue,
            None
        );
        assert_eq!(state.rename.position, 6);
        assert_eq!(state.rename.value, "Economie");
    }
    state.rename.position = 0;
    assert_eq!(
        state
            .step(Some(MenuAction::Details), &mut party, &data)
            .unwrap()
            .cue,
        None
    );
    assert_eq!(state.rename.mode, 1, "details changes keyboard mode");
    state
        .step(Some(MenuAction::Cancel), &mut party, &data)
        .unwrap();
    assert_eq!(
        (state.rename.column, state.rename.row, state.focus),
        (10, 7, Focus::Rename)
    );
    state.step(Some(MenuAction::Up), &mut party, &data).unwrap();
    state.step(Some(MenuAction::Up), &mut party, &data).unwrap();
    for _ in 0..8 {
        state
            .step(Some(MenuAction::Confirm), &mut party, &data)
            .unwrap();
    }
    assert!(state.rename.value.is_empty());
    state
        .step(Some(MenuAction::Down), &mut party, &data)
        .unwrap();
    assert_eq!(
        state
            .step(Some(MenuAction::Confirm), &mut party, &data)
            .unwrap()
            .cue,
        Some(symphonia_constants::ServiceCue::Error)
    );
    assert_eq!(state.focus, Focus::Rename);
    state
        .step(Some(MenuAction::Down), &mut party, &data)
        .unwrap();
    state
        .step(Some(MenuAction::Down), &mut party, &data)
        .unwrap();
    state
        .step(Some(MenuAction::Confirm), &mut party, &data)
        .unwrap();
    assert_eq!(state.rename.value, "Economie");
    state
        .step(Some(MenuAction::Cancel), &mut party, &data)
        .unwrap();
    state
        .step(Some(MenuAction::Confirm), &mut party, &data)
        .unwrap();
    assert_eq!(state.focus, Focus::Presets);
    assert!(party.strategy_presets.is_none());
    state
        .step(Some(MenuAction::Alternate), &mut party, &data)
        .unwrap();
    state.rename.column = 10;
    state.rename.row = 6;
    let confirmed = state
        .step(Some(MenuAction::Confirm), &mut party, &data)
        .unwrap();
    assert!(!confirmed.changed);
    assert!(party.strategy_presets.is_none());
}

#[test]
fn field_strategy_uses_existing_page_repeats_without_changing_rename_axis_meaning() {
    let (session, data, party) = fixture();
    let mut field = field_menu(session, data, party);
    field.page = menu::Page::Strategy;
    let page_down = FieldInput {
        scroll_direction: -1,
        ..Default::default()
    };
    assert_eq!(field.step(page_down), Some(38));
    assert_eq!((field.strategy.character, field.strategy.first), (4, 4));
    assert_eq!(
        field.step(page_down),
        None,
        "held axis acquired a second repeat owner"
    );
    field.step(Default::default());
    assert_eq!(
        field.step(FieldInput {
            scroll_direction: 1,
            ..Default::default()
        }),
        Some(38)
    );
    assert_eq!((field.strategy.character, field.strategy.first), (0, 0));
    field.step(Default::default());
    assert_eq!(
        field.step(FieldInput {
            pressed_buttons: [resonance_events::input::Button::NextPage].into(),
            ..Default::default()
        }),
        Some(38)
    );
    assert_eq!((field.strategy.character, field.strategy.first), (4, 4));
    field.strategy.focus = Focus::Rename;
    field.strategy.preset_opacity = 255;
    field.strategy.rename.value = "Reserve".into();
    field.strategy.rename.position = 2;
    assert_eq!(field.step(page_down), None);
    assert_eq!(
        field.strategy.rename.position, 2,
        "vertical C-stick became a horizontal rename command"
    );
    field.step(Default::default());
    assert_eq!(
        field.step(FieldInput {
            pressed_buttons: [resonance_events::input::Button::NextPage].into(),
            ..Default::default()
        }),
        Some(38)
    );
    assert_eq!(field.strategy.rename.position, 3);
}
