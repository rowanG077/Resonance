//! Each recipe ingredient supplies one action or a choice of scene phases.
use crate::{battle_normal::Event, battle_voice::Sound, characters};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(
    Debug,
    Clone,
    PartialEq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
    symphonia_script::TryMap,
)]
#[serde(deny_unknown_fields, bound(deserialize = "V: Deserialize<'de>"))]
pub struct Execution<V = Sound> {
    pub roles: [Role<V>; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    /// Used when neither the recipe nor its scene sets a stage color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voices: Vec<PairVoice<V>>,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
    symphonia_script::TryMap,
)]
#[serde(deny_unknown_fields, bound(deserialize = "V: Deserialize<'de>"))]
pub struct Role<V = Sound> {
    pub source: RoleSource,
    /// Allow interchangeable form participants to use this lane's phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form_phase: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<RolePlacement>,
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temporary_weapons: Option<TemporaryWeapons>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening_voice: Option<V>,
    /// Start at the first positive forward movement on the participant track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forward_feedback: Option<Feedback>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<(u16, Callback)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum RoleSource {
    /// Any owner of the matching ingredient can perform this local martial action.
    Action(crate::action::Key),
    /// The scene supplies a track for each listed owner.
    Phases(BTreeMap<characters::Key, u8>),
}

impl RoleSource {
    pub fn action(&self) -> Option<&crate::action::Key> {
        match self {
            Self::Action(key) => Some(key),
            Self::Phases(_) => None,
        }
    }

    fn accepts(&self, owner: &characters::Key) -> bool {
        match self {
            Self::Action(_) => true,
            Self::Phases(phases) => phases.contains_key(owner),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct TemporaryWeapons {
    /// Equip the scene's first part in both hands on the original rig.
    #[serde(default)]
    pub duplicate: bool,
    pub release_bones: Vec<String>,
    pub release_effect: u16,
    pub release_sound: Sound,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Feedback {
    pub duration: u16,
    pub limit: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct RolePlacement {
    pub direction: [f32; 3],
    pub distance: f32,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
    symphonia_script::TryMap,
)]
#[serde(deny_unknown_fields, bound(deserialize = "V: Deserialize<'de>"))]
pub struct PairVoice<V = Sound> {
    /// Omit for a line shared by all eligible pairs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub characters: Option<[characters::Key; 2]>,
    /// Index of the speaking role in this ordered pair.
    pub speaker: u8,
    pub sound: V,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Origin {
    World([f32; 3]),
    ActorRoot,
    ActorAim,
    TargetRoot,
    TargetAim,
    TargetAimHeight { minimum_height: f32 },
    TargetRootOffset { offset: [f32; 3], rotated: bool },
    TargetAimOffset { offset: [f32; 3], rotated: bool },
    WorldOffset { offset: [f32; 3], rotated: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Callback {
    Effect {
        member: u16,
        origin: Origin,
        scale: Option<f32>,
        follow: bool,
    },
    CommonEffect {
        member: u16,
        origin: Origin,
        scale: Option<f32>,
        follow: bool,
    },
    Projectile {
        member: u8,
        hit_variant: u8,
        origin: Origin,
        heading: Option<f32>,
        height: Option<f32>,
    },
    Feedback(Feedback),
    /// Launch once per participant tick. Only every nth shot can hit.
    ProjectileRing {
        member: u8,
        hit_variant: u8,
        velocity: [f32; 3],
        radius: f32,
        directions: u16,
        duration: u16,
        contact_interval: u16,
    },
    Scatter {
        members: Vec<u8>,
        hit_variant: u8,
        offset: [f32; 3],
        step: [f32; 3],
        range: u16,
        duration: u16,
    },
    HideWeapons {
        slots: Vec<u8>,
    },
    PositionFromTarget {
        height: f32,
        retreat: f32,
    },
    Ordinary(Event),
}

impl<V> Execution<V> {
    pub fn validate(&self) -> Result<()> {
        self.validate_at("$")
    }

    pub(crate) fn validate_at(&self, path: &str) -> Result<()> {
        for (role_index, role) in self.roles.iter().enumerate() {
            match &role.source {
                RoleSource::Phases(phases) => ensure!(!phases.is_empty(), "empty Unison role"),
                RoleSource::Action(_) => ensure!(
                    role.form_phase.is_none() && role.temporary_weapons.is_none(),
                    "Unison form phases and temporary weapons require a scene track"
                ),
            }
            if let Some(weapons) = &role.temporary_weapons {
                ensure!(
                    weapons.release_bones.iter().all(|bone| !bone.is_empty()),
                    "empty Unison weapon release bone"
                );
            }
            for (index, (tick, event)) in role.events.iter().enumerate() {
                match event {
                    Callback::Ordinary(event) => crate::resources::property(
                        format!(
                            r#"{path}["roles"][{role_index}]["events"][{index}][1]["ordinary"]"#
                        ),
                        event.validate_unison(),
                    )?,
                    Callback::ProjectileRing {
                        duration,
                        contact_interval,
                        directions,
                        velocity,
                        radius,
                        ..
                    } => ensure!(
                        *duration > 0
                            && tick.checked_add(duration - 1).is_some()
                            && *contact_interval > 0
                            && *directions > 0
                            && velocity.iter().all(|v| v.is_finite())
                            && radius.is_finite()
                            && *radius > 0.,
                        "invalid Unison projectile ring"
                    ),
                    Callback::Scatter {
                        duration,
                        members,
                        range,
                        offset,
                        step,
                        ..
                    } => ensure!(
                        *duration > 0
                            && tick.checked_add(duration - 1).is_some()
                            && !members.is_empty()
                            && *range > 0
                            && offset.iter().chain(step).all(|v| v.is_finite()),
                        "invalid Unison projectile scatter"
                    ),
                    _ => {}
                }
            }
            if let Some(placement) = role.placement {
                ensure!(
                    placement.direction.iter().all(|v| v.is_finite())
                        && placement.direction.iter().any(|v| *v != 0.)
                        && placement.distance.is_finite()
                        && placement.distance >= 0.,
                    "invalid authored Unison placement"
                );
            }
        }
        for voice in &self.voices {
            ensure!(
                voice.speaker < 2
                    && voice.characters.as_ref().is_none_or(|[first, second]| {
                        first != second
                            && self.roles[0].source.accepts(first)
                            && self.roles[1].source.accepts(second)
                    }),
                "invalid authored Unison pair voice"
            );
        }
        Ok(())
    }
}
