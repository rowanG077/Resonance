use super::{Frame, Menu, Page};

pub(super) fn snapshot(m: &Menu, frame: Option<&Frame>) -> serde_json::Value {
    let read = super::view(frame, "synopsis");
    // The historical trace resets the reader when the Main command is
    // accepted, before the journal has received its first layout pass.
    let entering = m.entering_page() == Some(Page::Synopsis);
    let reader = |key| if entering { 0 } else { read(key) };
    // The final fade step immediately returns to Main without another layout.
    let closed = frame.is_some() && m.page() != Page::Synopsis;
    serde_json::json!({
        "page_fade": if entering || closed { 255 } else { read("fade") },
        "page_closing": reader("closing") != 0,
        "row": read("row"),
        "first": read("first"),
        "reading": reader("reading") != 0,
        "line": reader("line"),
        "list_scroll": reader("list_scroll"),
        "text_scroll": reader("text_scroll"),
        "text_opacity": reader("opacity"),
        "text_closing": reader("text_closing") != 0,
    })
}
