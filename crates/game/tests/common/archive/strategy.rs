use resonance_game::menu::{Menu, Page};
use serde_json::{Value, json};

pub(super) fn snapshot(m: &Menu) -> Value {
    // The historical page was reset while Main was still sliding out.
    let (entering, state) = super::page_state(m, Page::Strategy);
    let get = |key| state(key, 0);
    let focus = [
        "Character",
        "Setting",
        "Options",
        "Presets",
        "PresetCharacter",
        "PresetSetting",
        "PresetOptions",
        "Rename",
    ][get("menu::strategy_state::view.focus") as usize];
    let previous = state("menu::strategy_state::view.previous", -1);
    json!({
        "page_fade": if entering { 255 } else { get("menu::strategy_state::view.fade") },
        "page_closing": get("menu::strategy_state::view.closing") != 0,
        "focus": focus,
        "character": get("menu::strategy_state::view.character"),
        "group": get("menu::strategy_state::view.group"),
        "option": get("menu::strategy_state::view.option"),
        "preset": get("menu::strategy_state::view.preset"),
        "first": get("menu::strategy_state::view.first"),
        "scroll": get("menu::strategy_state::view.scroll"),
        "preset_opacity": get("menu::strategy_state::view.preset_opacity"),
        "preset_closing": get("menu::strategy_state::view.preset_closing") != 0,
        "rename_opacity": get("menu::strategy_state::view.rename_opacity"),
        "description_previous": (previous >= 0).then(|| [get("menu::strategy_state::view.previous_group"), previous]),
        "description_fade": get("menu::strategy_state::view.description_fade"),
        "description_opacity": get("menu::strategy_state::view.description_opacity"),
        "rename": {
            "mode": get("menu::strategy_state::view.mode"),
            "value": if entering { "" } else { m.drafts().strategy_name.as_str() },
            "position": get("menu::strategy_state::view.position"),
            "column": get("menu::strategy_state::view.column"),
            "row": get("menu::strategy_state::view.row")
        }
    })
}
