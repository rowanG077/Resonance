//! Actual named arte rules; runtime handles belong only to encounter preparation.
use super::{Catalogue, Definition};
use crate::menu_data::{MenuTechniques, NamedText, Technique, TechniqueUse};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
pub type Key = crate::resources::Key<Entry>;
impl crate::resources::Resource for Entry {
    const FAMILY: &'static str = "arte";
    const ROOT: &'static str = "battle/artes";
    const ENTRY: &'static str = "arte.jsonc";
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub action: crate::action::Key,
    pub rules: Definition,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub menu: Menu,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub text: Value,
}
#[derive(
    Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct Menu {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tp_percent: bool,
    /// Selects the optional technique-menu marker sprite; zero means no marker.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub rank: u8,
    /// Event-only menu entries remain hidden until acquired.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub event_only: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub forget_with: Vec<Key>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_use: Option<TechniqueUse>,
    #[serde(default)]
    pub elemental: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elemental_base: Option<Key>,
}

impl crate::menu::Captioned for Entry {
    type Caption = NamedText;
    const CAPTION_KIND: &'static str = "arte";
    const NAME_KIND: &'static str = "technique";
    fn text(&self) -> &Value {
        &self.text
    }
}

pub struct Prepared {
    pub catalogue: Catalogue,
    pub menu: MenuTechniques,
}
pub fn load(files: &crate::prepared::Files) -> Result<Prepared> {
    load_namespace(
        files
            .library()
            .context("arte metadata namespace is unavailable")?,
    )
}
pub fn load_namespace(library: &crate::library::Library) -> Result<Prepared> {
    let catalogue = Catalogue::from_library(library)?;
    let mut menu = MenuTechniques::new();
    for (key, entry) in catalogue.entries.iter() {
        let rule = &entry.rules;
        menu.insert(
            key.clone(),
            Technique {
                tp: rule.tp_cost,
                tp_percent: entry.menu.tp_percent,
                unison_usable: rule.capabilities.offensive,
                rank: entry.menu.rank,
                element: rule.element_index(),
                level: rule.required_level,
                route: if entry.menu.event_only {
                    3
                } else {
                    match rule.learning.route {
                        None => 0,
                        Some(super::LearningRoute::Technical) => 1,
                        Some(super::LearningRoute::Strike) => 2,
                    }
                },
                prerequisite: rule.learning.parent.clone(),
                alternatives: entry.menu.forget_with.clone(),
                field_use: entry.menu.field_use,
                elemental: entry.menu.elemental,
            },
        );
    }
    Ok(Prepared { catalogue, menu })
}

impl Catalogue {
    pub fn from_library(library: &crate::library::Library) -> Result<Self> {
        let entries = library.catalogue::<Entry>()?.clone();
        let mut learning = BTreeMap::new();
        for (owner, character) in library.catalogue::<crate::characters::Entry>()?.iter() {
            if character.initial.is_none() {
                continue;
            }
            let sheet = crate::resources::Key::new(owner.as_str())?;
            let sheets = library.catalogue::<crate::characters::Learning>()?;
            let mut rows = Vec::new();
            if let Ok(sheet) = sheets.get(&sheet) {
                rows.extend(sheet);
                rows.sort_by_key(|(key, entry)| (entry.order, *key));
            }
            learning.insert(
                owner.clone(),
                rows.into_iter()
                    .map(|(_, entry)| entry.arte.clone())
                    .collect(),
            );
        }
        let mut catalogue = Self::new(entries, learning)?;
        catalogue.native_priority = library.native_priorities::<Entry>("bindings/artes.jsonc")?;
        Ok(catalogue)
    }
}
