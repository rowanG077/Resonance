pub(super) fn snapshot(m: &resonance_game::menu::Menu) -> serde_json::Value {
    serde_json::json!({
        "focus": if m.ui.get("menu::unison_state::listing", 0) == 0 { "Loadout" } else { "List" },
        "character": m.ui.get("menu::unison_state::slot", 0),
        "row": m.ui.get("menu::unison_state::row", 0),
        "first": m.ui.get("menu::unison_state::first", 0),
    })
}
