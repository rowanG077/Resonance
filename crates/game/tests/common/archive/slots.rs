use resonance_game::menu::Menu;
use serde_json::{Value, json};

pub(super) fn snapshot(m: &Menu) -> Value {
    let get = |key| m.ui.get(key, 0);
    let answer = m.ui.get("menu::slots_state::answer", -1);
    let confirmation = (answer >= 0).then_some(answer == 1);
    let opacity = get("menu::popup_state::opacity");
    let popup = (opacity != 0).then(|| {
        let kind = match get("menu::popup_state::kind") {
            0 => "notice",
            1 => "save",
            2 => "overwrite",
            3 => "load",
            value => panic!("unknown popup kind {value}"),
        };
        let content = if kind == "notice" {
            json!({"notice": m.popup_notice.as_deref()})
        } else {
            json!({"confirmation": {
                "kind": kind, "row": get("menu::popup_state::row"), "yes": get("menu::popup_state::yes") != 0
            }})
        };
        json!({"content": content, "opacity": opacity})
    });
    // The frozen traces for other screens include the inactive browser's
    // initial focus and device number in the retired wire format.
    json!({
        "focus": "Bank",
        "slots": [get("menu::slots_state::row"), 0, get("menu::slots_state::first"), confirmation, m.notice, popup]
    })
}
