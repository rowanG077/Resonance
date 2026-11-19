//! Actor weight and guard recovery parameters.
use serde::{Deserialize, Serialize};

pub const PATH: &str = "battle/recoil.jsonc";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Table<C: Ord = crate::characters::Key> {
    pub impulses: Vec<[f32; 2]>,
    pub suppression_distance: f32,
    pub guard_speed: f32,
    pub light_vertical_scale: f32,
    pub heavy_vertical_scale: f32,
    pub guard_recovery: GuardRecovery,
    /// Recovery bonuses for the default saved party strategy, keyed by party character ID.
    pub default_guard_recovery_bonuses: std::collections::BTreeMap<C, u8>,
}

/// Automatic guard chance when a controller returns to idle.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
pub struct GuardRecovery {
    pub base_chance: u8,
    /// Maximum absolute random variation in percentage points.
    pub variation: u8,
    /// Unspecified position, then the six position strategy choices.
    pub position_bonuses: [u8; 7],
}

impl GuardRecovery {
    pub fn bonus(self, position: u8) -> u8 {
        self.position_bonuses
            .get(usize::from(position))
            .copied()
            .unwrap_or(self.position_bonuses[0])
    }
}
