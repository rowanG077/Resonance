pub(super) fn snapshot(frame: Option<&super::Frame>) -> serde_json::Value {
    let read = super::view(frame, "manual");
    serde_json::json!({
        "page_fade": read("slide.fade"),
        "page_closing": read("slide.closing") != 0,
        "chapter": read("chapter"),
        "topic": read("topic"),
        "paragraph": read("paragraph"),
        "reading": read("reading") != 0,
    })
}
