//! The Unison loadout is independent of physical inputs and regular arte shortcuts.
use super::*;
use menu_fixture::press;
use resonance_content::input::{AxisDirection, InputChord, PhysicalInput, StandardAction};
use resonance_events::input::Button::{Accept, Cancel, Down, Ring};
use resonance_game::menu::{Menu, unison};

fn field_menu(slot: i32) -> Menu {
    let (session, party) = menu_fixture::fixture();
    let mut menu = menu_fixture::field_menu(Page::Unison, session, party);
    let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
    menu_fixture::set_story(progress, unison::UNLOCK_STORY);
    menu.ui.retain("menu::unison_state::slot", slot);
    menu.prime_page().unwrap();
    menu
}

#[test]
fn selecting_unison_changes_only_the_independent_loadout() {
    let mut menu = field_menu(0);
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    let shortcuts = [1, 2, 3, 4].map(|id| Some(menu_fixture::arte(id)));
    party.members[0].set_active_shortcuts(shortcuts.clone());
    party
        .assign_arte_binding(
            0,
            menu_fixture::arte(1),
            InputChord(vec![PhysicalInput::Key("F11".into())]),
        )
        .unwrap();
    let bindings = party.members[0].training.arte_bindings.clone();
    assert_eq!(bindings.len(), 5);
    let map = party.settings.preferences.keymap.clone();
    // The fixture's first two eligible artes are 2 and 3.
    let chosen = menu_fixture::arte(3);
    press(&mut menu, [Accept, Down, Accept]);
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    assert_eq!(party.members[0].training.unison_arte, Some(chosen.clone()));
    assert_eq!(party.members[0].active_shortcuts(), shortcuts);
    assert_eq!(party.members[0].training.arte_bindings, bindings);
    assert_eq!(party.settings.preferences.keymap, map);
    party.settings.preferences.keymap.assign(
        StandardAction::Confirm,
        PhysicalInput::Axis(AxisDirection::RightDown),
    );
    party.members[0].training.arte_bindings.clear();
    resonance_content::observe!("Unison independence";
        party.members[0].active_shortcuts() => [None, None, None, None];
        menu.party().members[0].active_unison_arte() => Some(&chosen);
    );
    let saved: resonance_events::party::Party =
        serde_json::from_slice(&serde_json::to_vec(menu.party()).unwrap()).unwrap();
    assert_eq!(saved.members[0].training.unison_arte, Some(chosen));
    press(&mut menu, [Accept, Down, Cancel]);
    assert_eq!(
        menu.party().members[0].training.unison_arte,
        Some(menu_fixture::arte(3))
    );
    press(&mut menu, [Ring]);
    assert_eq!(menu.party().members[0].training.unison_arte, None);
}

#[test]
fn choices_are_learned_unison_eligible_artes_in_catalogue_order() {
    let (session, mut party) = menu_fixture::fixture();
    let data = &session.rules;
    let allowed = &session.characters[&party.members[0].character].allowed_techniques;
    assert_eq!(allowed[1], menu_fixture::arte(1)); // No Unison placement.
    party.members[0].training.techniques.remove(&allowed[2]);
    let expected: Vec<_> = allowed
        .iter()
        .filter(|id| **id != allowed[1] && **id != allowed[2])
        .map(|id| data.arte_ui_handle(id).unwrap())
        .collect();
    let page = Roster::formation(&party, &session, false);
    assert_eq!(page.unison_artes(0).collect::<Vec<_>>(), expected);
    for id in &allowed[1..3] {
        assert!(party.assign_unison_arte(data, 0, Some(id.clone())).is_err());
    }
    assert_eq!(party.members[0].training.unison_arte, None);
}

#[test]
fn a_reassigned_guard_is_excluded_from_defaults_saved_choices_and_edits() {
    let (mut session, _) = menu_fixture::fixture();
    let data = menu_fixture::rules_mut(&mut session);
    let guard = menu_fixture::arte(2);
    data.special_guards
        .insert(menu_fixture::character(1), guard.clone());
    let data = &session.rules;
    let mut party = resonance_events::party::Party::new(&session, Default::default()).unwrap();
    assert_eq!(
        party.members[0].training.unison_arte,
        Some(menu_fixture::arte(3))
    );
    party.members[0].training.unison_arte = Some(guard.clone());
    assert!(party.members[0].active_unison_arte().is_none());
    let page = Roster::formation(&party, &session, false);
    let guard_id = data.arte_ui_handle(&guard).unwrap();
    assert!(!page.unison_artes(0).any(|id| id == guard_id));
    assert!(party.assign_unison_arte(data, 0, Some(guard)).is_err());
}

#[test]
fn opening_resets_stale_slots_and_leaving_selects_the_shared_character() {
    let mut menu = field_menu(4);
    assert_eq!(menu.roster().unison_count(), 4);
    press(&mut menu, [Down, Cancel]);
    assert_eq!(menu.page(), Page::Main);
    assert_eq!(menu.character, 1);
    assert_eq!(menu.ui.retained().get("menu::unison_state::slot", -1), 1);
}

#[test]
fn empty_choices_and_cancellation_do_not_read_missing_arte_text() {
    let mut menu = field_menu(0);
    press(&mut menu, [Accept]);
    menu_fixture::menu_rules_mut(&mut menu).techniques = Default::default();
    resonance_content::observe!("empty Unison slot";
        menu.step(Default::default()) => None;
        press(&mut menu, [Accept]) => Some(ServiceCue::Error.raw());
        press(&mut menu, [Cancel, Accept]) => Some(ServiceCue::Error.raw());
    );
    press(&mut menu, [Cancel]);
    assert_eq!(menu.page(), Page::Main);
}
