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
        if let Some(ItemIcon::Image(icon)) = &self.icon {
            crate::library::validate_path(&icon.image)?;
        }
        Ok(())
    }
    fn validate_links(&self, _: &Key, library: &crate::library::Library) -> Result<()> {
        if matches!(self.icon, Some(ItemIcon::Shared(_))) {
            crate::resources::property(r#"$["icon"]"#, self.resolved_icon(library.catalogue()?))?;
        }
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
    pub stats: EquipmentStats,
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
    pub icon: Option<ItemIcon>,
    #[serde(default, skip_serializing_if = "crate::menu::Caption::missing")]
    pub text: crate::menu::Caption<ItemText>,
}

/// Flat bonuses in displayed points. An omitted statistic contributes zero.
#[symphonia_script::asset(sparse, strict, Copy, Default, PartialEq, Eq)]
pub struct EquipmentStats {
    pub slash: i16,
    pub thrust: i16,
    pub defense: i16,
    pub intelligence: i16,
    pub accuracy: i16,
    pub evasion: i16,
    pub luck: i16,
}

impl EquipmentStats {
    /// Equip's parameter sort and automatic equipment use the same comparison.
    pub fn rating(self, slot: usize, thrust: bool) -> i16 {
        if slot != symphonia_constants::EquipmentSlot::Weapon.index() {
            self.defense
        } else if thrust {
            self.thrust
        } else {
            self.slash
        }
    }
}

/// A shared icon follows the referenced item's final image and crop across mods.
#[symphonia_script::asset]
#[serde(untagged)]
pub enum ItemIcon {
    Shared(Key),
    Image(Icon),
}

impl Entry {
    pub(crate) fn resolved_icon<'a>(
        &'a self,
        items: &'a Catalogue<Self>,
    ) -> Result<Option<&'a Icon>> {
        let Some(mut icon) = self.icon.as_ref() else {
            return Ok(None);
        };
        let mut seen = BTreeSet::new();
        loop {
            match icon {
                ItemIcon::Image(image) => return Ok(Some(image)),
                ItemIcon::Shared(key) => {
                    seen.insert(key)
                        .require_with(|| format!("cyclic item icon reference at {key}"))?;
                    icon = items
                        .get(key)?
                        .icon
                        .as_ref()
                        .with_context(|| format!("{key} has no icon"))?;
                }
            }
        }
    }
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
