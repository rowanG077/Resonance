use resonance_game::menu::{Menu, Page};
use serde_json::json;

pub(super) fn snapshot(m: &Menu) -> serde_json::Value {
    // The historical character picker initialized Tech on the way in.
    // The archive predates script-selected column counts.
    let (entering, read) = super::page_state(m, Page::Tech);
    let yes = read("menu::tech_state::yes", 0) != 0;
    let focus = |value| match value {
        0 => json!("Character"),
        1 => json!("Control"),
        2 => json!("List"),
        3 => json!("BindingError"),
        4 => json!({"ReplaceBinding":{"yes":yes}}),
        5 => json!("Target"),
        6 => json!("CannotForget"),
        7 => json!({"Forget":{"yes":yes}}),
        8 => json!("Shortcuts"),
        9 => json!("AssistCharacter"),
        10 => json!("AssistList"),
        11 => json!({"Closed":{"technique":null}}),
        _ => panic!("unknown Tech focus {value}"),
    };
    use resonance_game::menu::techniques::Recording;
    let (capture, selected, error, pending) = match &m.drafts().arte_binding {
        Recording::Capturing { input, target, .. } => (Some(input), Some(target), None, None),
        Recording::Conflict(old) => (None, None, None, Some(old)),
        Recording::Rejected(reason) => (None, None, Some(reason), None),
        _ => (None, None, None, None),
    };
    json!({
        "character": if entering { m.character as i32 } else { read("menu::tech_state::character", 0) },
        "focus": focus(read("menu::tech_state::focus", 8)),
        "bindings": false,
        "unison": read("menu::tech_state::directions_only", 0) != 0,
        "slot": read("menu::tech_state::slot", 0),
        "row": read("menu::tech_state::row", 0),
        "first": read("menu::tech_state::first", 0),
        "assist": read("menu::tech_state::assist", 0),
        "target": read("menu::tech_state::target", 0),
        "return_to": focus(read("menu::tech_state::return_to", 8)),
        "capture": capture,
        "binding_message": match read("menu::tech_state::message", 0) {
            1 => Some("Assigned"),
            2 => Some("Cleared"),
            _ => None,
        },
        "binding_error": error,
        "binding_technique": selected.map(|s| &s.technique),
        "binding_member": selected.map(|s| &s.character),
        "pending_binding": pending,
    })
}
