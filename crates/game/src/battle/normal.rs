//! Bind authored normal attacks to the actor's model and encounter resources.
use super::voice::Sound;
use anyhow::{Context, Result};
use resonance_battle::{
    AttackEvent, PreparedAttack, VoicePriority, WeaponSlot, WeaponTrailDuration,
};
use resonance_content::battle_action::Command as Op;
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
    pub recoil: &'a resonance_content::battle_recoil::Table,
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
                recoil: &self.rules.recoil,
                common: &self.common,
                tints: self.feedback.tints.as_deref(),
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
        .any(|(_, event)| matches!(event, Event::Command(Op::WeaponVisibility(_))))
    {
        let model = actor.model.context("missing normal attack model")?;
        events.push((
            0,
            AttackEvent::Command(Op::WeaponVisibility(
                model
                    .weapons
                    .iter()
                    .map(|weapon| (weapon.slot, true))
                    .collect(),
            )),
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
                let Some(event) = feedback(other, actor.voices_enabled, |line| match line {
                    Audio::Effect(cue) => sound(Sound::Cue(*cue)),
                    Audio::Voice(line) => sound(*line),
                })?
                else {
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
pub(super) fn weapon_event<H, E, S, V, P, F>(
    event: &Event<H, E, S, V, P, F>,
    model: Option<&resonance_battle::ModelDefinition>,
    manual_trails: bool,
    at: u16,
    events: &mut Vec<(u16, AttackEvent)>,
    hit: impl FnOnce(&H) -> Result<resonance_battle::HitRule>,
) -> Result<AttackEvent> {
    match event {
        Event::Contact(contact) => {
            if let Some(trail) = contact_trail(contact, manual_trails)? {
                events.push((at, trail));
            }
            let hit = hit(&contact.hit)?;
            let volume = super::hit::volume(contact, |attachments| {
                model
                    .context("attached contact requires its owner model")?
                    .contact_anchors(attachments)
            })?;
            Ok(AttackEvent::Contact(super::hit::contact(
                contact, volume, hit,
            )))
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

/// Activate the first carried slot's ribbon for four updates per authored
/// contact tick (the cooked duration includes its last tick).
fn contact_trail<H>(contact: &MeleeContact<H>, manual_trails: bool) -> Result<Option<AttackEvent>> {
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
    Ok(Some(AttackEvent::Command(Op::Trail {
        slot: WeaponSlot(slot),
        duration: WeaponTrailDuration::AtLeast(duration),
    })))
}

fn flight(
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

/// Normal attacks use cue numbers and original voice lines. Named tracks
/// use two roles of the sound family. The scheduling rules are shared.
pub(super) enum Audio<'a, S, V> {
    Effect(&'a S),
    Voice(&'a V),
}

pub(super) fn feedback<'a, H, E, S, V, P, F>(
    event: &'a Event<H, E, S, V, P, F>,
    voices: bool,
    mut bind: impl FnMut(Audio<'a, S, V>) -> Result<Option<Sound>>,
) -> Result<Option<AttackEvent>> {
    let mut resolve = |line: &'a V| bind(Audio::Voice(line));
    Ok(Some(match event {
        Event::Sound { cue, priority } => AttackEvent::Sound {
            sound: bind(Audio::Effect(cue))?,
            priority: *priority,
        },
        Event::Voice(Some(line)) if voices => {
            let Some(sound) = resolve(line)? else {
                return Ok(None);
            };
            AttackEvent::Voice {
                sound,
                priority: VoicePriority::Action,
            }
        }
        Event::WeightedVoice(choice) if voices => {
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
        Event::VoiceChoice {
            options,
            elemental_change,
            short_if_delayed,
        } if voices => {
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
        Event::Voice(_) | Event::WeightedVoice(_) | Event::VoiceChoice { .. } => {
            return Ok(None);
        }
        other => movement_event(other)?,
    }))
}

/// Only commands without actor resources pass directly to the battle.
pub(super) fn movement_event<H, E, S, V, P, F, M>(
    event: &Event<H, E, S, V, P, F, M>,
) -> Result<AttackEvent> {
    let Event::Command(command) = event else {
        anyhow::bail!("attack event requires actor resources");
    };
    Ok(AttackEvent::Command(command.clone()))
}

/// Compare the entire sequence, including equal-tick ordering.
#[cfg(test)]
macro_rules! timeline {
    ($events:expr; $($tick:pat => $event:pat),+ $(,)?) => {{
        let actual = ($events).as_slice();
        assert!(matches!(actual, [$(($tick, $event)),+]), "{}: {actual:?}", stringify!($events));
    }};
}
#[cfg(test)]
pub(super) use timeline;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::{ActionResources, EffectResource};

    #[test]
    fn voice_choices_keep_repeated_takes_and_the_delayed_line() -> Result<()> {
        let event: Event = Event::VoiceChoice {
            options: vec![Sound::Cue(1), Sound::Cue(2), Sound::Cue(1)],
            elemental_change: Some(false),
            short_if_delayed: Some(Sound::Cue(3)),
        };
        let resolve = |line: Audio<'_, u16, Sound>| {
            let Audio::Voice(Sound::Cue(id)) = line else {
                panic!()
            };
            Ok(Some(Sound::Named(u32::from(*id))))
        };
        let Some(AttackEvent::VoiceChoice {
            options,
            elemental_change,
            short_if_delayed,
        }) = feedback(&event, true, resolve)?
        else {
            panic!("expected a prepared voice choice")
        };
        observe!("voice options";
            &*options => &[Sound::Named(1), Sound::Named(2), Sound::Named(1)];
            elemental_change => Some(false);
            short_if_delayed => Some(Sound::Named(3));
            feedback(&event, true, |_| Ok(None))?.is_none();
        );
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
            recoil: &resonance_content::battle_recoil::Table {
                impulses: vec![[0., 0.]; 2],
                suppression_distance: 400.,
                guard_speed: 0.75,
                light_vertical_scale: 1.15,
                heavy_vertical_scale: 0.75,
                guard_recovery: Default::default(),
                default_guard_recovery_bonuses: Default::default(),
            },
        };
        let mut resources = ActionResources::default();
        let attack = prepare(&actor, &track, &mut resources, &mut |cue| {
            assert_eq!(cue, Sound::Cue(9));
            Ok(Some(Sound::Named(3)))
        })?;
        assert!(attack.recovery_pose.is_none());
        let [(4, AttackEvent::Contact(definition))] = attack.events.as_slice() else {
            panic!()
        };
        assert_eq!(definition.duration, 3);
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
        let contact: MeleeContact = serde_json::from_value(serde_json::json!({
            "duration": 11,
            "groups": [4, 0],
            "shape": { "kind": "box" },
            "radius": 10.,
            "height": 10.,
            "hit": { "kind": "slash", "power": "normal" }
        }))?;
        assert!(contact_trail(&contact, true)?.is_none());
        let Some(AttackEvent::Command(Op::Trail { slot, duration })) =
            contact_trail(&contact, false)?
        else {
            panic!("carried contact must request a ribbon");
        };
        assert_eq!(slot, WeaponSlot(4));
        assert_eq!(duration, WeaponTrailDuration::AtLeast(40));
        Ok(())
    }
}
