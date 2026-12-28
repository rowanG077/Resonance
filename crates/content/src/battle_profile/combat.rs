//! Party combat rules applied before equipment and EX skills.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct Combat {
    /// Base number of normal attacks, before extra hits from EX skills.
    #[serde(skip_serializing_if = "ordinary_combo")]
    pub normal_combo_limit: u8,
    /// At this many preceding normal links, chaining into an arte requires Super Blast.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arte_chain_limit: Option<u8>,
    /// Use the shorter reach of normal attacks when wielding a dagger.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dagger_reach: bool,
    /// Allow automatic control to store offensive spells when Spell Charge is equipped.
    #[serde(skip_serializing_if = "crate::defaults::is_enabled")]
    pub automatic_spell_charge: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub weapon_attachment: WeaponAttachment,
}

fn ordinary_combo(value: &u8) -> bool {
    *value == Combat::default().normal_combo_limit
}

impl Default for Combat {
    fn default() -> Self {
        Self {
            normal_combo_limit: 3,
            arte_chain_limit: None,
            dagger_reach: false,
            automatic_spell_charge: true,
            weapon_attachment: WeaponAttachment::ByPart,
        }
    }
}

impl Combat {
    pub fn validate(self) -> Result<()> {
        ensure!(self.normal_combo_limit > 0, "empty normal combo");
        ensure!(self.arte_chain_limit != Some(0), "empty arte chain");
        Ok(())
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WeaponAttachment {
    /// Each model part uses the matching attachment slot.
    #[default]
    ByPart,
    /// Slots 0 and 1 use the first card, slots 2 and 3 use the second.
    PairedCards,
    /// Follow the owner's motion bank and draw a string through the first ten bones.
    LinkedString { motion_offset: u16 },
}

#[test]
fn sparse_combat_overrides_preserve_defaults_and_reject_empty_chains() -> Result<()> {
    let default: Combat = serde_json::from_str("{}")?;
    assert_eq!(serde_json::to_string(&default)?, "{}");
    assert_eq!(default.normal_combo_limit, 3);
    assert!(default.automatic_spell_charge);
    let edited = serde_json::json!({
        "automatic_spell_charge": false,
        "weapon_attachment": {"linked_string": {"motion_offset": 60}}
    });
    let combat: Combat = serde_json::from_value(edited.clone())?;
    combat.validate()?;
    assert_eq!(serde_json::to_value(combat)?, edited);
    assert!(
        Combat {
            normal_combo_limit: 0,
            ..combat
        }
        .validate()
        .is_err()
    );
    assert!(
        Combat {
            arte_chain_limit: Some(0),
            ..combat
        }
        .validate()
        .is_err()
    );
    Ok(())
}
