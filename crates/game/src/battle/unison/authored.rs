//! Flatten scene tracks, role callbacks and form performances into actor actions.
use super::*;
use resonance_battle::{
    PreparedAttack, ProjectileShot, ShotHeading, UnisonRole, VoicePriority, WeaponSlot,
};
use resonance_content::Required;
use resonance_content::battle_action::Command as Op;
use resonance_content::battle_normal::Event;
use resonance_content::battle_scene::UnisonTrack;
use resonance_content::battle_unison::{Callback, Feedback, TemporaryWeapons};

pub(super) fn prepare(
    combination: &Combination,
    pairs: &[Pair],
    party: &BTreeMap<usize, HostMember<'_>>,
    resources: &mut Resources<'_>,
) -> Result<Option<UnisonCombination>> {
    let execution = &combination.execution;
    let performers: Vec<_> = pairs
        .iter()
        .filter(|pair| pair.iter().all(|actor| party.contains_key(&actor.slot)))
        .collect();
    if performers.is_empty() {
        return Ok(None);
    }
    let scene = resources
        .scenes
        .unison
        .get(&combination.scene)
        .cloned()
        .context("uncaptured Unison scene")?;
    let bank = scene.bank;
    let scene = &scene.choreography;
    let mut roles: [Vec<UnisonRole>; 2] = Default::default();
    for (index, role) in execution.roles.iter().enumerate() {
        let actors: BTreeMap<_, _> = performers
            .iter()
            .map(|pair| (pair[index].slot, &pair[index]))
            .collect();
        for (slot, performer) in actors {
            let actor = &party[&slot];
            let (mut attack, track, form) = match &performer.source {
                Source::Action(key) => (actor.attack(key, None, resources)?, None, None),
                Source::Phase(variant) => {
                    let form = actor.form.map(|tracks| &tracks[&combination.scene]);
                    let mut track = scene.unison_phase(*variant)?.clone();
                    if form.is_none() {
                        action::remove_empty_blends(&mut track, actor.null_motions)?;
                    }
                    (PreparedAttack::new(track.duration), Some(track), form)
                }
            };
            let temporary_weapons = if let Some(duplicate) = performer.weapon {
                actor
                    .temporary_weapons
                    .get(&(combination.scene.clone(), duplicate))
                    .filter(|weapons| !weapons.is_empty())
                    .context("missing authored Unison temporary weapon")?
                    .clone()
            } else {
                Vec::new()
            };
            action::prepare(
                &mut attack,
                track.as_ref(),
                Some((role, scene, form)),
                actor,
                &temporary_weapons,
                bank,
                resources,
            )?;
            add_forward_feedback(role, &mut attack)?;
            if actor.form.is_none()
                && let Some(voice) = &role.opening_voice
                && let Some(sound) = resources.voice(actor.source, Some(voice))?
            {
                let voice = AttackEvent::Voice {
                    sound,
                    priority: VoicePriority::Action,
                };
                attack.events.insert(0, (0, voice));
            }
            if let Some(weapon) = &role.temporary_weapons {
                let bank = bank.context("Unison weapon release requires a scene effects bank")?;
                release_weapon(weapon, actor, form, bank, resources, &mut attack)?;
            }
            attack.events.sort_by_key(|(at, _)| *at);
            roles[index].push(UnisonRole {
                actor: actor.actor,
                action: resources
                    .definitions
                    .insert(ActionDefinition::attack(attack, 0)),
                placement: role.placement,
                visible: role.visible,
                temporary_weapons,
            });
        }
    }
    let mut voices = Vec::new();
    for pair in performers {
        let [first, second] = pair.each_ref().map(|actor| &party[&actor.slot]);
        let pair = [first.actor, second.actor];
        if let Some(voice) = execution.voices.iter().find(|voice| {
            // Character-specific lines belong to the original cast.
            voice.characters.as_ref().is_none_or(|[a, b]| {
                first.form.is_none()
                    && second.form.is_none()
                    && a == first.character
                    && b == second.character
            })
        }) && let Some(sound) = (resources.sound)(
            resources
                .voices
                .sound(&voice.sound, sound::Role::ActionVoice)?,
        )? {
            voices.push((pair, pair[usize::from(voice.speaker)], sound));
        }
    }
    Ok(Some(UnisonCombination {
        roles,
        color: execution
            .color
            .or(scene.stage_color)
            .or(execution.fallback_color),
        voices,
    }))
}

/// Compile straight into the participant's attack. Only role callbacks use the
/// scene's blend clock. A form's replacement performance comes last on ties.
pub(super) fn schedule<R>(
    role: Option<&Role>,
    track: Option<&UnisonTrack>,
    form: Option<&FormTrack>,
    attack: &mut PreparedAttack,
    resources: &mut R,
    mut bind: impl FnMut(&mut R, &mut Vec<(u16, AttackEvent)>, u16, &Event) -> Result<()>,
    mut scene_events: impl FnMut(&mut R, &Callback) -> Result<Vec<AttackEvent>>,
) -> Result<()> {
    use resonance_content::battle_action::ContactAttachments;
    let traverses = form.is_some_and(|form| {
        form.events
            .iter()
            .any(|(_, event)| matches!(event, Event::Command(Op::TraverseTarget { .. })))
    });
    let events = &mut attack.events;
    let mut ordinary = |resources: &mut R, out: &mut Vec<_>, at, event: &Event| {
        if form.is_some() {
            if action::performance(event, traverses) {
                return Ok(());
            }
            if let Event::Contact(contact) = event {
                let mut contact = contact.clone();
                contact.attachments = match contact.attachments {
                    ContactAttachments::Groups(_) => ContactAttachments::Groups(vec![0]),
                    _ => ContactAttachments::BodyCenter {},
                };
                return bind(resources, out, at, &Event::Contact(contact));
            }
        }
        bind(resources, out, at, event)
    };
    for (at, event) in track.into_iter().flat_map(|t| &t.events) {
        ordinary(resources, events, *at, event)?;
    }
    let elapsed = |tick| -> Result<_> {
        let at = match track {
            Some(track) => action::elapsed(track, tick)?,
            None => tick,
        };
        (at <= attack.end_at).require("authored Unison callback exceeds participant duration")?;
        Ok(at)
    };
    for (tick, callback) in role.into_iter().flat_map(|r| &r.events) {
        let at = elapsed(*tick)?;
        let event = match callback {
            Callback::Ordinary(event) => {
                ordinary(resources, events, at, event)?;
                continue;
            }
            Callback::HideWeapons { slots } => AttackEvent::Command(Op::WeaponVisibility(
                slots
                    .iter()
                    .map(|&slot| (Some(WeaponSlot(slot)), false))
                    .collect(),
            )),
            Callback::Feedback(feedback) => feedback_event(*feedback),
            Callback::PositionFromTarget { height, retreat } => {
                AttackEvent::Command(Op::PositionFromTarget {
                    height: *height,
                    retreat: *retreat,
                })
            }
            _ => {
                // A launch may cross the admission of another pose blend.
                for (age, event) in scene_events(resources, callback)?.into_iter().enumerate() {
                    let tick = tick
                        .checked_add(u16::try_from(age)?)
                        .context("Unison release exceeds clock")?;
                    events.push((elapsed(tick)?, event));
                }
                continue;
            }
        };
        events.push((at, event));
    }
    if let Some(form) = form {
        (form
            .events
            .iter()
            .any(|(t, e)| *t == 0 && matches!(e, Event::Pose(_)))
            && form
                .events
                .iter()
                .all(|(at, e)| *at <= attack.end_at && action::performance(e, traverses)))
        .require("invalid Unison performance track")?;
        for (at, event) in &form.events {
            bind(resources, events, *at, event)?;
        }
    }
    Ok(())
}

fn feedback_event(Feedback { duration, limit }: Feedback) -> AttackEvent {
    AttackEvent::UnisonFeedback { duration, limit }
}

/// A form can replace the scene's dash with a crossing on a different tick.
fn add_forward_feedback(role: &Role, attack: &mut PreparedAttack) -> Result<()> {
    let Some(feedback) = role.forward_feedback else {
        return Ok(());
    };
    let at = attack
        .events
        .iter()
        .filter_map(|(at, event)| match event {
            AttackEvent::Command(Op::TraverseTarget { .. }) => Some(*at),
            AttackEvent::Command(Op::Move {
                forward: Some(speed),
                ..
            }) if *speed > 0. => Some(*at),
            _ => None,
        })
        .min()
        .context("missing combination forward movement")?;
    attack.events.push((at, feedback_event(feedback)));
    Ok(())
}

pub(super) fn scene_events(
    callback: &Callback,
    scene: &Scene,
    bank: Option<resonance_battle::ResourceId>,
    resources: &mut Resources<'_>,
) -> Result<Vec<AttackEvent>> {
    let event = match callback {
        Callback::Effect {
            member,
            origin: at,
            scale,
            follow,
        }
        | Callback::CommonEffect {
            member,
            origin: at,
            scale,
            follow,
        } => {
            let origin = at.bind(*follow)?;
            let effect_bank = if matches!(callback, Callback::CommonEffect { .. }) {
                resources.common
            } else {
                bank.context("Unison effect requires a scene effects bank")?
            };
            AttackEvent::EffectAt {
                appearance: resources.prepared.effect_member(effect_bank, *member)?,
                origin,
                heading: None,
                scale: *scale,
                follow: *follow,
            }
        }
        Callback::Projectile {
            member,
            hit_variant,
            origin: at,
            heading,
            height,
        } => AttackEvent::Projectile {
            definition: projectile(scene, *member, *hit_variant, bank, resources)?,
            shot: ProjectileShot {
                origin: at.bind(false)?,
                heading: heading.map_or(ShotHeading::Facing, ShotHeading::Fixed),
                height: *height,
                ..Default::default()
            },
        },
        Callback::Scatter {
            members,
            hit_variant,
            offset,
            step,
            range,
            duration,
        } => {
            let shot = AttackEvent::ScatteredProjectile {
                choices: members
                    .iter()
                    .map(|member| projectile(scene, *member, *hit_variant, bank, resources))
                    .collect::<Result<_>>()?,
                offset: *offset,
                step: *step,
                range: *range,
            };
            return Ok(vec![shot; usize::from(*duration)]);
        }
        Callback::ProjectileRing {
            member,
            hit_variant,
            velocity,
            radius,
            directions,
            duration,
            contact_interval,
        } => {
            let mut hit = projectile(scene, *member, *hit_variant, bank, resources)?;
            Arc::make_mut(&mut hit).velocity = *velocity;
            let mut visual = Arc::clone(&hit);
            Arc::make_mut(&mut visual).contact = None;
            return Ok((0..*duration)
                .map(|age| {
                    let contact = age.is_multiple_of(*contact_interval);
                    AttackEvent::ProjectileRing {
                        definition: Arc::clone(if contact { &hit } else { &visual }),
                        radius: *radius,
                        directions: *directions,
                    }
                })
                .collect());
        }
        _ => unreachable!("only scene callbacks need a bank"),
    };
    Ok(vec![event])
}

fn release_weapon(
    weapon: &TemporaryWeapons,
    actor: &HostMember<'_>,
    form: Option<&FormTrack>,
    bank: resonance_battle::ResourceId,
    resources: &mut Resources<'_>,
    attack: &mut PreparedAttack,
) -> Result<()> {
    let appearance = resources
        .prepared
        .effect_member(bank, weapon.release_effect)?;
    attack.events.push((
        attack.end_at,
        AttackEvent::sound((resources.sound)(weapon.release_sound)?),
    ));
    let bones = match form {
        Some(track) => track.release_bone.as_slice(),
        None => &weapon.release_bones,
    };
    for name in bones {
        let bone = actor
            .model
            .skeleton
            .bones
            .iter()
            .position(|bone| bone.name == *name)
            .and_then(|index| u16::try_from(index).ok())
            .with_context(|| format!("missing combination release bone {name}"))?;
        attack.events.push((
            attack.end_at,
            crate::battle::model::bone_effect(actor.model, bone, appearance, None),
        ));
    }
    Ok(())
}

fn projectile(
    scene: &Scene,
    member: u8,
    rule: u8,
    bank: Option<resonance_battle::ResourceId>,
    resources: &mut Resources<'_>,
) -> Result<Arc<resonance_battle::ProjectileDefinition>> {
    let row = scene
        .projectiles
        .get(usize::from(member))
        .context("missing combination projectile")?;
    // Callback hit rules are independent of projectile template selectors.
    let rule = row.hit(Some(usize::from(rule)))?;
    let hit =
        resources
            .prepared
            .native_hit(rule, &resources.rules.recoil, resources.sound, bank)?;
    let banks: &[(u8, resonance_battle::ResourceId)] = match bank {
        Some(bank) => &[(0, bank), (6, bank), (1, resources.techniques)],
        None => &[(1, resources.techniques)],
    };
    resources
        .prepared
        .projectile(resources.files, &row.projectile, hit, banks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::normal::timeline;
    use resonance_content::{battle_action::ActionPose, battle_normal::Event};
    use serde_json::json;

    fn pose(blend: u8) -> Event {
        Event::Pose(ActionPose {
            clip: 0,
            start: 0.,
            end: None,
            rate: 1.,
            blend,
            repeat: false,
        })
    }

    fn movement(
        role: &Role,
        track: Option<&UnisonTrack>,
        form: Option<Vec<(u16, Event)>>,
    ) -> Result<Vec<(u16, AttackEvent)>> {
        let form = form.map(|events| FormTrack {
            role: 0,
            phase: 0,
            events,
            release_bone: None,
        });
        let mut attack = PreparedAttack::new(track.map_or(8, |t| t.duration));
        schedule(
            Some(role),
            track,
            form.as_ref(),
            &mut attack,
            &mut (),
            |_, out, at, event| {
                let event = match event {
                    Event::Pose(pose) => AttackEvent::Pose(pose.try_map(|clip| -> Result<_> {
                        Ok(resonance_battle::MotionBinding {
                            model: resonance_battle::ResourceId(0),
                            clip,
                        })
                    })?),
                    Event::Command(op) => AttackEvent::Command(op.clone()),
                    _ => panic!("expected pose or movement"),
                };
                out.push((at, event));
                Ok(())
            },
            |_, cb| {
                let Callback::Scatter { duration, .. } = cb else {
                    unreachable!()
                };
                Ok(vec![
                    AttackEvent::Command(Op::Braking(0.5));
                    usize::from(*duration)
                ])
            },
        )?;
        Ok(attack.events)
    }

    #[test]
    fn forward_feedback_starts_on_the_first_positive_move() -> Result<()> {
        let role: Role = serde_json::from_value(json!({
            "source": {"action":"battle/artes/strike"}, "visible":true,
            "forward_feedback":{"duration":4,"limit":1}
        }))?;
        let mut attack = PreparedAttack::new(30);
        for (at, speed) in [(2, -1.), (18, 2.), (16, 1.)] {
            attack
                .events
                .push((at, AttackEvent::Command(Op::forward(speed))));
        }
        add_forward_feedback(&role, &mut attack)?;
        assert!(matches!(
            attack.events.last(),
            Some((16, AttackEvent::UnisonFeedback { .. }))
        ));
        Ok(())
    }

    #[test]
    fn only_forward_feedback_follows_the_forms_replacement_dash() -> Result<()> {
        let role: Role = serde_json::from_value(json!({
            "source": {"phases":{"characters/first":0}}, "visible":true,
            "forward_feedback":{"duration":4,"limit":1},
            "events":[[5,{"feedback":{"duration":2,"limit":1}}]]
        }))?;
        let track = UnisonTrack {
            duration: 30,
            events: vec![(0, pose(4)), (8, Event::Command(Op::forward(5.)))],
            ..Default::default()
        };
        let dash = Event::Command(Op::TraverseTarget {
            duration: 10,
            clearance: 12.,
            max_distance: 100.,
        });
        let commands = movement(&role, Some(&track), Some(vec![(0, pose(0)), (16, dash)]))?;
        let mut attack = PreparedAttack::new(track.duration);
        attack.events = commands;
        add_forward_feedback(&role, &mut attack)?;
        timeline!(attack.events;
            9 => AttackEvent::UnisonFeedback { duration: 2, .. },
            0 => AttackEvent::Pose(_),
            16 => AttackEvent::Command(Op::TraverseTarget { .. }),
            16 => AttackEvent::UnisonFeedback { duration: 4, .. },
        );
        Ok(())
    }

    #[test]
    fn repeated_launches_share_order_with_other_callbacks() -> Result<()> {
        let role: Role = serde_json::from_value(json!({
            "source": {"action":"battle/artes/strike"}, "visible":true,
            "events":[
                [5,{"feedback":{"duration":4,"limit":1}}],
                [4,{"scatter":{"members":[1],"hit_variant":0,"offset":[0,0,0],
                                "step":[1,0,1],"range":5,"duration":2}}],
                [5,{"ordinary":{"braking":0.25}}]
            ]
        }))?;
        let mut commands = movement(&role, None, None)?;
        commands.sort_by_key(|(at, _)| *at);
        timeline!(commands;
            4 => AttackEvent::Command(Op::Braking(0.5)),
            5 => AttackEvent::UnisonFeedback { .. },
            5 => AttackEvent::Command(Op::Braking(0.5)),
            5 => AttackEvent::Command(Op::Braking(0.25)),
        );
        Ok(())
    }

    #[test]
    fn visibility_callbacks_keep_declaration_order_after_pose_waits() -> Result<()> {
        let role: Role = serde_json::from_value(json!({
            "source": {"phases":{"characters/first":0}}, "visible":true,
            "events":[
                [5,{"hide_weapons":{"slots":[0]}}],
                [5,{"ordinary":{"weapon_visibility":[[0,true]]}}],
                [6,{"ordinary":{"weapon_visibility":[[0,true]]}}],
                [6,{"hide_weapons":{"slots":[0]}}]
            ]
        }))?;
        let track = UnisonTrack {
            duration: 20,
            events: vec![(0, pose(4))],
            ..Default::default()
        };
        for (source, delay) in [(Some(&track), 4), (None, 0)] {
            let mut events = movement(&role, source, None)?;
            if source.is_some() {
                assert!(matches!(events.remove(0), (0, AttackEvent::Pose(_))));
            }
            let expected = [(5, false), (5, true), (6, true), (6, false)];
            assert_eq!(events.len(), expected.len());
            for ((at, event), (tick, visible)) in events.into_iter().zip(expected) {
                let AttackEvent::Command(Op::WeaponVisibility(slots)) = event else {
                    panic!("expected weapon visibility")
                };
                assert_eq!((at, slots[0].1), (tick + delay, visible));
            }
        }
        // The form replaces ordinary rig visibility, retaining both scene commands.
        let mut commands = movement(&role, Some(&track), Some(track.events.clone()))?;
        commands.sort_by_key(|(at, _)| *at);
        timeline!(commands;
            0 => AttackEvent::Pose(_),
            9 => AttackEvent::Command(Op::WeaponVisibility(_)),
            10 => AttackEvent::Command(Op::WeaponVisibility(_)),
        );
        Ok(())
    }
}
