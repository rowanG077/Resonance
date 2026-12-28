//! Flatten scene tracks, role callbacks and form performances into actor actions.
use super::*;
use anyhow::ensure;
use resonance_battle::{AttackOrigin, UnisonPlacement, UnisonRole};
use resonance_content::battle_unison::{Callback, Execution, Origin};

fn has_pair(execution: &Execution, actors: &[Participant<'_>]) -> bool {
    actors.iter().any(|first| {
        phase(&execution.roles[0], 0, first.owner, first.track).is_some()
            && actors.iter().any(|second| {
                first.actor != second.actor
                    && phase(&execution.roles[1], 1, second.owner, second.track).is_some()
            })
    })
}

fn origin(value: Origin) -> Result<AttackOrigin> {
    Ok(match value {
        Origin::ActorRoot => AttackOrigin::ActorRoot,
        Origin::ActorAim => AttackOrigin::ActorAim,
        Origin::TargetRoot => AttackOrigin::TargetRoot,
        Origin::TargetAim => AttackOrigin::TargetAim,
        Origin::World(position) => {
            ensure!(
                position.iter().all(|v| v.is_finite()),
                "invalid Unison world point"
            );
            AttackOrigin::World(position)
        }
        Origin::TargetAimHeight { minimum_height } => {
            ensure!(minimum_height.is_finite(), "invalid Unison height clamp");
            AttackOrigin::TargetAimHeight { minimum_height }
        }
        Origin::TargetRootOffset { offset, rotated } => {
            ensure!(
                offset.iter().all(|v| v.is_finite()),
                "invalid Unison offset"
            );
            AttackOrigin::TargetRootOffset { offset, rotated }
        }
        Origin::TargetAimOffset { offset, rotated } => {
            ensure!(
                offset.iter().all(|v| v.is_finite()),
                "invalid Unison offset"
            );
            AttackOrigin::TargetAimOffset { offset, rotated }
        }
        Origin::WorldOffset { offset, rotated } => {
            ensure!(
                offset.iter().all(|v| v.is_finite()),
                "invalid Unison offset"
            );
            AttackOrigin::WorldOffset { offset, rotated }
        }
    })
}

pub(super) fn prepare(
    execution: &Execution,
    scene: &Scene,
    bank: Option<&EffectResource>,
    participants: &[Participant<'_>],
    resources: &mut Resources<'_>,
    actions: &mut ActionDefinitions,
) -> Result<Option<UnisonCombination>> {
    execution.validate()?;
    if !has_pair(execution, participants) {
        return Ok(None);
    }
    let mut roles: [Vec<UnisonRole>; 2] = Default::default();
    for (index, role) in execution.roles.iter().enumerate() {
        for actor in participants {
            let Some(variant) = phase(role, index, actor.owner, actor.track) else {
                continue;
            };
            let mut source = scene
                .actions
                .get(&variant)
                .context("missing authored Unison participant phase")?
                .prepared()?
                .clone();
            if actor.track.is_none() {
                action::remove_empty_blends(&mut source, actor.null_motions)?;
            }
            let callbacks = prepare_callbacks(role, &mut source, scene, bank, resources)?;
            if let Some(track) = actor.track {
                // Clock shared callbacks from the original track before replacing the performance.
                track.apply(&mut source)?;
            }
            let temporary_weapons = actor.temporary_weapons[index];
            let mut attack = action::prepare(&source, actor, temporary_weapons, bank, resources)?;
            if actor.track.is_none()
                && let Some(voice) = role.opening_voice
                && let Some(sound) = resources.voices.absolute(
                    crate::battle::model::ModelSource::Party(actor.owner.clone()),
                    Some(voice),
                    &mut resources.sound,
                )?
            {
                attack.events.insert(
                    0,
                    (
                        0,
                        AttackEvent::Voice {
                            sound,
                            priority: resonance_battle::VoicePriority::Action,
                        },
                    ),
                );
            }
            attack.events.extend(callbacks);
            if let Some(weapon) = &role.temporary_weapons {
                ensure!(
                    !temporary_weapons.is_empty(),
                    "missing authored Unison temporary weapon"
                );
                let bank = bank.context("Unison weapon release requires a scene effects bank")?;
                release_weapon(weapon, actor, bank, resources, &mut attack)?;
            }
            attack.events.sort_by_key(|(at, _)| *at);
            roles[index].push(UnisonRole {
                actor: actor.actor,
                action: actions.insert(ActionDefinition {
                    normal: None,
                    tp_cost: 0,
                    execution: ActionExecution::Attack(attack),
                }),
                placement: role.placement.map(|p| UnisonPlacement {
                    direction: p.direction,
                    distance: p.distance,
                }),
                visible: role.visible,
                temporary_weapons: temporary_weapons.to_vec(),
            });
        }
    }
    let mut voices = Vec::new();
    for voice in &execution.voices {
        let mut pair = Vec::new();
        for (role, name) in voice.characters.iter().enumerate() {
            if let Some(actor) = participants.iter().find(|actor| {
                actor.track.is_none()
                    && actor.owner == name
                    && phase(&execution.roles[role], role, actor.owner, actor.track).is_some()
            }) {
                pair.push(actor.actor);
            }
        }
        if pair.len() == 2
            && pair[0] != pair[1]
            && let Some(sound) = (resources.sound)(voice.sound)?
        {
            voices.push(([pair[0], pair[1]], pair[usize::from(voice.speaker)], sound));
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

/// Keep declaration order until the final stable sort. Feedback and a projectile
/// from a repeated release can share a tick even when the release starts earlier.
fn prepare_callbacks(
    role: &battle_unison::Role,
    source: &mut resonance_content::battle_martial::Attack,
    scene: &Scene,
    bank: Option<&EffectResource>,
    resources: &mut Resources<'_>,
) -> Result<Vec<(u16, AttackEvent)>> {
    let mut callbacks = Vec::new();
    for (tick, callback) in &role.events {
        let elapsed = |tick| -> Result<_> {
            let at = action::elapsed(source, tick)?;
            ensure!(
                at <= source.duration,
                "authored Unison callback exceeds participant duration"
            );
            Ok(at)
        };
        let at = elapsed(*tick)?;
        let event = match callback {
            Callback::Ordinary(event) => {
                source.events.push((at, event.clone()));
                continue;
            }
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
                ensure!(
                    !*follow
                        || matches!(
                            at,
                            Origin::ActorRoot
                                | Origin::ActorAim
                                | Origin::TargetRoot
                                | Origin::TargetAim
                        ),
                    "Unison offset effects cannot follow an unshifted anchor"
                );
                let effect_bank = if matches!(callback, Callback::CommonEffect { .. }) {
                    &resources.common
                } else {
                    bank.context("Unison effect requires a scene effects bank")?
                };
                AttackEvent::EffectAt {
                    appearance: resources.prepared.effect_member(effect_bank, *member)?,
                    origin: origin(*at)?,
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
                origin: origin(*at)?,
                heading: *heading,
                height: *height,
            },
            Callback::Feedback(feedback) => AttackEvent::UnisonFeedback {
                duration: feedback.duration,
                limit: feedback.limit,
            },
            Callback::Scatter {
                members,
                hit_variant,
                offset,
                step,
                range,
                duration,
            } => {
                let choices = members
                    .iter()
                    .map(|member| projectile(scene, *member, *hit_variant, bank, resources))
                    .collect::<Result<Arc<[_]>>>()?;
                for age in 0..*duration {
                    callbacks.push((
                        elapsed(tick + age)?,
                        AttackEvent::ScatteredProjectile {
                            choices: Arc::clone(&choices),
                            offset: *offset,
                            step: *step,
                            range: *range,
                        },
                    ));
                }
                continue;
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
                for age in 0..*duration {
                    let definition = if age.is_multiple_of(*contact_interval) {
                        &hit
                    } else {
                        &visual
                    };
                    callbacks.push((
                        elapsed(tick + age)?,
                        AttackEvent::ProjectileRing {
                            definition: Arc::clone(definition),
                            radius: *radius,
                            directions: *directions,
                        },
                    ));
                }
                continue;
            }
            Callback::HideWeapons { slots } => AttackEvent::WeaponVisibility(
                slots
                    .iter()
                    .map(|&slot| (Some(resonance_battle::WeaponSlot(slot)), false))
                    .collect(),
            ),
            Callback::PositionFromTarget { height, retreat } => AttackEvent::PositionFromTarget {
                height: *height,
                retreat: *retreat,
            },
        };
        callbacks.push((at, event));
    }
    source.events.sort_by_key(|(at, _)| *at);
    if let Some(feedback) = role.forward_feedback {
        // Movement timestamps already include the pose waits.
        let at = source
            .events
            .iter()
            .find_map(|(at, event)| match event {
                resonance_content::battle_normal::Event::Forward(speed) if *speed > 0. => Some(*at),
                _ => None,
            })
            .context("missing combination forward movement")?;
        callbacks.push((
            at,
            AttackEvent::UnisonFeedback {
                duration: feedback.duration,
                limit: feedback.limit,
            },
        ));
    }
    Ok(callbacks)
}

fn release_weapon(
    weapon: &battle_unison::TemporaryWeapons,
    actor: &Participant<'_>,
    bank: &EffectResource,
    resources: &mut Resources<'_>,
    attack: &mut resonance_battle::PreparedAttack,
) -> Result<()> {
    let appearance = resources
        .prepared
        .effect_member(bank, weapon.release_effect)?;
    attack.events.push((
        attack.end_at,
        AttackEvent::sound((resources.sound)(weapon.release_sound)?),
    ));
    let bones = match actor.track {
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
    let rule = row.hit_variant(usize::from(rule))?;
    let recoil = resources.recoil;
    let mut hit = crate::battle::hit::authored(rule, recoil)?;
    if let Some(sound) = rule.sound {
        hit.sound = (resources.sound)(Sound::Cue(sound))?;
    }
    if let Some(member) = rule.effect {
        let bank = bank.context("Unison projectile hit effect requires a scene effects bank")?;
        hit.effect = Some(resources.prepared.effect_member(bank, member)?);
    }
    let banks: &[(u8, &EffectResource)] = match bank {
        Some(bank) => &[(0, bank), (6, bank), (1, &resources.techniques)],
        None => &[(1, &resources.techniques)],
    };
    let mut definition =
        resources
            .prepared
            .projectile(resources.files, &row.projectile, hit, banks)?;
    Arc::make_mut(&mut definition)
        .contact
        .as_mut()
        .context("combination projectile has no contact")?
        .cooldown = rule.cooldown;
    Ok(definition)
}
