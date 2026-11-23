//! Summon schedules use tick zero for arrival and tick one for the first active update.
use crate::sound;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SummonSpell {
    pub title: String,
    pub entry_effect: u16,
    pub entry_sound: sound::Key,
    pub origin: SummonOrigin,
    pub focus_distance: f32,
    pub focus_ticks: u16,
    pub focus_world: bool,
    pub effects: Vec<SummonEmission>,
    pub contacts: Vec<SummonStrike>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voices: Vec<(u16, sound::Key)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sounds: Vec<(u16, sound::Key)>,
    pub blessing: SummonBlessing,
    /// First and last tick on which a party member can enter the blessing.
    pub blessing_ticks: [u16; 2],
    pub blessing_radius: f32,
    pub blessing_flash: [u8; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SummonEmission {
    pub tick: u16,
    /// Artwork in the active scene bank.
    pub member: u16,
    pub point: SummonPoint,
    pub heading: SummonHeading,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SummonStrike {
    pub tick: u16,
    pub projectile: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_variant: Option<u8>,
    pub point: SummonPoint,
    pub heading: SummonHeading,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SummonOrigin {
    World,
    TargetGround {
        height: f32,
        nudge: f32,
        direction_threshold: f32,
    },
    TargetDirection {
        height: f32,
        distance: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum SummonPoint {
    World,
    /// Local offset rotated by the heading captured on arrival.
    Arrival([f32; 3]),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum SummonHeading {
    Captured(f32),
    Caster,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
    symphonia_script::TryMap,
)]
#[serde(rename_all = "snake_case")]
pub enum SummonBlessing<E = u16> {
    Attack(u8),
    Defense(u8),
    Accuracy(u8),
    Magic(u8),
    AttackDefense { attack: u8, defense: u8 },
    Speed,
    PhysicalProtection,
    MagicalProtection,
    Heal { percent: u8, effect: E },
}
