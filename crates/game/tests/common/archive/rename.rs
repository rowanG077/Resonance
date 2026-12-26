use resonance_game::menu::{Menu, rename::Rename};

pub(super) fn snapshot(m: &Menu, draft: &Rename) -> serde_json::Value {
    let focus =
        ["Name", "Keyboard", "Commands"][m.ui.get("menu::rename_state::view.focus", 0) as usize];
    serde_json::json!({
        "focus": focus,
        "origin": if m.ui.get("menu::rename_state::view.from_items", 0) != 0 { "Items" } else { "Status" },
        "character": draft.character,
        "value": draft.value,
        "position": m.ui.get("menu::rename_state::view.position", 0),
        "column": m.ui.get("menu::rename_state::view.column", 0),
        "row": m.ui.get("menu::rename_state::view.row", 0),
        "command": m.ui.get("menu::rename_state::view.command", 0),
        "fade": m.ui.get("menu::rename_state::view.fade", 0),
        "closing": m.ui.get("menu::rename_state::view.closing", 0) != 0,
        "pending": m.ui.get("menu::rename_state::view.pending", 0) != 0,
    })
}
