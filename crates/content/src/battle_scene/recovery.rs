//! Stored-scene benefits may accompany an attack or stand alone.
use super::PatternOrigin;
use crate::battle_conditions::Condition;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecoveryTargets {
    Target,
    /// The ally chosen when the spell placed its scene.
    SceneTarget,
    OpponentTarget,
    Caster,
    LivingAllies,
    OtherAllies,
    LivingOpponents,
    OpponentArea {
        radius: f32,
        inclusive: bool,
    },
    Area {
        radius: f32,
        inclusive: bool,
    },
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryEffectPlacement {
    /// Recipient-owned center effect, scaled to the recipient. Group pulses use its heading.
    #[default]
    RecipientCenter,
    /// Recipient-owned root effect, with the recipient's heading and unit scale.
    RecipientRoot,
    /// Caster-owned recipient-center effect, with the caster's heading and unit scale.
    CasterFacingCenter,
    /// Caster-owned recipient-center effect, with the recipient's heading and scale.
    RecipientFacingCenter,
    /// Caster-owned recipient-center effect, with the recipient's heading and unit scale.
    RecipientFacingCenterUnscaled,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Recovery {
    /// Zero is scene initialization. Active callback age zero is tick one.
    pub ticks: Vec<u16>,
    /// Consecutive recipient checks starting at each tick.
    pub duration: u16,
    pub origin: RecoveryOrigin,
    pub targets: RecoveryTargets,
    /// Apply in order to each recipient, sharing one flash and effect.
    pub benefits: Vec<RecoveryBenefit>,
    /// Pay the caster's life once before resolving recipients.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub defeat_caster: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipient: Option<RecipientEffect>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub placement: RecoveryEffectPlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_member: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ring: Option<RecoveryRing>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub aid_response: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flash: Option<[u8; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecoveryBenefit {
    Hp {
        percent: u8,
        #[serde(default = "crate::defaults::enabled")]
        lucky: bool,
    },
    HpByDistance {
        percent: u8,
        distance_step: u16,
        penalty_per_step: u8,
        maximum_penalty: u8,
    },
    Tp {
        amount: u16,
    },
    Stop {
        duration: u16,
    },
    Haste {
        percent: u8,
        updates: u16,
    },
    /// Prevent enemy hit contacts without changing the recipient's action clock.
    Invulnerable {
        duration: u16,
    },
    CureAll,
    Resurrect {
        percent: u8,
    },
    /// Heal living recipients and bring fallen recipients back with the same percentage.
    Restore {
        percent: u8,
    },
    /// Grant one-use protection to a living ally, revive a fallen ally immediately.
    Revive {
        fallen_hp: u8,
    },
    /// Multiplies physical attack and defense after ordinary stat changes.
    PhysicalBoost {
        percent: u8,
        duration: u16,
    },
    ReviveByDistance(DistanceRecovery),
    /// Clear ailments and temporary item boosts while preserving blessings.
    Cleanse,
    Cure {
        magical: bool,
    },
    Barrier {
        magical: bool,
        duration: u16,
    },
    Stat {
        condition: Condition,
        percent: u8,
        /// Omit for a boost that lasts until removed or battle ends.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<u16>,
    },
    DefenseDown {
        amount: i16,
        chance: u8,
        /// Omit for a penalty that lasts until removed or battle ends.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<u16>,
        tint: [u8; 3],
    },
}

impl RecoveryBenefit {
    /// Prepared battle spells and authored releases share these limits.
    pub fn invalid_reason(self) -> Option<&'static str> {
        use Condition::{AttackUp, DefenseUp, LongChant, MagicAttackUp, ShortChant};
        Some(match self {
            Self::Stop { duration: 0 }
            | Self::Invulnerable { duration: 0 }
            | Self::PhysicalBoost { duration: 0, .. }
            | Self::DefenseDown {
                duration: Some(0), ..
            }
            | Self::Stat {
                duration: Some(0), ..
            } => "benefit duration must be positive",
            Self::PhysicalBoost { percent: 0, .. }
            | Self::HpByDistance { percent: 0, .. }
            | Self::Stat { percent: 0, .. } => "benefit percent must be positive",
            Self::ReviveByDistance(DistanceRecovery {
                distance_step: 0, ..
            })
            | Self::HpByDistance {
                distance_step: 0, ..
            } => "distance_step must be positive",
            Self::HpByDistance {
                penalty_per_step: 0,
                ..
            }
            | Self::HpByDistance {
                maximum_penalty: 0, ..
            } => "distance penalties must be positive",
            Self::Resurrect { percent: 101.. } | Self::Revive { fallen_hp: 101.. } => {
                "revival percentage cannot exceed 100"
            }
            Self::Restore { percent: 0 | 101.. } => "restore percent must be in 1..=100",
            Self::Stat { condition, .. }
                if !matches!(
                    condition,
                    AttackUp | DefenseUp | MagicAttackUp | ShortChant | LongChant
                ) =>
            {
                "unsupported stat condition"
            }
            _ => return None,
        })
    }

    pub(crate) fn validate_at(self, path: impl Into<String>) -> anyhow::Result<()> {
        if let Some(reason) = self.invalid_reason() {
            return crate::resources::property(path, Err(anyhow::anyhow!("{reason} ({self:?})")));
        }
        Ok(())
    }
}

/// Subtract one point per full horizontal step. Below the threshold the
/// callback replaces the result with a fixed percentage, even if higher.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct DistanceRecovery {
    pub percent: u8,
    pub distance_step: u16,
    pub threshold: u8,
    pub far_percent: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "bank", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecipientEffect {
    Scene { member: u16 },
    Techniques { member: u16 },
    Common { member: u16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct RecoveryRing {
    pub first_member: u16,
    pub first_heading: f32,
    pub heading_step: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryOrigin {
    Center,
    CasterRoot,
    Ground,
    RecipientCenter,
}

impl Recovery {
    pub fn scene_origin(&self) -> PatternOrigin {
        use RecoveryTargets::{Area, OpponentArea};
        match (self.origin, self.targets) {
            (RecoveryOrigin::Center, _) => PatternOrigin::SceneFixed { position: [0.; 3] },
            (RecoveryOrigin::CasterRoot, _) => PatternOrigin::SceneCasterRoot,
            // Purify places artwork at body height but tests the radius from the feet.
            (RecoveryOrigin::Ground, _)
            | (RecoveryOrigin::RecipientCenter, Area { .. } | OpponentArea { .. }) => {
                PatternOrigin::SceneGround { toward_caster: 0. }
            }
            (RecoveryOrigin::RecipientCenter, _) => {
                PatternOrigin::SceneTarget { minimum_height: 0. }
            }
        }
    }
}
