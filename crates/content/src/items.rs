//! Item rules, media and captions owned by their resource directory.
use crate::{
    diagnostics::Diagnostics,
    menu_data::{self, EquipmentProperties, ItemText},
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
mod format;
pub use format::*;
mod descriptions;
pub use descriptions::{Description, SuppressingDescription};
resource_paths!(Description as DescriptionKey; "equipment-description", "equipment-descriptions", "description.jsonc");

pub type Key = crate::resources::Key<Entry>;
impl crate::resources::Resource for Entry {
    resource_paths!("item", "items");
    fn validate(&self) -> Result<()> {
        if let Some(icon) = &self.icon {
            crate::library::validate_path(&icon.image)?;
        }
        Ok(())
    }
    fn validate_links(&self, _: &Key, library: &crate::library::Library) -> Result<()> {
        if let Some(form) = &self.properties.battle_form {
            crate::arte::document::validate_profile_skills(library, &form.profile, &form.artes)?;
        }
        Ok(())
    }
}

#[symphonia_script::asset(sparse, strict)]
pub struct Entry {
    #[required]
    pub category: Category,
    #[serde(default, skip_serializing_if = "Characters::is_empty")]
    pub characters: Characters,
    pub stack_limit: Option<u8>,
    pub field_usable: bool,
    pub battle_usable: bool,
    pub view: Option<menu_data::ItemView>,
    /// Slash, thrust, defense, intelligence, accuracy, evasion and luck.
    pub equipment_stats: [i16; 7],
    /// Break inventory sort ties. Defaults to the first matching native binding.
    pub native_order: Option<u32>,
    pub properties: EquipmentProperties,
    pub price: u32,
    pub transforms_to: Option<Key>,
    pub field_use: Option<Action>,
    pub battle_use: Option<BattlePolicy>,
    pub attention: Option<menu_data::ItemAttention>,
    pub meal_recovery_excluded: bool,
    pub model: Option<crate::battle_model::document::EquipmentKey>,
    pub icon: Option<Icon>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub text: Value,
}

#[symphonia_script::asset(strict)]
pub struct Icon {
    #[asset_schema(as = "crate::media::links::ImageFile")]
    pub image: String,
    pub rect: [u32; 4],
    pub size: [u32; 2],
}
#[symphonia_script::asset(sparse, Copy, PartialEq)]
pub struct BattlePolicy {
    #[serde(flatten)]
    pub effect: BattleUse,
    pub records_gel_use: bool,
    pub records_potion_use: bool,
}
#[symphonia_script::asset(kind, strict, Copy, PartialEq)]
pub enum BattleUse {
    Recover {
        hp: u8,
        tp: u8,
        #[serde(default)]
        party: bool,
    },
    FullRecovery,
    Revive,
    Cure {
        scope: crate::battle_conditions::Cure,
    },
    Grant {
        buff: crate::battle_conditions::Buff,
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

impl BattleUse {
    /// Party-wide and field effects use the item user's slot for targeting.
    pub fn targets_user(self) -> bool {
        matches!(
            self,
            Self::Recover { party: true, .. }
                | Self::AllDivide
                | Self::AllMultiply
                | Self::UnisonGauge
                | Self::Hourglass
        )
    }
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
        if entry.properties.battle_form.is_some() {
            requirements!("Narikiri Dolls must be unique: {key}" => entry.stack_limit == Some(1));
        }
        let mut item = entry.clone();
        item.native_order = item.native_order.or_else(|| order.get(key).copied());
        if !item.field_usable {
            item.field_use = None;
        }
        result.menu.insert(key.clone(), item);
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
