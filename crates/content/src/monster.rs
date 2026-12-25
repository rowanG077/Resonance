//! Named monster records; previews remain metadata until the viewer selects one.
use crate::prelude::*;
use crate::{items, menu_data::Element, model_preview::Key as PreviewKey};
use std::ops::{Deref, DerefMut};
pub const MONSTER_COUNT: usize = 251;
pub const BINDINGS: &str = "bindings/monsters.jsonc";
pub type Key = crate::resources::Key<Monster>;

#[symphonia_script::asset(strict, PartialEq, Eq)]
pub struct ItemDrop {
    pub item: items::Key,
    pub chance: u8,
}

/// Rover can steal Gald even when there is no item to take.
#[symphonia_script::asset(strict, omit_none, Default, PartialEq, Eq)]
pub struct Steal {
    pub item: Option<items::Key>,
    pub chance: u8,
}

/// Additional awards have no fixed Monster Book discovery slot.
pub type BonusDrops = BTreeMap<items::Key, BonusDrop>;
#[symphonia_script::asset(strict, Copy, PartialEq, Eq)]
pub struct BonusDrop {
    pub chance: u8,
    pub count: u8,
    pub modifiers: bool,
}

pub(crate) fn validate_bonus_drops(drops: &BonusDrops) -> Result<()> {
    for (item, drop) in drops {
        (drop.chance <= 100 && drop.count > 0).require_with(|| {
            format!(
                "bonus_drops[{item}] needs chance 0–100 and count 1–255, got {} and {}",
                drop.chance, drop.count
            )
        })?;
    }
    Ok(())
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum Affinity {
    #[default]
    Normal,
    Weak,
    Resistant,
    Absorb,
    Immune,
}

/// The combat table starts with non-elemental damage, followed by Element::ALL.
#[symphonia_script::asset(strict, sparse, array, Copy, Default, PartialEq, Eq)]
pub struct Affinities {
    pub neutral: Affinity,
    pub water: Affinity,
    pub wind: Affinity,
    pub fire: Affinity,
    pub earth: Affinity,
    pub lightning: Affinity,
    pub ice: Affinity,
    pub light: Affinity,
    pub darkness: Affinity,
}

impl Affinities {
    /// The Monster Book only displays elemental icons, in catalogue order.
    pub fn book_elements(self, weakness: bool) -> impl Iterator<Item = Element> {
        let slots: [Affinity; 9] = self.into();
        Element::ALL
            .into_iter()
            .filter(move |&element| match slots[1 + element as usize] {
                Affinity::Normal => false,
                Affinity::Weak => weakness,
                Affinity::Resistant | Affinity::Absorb | Affinity::Immune => !weakness,
            })
    }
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
pub type Records = crate::resources::Catalogue<Monster>;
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
#[symphonia_script::asset(strict, sparse(drops, bonus_drops, steal, affinities))]
pub struct Data {
    /// Display ordinal; native selectors are resolved only through bindings.
    pub number: u16,
    pub name: String,
    pub location: String,
    pub category: String,
    pub unseen_count_group: u8,
    pub statistics: Vec<MonsterStats>,
    /// Each slot has a persistent discovery flag in the Monster Book.
    pub drops: [Option<ItemDrop>; 2],
    pub bonus_drops: BonusDrops,
    pub grade: i16,
    pub steal: Steal,
    pub attack_element: Option<Element>,
    pub affinities: Affinities,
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
        validate_bonus_drops(&self.bonus_drops)?;
        (!self.name.is_empty()
            && (1..=16).contains(&self.statistics.len())
            && self.statistics[0].hp > 0
            && self.drops.iter().flatten().all(|drop| drop.chance <= 100)
            && self.steal.chance <= 100)
            .require("invalid monster record")
    }
}
impl Labels {
    pub fn validate(&self) -> Result<()> {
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
            self.labels
                .contains_key(key)
                .require_with(|| format!("missing monster label {key}"))?;
        }
        Ok(())
    }
    pub fn texts<'a>(&'a self, records: &'a Records) -> impl Iterator<Item = &'a str> {
        self.labels
            .values()
            .chain(
                records
                    .values()
                    .flat_map(|record| [&record.name, &record.location, &record.category]),
            )
            .map(String::as_str)
    }
}
