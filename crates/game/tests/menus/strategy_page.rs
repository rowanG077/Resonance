//! Strategy behavior uses small fixtures; authored masks and names use cooked data.
use super::*;
use menu_fixture::{field_menu, fixture, press};
use resonance_events::input::Button::{
    self, Accept, Cancel, Down, NextPage, PreviousPage, Right, Ring, Up,
};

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
    let title = |order, costume: &str| json!({"character":owner,"order":order,"costume":costume});
    let (base, _) = menu_fixture::library_with(|root| {
        menu_fixture::write(root, &first.entry_path(), &title(20, shared))
    })?;
    let edits = common::temporary_mod()?;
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
    menu_fixture::publish(
        edits.path(),
        json!({
            (format!("{other}/costume.jsonc")):{"character":owner},
            (alias.entry_path()):title(4,shared),
            (last.entry_path()):title(4,other),
        }),
    )?;
    let library = Library::open_paths(base.path(), &[edits.path().into()])?;
    let files = menu_fixture::files(&library)?;
    let session = Arc::new(SessionData::load(&files)?);
    let mut party = Party::new(&session, Default::default())?;
    party.members[0]
        .titles
        .extend([last.clone(), alias.clone()]);
    party.members[0].costume = resonance_content::costumes::Key::new(shared)?;
    let menu = field_menu(Page::Main, session, party);
    let first = Choice::Title(first);
    let last = Choice::Title(last);
    observe!("unlocked costumes";
        menu.status_choices(false).0 => [first.clone(), Choice::Title(alias), last.clone()];
        menu.status_choices(true) => (vec![Choice::Default, first.clone(), last], Some(first));
    );
    Ok(())
}

#[test]
fn strategy_queries_reject_unknown_slots_groups_presets_and_options() {
    let (session, party) = fixture();
    let menu = field_menu(Page::Strategy, session, party);
    let page = menu.roster();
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
    let session = common::session();
    let data = &session.rules;
    data.validate().unwrap();
    let mut party = Party::new(&session, Default::default()).unwrap();
    for member in 0..9 {
        party.formation = vec![party.members[member].character.clone()];
        let owner = &party.members[member];
        for group in 0..3 {
            let page = Roster::formation(&party, &session, false);
            let expected: Vec<_> = data.strategy.groups[group]
                .iter()
                .enumerate()
                .filter_map(|(i, row)| row.contains(&owner.character).then_some(i))
                .collect();
            observe!(format_args!("member {member}, group {group}");
                !expected.is_empty();
                page.options(0, group).unwrap().collect::<Vec<_>>() => expected;
                page.order(0, group, None).unwrap() => owner.strategy[group];
                owner.display_name(data).unwrap() => data.initial_names[&owner.character];
            );
        }
        party.members[member].name = Some(format!("Member{member}"));
        assert_eq!(
            party.members[member].display_name(data).unwrap(),
            format!("Member{member}")
        );
    }
    for group in 0..3 {
        let mask = |member: usize| {
            data.strategy.groups[group]
                .iter()
                .map(|row| row.contains(&party.members[member].character))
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
    let (mut session, mut party) = menu_fixture::fixture();
    party.members[0].strategy = [0; 3];
    let mut menu = field_menu(Page::Strategy, session.clone(), party);
    let owner = menu.party().members[0].character.clone();
    run_steps!(|key| press(&mut menu, [key]);
        [Accept, Accept, Down, Cancel] menu.party().members[0].strategy => [0; 3];
        [Accept, Down, Accept, Cancel] menu.party().members[0].strategy[0] => 1;
        [Ring, Right, Accept, Accept, Accept, Down, Down, Accept]
            menu.party().strategy_presets.as_ref().unwrap()[1].members[&owner][0] => 2;
        [] menu.party().members[0].strategy[0] => 1;
        [Cancel, Cancel, Ring, Accept, Cancel, Up, Accept];
    );
    let edited = menu.drafts().strategy_name.clone();
    assert_eq!(edited, "Aecond");
    let mut party = menu.party().clone();
    // An explicitly saved name stays fixed when the language changes.
    let data = menu_fixture::rules_mut(&mut session);
    let pinned = party.preset_name(data, 0, None).unwrap().into_owned();
    party.preset_mut(&data.strategy, 0).name = Some(pinned.clone());
    let saved: Party = serde_json::from_slice(&serde_json::to_vec(&party).unwrap()).unwrap();
    assert_eq!(saved.strategy_presets, party.strategy_presets);
    data.presentation.strategy.as_mut().unwrap().presets =
        Some(["Attaque", "Défense", "Soutien"].map(String::from));
    let mut expected = data.strategy_presets().unwrap();
    let mut restored = field_menu(Page::Strategy, session, saved);
    assert_eq!(
        restored.strategy_presets().unwrap().map(|p| p.name),
        [pinned.as_str(), &edited, "Soutien"]
    );
    press(&mut restored, [Ring, Right, Button::Menu]);
    expected[0].name = pinned;
    observe!("persistent preset overrides";
        restored.strategy_presets().unwrap() => expected;
        restored.party().strategy_presets.as_ref().unwrap()[1].name.is_none();
        restored.party().members[0].strategy[0] => 1;
    );
}

#[test]
fn equipment_pages_through_reserves_and_accepts_edits_during_transitions() {
    let (session, mut party) = fixture();
    let spare = menu_fixture::item(2);
    party.change_item(&session, &spare, 1).unwrap();
    let mut menu = field_menu(Page::Equip, session, party);
    menu.character = 3;
    menu.begin_opening();
    press(&mut menu, [NextPage; 5]);
    press(&mut menu, [PreviousPage]);
    assert_eq!(menu.character, 7);
    let member = menu.member_index();
    let weapon = |menu: &menu::Menu| menu.party().members[member].equipment[0].clone();
    assert_ne!(weapon(&menu), Some(spare.clone()));
    press(&mut menu, [Accept, Accept]);
    assert_eq!(weapon(&menu), Some(spare));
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
    let (mut session, party) = menu_fixture::fixture();
    let data = menu_fixture::rules_mut(&mut session);
    let captions = data.presentation.strategy.as_mut().unwrap();
    captions.presets.as_mut().unwrap()[0] = "Economie".into();
    let mut menu = field_menu(Page::Strategy, session, party);
    press(&mut menu, [Ring, Ring, Cancel, Up, Up]);
    press(&mut menu, [Accept; 8]);
    run_steps!(|key| press(&mut menu, [key]);
        [] menu.drafts().strategy_name.is_empty();
        [Down, Accept => Some(4), Down, Down, Accept] menu.drafts().strategy_name => "Economie";
        [Cancel, Accept] menu.party().strategy_presets.is_none();
        [Ring, Cancel, Up, Accept] menu.party().strategy_presets.is_none(), "unchanged default stays unpinned";
    );
}

#[test]
fn field_strategy_uses_existing_page_repeats_without_changing_rename_axis_meaning() {
    let (session, party) = fixture();
    let mut field = field_menu(Page::Strategy, session, party);
    let page_down = FieldInput {
        scroll_direction: -1,
        ..Default::default()
    };
    let value =
        |m: &menu::Menu, key: &str| m.ui.get(&format!("menu::strategy_state::view.{key}"), -1);
    run_steps!(|input| field.step(input);
        [page_down => Some(38)] value(&field, "character") => 4;
        [page_down => None, FieldInput::default()]; // A held axis cannot repeat yet.
    );
    press(&mut field, [Ring, Ring, NextPage, NextPage]);
    observe!("held rename input";
        field.step(page_down) => None;
        value(&field, "position") => 2, "vertical C-stick became a horizontal rename command";
    );
    for (position_pressed, position) in [([true, false], 1), ([false, true], 2)] {
        field.step(FieldInput {
            position_pressed,
            ..Default::default()
        });
        assert_eq!(value(&field, "position"), position);
    }
}
