use resonance_game::menu::{Menu, Page};

pub(super) fn snapshot(m: &Menu) -> serde_json::Value {
    // The historical character picker recorded the sheet's starting pose
    // before Status received the first layout pass.
    let (entering, state) = super::page_state(m, Page::Status);
    let read = |key| state(key, 0);
    let previous = state("menu::status_state::previous", -1);
    let focus = ["Name", "Title", "Costume"][read("menu::status_state::focus") as usize];
    serde_json::json!({
        "details": read("menu::status_state::details") != 0,
        "focus": focus,
        "row": read("menu::status_state::row"),
        "title_first": read("menu::status_state::first"),
        "page_fade": if entering { 206 } else { read("menu::status_state::fade") },
        "closing": read("menu::status_state::closing") != 0,
        "previous": (previous >= 0).then_some(previous),
        "portrait_fade": if entering { 240 } else { read("menu::status_state::portrait_fade") },
        "title_opacity": read("menu::status_state::title_opacity"),
        "title_closing": read("menu::status_state::title_closing") != 0,
    })
}
