/// Name a shared source slot with no maintained FieldModelId.
pub fn shared_name(id: u32) -> String {
    let mut first = 67867;
    for (count, sets) in [
        (9, &["ag", "db", "hb", "lb", "og", "pb"][..]),
        (25, &["lb", "lg", "mb", "mg", "mi", "pg", "ly"]),
    ] {
        for set in sets {
            if (first..first + count).contains(&id) {
                return format!("props/tiles/mini-{count}-{set}/tile-{:02}", id - first + 1);
            }
            first += count;
        }
    }
    format!("unidentified/model-{id}")
}

/// Standalone selectors are independent of similarly numbered field actors.
pub fn standalone_name(id: u32) -> String {
    match id {
        15..=17 => format!("characters/dogs/variant-{}", id - 14),
        _ => format!("unidentified/standalone-model-{id}"),
    }
}
