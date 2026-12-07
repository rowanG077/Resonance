//! Each recipe ingredient supplies one action or a choice of scene phases.
use crate::{battle_normal::Event, battle_voice::Sound, characters};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::collections::BTreeMap;
use symphonia_script::TryMap;

#[symphonia_script::asset(strict, sparse(voices), omit_none, PartialEq, TryMap)]
#[serde(bound(deserialize = "V: Deserialize<'de>"))]
pub struct Execution<V = Sound> {
    pub roles: [Role<V>; 2],
    pub color: Option<[u8; 3]>,
    /// Used when neither the recipe nor its scene sets a stage color.
    pub fallback_color: Option<[u8; 3]>,
    pub voices: Vec<PairVoice<V>>,
}

#[symphonia_script::asset(strict, sparse(events), omit_none, PartialEq, TryMap)]
#[serde(bound(deserialize = "V: Deserialize<'de>"))]
pub struct Role<V = Sound> {
    pub source: RoleSource,
    /// Allow interchangeable form participants to use this lane's phase.
    pub form_phase: Option<u8>,
    pub placement: Option<RolePlacement>,
    pub visible: bool,
    pub temporary_weapons: Option<TemporaryWeapons>,
    pub opening_voice: Option<V>,
    /// Start at the first positive forward movement or target traversal.
    pub forward_feedback: Option<Feedback>,
    pub events: Vec<(u16, Callback)>,
}

#[symphonia_script::asset(snake_case, strict, PartialEq)]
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

#[symphonia_script::asset(strict, PartialEq)]
pub struct TemporaryWeapons {
    /// Equip the scene's first part in both hands on the original rig.
    #[serde(default)]
    pub duplicate: bool,
    pub release_bones: Vec<String>,
    pub release_effect: u16,
    pub release_sound: Sound,
}

#[symphonia_script::asset(strict, Copy, PartialEq)]
pub struct Feedback {
    pub duration: u16,
    pub limit: u8,
}

#[symphonia_script::asset(strict, Copy, PartialEq)]
pub struct RolePlacement {
    pub direction: [f32; 3],
    pub distance: f32,
}

#[symphonia_script::asset(strict, omit_none, PartialEq, TryMap)]
#[serde(bound(deserialize = "V: Deserialize<'de>"))]
pub struct PairVoice<V = Sound> {
    /// Omit for a line shared by all eligible pairs.
    pub characters: Option<[characters::Key; 2]>,
    /// Index of the speaking role in this ordered pair.
    pub speaker: u8,
    pub sound: V,
}

#[symphonia_script::asset(snake_case, strict, Copy, PartialEq, TryMap)]
pub enum Origin<B = ()> {
    World([f32; 3]),
    ActorRoot,
    ActorAim,
    TargetRoot,
    TargetAim,
    TargetAimHeight {
        minimum_height: f32,
    },
    TargetRootOffset {
        offset: [f32; 3],
        rotated: bool,
    },
    TargetAimOffset {
        offset: [f32; 3],
        rotated: bool,
    },
    WorldOffset {
        offset: [f32; 3],
        rotated: bool,
    },
    /// A bound joint lives on the prepared actor, never in authored scene coordinates.
    #[serde(skip)]
    Bone(B),
}

#[symphonia_script::asset(snake_case, strict, PartialEq)]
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
                requirements!("empty Unison weapon release bone" =>
                    weapons.release_bones.iter().all(|bone| !bone.is_empty())
                );
            }
            for (index, (tick, event)) in role.events.iter().enumerate() {
                let fits = |duration: u16| duration > 0 && tick.checked_add(duration - 1).is_some();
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
                        fits(*duration)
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
                        fits(*duration)
                            && !members.is_empty()
                            && *range > 0
                            && offset.iter().chain(step).all(|v| v.is_finite()),
                        "invalid Unison projectile scatter"
                    ),
                    _ => {}
                }
            }
            if let Some(placement) = role.placement {
                requirements!("invalid authored Unison placement" =>
                    super::Host::valid_direction(&placement.direction),
                    placement.distance.is_finite(), placement.distance >= 0.
                );
            }
        }
        for voice in &self.voices {
            requirements!("invalid authored Unison pair voice" =>
                voice.speaker < 2,
                voice.characters.as_ref().is_none_or(|[first, second]| {
                    first != second
                        && self.roles[0].source.accepts(first)
                        && self.roles[1].source.accepts(second)
                })
            );
        }
        Ok(())
    }
}
