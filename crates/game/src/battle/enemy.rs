//! Prepare native enemy actions and hit volumes.

use super::{ActionDefinition, encounter::resources::Arte, model::ModelSource};
use anyhow::{Context, Result};
use resonance_battle::{
    ActionKey, AttackEvent as Event, AttackOrigin as Origin, Difficulty, MeleeAnchor,
    MeleeDefinition, MeleeVolume, ModelDefinition, PreparedAttack, PreparedSpell, VoicePriority,
    WeaponDefinition,
};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnemyStatistics {
    pub hp: i32,
    pub initial_hp: i32,
    pub tp: u16,
    pub initial_tp: u16,
    pub attack: i32,
    pub thrust: i32,
    pub defense: i32,
    pub intelligence: i32,
    pub accuracy: i32,
    pub evasion: i32,
    pub luck: u16,
    pub level: u8,
}

impl EnemyStatistics {
    pub(super) fn with_fixed_hp(mut self, hp: Option<u32>) -> Result<Self> {
        if let Some(hp) = hp {
            anyhow::ensure!(
                hp > 0 && hp <= i32::MAX as u32,
                "invalid fixed enemy health"
            );
            self.hp = hp as i32;
            self.initial_hp = self.hp;
        }
        Ok(self)
    }
}

/// Difficulty increases health, TP and offensive statistics. Imported storage
/// widths never limit combat arithmetic; only the actor's vital bounds apply.
pub fn statistics(source: &MonsterStats, difficulty: Difficulty) -> EnemyStatistics {
    let vital_numerator = difficulty as u64 + 2;
    let combat_numerator = difficulty as i32 + 4;
    let hp = |value: u32| (u64::from(value) * vital_numerator / 2).min(i32::MAX as u64) as i32;
    let tp = |value: u16| (u64::from(value) * vital_numerator / 2).min(u64::from(u16::MAX)) as u16;
    let combat = |value: i32| value.max(0) * combat_numerator / 4;
    let max_hp = hp(source.hp);
    let max_tp = tp(source.tp);
    EnemyStatistics {
        hp: max_hp,
        initial_hp: if source.initial_hp == 0 {
            max_hp
        } else {
            hp(source.initial_hp).min(max_hp)
        },
        tp: max_tp,
        initial_tp: if source.initial_tp == 0 {
            max_tp
        } else {
            tp(source.initial_tp).min(max_tp)
        },
        attack: combat(i32::from(source.attack)),
        thrust: combat(i32::from(source.thrust)),
        defense: i32::from(source.defense),
        intelligence: combat(i32::from(source.intelligence)),
        accuracy: combat(i32::from(source.accuracy)),
        evasion: combat(i32::from(source.evasion)),
        luck: u16::from(source.luck),
        level: source.level,
    }
}

pub(super) fn spawn<P>(
    monster: &resonance_content::monster::Monster<P>,
    rules: &battle_enemy::rules::Rules,
    stats: EnemyStatistics,
    variant: usize,
    recoil: &super::recoil::Parameters,
) -> Result<resonance_battle::Actor> {
    let mut actor = actor(
        monster,
        &rules.profile.body,
        rules.body_collider,
        rules.guard_recovery_bonus,
        stats,
        recoil,
    )?;
    for change in super::enemy_stage::changes(rules, variant) {
        actor.body.scale += change.scale_delta;
    }
    Ok(actor)
}

/// Construct gameplay state without loading a body, motion, or attachment.
pub(super) fn actor<P>(
    monster: &resonance_content::monster::Monster<P>,
    profile: &resonance_content::battle_profile::ProfileBody,
    collider: resonance_content::battle_profile::StandingCollider,
    guard_recovery_bonus: u8,
    stats: EnemyStatistics,
    recoil: &super::recoil::Parameters,
) -> Result<resonance_battle::Actor> {
    use resonance_battle::{Actor, Affinity, Body, Collider, CombatStats, Control, Side};
    let mut actor = Actor {
        overlimit: resonance_battle::OverLimit::new(
            u16::try_from(profile.initial_overlimit)
                .context("negative initial Over Limit charge")?,
        )?,
        guard: resonance_battle::Guard {
            recovery_bonus: guard_recovery_bonus,
            ..Default::default()
        },
        one_damage_per_hit: profile.traits.one_damage_per_hit.unwrap_or(false),
        hp: stats.initial_hp,
        tp: stats.initial_tp,
        body: Body {
            collider: Some(Collider::standing(collider.radius, collider.height)),
            ..Default::default()
        },
        ..Actor::new(
            Side::Enemy,
            Control::Enemy,
            resonance_battle::EquipmentAttributes {
                luck: stats.luck,
                affinities: monster.affinities.map(|code| match code {
                    1 => Affinity::Weak,
                    2 => Affinity::Resistant,
                    3 => Affinity::Absorb,
                    4 => Affinity::Immune,
                    _ => Affinity::Normal,
                }),
                base_element: monster.attack_element,
                ..resonance_battle::EquipmentAttributes::new(
                    stats.hp,
                    stats.tp,
                    CombatStats {
                        slash: stats.attack,
                        thrust: stats.thrust,
                        defense: stats.defense,
                        intelligence: stats.intelligence,
                        accuracy: stats.accuracy,
                        evasion: stats.evasion,
                        level: stats.level,
                    },
                )
            },
        )
    };
    // Prepare braking before an enemy can time out during approach.
    actor.movement.braking = 0.55;
    super::profile::apply(recoil, profile, &mut actor)?;
    actor.position[1] = profile.ground_offset;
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
                .map(|key| Arte::resolve(self.catalogue, key))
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
                        let skill = Arte::resolve(self.catalogue, &physical.arte)?;
                        self.feedback
                            .action_catalogues
                            .insert(key, resonance_battle::TechniqueId(skill.id));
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
            .get(&enemy)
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
        let arte = Arte::resolve(self.catalogue, key)?;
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
            let menus = self.menus.context("missing enemy spell menu data")?;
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
        common: &battle_enemy::Physical,
        bank: Option<&super::EffectResource>,
        events: &mut Vec<(u16, Event)>,
    ) -> Result<()> {
        const ARTE_BRAKING: f32 = 0.55;
        events.push((0, Event::Braking(ARTE_BRAKING)));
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
        if let Some(seal) = common.seal {
            self.seal_events(&common.launches, &common.callback_hits, seal, events)?;
        }
        if let Some(burst) = &common.contact_burst {
            let launch = common
                .launches
                .first()
                .context("missing physical arte release")?;
            events.push((launch.at, self.contact_burst(burst)?));
        }
        self.shockwaves(&common.shockwaves, events)?;
        Ok(())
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
            self.physical_opening(common, attack_bank.as_ref(), &mut events)?;
        }
        let weapons = if let Some(EnemyBehavior::ActionWeapons { actions, .. }) =
            &source.actions.policy.behavior
            && let Some(group) = actions.get(index).context("missing enemy weapon choice")?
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
                EnemyEvent::AnimationRate(_) if !body_motion => continue,
                _ => {}
            }
            let skill = execution.event_skill(event)?;
            let event = super::normal::bind_attack!(event, EnemyEvent => Event;
                values [
                    BattlePause, Tint, CapturedVisibility, CapturedForward, CapturedVertical,
                    Acceleration, TurnMotion,
                ]
                records [
                    CarriedPose { slot, clip => {
                        anyhow::ensure!(
                            model.is_some_and(|model| model.weapons.iter().any(|weapon| {
                                weapon.slot == Some(*slot) && weapon.has_carried_motion(*clip)
                            })),
                            "enemy {enemy} has no independent carried clip {clip} in slot {slot:?}"
                        );
                        *clip
                    }, rate, repeat },
                    Defeat { rewards },
                    WaitForEffectiveHit { deadline },
                    ReleaseCaptured { hitstun },
                    PositionFromTarget { height => f32::from(*height), retreat => f32::from(*retreat) },
                    OffsetPosition { height => f32::from(*height), retreat => f32::from(*retreat) },
                    StatUp { condition, amount },
                    AfflictOpponents { groups => groups.clone(), value, dispel },
                    PassThrough { enabled, duration },
                ]
                EnemyEvent::SkillPresentation { event, .. } => self.skill_presentation(
                    None,
                    skill.map(|key| self.arte_handle(key)).transpose()?,
                    model,
                    event.clone(),
                )?,
                EnemyEvent::AuthoredCallback { event, .. } => match event.as_ref() {
                    Callback::EmitProjectile { definition, hit, feedback } => {
                        let local = skill.map(|key| self.enemy_skill_bank(key)).transpose()?;
                        Event::projectile(self.martial_projectile(
                            definition, hit, *feedback, local.as_ref(),
                        )?)
                    }
                    Callback::Voice(sound) => {
                        let Some(sound) = self.voices.absolute(
                            ModelSource::Enemy(enemy), *sound, &mut self.sound,
                        )? else { continue };
                        Event::Voice { sound, priority: VoicePriority::Action }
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
                        origin: Origin::Bone(
                            MeleeAnchor {
                                group: None,
                                resource: weapon.primary_resource(),
                                bone: *bone,
                            },
                        ),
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
                    let rule = self.catalogue.definition(technique)?;
                    let stored = definition.transition_ticks > 0;
                    let effects = &rule.casting.effects;
                    let member = if stored { effects.opening_member() } else { effects.members()[1] };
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
                    let policy = self.item_policies.get(&item)
                        .context("enemy item has no prepared benefit")?;
                    anyhow::ensure!(
                        matches!((*party, policy.effect),
                            (true, Effect::Hourglass)
                            | (false, Effect::Recover { .. } | Effect::Revive | Effect::Buff(_))
                        ),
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
                    if matches!(&volume, MeleeVolume::Attached { anchors, .. } if anchors.is_empty())
                    {
                        continue;
                    }
                    let duration = contact.duration;
                    let definition = Arc::new(MeleeDefinition {
                        hit: self.prepared.native_hit(
                            &contact.hit,
                            self.recoil,
                            self.sound,
                            attack_bank
                                .as_ref()
                                .or_else(|| self.enemy_effects.get(&enemy)),
                        )?,
                        volume,
                        trail: None,
                    });
                    let previous = last_contact.replace(events.len());
                    if matches!(event, EnemyEvent::ContinueContact(_)) {
                        let previous = previous.context("enemy contact continuation has no previous window")?;
                        let (start, contact) = &mut events[previous];
                        let (Event::Contact { duration: span, .. } | Event::ContinueContact { duration: span, .. }) = contact else {
                            unreachable!("last_contact indexes a contact command")
                        };
                        anyhow::ensure!(start.checked_add(*span) == Some(*at),
                            "enemy contact continuation is not contiguous");
                        // Keep the window alive through the definition update.
                        *span = at.checked_add(duration).and_then(|end| end.checked_sub(*start))
                            .context("continued enemy contact exceeds tick range")?;
                        Event::ContinueContact { definition, duration }
                    } else {
                        Event::Contact { definition, duration }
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
                EnemyEvent::SetPosition(value) => Event::SetPosition(value.map(f32::from)),
                EnemyEvent::FaceTarget => Event::FaceTarget,
                EnemyEvent::Stun => Event::Stun,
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
            );
            events.push((*at, event));
        }
        if matches!(execution, EnemyExecution::Physical { .. }) {
            super::martial::default_notice(&mut events);
        }
        // Recovery keeps an already selected clip running.
        let last_pose = events.iter().rev().find_map(|(at, event)| match event {
            Event::Pose(pose) | Event::PoseKeepingParts(pose) if *at <= attack.duration => {
                Some(pose.motion.clip)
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
            && let Some(landing) = physical.landing
        {
            prepared.chain_at = None;
            self.finish_landing(&mut prepared, model, landing, &physical.callback_hits)?;
        }
        if prepared
            .events
            .iter()
            .any(|(_, event)| matches!(event, Event::ActionScene { .. }))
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
            .get(&enemy)
            .context("missing enemy effect bank")?;
        let rule = self
            .prepared
            .native_hit(hit, self.recoil, self.sound, Some(bank))?;
        self.prepared.projectile(
            self.files,
            definition,
            rule,
            hit.cooldown,
            &[(0, &self.common), (1, &self.techniques), (2, bank)],
        )
    }

    fn enemy_skill_bank(&self, skill: &ArteKey) -> Result<super::EffectResource> {
        let scene = resonance_battle::ArteScene::Skill(self.arte_handle(skill)?);
        self.arte_scenes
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
                .get(&enemy)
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
            .map(|rank| statistics(&source, rank));
        assert_eq!(
            scaled.map(|s| (s.hp, s.tp)),
            [(501, 91), (751, 136), (1002, 182)]
        );
        assert_eq!(
            scaled.map(|s| (s.initial_hp, s.initial_tp)),
            [(120, 20), (180, 30), (240, 40)]
        );
        assert_eq!(
            scaled.map(|s| (s.attack, s.thrust)),
            [(101, 83), (126, 103), (151, 124)]
        );
        assert!(
            scaled
                .iter()
                .all(|s| s.defense == 30 && s.luck == 25 && s.level == 10)
        );
        assert_eq!(source, before);
        let fixed = scaled[2].with_fixed_hp(Some(255)).unwrap();
        assert_eq!((fixed.hp, fixed.initial_hp), (255, 255));
        assert_eq!((fixed.tp, fixed.attack), (scaled[2].tp, scaled[2].attack));
        source.initial_hp = 0;
        source.initial_tp = 0;
        let full = statistics(&source, Difficulty::Hard);
        assert_eq!((full.initial_hp, full.initial_tp), (full.hp, full.tp));
        source.hp = u32::MAX;
        source.initial_hp = u32::MAX;
        source.tp = 40_000;
        source.initial_tp = u16::MAX;
        source.attack = u16::MAX;
        source.thrust = -3;
        source.intelligence = -1;
        let bounded = statistics(&source, Difficulty::Mania);
        assert_eq!((bounded.hp, bounded.initial_hp), (i32::MAX, i32::MAX));
        assert_eq!((bounded.tp, bounded.initial_tp), (u16::MAX, u16::MAX));
        assert!(bounded.attack > i32::from(u16::MAX));
        assert_eq!((bounded.thrust, bounded.intelligence), (0, 0));
    }
}
