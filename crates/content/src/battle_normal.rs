//! Authored normal attacks, prepared on one elapsed gameplay timeline.
use crate::{
    battle_action::{ActionHit, ActionPose, MeleeContact, WeaponSlot},
    battle_voice::Sound,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub mod document;

/// One continuous shot on the attacker's timeline. The last key ends the shot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct CameraShot {
    pub vertical_fov_degrees: f32,
    pub keys: Vec<CameraKey>,
}

impl CameraShot {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1.0..179.).contains(&self.vertical_fov_degrees),
            "camera_shot.vertical_fov_degrees must be in [1, 179)"
        );
        ensure!(
            self.keys.len() >= 2,
            "camera_shot requires at least two keys"
        );
        ensure!(
            self.keys[0].tick == 0,
            "camera_shot.keys[0].tick must be zero"
        );
        for (i, key) in self.keys.iter().enumerate() {
            ensure!(
                i == 0 || self.keys[i - 1].tick < key.tick,
                "camera_shot.keys[{i}].tick must increase"
            );
            ensure!(
                key.distance.is_finite() && key.distance > 0.,
                "camera_shot.keys[{i}].distance must be positive"
            );
            ensure!(
                key.pitch.abs() < 90.,
                "camera_shot.keys[{i}].pitch must be between -90 and 90 degrees"
            );
            ensure!(
                key.yaw.is_finite() && key.focus_offset.into_iter().all(f32::is_finite),
                "camera_shot.keys[{i}] needs finite yaw and focus_offset"
            );
        }
        Ok(())
    }

    pub fn validate_end(&self, start: u16, end: u16) -> Result<()> {
        ensure!(
            self.keys
                .last()
                .is_some_and(|key| key.tick <= end.saturating_sub(start)),
            "camera_shot starting at tick {start} exceeds the final tick {end}"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct CameraKey {
    /// Gameplay ticks since the camera event.
    pub tick: u16,
    /// Local point following the attacker's root.
    pub focus_offset: [f32; 3],
    pub distance: f32,
    /// Degrees from the side view toward the front of the attacker.
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Attack {
    pub duration: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_at: Option<u16>,
    /// Inclusive input deadline for this attack when earlier than its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combo_input_until: Option<u16>,
    pub recovery: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_pose: Option<ActionPose>,
    pub events: Vec<(u16, Event)>,
}

/// A resident member uses the timeline's hit. A named projectile owns its hit and rebounds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub enum ProjectileRef {
    Resident(u8),
    Named(crate::action::ProjectileKey),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(
    rename_all = "snake_case",
    bound(
        serialize = "H: Serialize, E: Serialize, S: Serialize, V: Serialize, P: Serialize, F: Serialize, M: crate::battle_motion::Label",
        deserialize = "H: Deserialize<'de>, E: Deserialize<'de>, S: Deserialize<'de>, V: Deserialize<'de>, P: Deserialize<'de>, F: Deserialize<'de>, M: crate::battle_motion::Label"
    )
)]
#[derive(symphonia_script::TryMap)]
pub enum Event<
    H = ActionHit,
    E = u16,
    S = u16,
    V = Sound,
    P = ProjectileRef,
    F = crate::battle_martial::ProjectileFeedback,
    M = u16,
> {
    Effect(E),
    Pose(ActionPose<M>),
    AnimationRate(f32),
    Contact(MeleeContact<H>),
    /// Release a shared projectile.
    Projectile {
        member: P,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hit: Option<H>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feedback: Option<F>,
    },
    /// A callback-owned launch normalized to the same projectile recipe as the
    /// resident table. Bank two refers to this technique's stored skill artwork.
    EmitProjectile {
        definition: Box<crate::battle_projectile::Projectile>,
        hit: H,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feedback: Option<F>,
    },
    /// Recover living allies within horizontal range, excluding the action owner.
    HealOtherAllies {
        radius: f32,
        percent: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tint: Option<[u8; 3]>,
    },
    Throw {
        slot: WeaponSlot,
        flight: WeaponFlight,
        radius: f32,
        hit: H,
    },
    Forward(f32),
    Vertical(f32),
    Gravity(f32),
    Turn(f32),
    /// Cross to the far side of the target over a finite, eased movement.
    TraverseTarget {
        duration: u16,
        clearance: f32,
        /// Maximum planar travel, including the clearance beyond the target.
        max_distance: f32,
    },
    /// Suppress hit reactions for this many updates; zero clears the protection.
    ReactionArmor(u16),
    TransitionProtection(u16),
    /// Reserve new action admissions while existing combat work continues.
    ActionScene {
        party_protection: u16,
    },
    /// Restore a percentage of maximum HP on this frame.
    HealSelf(u8),
    DefenseUp(i16),
    SecondaryWind {
        enabled: bool,
        duration: u16,
    },
    CameraShot(CameraShot),
    CameraDistance {
        distance: f32,
        duration: u16,
        /// Local point on the attacker, sampled once when the shot starts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focus_offset: Option<[f32; 3]>,
    },
    PassThrough(bool),
    Braking(f32),
    WeaponVisibility {
        slot: WeaponSlot,
        visible: bool,
    },
    /// Restore the original carried appearance when this action ends or is interrupted.
    ActionWeaponVisibility {
        slot: WeaponSlot,
        visible: bool,
    },
    Trail {
        slot: WeaponSlot,
        duration: u16,
    },
    Sound {
        cue: S,
        priority: u8,
    },
    Voice(Option<V>),
    WeightedVoice(crate::battle_voice::Choice<V>),
    /// Choose a take when the event fires. Repeated entries give a take
    /// more weight. A condition distinguishes an automatic elemental
    /// change from a direct request for the same technique.
    VoiceChoice {
        options: Vec<V>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        elemental_change: Option<bool>,
        /// A shorter take for a call held behind a previous line.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        short_if_delayed: Option<V>,
    },
}

impl<H, E, S, V, P, F, M> Event<H, E, S, V, P, F, M> {
    pub fn sound(cue: S) -> Self {
        Self::Sound { cue, priority: 1 }
    }

    #[expect(
        clippy::type_complexity,
        reason = "Only the motion type changes across the seven event parameters."
    )]
    pub fn try_map_motion<N, Error>(
        self,
        bind: impl FnMut(M) -> Result<N, Error>,
    ) -> Result<Event<H, E, S, V, P, F, N>, Error> {
        self.try_map(Ok, Ok, Ok, Ok, Ok, Ok, bind)
    }

    pub(crate) fn hit(&self) -> Option<&H> {
        match self {
            Self::Contact(contact) => Some(&contact.hit),
            Self::Projectile { hit, .. } => hit.as_ref(),
            Self::EmitProjectile { hit, .. } => Some(hit),
            Self::Throw { hit, .. } => Some(hit),
            _ => None,
        }
    }
}

impl<S, V> Event<ActionHit, u16, S, V> {
    pub(crate) fn uses_skill_projectile_effect(&self) -> bool {
        let Self::EmitProjectile { definition, .. } = self else {
            return false;
        };
        let row = &definition.bindings;
        [row.birth_effect, row.trail_effect, row.ground_effect]
            .iter()
            .any(|effect| effect.bank == 2 && effect.member != 0)
    }

    pub(crate) fn feedback_sounds(&self) -> impl Iterator<Item = Sound> {
        let contact = self.hit().and_then(|hit| hit.sound).map(Sound::Cue);
        let projectile = match self {
            Self::Projectile {
                feedback: Some(feedback),
                ..
            }
            | Self::EmitProjectile {
                feedback: Some(feedback),
                ..
            } if feedback.sound != 0 => Some(Sound::Cue(feedback.sound)),
            _ => None,
        };
        contact.into_iter().chain(projectile)
    }
}

impl Event {
    /// Timeline audio and explicit contact/projectile feedback share one owner.
    pub fn sounds(&self) -> impl Iterator<Item = Sound> {
        let direct = match self {
            Self::Sound { cue: id, .. } => Some(Sound::Cue(*id)),
            Self::Voice(sound) => *sound,
            _ => None,
        };
        let (choices, short): (&[Sound], _) = match self {
            Self::VoiceChoice {
                options,
                short_if_delayed,
                ..
            } => (options, *short_if_delayed),
            _ => (&[], None),
        };
        let weighted = match self {
            Self::WeightedVoice(choice) => choice.sounds,
            _ => [None; 2],
        };
        direct
            .into_iter()
            .chain(self.feedback_sounds())
            .chain(weighted.into_iter().flatten())
            .chain(choices.iter().copied())
            .chain(short)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct WeaponFlight {
    pub outbound_ticks: u16,
    pub speed: f32,
    pub return_speed: f32,
    pub direction_y: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_traversal_requires_a_distance() -> anyhow::Result<()> {
        assert!(
            serde_json::from_str::<Event>(r#"{"traverse_target":{"duration":9,"clearance":70.0}}"#)
                .is_err()
        );
        let explicit: Event = serde_json::from_str(
            r#"{"traverse_target":{"duration":9,"clearance":70.0,"max_distance":120.0}}"#,
        )?;
        assert!(matches!(
            explicit,
            Event::TraverseTarget {
                max_distance: 120.,
                ..
            }
        ));
        assert_eq!(
            serde_json::from_value::<Event>(serde_json::to_value(&explicit)?)?,
            explicit
        );
        Ok(())
    }
}
