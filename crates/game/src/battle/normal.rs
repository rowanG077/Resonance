//! Bind authored normal attacks to the actor's model and encounter resources.
use super::voice::Sound;
use anyhow::{Context, Result};
use resonance_battle::{
    AttackEvent, PreparedAttack, VoicePriority, WeaponSlot, WeaponTrailDuration,
};
use resonance_content::{
    battle_action::{ActionHit, MeleeContact},
    battle_martial::TrackEvent,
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
        model: Option<&resonance_battle::ModelDefinition>,
        null_motions: &BTreeSet<u16>,
    ) -> Result<PreparedAttack> {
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
            &mut self.prepared,
            &mut self.sound,
        )
    }
}

pub fn prepare(
    actor: &Resources<'_>,
    attack: &Attack,
    resources: &mut super::ActionResources,
    sound: &mut impl FnMut(Sound) -> Result<Option<resonance_battle::Sound>>,
) -> Result<PreparedAttack> {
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
            Event::Contact(_) | Event::Throw { .. } => {
                weapon_event(event, actor.model, false, *at, &mut events, |hit| {
                    resources.native_hit(hit, actor.recoil, sound, Some(actor.common))
                })?
            }
            Event::Projectile { .. } | Event::EmitProjectile { .. } => {
                anyhow::bail!("normal projectile recipe is not prepared")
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
    Ok(PreparedAttack {
        events,
        chain_at: attack.chain_at,
        combo_input_until: attack.combo_input_until,
        recovery_pose: attack.recovery_pose.map(bind_pose).transpose()?.flatten(),
        recovery: attack.recovery,
        ..PreparedAttack::new(attack.duration)
    })
}

/// The same carried-weapon commands appear on normal, martial and Unison tracks.
pub(super) fn weapon_event<S, V>(
    event: &TrackEvent<S, V>,
    model: Option<&resonance_battle::ModelDefinition>,
    manual_trails: bool,
    at: u16,
    events: &mut Vec<(u16, AttackEvent)>,
    hit: impl FnOnce(&ActionHit) -> Result<resonance_battle::HitRule>,
) -> Result<AttackEvent> {
    match event {
        Event::Contact(contact) => {
            if let Some(trail) = contact_trail(contact, manual_trails)? {
                events.push((at, trail));
            }
            contact_event(contact, model, hit(&contact.hit)?)
        }
        Event::Throw {
            slot,
            flight: profile,
            radius,
            hit: source,
        } => Ok(AttackEvent::Throw(Arc::new(flight(
            *slot,
            *profile,
            *radius,
            hit(source)?,
        )))),
        _ => anyhow::bail!("expected a carried weapon command"),
    }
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

// All mapped enums remain exhaustive. Name fields that are copied unchanged,
// and spell out only the fields whose representation changes at binding time.
macro_rules! bind_variants {
    (@field $name:ident) => { *$name };
    (@field $name:ident => $binding:expr) => { $binding };
    ($input:expr, $from:ident => $to:ident;
        values [$($value:ident),* $(,)?]
        records [$($record:ident { $($field:ident $(=> $binding:expr)?),+ $(,)? }),* $(,)?]
        $($custom:tt)*
    ) => {
        match $input {
            $($from::$value(value) => $to::$value(*value),)*
            $($from::$record { $($field),* } => $to::$record {
                $($field: crate::battle::normal::bind_variants!(@field $field $(=> $binding)?)),*
            },)*
            $($custom)*
        }
    };
}
pub(super) use bind_variants;

// Enemy and party tracks share the same movement and attachment commands.
macro_rules! bind_attack {
    ($input:expr, $from:ident => $to:ident;
        values [$($value:ident),* $(,)?]
        records [$($record:tt)*]
        $($custom:tt)*
    ) => {
        crate::battle::normal::bind_variants!($input,$from => $to;
            values [Braking, Gravity, AnimationRate, ReactionArmor, $($value),*]
            records [
                SecondaryWind { enabled, duration },
                Trail { slot, duration => resonance_battle::WeaponTrailDuration::Set(*duration) },
                $($record)*
            ]
            $from::Forward(speed) => $to::Move { forward: Some(*speed), vertical: None },
            $from::Vertical(speed) => $to::Move { forward: None, vertical: Some(*speed) },
            $from::WeaponVisibility { slot, visible } => $to::WeaponVisibility(vec![(Some(*slot), *visible)]),
            $($custom)*
        )
    };
}
pub(super) use bind_attack;

/// Movement and visibility commands have the same meaning for normal attacks,
/// martial artes, and combined Unison attacks.
pub(super) fn movement_event<H, E, S, V, P, F, M>(
    event: &Event<H, E, S, V, P, F, M>,
) -> Result<AttackEvent> {
    Ok(bind_attack!(event, Event => AttackEvent;
        values [Turn, TransitionProtection, HealSelf]
        records [
            CameraDistance { distance, duration, focus_offset },
            TraverseTarget { duration, clearance, max_distance },
            ActionScene { party_protection },
            HealOtherAllies { radius, percent, tint },
        ]
        Event::CameraShot(shot) => AttackEvent::CameraShot(Arc::new(shot.clone())),
        Event::DefenseUp(amount) => AttackEvent::StatUp {
            condition: resonance_battle::conditions::Condition::DefenseUp,
            amount: *amount,
        },
        Event::PassThrough(value) => AttackEvent::PassThrough {
            enabled: *value,
            duration: 0,
        },
        Event::ActionWeaponVisibility { slot, visible } => {
            AttackEvent::ActionWeaponVisibility(vec![(Some(*slot), *visible)])
        }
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
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::{ActionResources, EffectResource, recoil};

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
            common: &EffectResource::empty(10),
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
        let attack = prepare(&actor, &track, &mut resources, &mut |cue| {
            assert_eq!(cue, Sound::Cue(9));
            Ok(Some(Sound::Named(3)))
        })?;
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
