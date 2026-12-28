//! Text selection is independent of the spoken dialogue catalogue.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    English,
    French,
    Spanish,
    German,
    Italian,
}

impl Language {
    pub const ALL: [Self; 5] = [
        Self::English,
        Self::French,
        Self::Spanish,
        Self::German,
        Self::Italian,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::English => "english",
            Self::French => "french",
            Self::Spanish => "spanish",
            Self::German => "german",
            Self::Italian => "italian",
        }
    }

    /// Shown in the language itself so the user can always find it.
    pub fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::French => "Français",
            Self::Spanish => "Español",
            Self::German => "Deutsch",
            Self::Italian => "Italiano",
        }
    }

    /// One-based index in the game's text tables.
    pub fn slot(self) -> u32 {
        self as u32 + 1
    }
}

pub use symphonia_script_compiler::MESSAGE_MARKER;

pub fn path(language: Language, logical: &str) -> String {
    format!("localization/{}/{logical}", language.name())
}

/// A preference stores the ID. A mod may change its menu label without
/// invalidating the player's choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextLanguage {
    pub id: String,
    pub label: String,
}

impl From<Language> for TextLanguage {
    fn from(language: Language) -> Self {
        Self {
            id: language.name().into(),
            label: language.label().into(),
        }
    }
}

pub fn english() -> String {
    Language::English.name().into()
}

pub fn is_english(id: &str) -> bool {
    id == Language::English.name()
}

/// Whether a logical asset path follows the audio language setting.
pub fn audio_resource(path: &str) -> bool {
    use crate::field_audio::document::{EFFECTS, MUSIC, SPEECH};
    path.starts_with("audio/")
        || matches!(path, EFFECTS | MUSIC | SPEECH)
        || path.ends_with(".flac")
}

pub fn valid_id(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
}

/// Sparse replacements for a localization document, keyed by JSON Pointer.
pub fn difference(base: &Value, translated: &Value) -> BTreeMap<String, Value> {
    let mut changes = BTreeMap::new();
    collect_changes(base, translated, "", &mut changes);
    changes
}

// JSON Pointer addresses are relative to the base document. Replacing
// variable-length collections as a unit also handles translated line wraps.
fn collect_changes(
    base: &Value,
    translated: &Value,
    pointer: &str,
    changes: &mut BTreeMap<String, Value>,
) {
    match (base, translated) {
        (Value::Object(a), Value::Object(b))
            if a.len() == b.len() && a.keys().all(|k| b.contains_key(k)) =>
        {
            for (key, value) in b {
                let segment = key.replace('~', "~0").replace('/', "~1");
                collect_changes(&a[key], value, &format!("{pointer}/{segment}"), changes);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (index, (old, new)) in a.iter().zip(b).enumerate() {
                collect_changes(old, new, &format!("{pointer}/{index}"), changes);
            }
        }
        _ if base != translated => {
            changes.insert(pointer.to_owned(), translated.clone());
        }
        _ => {}
    }
}
