//! Start changes item information without editing the selected equipment or party.
#[path = "common/field_menu.rs"]
mod menu_fixture;
use menu_fixture::{field_menu, press};
use resonance_events::input::Button::Start;
use resonance_game::menu::Page;

#[test]
fn item_information_mode_survives_menu_page_changes_and_does_not_toggle_party_stats() {
    let (session, data, party) = menu_fixture::fixture();
    let mut menu = field_menu(Page::Main, session, data, party);
    let before = serde_json::to_value(menu.party()).unwrap();
    for (page, expected) in [
        (Page::Equip, true),
        (Page::Items, false),
        (Page::Collection, true),
        (Page::WorldMap, false),
    ] {
        menu.start_at(page);
        assert_eq!(press(&mut menu, [Start]), Some(1));
        assert_eq!(
            menu.ui.get("menu::item_state::statistics", -1),
            i32::from(expected)
        );
        assert_eq!(
            menu.ui.retained().get("menu::item_state::statistics", -1),
            i32::from(expected),
            "{page:?} must retain the item display mode when the menu closes"
        );
        assert_eq!(menu.ui.get("menu::main_state::statistics", 0), 0);
        assert_eq!(serde_json::to_value(menu.party()).unwrap(), before);
    }
    menu.start_at(Page::Main);
    assert_eq!(press(&mut menu, [Start]), Some(1));
    assert_eq!(menu.ui.get("menu::main_state::statistics", 0), 1);
    assert_eq!(menu.ui.retained().get("menu::main_state::statistics", 0), 0);
    assert_eq!(menu.ui.get("menu::item_state::statistics", -1), 0);
}
