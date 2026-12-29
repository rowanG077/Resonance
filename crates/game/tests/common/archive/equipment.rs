use resonance_game::menu::{Menu, Page};
use serde_json::{Value, json};

pub(super) fn snapshot(m: &Menu) -> Value {
    // The old picker reset the cursor as soon as the wearer was confirmed.
    let (entering, state) = super::page_state(m, Page::Equip);
    let ui = &m.ui;
    let blend = state("menu::equip_state::blend", 255);
    let read = |key| state(key, 0);
    let previous = read("menu::equip_state::previous");
    let focus = if entering {
        1
    } else {
        ui.get("menu::equip_state::focus", -1)
    };
    json!({
        "page_fade": if entering { 255 } else { read("menu::equip_state::fade") },
        "page_closing": read("menu::equip_state::closing") != 0,
        "focus": match focus {
            0 => json!("Character"),
            -1 | 1 => json!("Slots"),
            2 => json!("List"),
            3 | 4 => json!({"Optimal": {"thrust": focus == 4}}),
            _ => panic!("unknown equipment focus {focus}"),
        },
        "slot": read("menu::equip_state::slot"),
        "row": read("menu::equip_state::row"),
        "first": read("menu::equip_state::first"),
        "scroll": read("menu::equip_state::scroll"),
        "by_parameter": ui.get("menu::equip_state::parameter", 0) != 0,
        // The archived page copied this preference on entry.
        "statistics": focus >= 0 && ui.get("menu::item_state::statistics", 0) != 0,
        "description_previous": (previous != 0).then_some(previous),
        "description_fade": if entering { 240 } else { read("menu::equip_state::caption") },
        "description_opacity": blend,
    })
}
