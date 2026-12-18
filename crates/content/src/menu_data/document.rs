//! Remaining menu owners. Numeric runtime tables are prepared from these names.
use super::*;
use serde_json::Value;
#[cfg(test)]
mod tests;

/// This fixed support document owns menu-wide captions, not gameplay rows.
#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Presentation {
    pub labels: Value,
    pub items: Value,
    pub status: Value,
}
/// Publication names follow captions; genuine variants get a small numbered suffix.
pub fn unique_name<T>(caption: &str, entries: &BTreeMap<String, T>) -> String {
    let base = caption
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if base.is_empty() {
        "untitled".into()
    } else {
        base
    };
    let mut key = base.clone();
    let mut suffix = 2;
    while entries.contains_key(&key) {
        key = format!("{base}-{suffix}");
        suffix += 1;
    }
    key
}
