//! Item rules, media and captions owned by their resource directory.
use crate::{
    diagnostics::Diagnostics,
    menu_data::{self, EquipmentProperties, Item, ItemText, ItemUse},
    session::ItemDefinition,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
mod format;
pub use format::*;
mod descriptions;
pub use descriptions::{Description, SuppressingDescription};
pub type DescriptionKey = crate::resources::Key<Description>;
impl crate::resources::Resource for Description {
    const FAMILY: &'static str = "equipment-description";
    const ROOT: &'static str = "equipment-descriptions";
    const ENTRY: &'static str = "description.jsonc";
}

pub type Key = crate::resources::Key<Entry>;
impl crate::resources::Resource for Entry {
    const FAMILY: &'static str = "item";
    const ROOT: &'static str = "items";
    const ENTRY: &'static str = "item.jsonc";
    fn validate(&self) -> Result<()> {
        if let Characters::Named(owners) = &self.characters {
            ensure!(
                owners
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    == owners.len(),
                "duplicate item character eligibility"
            );
        }
        ensure!(
            self.stack_limit
                .is_none_or(|limit| (1..=99).contains(&limit)),
            "invalid item stack limit"
        );
        ensure!(
            self.properties.free_arte_chance <= 100,
            "invalid free arte chance"
        );
        let curve = self.properties.combo_damage;
        ensure!(
            (curve.per_hit == 0) == (curve.limit == 0),
            "combo damage needs both per_hit and limit"
        );
        if let Some(icon) = &self.icon {
            crate::library::validate_path(&icon.image)?;
            ensure!(
                icon.size.iter().all(|size| *size > 0)
                    && icon.rect[2] > 0
                    && icon.rect[3] > 0
                    && icon.rect[0]
                        .checked_add(icon.rect[2])
                        .is_some_and(|right| right <= icon.size[0])
                    && icon.rect[1]
                        .checked_add(icon.rect[3])
                        .is_some_and(|bottom| bottom <= icon.size[1]),
                "invalid item icon"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub category: Category,
    #[serde(default, skip_serializing_if = "Characters::is_empty")]
    pub characters: Characters,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_limit: Option<u8>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub field_usable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub battle_usable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<menu_data::ItemView>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stats: BTreeMap<Statistic, i16>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub properties: EquipmentProperties,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub price: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transforms_to: Option<Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_use: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battle_use: Option<BattlePolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attention: Option<menu_data::ItemAttention>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub meal_recovery_excluded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<crate::battle_model::document::EquipmentKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Icon>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub text: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Icon {
    pub image: String,
    pub rect: [u32; 4],
    pub size: [u32; 2],
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct BattlePolicy {
    #[serde(flatten)]
    pub effect: BattleUse,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub records_gel_use: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub records_potion_use: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BattleUse {
    Recover {
        hp: u8,
        tp: u8,
        #[serde(default)]
        party: bool,
    },
    FullRecovery,
    Revive,
    Cure,
    CureAll,
    AntiMagic,
    Flare,
    Guard,
    Acuity,
    PhysicalAilmentGuard,
    MagicalAilmentGuard,
    PhysicalBarrier {
        persistent: bool,
    },
    MagicalBarrier {
        persistent: bool,
    },
    Quartz {
        element: menu_data::Element,
    },
    Scan,
    AllDivide,
    AllMultiply,
    UnisonGauge,
    OverLimit,
    Hourglass,
    Haste {
        percent: u8,
        duration: u16,
    },
}

impl crate::menu::Captioned for Entry {
    type Caption = ItemText;
    const CAPTION_KIND: &'static str = "item";
    fn text(&self) -> &Value {
        &self.text
    }
}

pub struct Prepared {
    pub menu: menu_data::MenuItems,
    pub inventory: BTreeMap<Key, ItemDefinition>,
    pub(crate) entries: crate::resources::Catalogue<Entry>,
    pub status: menu_data::StatusData,
    descriptions: crate::resources::Catalogue<Description>,
}
pub fn load(files: &crate::prepared::Files) -> Result<Prepared> {
    let order = files
        .library()
        .context("item metadata namespace is unavailable")?
        .native_priorities::<Entry>("bindings/items.jsonc")?;
    let mut result = Prepared {
        menu: menu_data::MenuItems::new(),
        inventory: BTreeMap::new(),
        entries: files.catalogue::<Entry>()?.clone(),
        status: Default::default(),
        descriptions: files.catalogue::<Description>()?.clone(),
    };
    for (key, description) in result.descriptions.iter() {
        let (suppresses, _) = description.parts()?;
        result.status.equipment_effects.insert(
            key.clone(),
            menu_data::EquipmentEffect {
                suppresses: suppresses.to_vec(),
            },
        );
    }
    for (key, entry) in result.entries.iter() {
        let category = entry.category;
        let mut stats = [0; 7];
        for (&stat, &value) in &entry.stats {
            stats[stat as usize] = value;
        }
        result.menu.insert(
            key.clone(),
            Item {
                category,
                native_order: order.get(key).copied(),
                field_usable: entry.field_usable,
                battle_usable: entry.battle_usable,
                view: entry.view,
                equipment_stats: stats,
                properties: entry.properties.clone(),
                price: entry.price,
                transforms_to: entry.transforms_to.clone(),
                field_use: entry.field_use.map(ItemUse::try_from).transpose()?,
                attention: entry.attention,
                meal_recovery_excluded: entry.meal_recovery_excluded,
                battle_use: entry.battle_use,
                icon: entry.icon.clone(),
                model: entry.model.clone(),
            },
        );
        result.inventory.insert(
            key.clone(),
            ItemDefinition {
                equipment_kind: entry.category.equipment_kind(),
                allowed_characters: entry.characters.clone(),
                stack_limit: entry
                    .stack_limit
                    .unwrap_or_else(|| crate::session::item_stack_limit(category)),
            },
        );
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
