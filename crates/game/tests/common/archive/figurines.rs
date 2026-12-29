pub(super) fn snapshot(frame: Option<&super::Frame>) -> serde_json::Value {
    let read = super::view(frame, "book");
    serde_json::json!({
        "row": read("row"),
        "first": read("first"),
        "scroll": read("scroll"),
        "page_fade": read("slide.fade"),
        "page_closing": read("slide.closing") != 0,
        "model_row": read("model_row"),
        "model_opacity": read("opacity"),
        "animation_tick": read("tick"),
        "model_started": read("started") != 0,
    })
}
