use serde_json::{Value, json};

pub(super) fn snapshot(frame: Option<&super::Frame>) -> Value {
    // Both model books use the same list and preview animation.
    let mut book = super::figurines::snapshot(frame);
    let read = super::view(frame, "book");
    book["variant"] = json!(read("variant"));
    book["listing"] = json!(read("listing") != 0);
    book["list_row"] = json!(read("cursor"));
    book["yaw"] = json!(frame.map_or(330., |_| f32::from_bits(read("yaw") as u32)));
    book["distance"] = json!(frame.map_or(960., |_| f32::from_bits(read("distance") as u32)));
    book
}
