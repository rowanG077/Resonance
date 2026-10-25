//! Authored normal attacks, prepared on one elapsed gameplay timeline.
use crate::{
    battle_action::{ActionHit, ActionPose, MeleeContact, WeaponSlot},
    battle_voice::Sound,
};
use serde::{Deserialize, Serialize};

pub mod document;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(
    deny_unknown_fields,
    bound(
        serialize = "E: Serialize, C: Serialize + Default + PartialEq",
        deserialize = "E: Deserialize<'de>, C: Deserialize<'de> + Default"
    )
)]
pub struct Attack<E = Event, C = Continuation> {
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub continuation: C,
    pub duration: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_at: Option<u16>,
    /// A second combo decision on the same attack timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_retry_at: Option<u16>,
    /// Inclusive input deadline for this attack when earlier than its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combo_input_until: Option<u16>,
    pub recovery: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_pose: Option<ActionPose>,
    pub reach: [u16; 2],
    pub events: Vec<(u16, E)>,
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
    P = u8,
    F = crate::battle_martial::ProjectileFeedback,
    M = u16,
> {
    Effect(E),
    Pose(ActionPose<M>),
    AnimationRate(f32),
    Contact(MeleeContact<H>),
    /// Release a shared projectile. A missing hit retains the technique's recipe.
    Projectile {
        member: P,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hit: Option<H>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feedback: Option<F>,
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
        /// Older authored actions retain a finite, short-range lunge.
        #[serde(default = "default_traversal_max_distance")]
        max_distance: f32,
    },
    /// Suppress hit reactions for this many updates; zero clears the protection.
    ReactionArmor(u16),
    SecondaryWind {
        enabled: bool,
        duration: u16,
    },
    CameraDistance {
        distance: f32,
        duration: u16,
    },
    PassThrough(bool),
    Braking(f32),
    WeaponVisibility {
        slot: WeaponSlot,
        visible: bool,
    },
    Trail {
        slot: WeaponSlot,
        duration: u16,
    },
    Sound(S),
    Voice(Option<V>),
}

impl<H, E, S, V, P, F, M> Event<H, E, S, V, P, F, M> {
    pub fn try_map_motion<N, Error>(
        self,
        bind: impl FnMut(M) -> Result<N, Error>,
    ) -> Result<Event<H, E, S, V, P, F, N>, Error> {
        self.try_map(Ok, Ok, Ok, Ok, Ok, Ok, bind)
    }
}

impl<H> Event<H> {
    pub(crate) fn hit(&self) -> Option<&H> {
        match self {
            Self::Contact(contact) => Some(&contact.hit),
            Self::Projectile { hit, .. } => hit.as_ref(),
            Self::Throw { hit, .. } => Some(hit),
            _ => None,
        }
    }
}

impl Event {
    /// Timeline audio and explicit contact/projectile feedback share one owner.
    pub fn sounds(&self) -> impl Iterator<Item = Sound> {
        let direct = match self {
            Self::Sound(id) => Some(Sound::Cue(*id)),
            Self::Voice(sound) => *sound,
            _ => None,
        };
        let contact = self.hit().and_then(|hit| hit.sound).map(Sound::Cue);
        let projectile = match self {
            Self::Projectile {
                feedback: Some(feedback),
                ..
            } => Some(Sound::Cue(feedback.sound)),
            _ => None,
        };
        [direct, contact, projectile].into_iter().flatten()
    }
}

/// Directional successors and the selection used for any other input.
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
pub struct Continuation {
    pub directions: u8,
    pub fallback: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct WeaponFlight {
    pub outbound_ticks: u16,
    pub speed: f32,
    pub return_speed: f32,
    pub direction_y: f32,
}

fn default_traversal_max_distance() -> f32 {
    200.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_target_traversal_gets_a_bounded_default() -> anyhow::Result<()> {
        let event: Event =
            serde_json::from_str(r#"{"traverse_target":{"duration":9,"clearance":70.0}}"#)?;
        assert!(matches!(
            event,
            Event::TraverseTarget {
                max_distance: 200.,
                ..
            }
        ));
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
