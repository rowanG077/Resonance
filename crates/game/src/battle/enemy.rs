//! Prepare native enemy actions and hit volumes.

use super::{ActionDefinition, encounter::resources::Arte, model::ModelSource};
use anyhow::{Context, Result};
use resonance_battle::{
    ActionKey, AttackEvent as Event, AttackOrigin as Origin, Difficulty, MeleeAnchor, MeleeVolume,
    ModelDefinition, PreparedAttack, PreparedSpell, VoicePriority, WeaponDefinition,
};
use resonance_content::battle_action::Command as Op;
use resonance_content::{
    action::{Execution, Release},
    arte::document::Key as ArteKey,
    battle_action::{ActionPose, EnemyBehavior, EnemyEvent, EnemyExecution},
    battle_enemy,
    battle_normal::Event as Callback,
    monster::MonsterStats,
};
use std::{collections::BTreeSet, sync::Arc};
use symphonia_constants::MonsterId;

#[cfg(test)]
mod final_fury_tests;

/// Difficulty increases health, TP and offensive statistics. Imported storage
/// widths never limit combat arithmetic; only the actor's vital bounds apply.
fn statistics(
    source: &MonsterStats,
    difficulty: Difficulty,
    fixed: Option<u32>,
) -> Result<resonance_battle::Actor> {
    use resonance_battle::{Actor, CombatStats, Control, EquipmentAttributes, Side};
    let vital_numerator = difficulty as u64 + 2;
    let combat_numerator = difficulty as i32 + 4;
    let hp = |value: u32| (u64::from(value) * vital_numerator / 2).min(i32::MAX as u64) as i32;
    let tp = |value: u16| (u64::from(value) * vital_numerator / 2).min(u64::from(u16::MAX)) as u16;
    let combat = |value: i32| value.max(0) * combat_numerator / 4;
    let combat = CombatStats {
        slash: combat(i32::from(source.attack)),
        thrust: combat(i32::from(source.thrust)),
        defense: i32::from(source.defense),
        intelligence: combat(i32::from(source.intelligence)),
        accuracy: combat(i32::from(source.accuracy)),
        evasion: combat(i32::from(source.evasion)),
        level: source.level,
    };
    let max_hp = if let Some(value) = fixed {
        anyhow::ensure!(
            value > 0 && value <= i32::MAX as u32,
            "invalid fixed enemy health"
        );
        value as i32
    } else {
        hp(source.hp)
    };
    let mut gear = EquipmentAttributes::new(max_hp, tp(source.tp), combat);
    gear.luck = u16::from(source.luck);
    let mut actor = Actor::new(Side::Enemy, Control::Enemy, gear);
    if fixed.is_none() && source.initial_hp != 0 {
        actor.hp = hp(source.initial_hp);
    }
    if source.initial_tp != 0 {
        actor.tp = tp(source.initial_tp);
    }
    Ok(actor)
}

/// Live encounters can override HP. A detached viewer uses the Monster Book values.
pub(super) fn spawn<P>(
    monster: &resonance_content::monster::Monster<P>,
    rules: &battle_enemy::rules::Rules,
    variant: usize,
    difficulty: Difficulty,
    fixed_hp: Option<u32>,
    recoil: &resonance_content::battle_recoil::Table,
) -> Result<resonance_battle::Actor> {
    use resonance_battle::{Affinity::*, Collider, OverLimit};
    let row = monster
        .statistics
        .get(variant)
        .context("enemy statistics variant is not authored")?;
    let mut actor = statistics(row, difficulty, fixed_hp)?;
    let profile = &rules.profile.body;
    let collider = rules.body_collider;
    let gear = &mut actor.equipment;
    gear.base_element = monster.attack_element;
    gear.affinities = monster.affinities.map(|code| match code {
        1 => Weak,
        2 => Resistant,
        3 => Absorb,
        4 => Immune,
        _ => Normal,
    });

    actor.body.collider = Some(Collider::standing(collider.radius, collider.height));
    actor.overlimit = OverLimit::new(
        profile
            .initial_overlimit
            .try_into()
            .context("negative initial Over Limit charge")?,
    )?;
    actor.guard.recovery_bonus = rules.guard_recovery_bonus;
    actor.one_damage_per_hit = profile.traits.one_damage_per_hit.unwrap_or(false);
    // Prepare braking before an enemy can time out during approach.
    actor.movement.braking = 0.55;
    super::profile::apply(recoil, profile, &mut actor)?;
    actor.position[1] = profile.ground_offset;
    for change in super::enemy_stage::changes(rules, variant) {
        actor.body.scale += change.scale_delta;
    }
    Ok(actor)
}

pub const PUMPKIN_TREE: u8 = MonsterId::PumpkinTree.raw();
pub const SEWER_RAT: u8 = MonsterId::SewerRat34.raw();
pub const ZOMBIE: u8 = MonsterId::Zombie.raw();
pub const GHOUL: u8 = MonsterId::Ghoul.raw();

struct EnemyAction<'a> {
    enemy: u8,
    index: usize,
    model: Option<&'a ModelDefinition>,
    source: &'a battle_enemy::rules::Rules,
    metadata: &'a resonance_content::battle_action::EnemyAction<
        battle_enemy::rules::Execution,
        resonance_content::sound::Key,
        battle_enemy::document::Key,
    >,
}

/// A direct spell can debuff the opponent and deal elemental damage together.
/// Only damaging projectiles contribute to its Special Guard warning.
pub(super) fn projectile_threat(
    aim: resonance_battle::TechniqueTarget,
    spell: &PreparedSpell,
) -> Option<resonance_battle::CastingThreat> {
    use resonance_battle::{CastingThreat, HitElement, Power, TechniqueTarget};

    if aim != TechniqueTarget::Enemy {
        return None;
    }
    let mut hits = spell
        .projectiles
        .iter()
        .filter_map(|shot| shot.definition.contact.as_ref())
        .map(|contact| &contact.hit)
        .filter(|hit| !matches!(hit.power, Power::Fixed(0) | Power::Percent(0)));
    let HitElement::Element(element) = hits.next()?.element else {
        return None;
    };
    hits.all(|hit| hit.element == HitElement::Element(element))
        .then_some(CastingThreat {
            offensive: true,
            element: Some(element),
        })
}

impl super::encounter::resources::Resources<'_> {
    pub(crate) fn enemy(
        &mut self,
        enemy: u8,
        model: Option<&ModelDefinition>,
        source: &battle_enemy::rules::Rules,
        weapon_groups: &[Vec<Arc<WeaponDefinition>>],
    ) -> Result<Vec<(ActionKey, u16)>> {
        let owner = ModelSource::Enemy(enemy);
        let mut actions = Vec::new();
        for (index, metadata) in source.actions.rows.iter().enumerate() {
            if let Some(reason) = &metadata.unsupported_reason {
                anyhow::bail!("enemy {enemy} action {index}: {reason}");
            }
            let execution = metadata
                .execution
                .as_ref()
                .context("missing enemy action")?;
            let mut arte = execution
                .spell()
                .map(|key| Arte::resolve(&self.rules.techniques, key))
                .transpose()?;
            let key = match arte {
                Some(arte) => &arte.entry.action,
                None => execution.action().context("missing enemy action")?,
            };
            let selected = self
                .actions
                .get(key)
                .with_context(|| format!("uncaptured enemy action {key}"))?;
            let cost = u16::from(match arte {
                Some(arte) if metadata.tp == 0 => arte.entry.rules.tp_cost,
                _ => metadata.tp,
            });
            let input = EnemyAction {
                enemy,
                index,
                model,
                source,
                metadata,
            };
            let action = match &selected.execution {
                Execution::Enemy { track } => {
                    let key = self.enemy_track(input, track, weapon_groups)?;
                    if let EnemyExecution::Physical { physical, .. } = track.as_ref() {
                        let skill = Arte::resolve(&self.rules.techniques, &physical.arte)?;
                        self.feedback.register(key, skill.id);
                        arte = Some(skill);
                    }
                    key
                }
                Execution::Cast { release } => self.enemy_cast(input, arte, key, release, cost)?,
                Execution::Martial(track) => {
                    let attack = self.local_attack(&owner, key, track, model)?;
                    self.definitions
                        .insert(ActionDefinition::attack(attack, cost))
                }
                _ => anyhow::bail!("unsupported enemy action {key}"),
            };
            // Selection checks the enemy row and the shared arte independently.
            // The action's TP cost still determines payment at execution.
            let minimum_tp = match arte {
                Some(arte) => metadata.tp.max(arte.entry.rules.tp_cost),
                None => metadata.tp,
            };
            actions.push((action, u16::from(minimum_tp)));
        }
        if let Some(resource) = self
            .enemy_effects
            .get(usize::from(enemy))
            .and_then(|resource| self.prepared.effects.get(&resource.resource))
        {
            super::effect_program::validate_owner(resource, model)
                .with_context(|| format!("enemy {enemy} effect origins"))?;
        }
        Ok(actions)
    }
    pub(super) fn enemy_spell(
        &mut self,
        enemy: u8,
        key: &ArteKey,
        motion: Option<(&ModelDefinition, &BTreeSet<u16>)>,
    ) -> Result<Arc<PreparedSpell>> {
        let arte = Arte::resolve(&self.rules.techniques, key)?;
        let selected = self
            .actions
            .get(&arte.entry.action)
            .context("uncaptured enemy spell action")?;
        let Execution::Cast { release } = &selected.execution else {
            anyhow::bail!("referenced enemy action is not a spell")
        };
        let mut spell = self.cast_spell(&ModelSource::Enemy(enemy), arte, release, motion)?;
        // Embedded releases have no independent casting action for the HUD
        // to name. Bind the localized title on the same timed reveal.
        if spell.cutin.is_some()
            && let Some(cutin) = &mut Arc::make_mut(&mut spell).cutin
            && let Some((tick, duration)) = cutin.deferred_notice.take()
        {
            let menus = &self
                .encounter
                .context("missing enemy spell menu data")?
                .menus;
            cutin.reveal = Some((tick, menus.technique_text(key)?.name.clone(), duration));
        }
        Ok(spell)
    }

    fn enemy_cast(
        &mut self,
        EnemyAction {
            enemy,
            model,
            source,
            metadata,
            ..
        }: EnemyAction<'_>,
        arte: Option<Arte<'_>>,
        key: &resonance_content::action::Key,
        release: &Release,
        tp_cost: u16,
    ) -> Result<ActionKey> {
        let owner = ModelSource::Enemy(enemy);
        let mut cast = if let Some(arte) = arte {
            self.casting(&owner, arte, release, model, &source.null_motions)?
        } else {
            use resonance_content::{arte::TechniqueTarget, battle_action::TargetPolicy};
            let Release::Timeline(spell) = release else {
                anyhow::bail!("enemy cast {key} requires a spell arte")
            };
            let aim = if metadata.target_policy.or(source.target_strategy)
                == Some(TargetPolicy::SelfTarget)
            {
                TechniqueTarget::SelfTarget
            } else if metadata.target_allies {
                TechniqueTarget::Ally
            } else {
                TechniqueTarget::Enemy
            };
            let prepared = Arc::new(self.timeline_release(spell, aim)?);
            self.timeline_cast(&owner, key, model, spell, aim, prepared)?
        };
        cast.armor = metadata.cast_armor;
        if let Some(ticks) = metadata.cast_ticks {
            cast.duration_override = Some(u32::from(ticks));
        }
        let profile_cast = !matches!(release, Release::Timeline(_));
        let voice = metadata
            .voices
            .release
            .as_ref()
            .map(|key| {
                self.voices
                    .sound(key, resonance_content::sound::Role::ActionVoice)
                    .and_then(&mut self.sound)
            })
            .transpose()?;
        if !profile_cast {
            if let Some(ticks) = metadata.cast_ticks {
                cast.profile_ticks = i16::try_from(ticks)?;
            }
            if let Some(sound) = voice {
                let sound = sound.context("required enemy release voice was suppressed")?;
                cast.release_voice = source.profile.voices.is_some().then_some(sound);
            }
        }
        let voice = if profile_cast { voice.flatten() } else { None };
        self.register_cast(&owner, arte, cast, tp_cost, voice)
    }
    fn physical_opening(
        &mut self,
        common: &resonance_content::battle_martial::Callbacks,
        bank: Option<&super::EffectResource>,
        events: &mut Vec<(u16, Event)>,
    ) -> Result<()> {
        const ARTE_BRAKING: f32 = 0.55;
        events.push((0, Event::Command(Op::Braking(ARTE_BRAKING))));
        if let Some(member) = common.effect {
            let appearance = self
                .prepared
                .effect_member(bank.unwrap_or(&self.techniques), member)?;
            let origin = Origin::ActorRoot;
            events.push((
                0,
                if bank.is_some() {
                    Event::InitializedActionEffect { appearance, origin }
                } else {
                    Event::ActionEffect { appearance, origin }
                },
            ));
        }
        // Enemy callback order differs from party artes on a shared release tick.
        self.seal_events(common, events)?;
        self.contact_burst(common, events)?;
        self.shockwaves(&common.shockwaves, events)
    }

    fn enemy_track(
        &mut self,
        EnemyAction {
            enemy,
            model,
            source,
            metadata,
            index,
        }: EnemyAction<'_>,
        execution: &EnemyExecution,
        weapon_groups: &[Vec<Arc<WeaponDefinition>>],
    ) -> Result<ActionKey> {
        let body_motion = !source.profile.traits.body_motion_disabled;
        let pose = |source: ActionPose| -> Result<_> {
            super::model::action_pose(model, source)
                .with_context(|| format!("missing enemy {enemy} action clip {}", source.clip))
        };
        let attack = match execution {
            EnemyExecution::LeaveArena => {
                return Ok(self.definitions.insert(ActionDefinition {
                    normal: None,
                    tp_cost: u16::from(metadata.tp),
                    execution: super::ActionExecution::LeaveArena,
                }));
            }
            EnemyExecution::Attack(attack) | EnemyExecution::Physical { attack, .. } => attack,
        };
        let mut events = vec![(0, Event::Armor(attack.armor))];
        let attack_bank = execution
            .effect_skill()
            .map(|skill| self.enemy_skill_bank(skill))
            .transpose()?;
        if let EnemyExecution::Physical {
            physical: common, ..
        } = execution
        {
            self.physical_opening(&common.callbacks, attack_bank.as_deref(), &mut events)?;
        }
        let weapons = if let Some(EnemyBehavior::ActionWeapons(weapons)) =
            &source.actions.policy.behavior
            && let Some(group) = weapons
                .actions
                .get(index)
                .context("missing enemy weapon choice")?
        {
            weapon_groups
                .get(usize::from(*group))
                .context("missing enemy weapon group")?
                .as_slice()
        } else {
            model.map_or(&[][..], |model| model.weapons.as_slice())
        };
        let mut last_contact: Option<usize> = None;
        for (at, event) in &attack.events {
            match event {
                // An authored empty visual slot keeps the current pose.
                EnemyEvent::Pose(pose)
                | EnemyEvent::PartialPose { pose, .. }
                | EnemyEvent::PoseKeepingParts(pose)
                    if !body_motion
                        || (source.null_motions.contains(&pose.clip)
                            && super::model::motion(model, pose.clip).is_none()) =>
                {
                    continue;
                }
                EnemyEvent::Command(Op::AnimationRate(_)) if !body_motion => continue,
                _ => {}
            }
            let skill = execution.event_skill(event)?;
            let event = match event {
                EnemyEvent::Command(command) => Event::Command(command.clone()),
                EnemyEvent::CarriedPose {
                    slot,
                    clip,
                    rate,
                    repeat,
                } => {
                    anyhow::ensure!(
                        model.is_some_and(|model| model.weapons.iter().any(|weapon| {
                            weapon.slot == Some(*slot) && weapon.has_carried_motion(*clip)
                        })),
                        "enemy {enemy} has no independent carried clip {clip} in slot {slot:?}"
                    );
                    Event::CarriedPose {
                        slot: *slot,
                        clip: *clip,
                        rate: *rate,
                        repeat: *repeat,
                    }
                }
                EnemyEvent::SkillPresentation { event, .. } => self.skill_presentation(
                    None,
                    skill.map(|key| self.arte_handle(key)).transpose()?,
                    model,
                    event.clone(),
                )?,
                EnemyEvent::AuthoredCallback { event, .. } => match event.as_ref() {
                    Callback::EmitProjectile {
                        definition,
                        hit,
                        feedback,
                    } => {
                        let local = skill.map(|key| self.enemy_skill_bank(key)).transpose()?;
                        Event::projectile(self.martial_projectile(
                            definition,
                            hit,
                            *feedback,
                            local.as_deref(),
                        )?)
                    }
                    Callback::Voice(sound) => {
                        let Some(sound) = self.voices.absolute(
                            ModelSource::Enemy(enemy),
                            *sound,
                            &mut self.sound,
                        )?
                        else {
                            continue;
                        };
                        Event::Voice {
                            sound,
                            priority: VoicePriority::Action,
                        }
                    }
                    other => super::normal::movement_event(other)?,
                },
                EnemyEvent::Effect(member) => Event::ActionEffect {
                    appearance: self.enemy_effect(enemy, *member)?,
                    origin: Origin::ActorRoot,
                },
                EnemyEvent::CarriedEffect { slot, bone, member } => {
                    let weapon = weapons
                        .iter()
                        .find(|weapon| weapon.slot == Some(*slot))
                        .context("carried effect weapon is not prepared")?;
                    anyhow::ensure!(
                        usize::from(*bone) < weapon.bone_count(),
                        "carried effect bone is not prepared"
                    );
                    Event::InitializedEffect {
                        appearance: self.enemy_effect(enemy, *member)?,
                        origin: Origin::Bone(MeleeAnchor {
                            group: None,
                            resource: weapon.primary_resource(),
                            bone: *bone,
                        }),
                    }
                }
                EnemyEvent::CommonEffect(member) => Event::InitializedEffect {
                    appearance: self.prepared.effect_member(&self.common, *member)?,
                    origin: Origin::ActorAim,
                },
                EnemyEvent::ReleaseSpell { technique, slot } => {
                    let motion = model
                        .filter(|_| body_motion)
                        .map(|model| (model, &source.null_motions));
                    let definition = self.enemy_spell(enemy, technique, motion)?;
                    let rule = self.rules.techniques.definition(technique)?;
                    let stored = definition.transition_ticks > 0;
                    let effects = &rule.casting.effects;
                    let member = if stored {
                        effects.opening_member()
                    } else {
                        effects.members()[1]
                    };
                    Event::ReleaseSpell {
                        definition,
                        aim: rule.capabilities.target,
                        slot: *slot,
                        effect: Some(self.prepared.effect_member(&self.common, member.raw())?),
                        tint: self.element_tint(rule.element_index()),
                        sound: self.release_cue(stored)?,
                    }
                }
                EnemyEvent::UseItem { item, party } => {
                    use resonance_battle::item::Effect;
                    use resonance_content::{items::Entry, menu_data::ui_handle};
                    let item = ui_handle(self.files.catalogue::<Entry>()?.resolve(item)?)?;
                    let policy = self
                        .item_policies
                        .get(&item)
                        .context("enemy item has no prepared benefit")?;
                    anyhow::ensure!(
                        if *party {
                            policy.effect == Effect::Hourglass
                        } else {
                            matches!(
                                policy.effect,
                                Effect::Recover { party: false, .. }
                                    | Effect::Revive
                                    | Effect::Grant { .. }
                            )
                        },
                        "enemy item recipient scope is not prepared"
                    );
                    Event::UseItem(item)
                }
                EnemyEvent::WaitForHit { deadline } => Event::WaitForHit {
                    deadline: *deadline,
                    recovery: body_motion
                        .then(|| pose(attack.recovery_pose))
                        .transpose()?,
                },
                EnemyEvent::Pose(source) => Event::Pose(pose(*source)?),
                EnemyEvent::PartialPose {
                    first_bone,
                    pose: source,
                } => {
                    let count = model
                        .context("missing enemy partial-pose model")?
                        .skeleton
                        .bones
                        .len();
                    anyhow::ensure!(
                        usize::from(*first_bone) < count,
                        "partial-pose bone exceeds enemy model"
                    );
                    Event::PartialPose {
                        pose: pose(*source)?,
                        bones: (usize::from(*first_bone)..count)
                            .map(|bone| bone as u16)
                            .collect(),
                    }
                }
                EnemyEvent::PoseKeepingParts(source) => Event::PoseKeepingParts(pose(*source)?),
                EnemyEvent::Contact(contact) | EnemyEvent::ContinueContact(contact) => {
                    let volume = super::hit::volume(contact, |attachments| {
                        let model = model.context("missing enemy melee model")?;
                        model
                            .contact_anchors_with_weapons(attachments, weapons, |group| {
                                // Enemy bodies reserve twelve slots, including empty ones.
                                anyhow::ensure!(
                                    group < 12,
                                    "missing enemy melee attachment group {group}"
                                );
                                Ok(())
                            })
                            .with_context(|| {
                                format!("enemy {enemy} action {index} contact at {at}")
                            })
                    })?;
                    if matches!(&volume, MeleeVolume::Attached(anchors) if anchors.is_empty()) {
                        continue;
                    }
                    let hit = self.prepared.native_hit(
                        &contact.hit,
                        &self.rules.recoil,
                        self.sound,
                        attack_bank
                            .as_deref()
                            .or_else(|| self.enemy_effects.get(usize::from(enemy))),
                    )?;
                    let definition = super::hit::contact(contact, volume, hit);
                    let previous = last_contact.replace(events.len());
                    if matches!(event, EnemyEvent::ContinueContact(_)) {
                        let previous = previous
                            .context("enemy contact continuation has no previous window")?;
                        let (start, contact) = &mut events[previous];
                        let (Event::Contact(previous) | Event::ContinueContact(previous)) = contact
                        else {
                            unreachable!("last_contact indexes a contact command")
                        };
                        let span = &mut Arc::make_mut(previous).duration;
                        anyhow::ensure!(
                            start.checked_add(*span) == Some(*at),
                            "enemy contact continuation is not contiguous"
                        );
                        // Keep the window alive through the definition update.
                        *span = at
                            .checked_add(definition.duration)
                            .and_then(|end| end.checked_sub(*start))
                            .context("continued enemy contact exceeds tick range")?;
                        Event::ContinueContact(definition)
                    } else {
                        Event::Contact(definition)
                    }
                }
                EnemyEvent::Projectile {
                    definition,
                    hit,
                    feedback,
                } => {
                    let projectile = self.enemy_projectile(enemy, model, definition, hit)?;
                    Event::projectile(self.with_projectile_feedback(projectile, *feedback)?)
                }
                EnemyEvent::GroundProjectiles {
                    definitions,
                    hit,
                    retreat,
                } => Event::GroundProjectiles {
                    definitions: [
                        self.enemy_projectile(enemy, model, &definitions[0], hit)?,
                        self.enemy_projectile(enemy, model, &definitions[1], hit)?,
                    ],
                    retreat: *retreat,
                },
                EnemyEvent::Sound(cue) => {
                    Event::sound((self.sound)(super::voice::Sound::Cue(*cue))?)
                }
                EnemyEvent::Voice {
                    sound,
                    announcement,
                } => {
                    let Some(sound) = sound.map(&mut self.sound).transpose()?.flatten() else {
                        continue;
                    };
                    Event::Voice {
                        sound,
                        priority: if *announcement {
                            VoicePriority::Announcement
                        } else {
                            VoicePriority::Action
                        },
                    }
                }
            };
            events.push((*at, event));
        }
        if matches!(execution, EnemyExecution::Physical { .. }) {
            super::martial::default_notice(&mut events);
        }
        // Recovery keeps an already selected clip running.
        let last_pose = events.iter().rev().find_map(|(at, event)| match event {
            Event::Pose(pose) | Event::PoseKeepingParts(pose) if *at <= attack.duration => {
                Some(pose.clip.clip)
            }
            _ => None,
        });
        // An ordinary attack without pose commands retains its live animation.
        let keeps_live_pose = last_pose.is_none() && matches!(execution, EnemyExecution::Attack(_));
        if body_motion && !keeps_live_pose && last_pose != Some(attack.recovery_pose.clip) {
            events.push((attack.duration, Event::Pose(pose(attack.recovery_pose)?)));
        }
        events.sort_by_key(|(at, _)| *at);
        let mut prepared = PreparedAttack {
            events,
            chain_at: attack.chain_at,
            recovery: u16::from(attack.recovery_ticks),
            ..PreparedAttack::new(attack.duration)
        };
        if let Some(r) = &attack.contact_recovery {
            prepared.contact_recovery = Some(resonance_battle::ContactRecovery {
                pose: r.pose.filter(|_| body_motion).map(pose).transpose()?,
                movement: r.movement,
                braking: r.braking,
                pass_through_ticks: r.pass_through_ticks,
                voice: r.voice.map(&mut self.sound).transpose()?.flatten(),
                expressions: r.expressions,
            });
        }
        if let EnemyExecution::Physical { physical, .. } = execution
            && let Some(landing) = physical.callbacks.landing
        {
            prepared.chain_at = None;
            self.finish_landing(
                &mut prepared,
                model,
                landing,
                &physical.callbacks.callback_hits,
            )?;
        }
        if prepared
            .events
            .iter()
            .any(|(_, event)| matches!(event, Event::Command(Op::ActionScene { .. })))
        {
            prepared.chain_at = None;
        }
        Ok(self
            .definitions
            .insert(ActionDefinition::attack(prepared, u16::from(metadata.tp))))
    }
    fn enemy_projectile(
        &mut self,
        enemy: u8,
        model: Option<&ModelDefinition>,
        definition: &resonance_content::battle_projectile::Projectile,
        hit: &resonance_content::battle_action::ActionHit,
    ) -> Result<Arc<resonance_battle::ProjectileDefinition>> {
        use resonance_content::battle_projectile::ProjectileOrigin;
        let motion = &definition.motion;
        let origin = match motion.origin {
            ProjectileOrigin::Bone(bone) => Some(bone),
            _ => None,
        };
        for bone in [
            origin,
            motion.bone_direction.map(|v| v.from),
            motion.bone_direction.map(|v| v.to),
        ]
        .into_iter()
        .flatten()
        {
            let model = model.context("enemy projectile bone binding has no body model")?;
            anyhow::ensure!(
                usize::from(bone) < model.skeleton.bones.len(),
                "enemy {enemy} projectile bone {bone} exceeds body model"
            );
        }
        let bank = self
            .enemy_effects
            .get(usize::from(enemy))
            .context("missing enemy effect bank")?;
        let rule = self
            .prepared
            .native_hit(hit, &self.rules.recoil, self.sound, Some(bank))?;
        self.prepared.projectile(
            self.files,
            definition,
            rule,
            &[(0, &self.common), (1, &self.techniques), (2, bank)],
        )
    }

    fn enemy_skill_bank(&self, skill: &ArteKey) -> Result<Arc<super::EffectResource>> {
        let scene = resonance_battle::ArteScene::Skill(self.arte_handle(skill)?);
        self.scenes
            .artes
            .get(&scene)
            .and_then(|scene| scene.bank.clone())
            .with_context(|| format!("missing enemy skill artwork for {skill}"))
    }

    fn enemy_effect(
        &mut self,
        enemy: u8,
        member: u16,
    ) -> Result<resonance_battle::EffectAppearance> {
        self.prepared.effect_member(
            self.enemy_effects
                .get(usize::from(enemy))
                .context("missing enemy effect bank")?,
            member,
        )
    }
}

#[cfg(test)]
mod statistics_tests {
    use super::*;

    #[test]
    fn difficulty_scales_offense_and_vitals_without_changing_source_or_defense() {
        let mut source = MonsterStats {
            hp: 501,
            initial_hp: 120,
            tp: 91,
            initial_tp: 20,
            attack: 101,
            thrust: 83,
            defense: 30,
            intelligence: 43,
            accuracy: 53,
            evasion: 23,
            luck: 25,
            level: 10,
            experience: 17,
            gald: 41,
        };
        let before = source.clone();
        let scaled = [Difficulty::Normal, Difficulty::Hard, Difficulty::Mania]
            .map(|rank| statistics(&source, rank, None).unwrap());
        let gear = scaled.each_ref().map(|actor| &actor.equipment);
        observe!("enemy difficulty scaling";
            gear.map(|s| (s.max_hp, s.max_tp)) => [(501, 91), (751, 136), (1002, 182)];
            scaled.each_ref().map(|s| (s.hp, s.tp)) => [(120, 20), (180, 30), (240, 40)];
            gear.map(|s| (s.stats.slash, s.stats.thrust)) => [(101, 83), (126, 103), (151, 124)];
            gear.iter().all(|s| s.stats.defense == 30 && s.luck == 25 && s.stats.level == 10);
            source => before;
        );
        let fixed = statistics(&source, Difficulty::Mania, Some(255)).unwrap();
        assert_eq!((fixed.equipment.max_hp, fixed.hp), (255, 255));
        assert_eq!(
            (fixed.equipment.max_tp, fixed.equipment.stats.slash),
            (gear[2].max_tp, gear[2].stats.slash)
        );
        source.initial_hp = 0;
        source.initial_tp = 0;
        let full = statistics(&source, Difficulty::Hard, None).unwrap();
        assert_eq!(
            (full.hp, full.tp),
            (full.equipment.max_hp, full.equipment.max_tp)
        );
        source.hp = u32::MAX;
        source.initial_hp = u32::MAX;
        source.tp = 40_000;
        source.initial_tp = u16::MAX;
        source.attack = u16::MAX;
        source.thrust = -3;
        source.intelligence = -1;
        let bounded = statistics(&source, Difficulty::Mania, None).unwrap();
        let stats = &bounded.equipment.stats;
        observe!("presentation widths do not truncate combat stats";
            (bounded.equipment.max_hp,bounded.hp) => (i32::MAX, i32::MAX);
            (bounded.equipment.max_tp,bounded.tp) => (u16::MAX, u16::MAX);
            stats.slash > i32::from(u16::MAX);
            (stats.thrust,stats.intelligence) => (0,0);
        );
    }
}
