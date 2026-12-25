/// Name a shared source slot with no maintained FieldModelId.
pub fn shared_name(id: u32) -> String {
    let mut first = 67867;
    for (count, set) in [
        (9, "9-ag"),
        (9, "9-db"),
        (9, "9-hb"),
        (9, "9-lb"),
        (9, "9-og"),
        (9, "9-pb"),
        (25, "25-lb"),
        (25, "25-lg"),
        (25, "25-mb"),
        (25, "25-mg"),
        (25, "25-mi"),
        (25, "25-pg"),
        (25, "25-ly"),
    ] {
        if (first..first + count).contains(&id) {
            return format!("props/tiles/mini-{set}/tile-{:02}", id - first + 1);
        }
        first += count;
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
