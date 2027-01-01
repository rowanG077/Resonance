//! Stored-scene benefits may accompany an attack or stand alone.
use super::PatternOrigin;
use crate::battle_conditions::{Buff, Condition, Cure};

#[symphonia_script::asset(kind, strict, Copy, PartialEq)]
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

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq)]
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

#[symphonia_script::asset(sparse(defeat_caster, placement, aid_response), omit_none, strict)]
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
    pub defeat_caster: bool,
    pub recipient: Option<RecipientEffect>,
    pub placement: RecoveryEffectPlacement,
    pub startup_member: Option<u16>,
    pub ring: Option<RecoveryRing>,
    pub aid_response: bool,
    pub flash: Option<[u8; 3]>,
}

#[symphonia_script::asset(kind, strict, omit_none, Copy, PartialEq)]
pub enum RecoveryBenefit {
    /// An inspection binds its common effects before the recipient visit.
    #[serde(skip)]
    Scan {
        location: bool,
    },
    /// The same status scopes and buffs apply to item effects.
    Cure {
        scope: Cure,
    },
    Grant {
        buff: Buff,
    },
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
    ReviveByDistance(DistanceRecovery),
    Stat {
        condition: Condition,
        percent: u8,
        /// Omit for a boost that lasts until removed or battle ends.
        duration: Option<u16>,
    },
    DefenseDown {
        amount: i16,
        chance: u8,
        /// Omit for a penalty that lasts until removed or battle ends.
        duration: Option<u16>,
        tint: [u8; 3],
    },
}

impl From<Cure> for RecoveryBenefit {
    fn from(scope: Cure) -> Self {
        Self::Cure { scope }
    }
}
impl From<Buff> for RecoveryBenefit {
    fn from(buff: Buff) -> Self {
        Self::Grant { buff }
    }
}

impl RecoveryBenefit {
    /// Prepared battle spells and authored releases share these limits.
    pub fn invalid_reason(self) -> Option<&'static str> {
        use Condition::{AttackUp, DefenseUp, LongChant, MagicAttackUp, ShortChant};
        Some(match self {
            Self::Stop { duration: 0 }
            | Self::Grant {
                buff: Buff::Invulnerable { duration: 0 } | Buff::PhysicalBoost { duration: 0, .. },
            }
            | Self::DefenseDown {
                duration: Some(0), ..
            }
            | Self::Stat {
                duration: Some(0), ..
            } => "benefit duration must be positive",
            Self::Grant {
                buff: Buff::PhysicalBoost { percent: 0, .. },
            }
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
#[symphonia_script::asset(strict, Copy, PartialEq)]
pub struct DistanceRecovery {
    pub percent: u8,
    pub distance_step: u16,
    pub threshold: u8,
    pub far_percent: u8,
}

#[symphonia_script::asset(Copy, PartialEq)]
#[serde(tag = "bank", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecipientEffect {
    Scene { member: u16 },
    Techniques { member: u16 },
    Common { member: u16 },
}

#[symphonia_script::asset(strict, Copy, PartialEq)]
pub struct RecoveryRing {
    pub first_member: u16,
    pub first_heading: f32,
    pub heading_step: f32,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq)]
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
