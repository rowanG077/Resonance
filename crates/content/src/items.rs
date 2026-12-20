//! Item rules, media and captions owned by their resource directory.
use crate::menu_data::{self, EquipmentProperties, ItemText};
use crate::prelude::*;
use serde_json::Value;
mod format;
pub use format::*;
mod descriptions;
pub use descriptions::{Description, SuppressingDescription};
pub type DescriptionKey = crate::resources::Key<Description>;
impl crate::resources::Resource for Description {
    resource_paths!(
        "equipment-description",
        "equipment-descriptions",
        "description.jsonc"
    );
    fn validate(&self) -> Result<()> {
        (!matches!(self, Self::Text(value) if value.is_object()))
            .require("equipment description object needs text and suppresses")
    }
}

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
    #[serde(default, skip_serializing_if = "crate::menu::Caption::missing")]
    #[asset_schema(as = "Value")]
    pub text: crate::menu::Caption<ItemText>,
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

#[cfg(test)]
mod tests;
