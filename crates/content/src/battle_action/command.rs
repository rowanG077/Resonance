//! Resource-free commands have the same operands in authored tracks and in battle.
//! Binding a track only resolves commands that refer to model, hit or scene resources.
use super::{Condition, WeaponSlot};
use crate::battle_normal::CameraShot;
use anyhow::{Result, ensure};
use std::sync::Arc;

/// Contacts can extend a ribbon. Explicit commands and flying weapons set its timer.
#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum WeaponTrailDuration {
    AtLeast(u16),
    Set(u16),
    /// A moving weapon refreshes its trail after the action countdown.
    RefreshAfterCountdown(u16),
}

impl WeaponTrailDuration {
    pub fn apply(self, remaining: u16) -> u16 {
        match self {
            Self::AtLeast(duration) => remaining.max(duration),
            Self::Set(duration) | Self::RefreshAfterCountdown(duration) => duration,
        }
    }

    /// The duration available to draw on an update that consumed the action countdown.
    pub fn after_countdown(self) -> Self {
        match self {
            Self::AtLeast(duration) => Self::AtLeast(duration.saturating_sub(1)),
            Self::Set(duration) => Self::Set(duration.saturating_sub(1)),
            Self::RefreshAfterCountdown(_) => self,
        }
    }
}

#[symphonia_script::asset(snake_case, omit_none, PartialEq)]
pub enum Command {
    /// Defeat the owner without damage. Released projectiles remain independent.
    Defeat {
        rewards: bool,
    },
    Stun,
    /// Pause until an unguarded hit overcomes reaction protection.
    WaitForEffectiveHit {
        deadline: u16,
    },
    /// Update either speed independently, retaining the other component.
    Move {
        forward: Option<f32>,
        vertical: Option<f32>,
    },
    Acceleration(f32),
    Gravity(f32),
    Braking(f32),
    Turn(f32),
    /// Turn movement from its retained action direction and add degrees to facing.
    TurnMotion(f32),
    /// Align facing and action movement with the current target bearing.
    FaceTarget,
    /// Cross to the far side of the target over a finite, eased movement.
    TraverseTarget {
        duration: u16,
        clearance: f32,
        /// Maximum planar travel, including the clearance beyond the target.
        max_distance: f32,
    },
    /// Replace world position without changing velocity.
    SetPosition([i16; 3]),
    /// Start at the target, retreat along its cached bearing, then set height.
    PositionFromTarget {
        height: f32,
        retreat: f32,
    },
    /// Retreat from the current position along the cached target bearing, then set height.
    OffsetPosition {
        height: i16,
        retreat: i16,
    },
    CameraShot(Arc<CameraShot>),
    CameraDistance {
        distance: f32,
        duration: u16,
        /// Local point on the attacker, sampled once when the shot starts.
        focus_offset: Option<[f32; 3]>,
    },
    /// Recover living allies within horizontal range, excluding the action owner.
    HealOtherAllies {
        radius: f32,
        percent: u8,
        tint: Option<[u8; 3]>,
    },
    /// Restore a percentage of maximum HP on this frame.
    HealSelf(u8),
    SecondaryWind {
        enabled: bool,
        duration: u16,
    },
    PassThrough {
        enabled: bool,
        /// Zero lasts until the action ends. Otherwise shared actor updates count down.
        duration: u8,
    },
    /// Suppress hit reactions for this many common updates. Zero clears the protection.
    ReactionArmor(u16),
    TransitionProtection(u16),
    /// Reserve new action admissions while existing combat work continues.
    ActionScene {
        party_protection: u16,
    },
    /// Apply a temporary percentage increase to the owner.
    StatUp {
        condition: Condition,
        amount: i16,
    },
    /// Apply one random condition from each group to every living opponent.
    AfflictOpponents {
        groups: Vec<Vec<Condition>>,
        /// Magnitude for stat changes. Ordinary ailments ignore this.
        value: i8,
        dispel: bool,
    },
    ReleaseCaptured {
        hitstun: u16,
    },
    CapturedVisibility(bool),
    CapturedForward(f32),
    CapturedVertical(f32),
    /// Hold gameplay while the acting model and its activation effects animate.
    BattlePause(u16),
    Trail {
        slot: WeaponSlot,
        duration: WeaponTrailDuration,
    },
    /// Temporary RGB tint, returning to the stage color one unit per update.
    Tint([u8; 3]),
    AnimationRate(f32),
    WeaponVisibility(Vec<(Option<WeaponSlot>, bool)>),
    /// Restore the original carried appearance when this action ends or is interrupted.
    ActionWeaponVisibility(Vec<(Option<WeaponSlot>, bool)>),
}

pub fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.
}

pub fn nonnegative(value: f32) -> bool {
    value.is_finite() && value >= 0.
}

pub fn finite<const N: usize>(point: [f32; N]) -> bool {
    point.into_iter().all(f32::is_finite)
}

impl Command {
    pub const fn forward(speed: f32) -> Self {
        Self::Move {
            forward: Some(speed),
            vertical: None,
        }
    }
    pub const fn vertical(speed: f32) -> Self {
        Self::Move {
            forward: None,
            vertical: Some(speed),
        }
    }
    pub const fn trail(slot: WeaponSlot, duration: u16) -> Self {
        Self::Trail {
            slot,
            duration: WeaponTrailDuration::Set(duration),
        }
    }

    /// Check each operand independently. Track validation checks timing and actor resources.
    pub fn validate(&self) -> Result<()> {
        use Command::*;
        match *self {
            CameraShot(ref shot) => shot.validate()?,
            Move { forward, vertical } => ensure!(
                forward.is_none_or(f32::is_finite) && vertical.is_none_or(f32::is_finite),
                "invalid attack movement"
            ),
            Acceleration(v) | Gravity(v) | Turn(v) | TurnMotion(v) | CapturedForward(v)
            | CapturedVertical(v) => ensure!(v.is_finite(), "invalid attack acceleration"),
            Braking(v) => ensure!(nonnegative(v), "invalid attack braking"),
            TraverseTarget {
                duration,
                clearance,
                max_distance,
            } => ensure!(
                duration > 0 && positive(clearance) && positive(max_distance),
                "invalid target traversal"
            ),
            PositionFromTarget { height, retreat } => {
                ensure!(finite([height, retreat]), "invalid action position offset")
            }
            CameraDistance {
                distance,
                duration,
                focus_offset,
            } => ensure!(
                positive(distance) && duration != 0 && focus_offset.is_none_or(finite),
                "invalid attack camera shot"
            ),
            HealOtherAllies {
                radius, percent, ..
            } => ensure!(
                positive(radius) && (1..=100).contains(&percent),
                "invalid nearby ally recovery"
            ),
            HealSelf(percent) => ensure!(
                (1..=100).contains(&percent),
                "invalid self healing percentage"
            ),
            TransitionProtection(duration) => ensure!(duration > 0, "empty transition protection"),
            StatUp { condition, amount } => {
                use super::Condition::{AttackUp, DefenseUp};
                requirements!("unsupported action stat increase" =>
                    amount >= 0, matches!(condition, AttackUp | DefenseUp)
                );
            }
            AfflictOpponents { ref groups, .. } => ensure!(
                !groups.is_empty() && groups.iter().all(|group| !group.is_empty()),
                "empty opponent affliction choices"
            ),
            BattlePause(duration) => ensure!(duration != 0, "empty battle pause"),
            AnimationRate(rate) => ensure!(
                super::valid_animation_rate(rate),
                "invalid animation_rate {rate}"
            ),
            _ => {}
        }
        Ok(())
    }
}
