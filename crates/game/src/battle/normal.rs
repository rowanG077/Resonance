//! Bind authored normal attacks to the actor's model and encounter resources.
use super::{ActionDefinition, voice::Sound};
use anyhow::{Context, Result};
use resonance_battle::{AttackEvent, NormalAttack, VoicePriority, WeaponSlot, WeaponTrailDuration};
use resonance_content::{
    battle_action::MeleeContact,
    battle_normal::{Attack, Event, WeaponFlight},
    battle_voice::Choice,
};
use std::{collections::BTreeSet, sync::Arc};

/// Prepared actor inputs shared by encounter and focused action preparation.
pub struct Resources<'a> {
    pub voices_enabled: bool,
    pub model: Option<&'a resonance_battle::ModelDefinition>,
    pub null_motions: &'a BTreeSet<u16>,
    pub common: &'a super::EffectResource,
    pub tints: Option<&'a resonance_content::battle_effect::Tints>,
    pub recoil: &'a super::recoil::Parameters,
}

impl super::encounter::resources::Resources<'_> {
    /// A battle form can also use its neutral attack to open Unison.
    pub(super) fn prepare_normal(
        &mut self,
        source: &super::model::ModelSource,
        track: &Attack,
        role: NormalAttack,
        model: Option<&resonance_battle::ModelDefinition>,
        null_motions: &BTreeSet<u16>,
    ) -> Result<ActionDefinition> {
        prepare(
            &Resources {
                voices_enabled: self.voices.available_voices(source)?.is_some(),
                model,
                null_motions,
                recoil: self.recoil,
                common: &self.common,
                tints: self.tints,
            },
            track,
            role,
            &mut self.prepared,
            &mut self.sound,
        )
    }
}

pub fn prepare(
    actor: &Resources<'_>,
    attack: &Attack,
    normal: NormalAttack,
    resources: &mut super::ActionResources,
    sound: &mut impl FnMut(Sound) -> Result<Option<resonance_battle::Sound>>,
) -> Result<ActionDefinition> {
    let mut events = Vec::new();
    let bind_pose = |pose| {
        let Some(model) = actor.model else {
            return Ok(None);
        };
        super::model::action_pose_or_hold(model, pose, actor.null_motions.contains(&pose.clip))
    };
    if attack
        .events
        .iter()
        .any(|(_, event)| matches!(event, Event::WeaponVisibility { .. }))
    {
        let model = actor.model.context("missing normal attack model")?;
        events.push((
            0,
            AttackEvent::WeaponVisibility(
                model
                    .weapons
                    .iter()
                    .map(|weapon| (weapon.slot, true))
                    .collect(),
            ),
        ));
    }
    for (at, event) in &attack.events {
        let event = match event {
            Event::Pose(source) => {
                let Some(pose) = bind_pose(*source)? else {
                    continue;
                };
                AttackEvent::Pose(pose)
            }
            Event::Contact(contact) => {
                if let Some(trail) = contact_trail(contact, false)? {
                    events.push((*at, trail));
                }
                let hit =
                    resources.native_hit(&contact.hit, actor.recoil, sound, Some(actor.common))?;
                contact_event(contact, actor.model, hit)?
            }
            Event::Projectile { .. } | Event::EmitProjectile { .. } => {
                anyhow::bail!("normal projectile recipe is not prepared")
            }
            Event::Throw {
                slot,
                flight: profile,
                radius,
                hit,
            } => {
                let hit = resources.native_hit(hit, actor.recoil, sound, Some(actor.common))?;
                AttackEvent::Throw(Arc::new(flight(*slot, *profile, *radius, hit)))
            }
            Event::Sound { cue, priority } => AttackEvent::Sound {
                sound: sound(Sound::Cue(*cue))?,
                priority: *priority,
            },
            Event::Effect(member) => {
                let appearance = resources.effect_member(actor.common, *member)?;
                AttackEvent::Effect {
                    centered: false,
                    appearance,
                    tints: std::array::from_fn(|element| {
                        actor
                            .tints
                            .and_then(|tints| tints.effect(element))
                            .unwrap_or_default()
                    }),
                }
            }
            other => {
                let voice = actor.voices_enabled.then_some(|line: &Sound| sound(*line));
                let Some(event) = voice_or_movement(other, voice)? else {
                    continue;
                };
                event
            }
        };
        events.push((*at, event));
    }
    events.sort_by_key(|(at, _)| *at);
    Ok(ActionDefinition {
        normal: Some(normal),
        execution: super::ActionExecution::Attack(resonance_battle::PreparedAttack {
            events,
            chain_at: attack.chain_at,
            combo_input_until: attack.combo_input_until,
            recovery_pose: attack.recovery_pose.map(bind_pose).transpose()?.flatten(),
            recovery: attack.recovery,
            ..resonance_battle::PreparedAttack::new(attack.duration)
        }),
        tp_cost: 0,
    })
}

pub(super) fn contact_event<H>(
    contact: &MeleeContact<H>,
    model: Option<&resonance_battle::ModelDefinition>,
    hit: resonance_battle::HitRule,
) -> Result<AttackEvent> {
    let volume = super::hit::volume(contact, |attachments| {
        model
            .context("attached contact requires its owner model")?
            .contact_anchors(attachments)
    })?;
    Ok(super::hit::contact(contact.duration, volume, hit))
}

/// Activate the first carried slot's ribbon for four updates per authored
/// contact tick (the cooked duration includes its last tick).
pub(super) fn contact_trail(
    contact: &MeleeContact,
    manual_trails: bool,
) -> Result<Option<AttackEvent>> {
    if manual_trails {
        return Ok(None);
    }
    let resonance_content::battle_action::ContactAttachments::Groups(groups) = &contact.attachments
    else {
        return Ok(None);
    };
    let Some(&slot) = groups.first() else {
        return Ok(None);
    };
    let duration = contact
        .duration
        .checked_sub(1)
        .and_then(|ticks| ticks.checked_mul(4))
        .context("contact ribbon duration exceeds limit")?;
    Ok(Some(AttackEvent::Trail {
        slot: WeaponSlot(slot),
        duration: WeaponTrailDuration::AtLeast(duration),
    }))
}

pub(super) fn flight(
    slot: WeaponSlot,
    profile: WeaponFlight,
    radius: f32,
    mut hit: resonance_battle::HitRule,
) -> resonance_battle::WeaponFlightDefinition {
    // A thrown weapon doesn't pause its owner on contact with an Over Limit target.
    hit.overlimit_pause = false;
    resonance_battle::WeaponFlightDefinition {
        slot,
        origin: [0., 70., 25.],
        outbound_ticks: u32::from(profile.outbound_ticks),
        speed: profile.speed,
        return_speed: profile.return_speed,
        direction_y: profile.direction_y,
        hit,
        radius,
    }
}

/// Bind each take now, leaving the choice and its timing to the battle.
pub(super) fn voice_or_movement<H, E, S, V, P, F>(
    event: &Event<H, E, S, V, P, F>,
    voice: Option<impl FnMut(&V) -> Result<Option<Sound>>>,
) -> Result<Option<AttackEvent>> {
    Ok(Some(match (event, voice) {
        (Event::Voice(Some(line)), Some(mut resolve)) => {
            let Some(sound) = resolve(line)? else {
                return Ok(None);
            };
            AttackEvent::Voice {
                sound,
                priority: VoicePriority::Action,
            }
        }
        (Event::WeightedVoice(choice), Some(mut resolve)) => {
            choice.validate()?;
            let mut sounds = [None; 2];
            for (take, line) in sounds.iter_mut().zip(&choice.sounds) {
                *take = line.as_ref().map(&mut resolve).transpose()?.flatten();
            }
            AttackEvent::WeightedVoice {
                choice: Choice {
                    sounds,
                    first_chance: choice.first_chance,
                },
                priority: VoicePriority::Action,
            }
        }
        (
            Event::VoiceChoice {
                options,
                elemental_change,
                short_if_delayed,
            },
            Some(mut resolve),
        ) => {
            anyhow::ensure!(!options.is_empty(), "attack voice has no options");
            let options = options
                .iter()
                .filter_map(|line| resolve(line).transpose())
                .collect::<Result<Vec<_>>>()?;
            if options.is_empty() {
                return Ok(None);
            }
            AttackEvent::VoiceChoice {
                options: options.into(),
                elemental_change: *elemental_change,
                short_if_delayed: short_if_delayed
                    .as_ref()
                    .map(resolve)
                    .transpose()?
                    .flatten(),
            }
        }
        (Event::Voice(_) | Event::WeightedVoice(_) | Event::VoiceChoice { .. }, _) => {
            return Ok(None);
        }
        (other, _) => movement_event(other)?,
    }))
}

/// Movement and visibility commands have the same meaning for normal attacks,
/// martial artes, and combined Unison attacks.
pub(super) fn movement_event<H, E, S, V, P, F, M>(
    event: &Event<H, E, S, V, P, F, M>,
) -> Result<AttackEvent> {
    Ok(match event {
        Event::Braking(value) => AttackEvent::Braking(*value),
        Event::Gravity(value) => AttackEvent::Gravity(*value),
        Event::AnimationRate(value) => AttackEvent::AnimationRate(*value),
        Event::CameraDistance {
            distance,
            duration,
            focus_offset,
        } => AttackEvent::CameraDistance {
            distance: *distance,
            duration: *duration,
            focus_offset: *focus_offset,
        },
        Event::Turn(value) => AttackEvent::Turn(*value),
        Event::TraverseTarget {
            duration,
            clearance,
            max_distance,
        } => AttackEvent::TraverseTarget {
            duration: *duration,
            clearance: *clearance,
            max_distance: *max_distance,
        },
        Event::ReactionArmor(duration) => AttackEvent::ReactionArmor(*duration),
        Event::TransitionProtection(duration) => AttackEvent::TransitionProtection(*duration),
        Event::ActionScene { party_protection } => AttackEvent::ActionScene {
            party_protection: *party_protection,
        },
        Event::HealOtherAllies {
            radius,
            percent,
            tint,
        } => AttackEvent::HealOtherAllies {
            radius: *radius,
            percent: *percent,
            tint: *tint,
        },
        Event::HealSelf(percent) => AttackEvent::HealSelf(*percent),
        Event::DefenseUp(amount) => AttackEvent::StatUp {
            condition: resonance_battle::conditions::Condition::DefenseUp,
            amount: *amount,
        },
        Event::SecondaryWind { enabled, duration } => AttackEvent::SecondaryWind {
            enabled: *enabled,
            duration: *duration,
        },
        Event::PassThrough(value) => AttackEvent::PassThrough {
            enabled: *value,
            duration: 0,
        },
        Event::Forward(value) => AttackEvent::Move {
            forward: Some(*value),
            vertical: None,
        },
        Event::Vertical(value) => AttackEvent::Move {
            forward: None,
            vertical: Some(*value),
        },
        Event::WeaponVisibility { slot, visible } => {
            AttackEvent::WeaponVisibility(vec![(Some(*slot), *visible)])
        }
        Event::ActionWeaponVisibility { slot, visible } => {
            AttackEvent::ActionWeaponVisibility(vec![(Some(*slot), *visible)])
        }
        Event::Trail { slot, duration } => AttackEvent::Trail {
            slot: *slot,
            duration: WeaponTrailDuration::Set(*duration),
        },
        Event::Pose(_)
        | Event::Contact(_)
        | Event::Projectile { .. }
        | Event::EmitProjectile { .. }
        | Event::Throw { .. }
        | Event::Sound { .. }
        | Event::Voice(_)
        | Event::WeightedVoice(_)
        | Event::VoiceChoice { .. }
        | Event::Effect(_) => {
            anyhow::bail!("attack event requires actor resources")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::{ActionExecution, ActionResources, EffectResource, recoil};

    #[test]
    fn voice_choices_keep_repeated_takes_and_the_delayed_line() -> Result<()> {
        let event: Event = Event::VoiceChoice {
            options: vec![Sound::Cue(1), Sound::Cue(2), Sound::Cue(1)],
            elemental_change: Some(false),
            short_if_delayed: Some(Sound::Cue(3)),
        };
        let resolve = |line: &Sound| {
            let Sound::Cue(id) = line else { panic!() };
            Ok(Some(Sound::Named(u32::from(*id))))
        };
        let Some(AttackEvent::VoiceChoice {
            options,
            elemental_change,
            short_if_delayed,
        }) = voice_or_movement(&event, Some(resolve))?
        else {
            panic!("expected a prepared voice choice")
        };
        assert_eq!(
            &*options,
            &[Sound::Named(1), Sound::Named(2), Sound::Named(1)]
        );
        assert_eq!(elemental_change, Some(false));
        assert_eq!(short_if_delayed, Some(Sound::Named(3)));
        assert!(voice_or_movement(&event, Some(|_: &Sound| Ok(None)))?.is_none());
        Ok(())
    }

    #[test]
    fn a_suppressed_weighted_voice_still_schedules_the_draw() -> Result<()> {
        let event: Event = Event::WeightedVoice(Choice {
            sounds: [None, Some(Sound::Cue(1))],
            first_chance: 30,
        });
        let muted = |_: &Sound| Ok(None);
        let Some(AttackEvent::WeightedVoice { choice, .. }) =
            voice_or_movement(&event, Some(muted))?
        else {
            panic!("expected a weighted voice event")
        };
        assert_eq!(choice.sounds, [None; 2]);
        assert_eq!(choice.first_chance, 30);
        Ok(())
    }

    #[test]
    fn normal_track_binds_centered_contacts_and_feedback_without_a_character_role() -> Result<()> {
        let track = serde_json::from_value(serde_json::json!({
            "duration": 12, "recovery": 3,
            "recovery_pose": {"clip": "idle"},
            "events": [[0, {"pose": {"clip": "slot-46"}}], [4, {"contact":{
                "duration": 3, "body_center": {}, "shape": {"kind": "box"},
                "radius": 15., "height": 20.,
                "hit": {"kind": "slash", "power": "normal", "sound": 9, "effect": 7}
            }}]]
        }))?;
        let actor = Resources {
            voices_enabled: false,
            model: None,
            null_motions: &BTreeSet::new(),
            common: &EffectResource {
                bank: None,
                resource: resonance_battle::ResourceId(10),
                members: vec![],
                models: Default::default(),
            },
            tints: None,
            recoil: &recoil::Parameters::from_table(resonance_content::battle_recoil::Table {
                impulses: vec![[0., 0.]; 2],
                suppression_distance: 400.,
                guard_speed: 0.75,
                light_vertical_scale: 1.15,
                heavy_vertical_scale: 0.75,
                guard_recovery: Default::default(),
                default_guard_recovery_bonuses: Default::default(),
            }),
        };
        let mut resources = ActionResources::default();
        let action = prepare(
            &actor,
            &track,
            NormalAttack::Neutral,
            &mut resources,
            &mut |cue| {
                assert_eq!(cue, Sound::Cue(9));
                Ok(Some(Sound::Named(3)))
            },
        )?;
        let ActionExecution::Attack(attack) = action.execution else {
            panic!()
        };
        assert!(attack.recovery_pose.is_none());
        let [
            (
                4,
                AttackEvent::Contact {
                    definition,
                    duration: 3,
                },
            ),
        ] = attack.events.as_slice()
        else {
            panic!()
        };
        assert_eq!(definition.hit.sound, Some(Sound::Named(3)));
        assert_eq!(definition.hit.effect.unwrap().member, 7);
        assert!(definition.hit.overlimit_pause);
        let thrown = flight(
            WeaponSlot(0),
            WeaponFlight {
                outbound_ticks: 2,
                speed: 10.,
                return_speed: 12.,
                direction_y: 0.,
            },
            15.,
            definition.hit,
        );
        assert!(!thrown.hit.overlimit_pause);
        assert_eq!(resources.effects[&actor.common.resource].members, [7]);
        Ok(())
    }

    #[test]
    fn contact_ribbons_support_higher_carried_slots() -> Result<()> {
        let contact = serde_json::from_value(serde_json::json!({
            "duration": 11,
            "groups": [4, 0],
            "shape": { "kind": "box" },
            "radius": 10.,
            "height": 10.,
            "hit": { "kind": "slash", "power": "normal" }
        }))?;
        assert!(contact_trail(&contact, true)?.is_none());
        let Some(AttackEvent::Trail { slot, duration }) = contact_trail(&contact, false)? else {
            panic!("carried contact must request a ribbon");
        };
        assert_eq!(slot, WeaponSlot(4));
        assert_eq!(duration, WeaponTrailDuration::AtLeast(40));
        Ok(())
    }
}
