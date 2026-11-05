//! Named monster records; previews remain metadata until the viewer selects one.
use crate::{items, menu_data::Element, model_preview::Key as PreviewKey};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
};
pub const MONSTER_COUNT: usize = 251;
pub const BINDINGS: &str = "bindings/monsters.jsonc";
pub type Key = crate::resources::Key<Monster>;

/// Additional awards have no fixed Monster Book discovery slot.
pub type BonusDrops = BTreeMap<items::Key, BonusDrop>;
#[symphonia_script::asset(Copy, PartialEq, Eq)]
pub struct BonusDrop {
    pub chance: u8,
    pub count: u8,
    pub modifiers: bool,
}

impl crate::resources::Resource for Monster {
    resource_paths!("monster", "monsters");
    fn validate(&self) -> Result<()> {
        self.data.validate()
    }
}
#[symphonia_script::asset(strict)]
pub struct Labels {
    pub labels: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonsterBook {
    pub records: BTreeMap<Key, Monster>,
    pub labels: BTreeMap<String, String>,
}
#[symphonia_script::asset(strict)]
pub struct Monster<P = PreviewKey> {
    #[serde(flatten)]
    pub data: Data,
    pub preview: P,
}
impl<P> Deref for Monster<P> {
    type Target = Data;
    fn deref(&self) -> &Data {
        &self.data
    }
}
impl<P> DerefMut for Monster<P> {
    fn deref_mut(&mut self) -> &mut Data {
        &mut self.data
    }
}
#[symphonia_script::asset(strict)]
pub struct Data {
    /// Display ordinal; native selectors are resolved only through bindings.
    pub number: u16,
    pub name: String,
    pub location: String,
    pub category: String,
    pub unseen_count_group: u8,
    pub statistics: Vec<MonsterStats>,
    pub drops: [Option<items::Key>; 2],
    pub drop_chances: [u8; 2],
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bonus_drops: BonusDrops,
    pub grade: i16,
    pub steal: Option<items::Key>,
    pub steal_chance: u8,
    pub attack_element: Option<Element>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub affinities: [i8; 9],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weaknesses: Vec<Element>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resistances: Vec<Element>,
}
#[symphonia_script::asset(PartialEq, Eq)]
pub struct MonsterStats {
    pub hp: u32,
    pub tp: u16,
    /// A source value of zero starts the enemy at its maximum HP/TP.
    pub initial_hp: u32,
    pub initial_tp: u16,
    pub attack: u16,
    pub thrust: i16,
    pub defense: u16,
    pub intelligence: i16,
    pub accuracy: i16,
    pub evasion: i16,
    pub luck: u8,
    pub level: u8,
    pub experience: u32,
    pub gald: u32,
}

impl Data {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.is_empty()
                && (1..=16).contains(&self.statistics.len())
                && self.statistics[0].hp > 0
                && self.drop_chances.iter().all(|chance| *chance <= 100)
                && self.steal_chance <= 100,
            "invalid monster record"
        );
        Ok(())
    }
}
impl MonsterBook {
    pub(crate) fn from_labels(labels: &Labels, files: &crate::prepared::Files) -> Result<Self> {
        Ok(Self {
            records: files
                .catalogue::<Monster>()?
                .iter()
                .map(|(key, entry)| (key.clone(), entry.clone()))
                .collect(),
            labels: labels.labels.clone(),
        })
    }
    pub fn validate(&self, _item_count: usize) -> Result<()> {
        for record in self.records.values() {
            record.data.validate()?;
        }
        for key in [
            "title",
            "number",
            "hp",
            "tp",
            "attack",
            "experience",
            "gald",
            "defense",
            "drops",
            "steal",
            "location",
            "attack_element",
            "weak",
            "strong",
            "battle_rank",
            "normal",
            "hard",
            "mania",
            "unknown_stat",
            "unknown_item",
        ] {
            ensure!(self.labels.contains_key(key), "missing monster label {key}");
        }
        Ok(())
    }
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.labels
            .values()
            .chain(
                self.records
                    .values()
                    .flat_map(|record| [&record.name, &record.location, &record.category]),
            )
            .map(String::as_str)
    }
}
pub fn capture(
    snapshot: &mut crate::library::Snapshot,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    crate::model_preview::document::capture_catalogue::<Monster>(
        snapshot,
        crate::menu_data::MONSTER_BOOK_PATH,
        |entry| &entry.preview,
        cancelled,
    )
}
