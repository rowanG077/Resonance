use resonance_game::menu::{Menu, Page};
use serde_json::{Value, json};

pub(super) fn description(value: i32) -> Value {
    match value {
        -1 => json!("None"),
        ..=-2 => json!({"Category": -2 - value}),
        id => json!({"Item": id}),
    }
}

fn notice(m: &Menu) -> Option<String> {
    let kind = m.ui.get("menu::items_state::notice", 0);
    if kind == 0 {
        return None;
    }
    let data = &m.resources.as_ref().unwrap().data;
    let key = [
        "",
        "discarded",
        "transformed",
        "transform_empty",
        "transform_full",
        "holy_aura",
        "dark_aura",
    ][kind as usize];
    let label = data.label(key).unwrap();
    if matches!(kind, 1 | 2) {
        let item = m.ui.get("menu::items_state::notice_item", -1);
        Some(label.replace("%s", &data.item_ui_text(item as u16).unwrap().name))
    } else {
        Some(label.to_owned())
    }
}

pub(super) fn snapshot(m: &Menu) -> Value {
    let ui = &m.ui;
    // Main used to reset the opening pose before its closing transition.
    let (entering, read) = super::page_state(m, Page::Items);
    let initial = |key, default| if entering { default } else { ui.get(key, 0) };
    let focus = match read("menu::items_state::focus", 1) {
        0 => "Categories".to_owned(),
        1 => "List".to_owned(),
        2 => "Target".to_owned(),
        3 => format!("Transform({})", ui.get("menu::items_state::bottle", -1)),
        4 => "Discard(false)".to_owned(),
        5 => "Discard(true)".to_owned(),
        other => panic!("unknown inventory focus {other}"),
    };
    let category = ui.get("menu::items_state::category", 1);
    let mut row = ui.get("menu::items_state::row", 0);
    let mut first = ui.get("menu::items_state::first", 0);
    if entering {
        let count = m.inventory_items(category as usize, false).len();
        row = row.min(count.saturating_sub(1) as i32);
        let line = row / 2 * 2;
        first = first.clamp(line - 16, line);
    }
    let result = ui.get("menu::items_state::result", -1);
    let previous = read("menu::items_state::description_previous", -1);
    json!({
        "focus": focus,
        "inventory": [
            initial("menu::items_state::page_fade", 206), initial("menu::items_state::page_closing", 0) != 0,
            category, row, first, initial("menu::items_state::scroll", 0), notice(m),
            {
                "original_row": ui.get("menu::items_state::original_row", 0),
                "original_first": ui.get("menu::items_state::original_first", 0),
                "result": (result > 0).then_some(result),
            },
            description(previous), initial("menu::items_state::description_fade", 240),
            ui.get("menu::items_state::description_opacity", 255)
        ],
        "target": [
            ui.get("menu::items_state::target", 0), ui.get("menu::items_state::target_all", 0) != 0,
            ui.get("menu::items_state::target_equipment", 0) != 0, ui.get("menu::items_state::target_preview", 0),
            ui.get("menu::items_state::target_ticks", 0), initial("menu::items_state::target_opacity", 0),
            initial("menu::items_state::target_closing", 0) != 0
        ],
    })
}
