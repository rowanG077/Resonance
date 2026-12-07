//! Actor weight and guard recovery parameters.
use std::collections::BTreeMap;

pub const PATH: &str = "battle/recoil.jsonc";

/// Impulses are indexed by the request byte in a hit. Each pair is
/// [horizontal speed, vertical speed] in battle units per update.
#[symphonia_script::asset(checked, strict, PartialEq)]
pub struct Table {
    pub impulses: Vec<[f32; 2]>,
    pub suppression_distance: f32,
    pub guard_speed: f32,
    pub light_vertical_scale: f32,
    pub heavy_vertical_scale: f32,
    pub guard_recovery: GuardRecovery,
    /// Recovery bonuses for the default saved party strategy, keyed by party character ID.
    pub default_guard_recovery_bonuses: BTreeMap<crate::characters::Key, u8>,
}

impl Table {
    fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            (1..=256).contains(&self.impulses.len()),
            "recoil impulses must cover 1 to 256 consecutive request IDs starting at zero"
        );
        Ok(())
    }

    /// The unspecified strategy uses the character's cooked default if available.
    pub fn guard_recovery_bonus(&self, position: u8, character: &crate::characters::Key) -> u8 {
        if position == 0
            && let Some(&bonus) = self.default_guard_recovery_bonuses.get(character)
        {
            bonus
        } else {
            self.guard_recovery.bonus(position)
        }
    }

    #[cfg(feature = "test-support")]
    pub fn fixture(owner: impl Fn(u8) -> crate::characters::Key) -> Self {
        Self {
            impulses: vec![[0.; 2]; 19],
            suppression_distance: 0.,
            guard_speed: 3.,
            light_vertical_scale: 1.15,
            heavy_vertical_scale: 0.75,
            guard_recovery: GuardRecovery {
                base_chance: 75,
                variation: 4,
                position_bonuses: [0, 0, 5, 25, 10, 10, 10],
            },
            default_guard_recovery_bonuses: [(1, 0), (2, 5), (3, 25), (4, 10)]
                .map(|(id, bonus)| (owner(id), bonus))
                .into(),
        }
    }
}

/// Automatic guard chance when a controller returns to idle.
#[symphonia_script::asset(Copy, PartialEq, Eq, Default)]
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
