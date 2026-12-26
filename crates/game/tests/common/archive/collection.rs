use serde_json::{Value, json};

pub(super) fn snapshot(frame: Option<&super::Frame>) -> Value {
    let read = super::view(frame, "collection");
    let previous = frame.map_or(-1, |_| read("description_previous"));
    json!({
        "page_fade": read("slide.fade"),
        "page_closing": read("slide.closing") != 0,
        "category": read("category"),
        "row": read("row"),
        "first": read("first"),
        "categories": read("categories") != 0,
        "scroll": read("scroll"),
        "description_previous": super::inventory::description(previous),
        "description_fade": read("description_fade"),
        "description_opacity": read("description_opacity"),
    })
}
