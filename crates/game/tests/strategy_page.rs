//! Strategy behavior uses small fixtures; authored masks and names use cooked data.
mod common;
#[path = "common/field_menu.rs"]
mod menu_fixture;
use menu_fixture::{field_menu, fixture, press};
use resonance_content::session::SessionData;
use resonance_events::{
    input::Button::{self, Accept, Cancel, Down, NextPage, PreviousPage, Right, Ring, Up},
    party::Party,
};
use resonance_game::{
    field::FieldInput,
    menu::{self, Page, strategy::Page as StrategyPage},
};
use std::sync::Arc;

#[test]
fn title_mod_orders_titles_and_uses_the_first_unlock_for_each_costume() -> anyhow::Result<()> {
    use menu::status::Choice;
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
    let menu = field_menu(
        Page::Main,
        session.clone(),
        session.rules.clone().unwrap(),
        party,
    );
    assert_eq!(
        menu.status_choices(false).0,
        [first.clone(), alias, last.clone()].map(Choice::Title)
    );
    assert_eq!(
        menu.status_choices(true),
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
fn strategy_queries_reject_unknown_slots_groups_presets_and_options() {
    let (session, data, party) = fixture();
    let menu = field_menu(Page::Strategy, session, data, party);
    let page = menu.strategy_page();
    assert!(page.order(page.party.formation.len(), 0, None).is_err());
    assert!(page.order(0, 3, None).is_err());
    assert!(page.order(0, 0, Some(3)).is_err());
    assert!(page.option_id(0, 3, 0).is_err());
    let count = page.options(0, 0).unwrap().count();
    assert!(page.option_id(0, 0, count).is_err());
}

#[test]
#[ignore = "requires locally cooked Strategy masks and character names"]
fn borrowed_strategy_page_covers_all_nine_character_masks_and_names() {
    let data = common::menu();
    data.validate().unwrap();
    let mut party = Party::new(&common::session(), Default::default()).unwrap();
    for member in 0..9 {
        party.formation = vec![party.members[member].character.clone()];
        for group in 0..3 {
            let page = StrategyPage {
                party: &party,
                data: &data,
                draft_name: "",
            };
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
            assert_eq!(
                page.options(0, group).unwrap().collect::<Vec<_>>(),
                expected
            );
            assert_eq!(
                page.order(0, group, None).unwrap(),
                party.members[member].strategy[group]
            );
            assert_eq!(
                page.party.members[member].display_name(&data).unwrap(),
                data.initial_names[&party.members[member].character]
            );
        }
        party.members[member].name = Some(format!("Member{member}"));
        assert_eq!(
            party.members[member].display_name(&data).unwrap(),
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
    let (session, mut data, mut party) = menu_fixture::fixture();
    party.members[0].strategy = [0; 3];
    let mut menu = field_menu(Page::Strategy, session.clone(), data.clone(), party);
    press(&mut menu, [Accept, Accept, Down, Cancel]);
    assert_eq!(menu.party().members[0].strategy, [0; 3]);
    press(&mut menu, [Accept, Down, Accept, Cancel]);
    assert_eq!(menu.party().members[0].strategy[0], 1);
    press(
        &mut menu,
        [Ring, Right, Accept, Accept, Accept, Down, Down, Accept],
    );
    let party = menu.party();
    assert_eq!(
        party.strategy_presets.as_ref().unwrap()[1].members[&party.members[0].character][0],
        2
    );
    assert_eq!(party.members[0].strategy[0], 1);
    press(
        &mut menu,
        [Cancel, Cancel, Ring, Accept, Cancel, Up, Accept],
    );
    let edited = menu.drafts().strategy_name.clone();
    assert_eq!(edited, "Aecond");
    let mut party = menu.party().clone();
    // An explicitly saved name stays fixed when the language changes.
    let pinned = party.preset_name(&data, 0, None).unwrap().into_owned();
    party.preset_mut(&data.strategy, 0).name = Some(pinned.clone());
    let saved: Party = serde_json::from_slice(&serde_json::to_vec(&party).unwrap()).unwrap();
    assert_eq!(saved.strategy_presets, party.strategy_presets);
    data.presentation.strategy.as_mut().unwrap().presets =
        Some(["Attaque", "Défense", "Soutien"].map(String::from));
    let mut expected = data.strategy_presets().unwrap();
    let mut restored = field_menu(Page::Strategy, session, data, saved);
    assert_eq!(
        restored.strategy_presets().unwrap().map(|p| p.name),
        [pinned.as_str(), &edited, "Soutien"]
    );
    press(&mut restored, [Ring, Right, Button::Menu]);
    expected[0].name = pinned;
    assert_eq!(restored.strategy_presets().unwrap(), expected);
    assert!(
        restored.party().strategy_presets.as_ref().unwrap()[1]
            .name
            .is_none()
    );
    assert_eq!(restored.party().members[0].strategy[0], 1);
}

#[test]
fn equipment_pages_through_reserves_and_accepts_edits_during_transitions() {
    let (session, data, mut party) = fixture();
    let spare = menu_fixture::item(2);
    party.change_item(&session, &spare, 1).unwrap();
    let mut menu = field_menu(Page::Equip, session, data, party);
    menu.character = 3;
    menu.begin_opening();
    press(
        &mut menu,
        [
            NextPage,
            NextPage,
            NextPage,
            NextPage,
            NextPage,
            PreviousPage,
        ],
    );
    assert_eq!(menu.character, 7);
    let member = menu.member_index();
    assert_ne!(
        menu.party().members[member].equipment[0],
        Some(spare.clone())
    );
    press(&mut menu, [Accept, Accept]);
    assert_eq!(menu.party().members[member].equipment[0], Some(spare));
    let committed = serde_json::to_value(menu.party()).unwrap();
    press(&mut menu, [Cancel, Cancel]);
    for _ in 0..20 {
        menu.step(Default::default());
    }
    assert_eq!(menu.page(), Page::Main);
    assert_eq!(serde_json::to_value(menu.party()).unwrap(), committed);
}

#[test]
fn rename_rejects_empty_names_restores_original_and_cancels_without_saving() {
    let (session, mut data, party) = menu_fixture::fixture();
    let captions = data.presentation.strategy.as_mut().unwrap();
    captions.presets.as_mut().unwrap()[0] = "Economie".into();
    let mut menu = field_menu(Page::Strategy, session, data, party);
    press(&mut menu, [Ring, Ring, Cancel, Up, Up]);
    press(&mut menu, [Accept; 8]);
    assert!(menu.drafts().strategy_name.is_empty());
    assert_eq!(press(&mut menu, [Down, Accept]), Some(4));
    press(&mut menu, [Down, Down, Accept]);
    assert_eq!(menu.drafts().strategy_name, "Economie");
    press(&mut menu, [Cancel, Accept]);
    assert!(menu.party().strategy_presets.is_none());
    // Saving an unchanged default should also leave the name unpinned.
    press(&mut menu, [Ring, Cancel, Up, Accept]);
    assert!(menu.party().strategy_presets.is_none());
}

#[test]
fn field_strategy_uses_existing_page_repeats_without_changing_rename_axis_meaning() {
    let (session, data, party) = fixture();
    let mut field = field_menu(Page::Strategy, session, data, party);
    let page_down = FieldInput {
        scroll_direction: -1,
        ..Default::default()
    };
    assert_eq!(field.step(page_down), Some(38));
    assert_eq!(field.ui.get("menu::strategy_state::view.character", -1), 4);
    assert_eq!(
        field.step(page_down),
        None,
        "held axis repeated prematurely"
    );
    field.step(Default::default());
    press(&mut field, [Ring, Ring, NextPage, NextPage]);
    assert_eq!(field.step(page_down), None);
    assert_eq!(
        field.ui.get("menu::strategy_state::view.position", -1),
        2,
        "vertical C-stick became a horizontal rename command"
    );
    for (position_pressed, position) in [([true, false], 1), ([false, true], 2)] {
        field.step(FieldInput {
            position_pressed,
            ..Default::default()
        });
        assert_eq!(
            field.ui.get("menu::strategy_state::view.position", -1),
            position
        );
    }
}
