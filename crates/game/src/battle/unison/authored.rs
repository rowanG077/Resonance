//! Flatten scene tracks, role callbacks and form performances into actor actions.
use super::*;
use action::Command;
use anyhow::ensure;
use resonance_battle::{
    AttackOrigin, PreparedAttack, UnisonPlacement, UnisonRole, VoicePriority, WeaponSlot,
};
use resonance_content::battle_scene::UnisonTrack;
use resonance_content::battle_unison::{Callback, Feedback, Origin, TemporaryWeapons};

fn origin(value: Origin, follow: bool) -> Result<AttackOrigin> {
    let finite = |v: [f32; 3]| -> Result<_> {
        ensure!(v.into_iter().all(f32::is_finite), "invalid Unison offset");
        Ok(v)
    };
    let origin = match value {
        Origin::ActorRoot => return Ok(AttackOrigin::ActorRoot),
        Origin::ActorAim => return Ok(AttackOrigin::ActorAim),
        Origin::TargetRoot => return Ok(AttackOrigin::TargetRoot),
        Origin::TargetAim => return Ok(AttackOrigin::TargetAim),
        Origin::World(position) => AttackOrigin::World(finite(position)?),
        Origin::TargetAimHeight { minimum_height } => {
            ensure!(minimum_height.is_finite(), "invalid Unison height clamp");
            AttackOrigin::TargetAimHeight { minimum_height }
        }
        Origin::TargetRootOffset { offset, rotated } => AttackOrigin::TargetRootOffset {
            offset: finite(offset)?,
            rotated,
        },
        Origin::TargetAimOffset { offset, rotated } => AttackOrigin::TargetAimOffset {
            offset: finite(offset)?,
            rotated,
        },
        Origin::WorldOffset { offset, rotated } => AttackOrigin::WorldOffset {
            offset: finite(offset)?,
            rotated,
        },
    };
    ensure!(
        !follow,
        "Unison offset effects cannot follow an unshifted anchor"
    );
    Ok(origin)
}

pub(super) fn prepare(
    combination: &Combination,
    pairs: &[Pair],
    party: &BTreeMap<usize, HostMember<'_>>,
    resources: &mut Resources<'_>,
    actions: &mut ActionDefinitions,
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
        .unison_scenes
        .get(&combination.scene)
        .cloned()
        .context("uncaptured Unison scene")?;
    let bank = scene.bank.as_ref();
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
                    let mut attack = PreparedAttack::new(track.duration);
                    attack.recovery = track.recovery;
                    (attack, Some(track), form)
                }
            };
            let mut commands =
                prepare_callbacks(role, track.as_ref(), attack.end_at, |callback| {
                    scene_events(callback, scene, bank, resources)
                })?;
            if let Some(form) = form {
                // Use the original scene clock, then replace the performance for this rig.
                form.apply(&mut commands, attack.end_at)?;
            }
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
                commands,
                track.as_ref(),
                actor,
                &temporary_weapons,
                bank,
                resources,
            )?;
            add_forward_feedback(role, &mut attack)?;
            if actor.form.is_none()
                && let Some(voice) = &role.opening_voice
                && let Some(sound) = resources.voices.absolute_keyed(
                    actor.source(),
                    Some(voice),
                    &mut resources.sound,
                )?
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
                action: actions.insert(ActionDefinition::attack(attack, 0)),
                placement: role.placement.map(|p| UnisonPlacement {
                    direction: p.direction,
                    distance: p.distance,
                }),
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

/// Keep callbacks together until the final stable sort. A repeated release
/// can share a tick with a later declaration, even if it started earlier.
fn prepare_callbacks(
    role: &Role,
    track: Option<&UnisonTrack>,
    end_at: u16,
    mut scene_events: impl FnMut(&Callback) -> Result<Vec<AttackEvent>>,
) -> Result<Vec<(u16, Command)>> {
    let mut commands: Vec<_> = track
        .into_iter()
        .flat_map(|source| &source.events)
        .map(|(at, event)| (*at, Command::Ordinary(event.clone())))
        .collect();
    let elapsed = |tick| -> Result<_> {
        let at = match track {
            Some(track) => action::elapsed(track, tick)?,
            None => tick,
        };
        ensure!(
            at <= end_at,
            "authored Unison callback exceeds participant duration"
        );
        Ok(at)
    };
    for (tick, callback) in &role.events {
        let command = match callback {
            Callback::Ordinary(event) => Command::Ordinary(event.clone()),
            Callback::HideWeapons { slots } => Command::Prepared(AttackEvent::WeaponVisibility(
                slots
                    .iter()
                    .map(|&slot| (Some(WeaponSlot(slot)), false))
                    .collect(),
            )),
            Callback::Feedback(feedback) => Command::Prepared(feedback_event(*feedback)),
            Callback::PositionFromTarget { height, retreat } => {
                Command::Prepared(AttackEvent::PositionFromTarget {
                    height: *height,
                    retreat: *retreat,
                })
            }
            Callback::Effect { .. }
            | Callback::CommonEffect { .. }
            | Callback::Projectile { .. }
            | Callback::ProjectileRing { .. }
            | Callback::Scatter { .. } => {
                for (age, event) in scene_events(callback)?.into_iter().enumerate() {
                    commands.push((
                        elapsed(tick + u16::try_from(age)?)?,
                        Command::Prepared(event),
                    ));
                }
                continue;
            }
        };
        commands.push((elapsed(*tick)?, command));
    }
    Ok(commands)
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
            AttackEvent::TraverseTarget { .. } => Some(*at),
            AttackEvent::Move {
                forward: Some(speed),
                ..
            } if *speed > 0. => Some(*at),
            _ => None,
        })
        .min()
        .context("missing combination forward movement")?;
    attack.events.push((at, feedback_event(feedback)));
    Ok(())
}

fn scene_events(
    callback: &Callback,
    scene: &Scene,
    bank: Option<&EffectResource>,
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
            let origin = origin(*at, *follow)?;
            let effect_bank = if matches!(callback, Callback::CommonEffect { .. }) {
                &resources.common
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
        } => AttackEvent::ProjectileAt {
            definition: projectile(scene, *member, *hit_variant, bank, resources)?,
            origin: origin(*at, false)?,
            heading: *heading,
            height: *height,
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
    bank: &EffectResource,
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
            AttackEvent::EffectAt {
                appearance,
                origin: AttackOrigin::Bone(resonance_battle::MeleeAnchor {
                    group: None,
                    resource: actor.model.resource,
                    bone,
                }),
                heading: None,
                scale: None,
                follow: false,
            },
        ));
    }
    Ok(())
}

fn projectile(
    scene: &Scene,
    member: u8,
    rule: u8,
    bank: Option<&EffectResource>,
    resources: &mut Resources<'_>,
) -> Result<Arc<resonance_battle::ProjectileDefinition>> {
    let row = scene
        .projectiles
        .get(usize::from(member))
        .context("missing combination projectile")?;
    // Callback hit rules are independent of projectile template selectors.
    let rule = row.hit(Some(usize::from(rule)))?;
    let hit = resources
        .prepared
        .native_hit(rule, resources.recoil, resources.sound, bank)?;
    let banks: &[(u8, &EffectResource)] = match bank {
        Some(bank) => &[(0, bank), (6, bank), (1, &resources.techniques)],
        None => &[(1, &resources.techniques)],
    };
    resources
        .prepared
        .projectile(resources.files, &row.projectile, hit, rule.cooldown, banks)
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn form_commands(
        role: &Role,
        track: &UnisonTrack,
        events: Vec<(u16, Event)>,
    ) -> Result<Vec<(u16, Command)>> {
        let mut commands =
            prepare_callbacks(role, Some(track), track.duration, |_| unreachable!())?;
        let form = FormTrack {
            role: 0,
            phase: 0,
            events,
            release_bone: None,
        };
        form.apply(&mut commands, track.duration)?;
        Ok(commands)
    }

    fn movement(commands: Vec<(u16, Command)>) -> Result<Vec<(u16, AttackEvent)>> {
        let mut events = Vec::new();
        for (at, command) in commands {
            let event = match command {
                Command::Ordinary(Event::Pose(_)) => continue,
                Command::Ordinary(event) => crate::battle::normal::movement_event(&event)?,
                Command::Prepared(event) => event,
            };
            events.push((at, event));
        }
        Ok(events)
    }

    #[test]
    fn forward_feedback_starts_on_the_first_positive_move() -> Result<()> {
        let role: Role = serde_json::from_value(json!({
            "source": {"action":"battle/artes/strike"}, "visible":true,
            "forward_feedback":{"duration":4,"limit":1}
        }))?;
        let mut attack = PreparedAttack::new(30);
        for (at, speed) in [(2, -1.), (18, 2.), (16, 1.)] {
            let event: Event = Event::Forward(speed);
            attack
                .events
                .push((at, crate::battle::normal::movement_event(&event)?));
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
            events: vec![(0, pose(4)), (8, Event::Forward(5.))],
            ..Default::default()
        };
        let dash = Event::TraverseTarget {
            duration: 10,
            clearance: 12.,
            max_distance: 100.,
        };
        let commands = form_commands(&role, &track, vec![(0, pose(0)), (16, dash)])?;
        let mut attack = PreparedAttack::new(track.duration);
        attack.events = movement(commands)?;
        add_forward_feedback(&role, &mut attack)?;
        assert!(matches!(
            attack.events.as_slice(),
            [
                (9, AttackEvent::UnisonFeedback { duration: 2, .. }),
                (16, AttackEvent::TraverseTarget { .. }),
                (16, AttackEvent::UnisonFeedback { duration: 4, .. }),
            ]
        ));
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
        let mut commands = prepare_callbacks(&role, None, 8, |callback| {
            let Callback::Scatter { duration, .. } = callback else {
                unreachable!()
            };
            // Stand in for a prepared projectile without requiring a scene bank.
            Ok(vec![AttackEvent::Braking(0.5); usize::from(*duration)])
        })?;
        commands.sort_by_key(|(at, _)| *at);
        assert!(matches!(
            commands.as_slice(),
            [
                (4, Command::Prepared(AttackEvent::Braking(0.5))),
                (5, Command::Prepared(AttackEvent::UnisonFeedback { .. })),
                (5, Command::Prepared(AttackEvent::Braking(0.5))),
                (5, Command::Ordinary(Event::Braking(0.25))),
            ]
        ));
        Ok(())
    }

    #[test]
    fn visibility_callbacks_keep_declaration_order_after_pose_waits() -> Result<()> {
        let role: Role = serde_json::from_value(json!({
            "source": {"phases":{"characters/first":0}}, "visible":true,
            "events":[
                [5,{"hide_weapons":{"slots":[0]}}],
                [5,{"ordinary":{"weapon_visibility":{"slot":0,"visible":true}}}],
                [6,{"ordinary":{"weapon_visibility":{"slot":0,"visible":true}}}],
                [6,{"hide_weapons":{"slots":[0]}}]
            ]
        }))?;
        let track = UnisonTrack {
            duration: 20,
            events: vec![(0, pose(4))],
            ..Default::default()
        };
        for (source, delay) in [(Some(&track), 4), (None, 0)] {
            let commands = prepare_callbacks(&role, source, track.duration, |_| unreachable!())?;
            let events = movement(commands)?;
            let expected = [(5, false), (5, true), (6, true), (6, false)];
            assert_eq!(events.len(), expected.len());
            for ((at, event), (tick, visible)) in events.into_iter().zip(expected) {
                let AttackEvent::WeaponVisibility(slots) = event else {
                    panic!("expected weapon visibility")
                };
                assert_eq!((at, slots[0].1), (tick + delay, visible));
            }
        }
        // The form replaces ordinary rig visibility, retaining both scene commands.
        let mut commands = form_commands(&role, &track, track.events.clone())?;
        commands.sort_by_key(|(at, _)| *at);
        assert!(matches!(
            commands.as_slice(),
            [
                (0, Command::Ordinary(Event::Pose(_))),
                (9, Command::Prepared(AttackEvent::WeaponVisibility(_))),
                (10, Command::Prepared(AttackEvent::WeaponVisibility(_)))
            ]
        ));
        Ok(())
    }
}
