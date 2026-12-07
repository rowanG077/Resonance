//! Authored normal attacks, prepared on one elapsed gameplay timeline.
#[cfg(test)]
use crate::battle_action::Command as Op;
use crate::{
    battle_action::{ActionHit, ActionPose, Command, MeleeContact, WeaponSlot},
    battle_voice::Sound,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};

pub mod document;

/// One continuous shot on the attacker's timeline. The last key ends the shot.
#[symphonia_script::asset(strict, PartialEq)]
pub struct CameraShot {
    pub vertical_fov_degrees: f32,
    pub keys: Vec<CameraKey>,
}

impl CameraShot {
    pub fn validate(&self) -> Result<()> {
        requirements! {
            "camera_shot.vertical_fov_degrees must be in [1, 179)" =>
                (1.0..179.).contains(&self.vertical_fov_degrees);
            "camera_shot requires at least two keys" => self.keys.len() >= 2;
            "camera_shot.keys[0].tick must be zero" => self.keys[0].tick == 0;
        }
        for (i, key) in self.keys.iter().enumerate() {
            requirements! {
                "camera_shot.keys[{i}].tick must increase" =>
                    i == 0 || self.keys[i - 1].tick < key.tick;
                "camera_shot.keys[{i}].distance must be positive" =>
                    key.distance.is_finite(), key.distance > 0.;
                "camera_shot.keys[{i}].pitch must be between -90 and 90 degrees" =>
                    key.pitch.abs() < 90.;
                "camera_shot.keys[{i}] needs finite yaw and focus_offset" =>
                    key.yaw.is_finite(), key.focus_offset.into_iter().all(f32::is_finite);
            }
        }
        Ok(())
    }

    pub fn validate_end(&self, start: u16, end: u16) -> Result<()> {
        requirements!("camera_shot starting at tick {start} exceeds the final tick {end}" =>
            self.keys
                .last()
                .is_some_and(|key| key.tick <= end.saturating_sub(start))
        );
        Ok(())
    }
}

#[symphonia_script::asset(strict, Copy, PartialEq)]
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

#[symphonia_script::asset(omit_none, strict, PartialEq)]
pub struct Attack {
    pub duration: u16,
    pub chain_at: Option<u16>,
    /// Inclusive input deadline for this attack when earlier than its end.
    pub combo_input_until: Option<u16>,
    pub recovery: u16,
    pub recovery_pose: Option<ActionPose>,
    pub events: Vec<(u16, Event)>,
}

/// A resident member uses the timeline's hit. A named projectile owns its hit and rebounds.
#[symphonia_script::asset(PartialEq)]
#[serde(untagged)]
pub enum ProjectileRef {
    Resident(u8),
    Named(crate::action::ProjectileKey),
}

#[symphonia_script::asset(omit_none, PartialEq)]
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
    Contact(MeleeContact<H, crate::battle_action::ContactAttachments>),
    /// Release a shared projectile.
    Projectile {
        member: P,
        hit: Option<H>,
        feedback: Option<F>,
    },
    /// A callback-owned launch normalized to the same projectile recipe as the
    /// resident table. Bank two refers to this technique's stored skill artwork.
    EmitProjectile {
        definition: Box<crate::battle_projectile::Projectile>,
        hit: H,
        feedback: Option<F>,
    },
    Throw {
        slot: WeaponSlot,
        flight: WeaponFlight,
        radius: f32,
        hit: H,
    },
    Sound {
        #[asset_schema(as = "crate::sound::EffectKey<S>")]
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
        elemental_change: Option<bool>,
        /// A shorter take for a call held behind a previous line.
        short_if_delayed: Option<V>,
    },
    #[serde(untagged)]
    Command(Command),
}

impl<H, E, S, V, P, F, M> Event<H, E, S, V, P, F, M> {
    pub fn sound(cue: S) -> Self {
        Self::Sound { cue, priority: 1 }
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

#[symphonia_script::asset(Copy, PartialEq)]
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
        crate::observe!("explicit traversal command round trip";
            matches!(explicit, Event::Command(Op::TraverseTarget { max_distance: 120.,.. }));
            serde_json::from_value::<Event>(serde_json::to_value(&explicit)?)? => explicit;
        );
        Ok(())
    }
}
