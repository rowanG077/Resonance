//! Prepare native enemy actions and hit volumes.

use super::ActionDefinition;
use anyhow::{Context, Result};
use resonance_battle::Difficulty;
use resonance_content::{battle_enemy, monster::MonsterStats};
use symphonia_constants::BattleCue;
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
    model: Option<&'a resonance_battle::ModelDefinition>,
    source: &'a battle_enemy::rules::Rules,
    metadata: &'a resonance_content::battle_action::EnemyAction<
        resonance_content::action::Key,
        resonance_content::sound::Key,
        battle_enemy::document::Key,
    >,
}

/// Direct enemy spells have no arte metadata. Only announce an element when
/// the damaging projectiles in the release all specify the same one.
fn projectile_threat(
    spell: &resonance_battle::PreparedSpell,
) -> Option<resonance_battle::CastingThreat> {
    use resonance_battle::{CastingThreat, HitElement, Power};

    if !spell.recovery.is_empty() {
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
        model: Option<&resonance_battle::ModelDefinition>,
        source: &battle_enemy::rules::Rules,
        weapon_groups: &[Vec<std::sync::Arc<resonance_battle::WeaponDefinition>>],
        bindings: &mut resonance_battle::ActionDefinitions,
    ) -> Result<Vec<(resonance_battle::ActionKey, u16)>> {
        use resonance_content::action::Execution;
        self.current_source = Some(super::model::ModelSource::Enemy(enemy));
        let mut actions = Vec::new();
        for (index, metadata) in source.actions.rows.iter().enumerate() {
            if let Some(reason) = &metadata.unsupported_reason {
                anyhow::bail!("enemy {enemy} action {index}: {reason}");
            }
            let key = metadata
                .execution
                .as_ref()
                .context("missing enemy action")?;
            let selected = self
                .actions
                .get(key)
                .with_context(|| format!("uncaptured enemy action {key}"))?;
            self.current_arte = None;
            let input = EnemyAction {
                enemy,
                model,
                source,
                metadata,
            };
            let action = match selected.definition.execution {
                Execution::NativeEnemy { .. } => {
                    let native = selected
                        .native_enemy
                        .as_deref()
                        .with_context(|| format!("missing native execution for {key}"))?;
                    if let resonance_content::battle_action::EnemyExecution::Physical {
                        technique,
                        ..
                    } = native
                    {
                        self.current_arte = Some(self.enemy_arte(*technique)?);
                    }
                    self.native_enemy(input, index, native, weapon_groups, bindings)?
                }
                Execution::NativeRecipe { original_arte } => {
                    let catalogue = self.native_arte(original_arte)?;
                    self.current_arte = Some(catalogue.clone());
                    self.enemy_cast(input, &catalogue, original_arte, bindings)?
                }
                _ => {
                    let mut action =
                        self.authored(key, &selected.definition, model, u16::from(metadata.tp))?;
                    if let resonance_battle::ActionExecution::Casting(cast) = &mut action.execution
                    {
                        let cast = std::sync::Arc::make_mut(cast);
                        cast.armor = metadata.cast_armor;
                        if !metadata.target_allies {
                            cast.threat = projectile_threat(&cast.release);
                        }
                        if let Some(ticks) = metadata.cast_ticks {
                            cast.duration_override = Some(u32::from(ticks));
                            cast.profile_ticks = i16::try_from(ticks)?;
                        }
                        if let Some(key) = &metadata.voices.release {
                            let sound = self
                                .voices
                                .sound(key, resonance_content::sound::Role::ActionVoice)?;
                            let sound = (self.sound)(sound)?
                                .context("required enemy release voice was suppressed")?;
                            cast.release_voice = source.profile.voices.is_some().then_some(sound);
                        }
                    }
                    bindings.insert(action)
                }
            };
            // Selection checks the enemy row and the shared arte independently.
            // The action's TP cost still determines payment at execution.
            let minimum_tp = match &self.current_arte {
                Some(arte) => metadata.tp.max(self.catalogue.definition(arte)?.tp_cost),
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
    fn enemy_arte(&self, native: u16) -> Result<resonance_content::arte::document::Key> {
        self.files
            .document::<resonance_content::battle_rules::NativeMatching>(
                resonance_content::battle_rules::UNISON_MATCHING,
            )?
            .target(u32::from(native))
            .cloned()
    }
    pub(super) fn enemy_spell(
        &mut self,
        key: &resonance_content::arte::document::Key,
    ) -> Result<std::sync::Arc<resonance_battle::PreparedSpell>> {
        let action = self
            .files
            .catalogue::<resonance_content::arte::document::Entry>()?
            .get(key)?
            .action
            .clone();
        let selected = self
            .actions
            .get(&action)
            .context("uncaptured enemy spell action")?;
        match &selected.definition.execution {
            resonance_content::action::Execution::NativeRecipe { original_arte } => {
                let previous = self.current_arte.replace(key.clone());
                let result = self.spell(*original_arte);
                self.current_arte = previous;
                result
            }
            resonance_content::action::Execution::Spell(spell) => {
                self.with_authored(&action, None, |context| context.release(spell))
            }
            _ => anyhow::bail!("referenced enemy action is not a spell"),
        }
    }
    fn enemy_cast(
        &mut self,
        EnemyAction {
            enemy,
            model,
            source,
            metadata,
        }: EnemyAction<'_>,
        catalogue: &resonance_content::arte::document::Key,
        original: u16,
        bindings: &mut resonance_battle::ActionDefinitions,
    ) -> Result<resonance_battle::ActionKey> {
        use std::sync::Arc;
        let body_motion = !source.profile.traits.body_motion_disabled;
        anyhow::ensure!(
            self.catalogue.definition(catalogue)?.capabilities.spell,
            "native enemy arte {original} requires a physical action"
        );
        let (mut cast, mut feedback) = self.casting(
            super::model::ModelSource::Enemy(enemy),
            catalogue,
            original,
            metadata.cast_ticks.map(u32::from),
        )?;
        Arc::make_mut(&mut cast).armor = metadata.cast_armor;
        if cast.release.transition_ticks > 0 && cast.release.summon.is_none() {
            if body_motion {
                Arc::make_mut(&mut cast).release_pose =
                    super::encounter::resources::stored_cast_pose(
                        model.context("stored spell requires its caster model")?,
                        source.profile.casting,
                        &source.null_motions,
                        cast.release.transition_ticks,
                    )?;
            }
        } else {
            Arc::make_mut(&mut cast).release_pose =
                super::encounter::resources::anticipated_cast_pose(
                    model,
                    source.profile.casting,
                    body_motion,
                )?;
        }
        feedback.release_voice = metadata
            .voices
            .release
            .as_ref()
            .map(|key| {
                self.voices
                    .sound(key, resonance_content::sound::Role::ActionVoice)
                    .and_then(&mut self.sound)
            })
            .transpose()?
            .flatten();
        let key = bindings.insert(ActionDefinition {
            normal: None,
            tp_cost: u16::from(if metadata.tp == 0 {
                self.catalogue.definition(catalogue)?.tp_cost
            } else {
                metadata.tp
            }),
            execution: super::ActionExecution::Casting(cast),
        });
        self.feedback.casting.insert(key, feedback);
        Ok(key)
    }
    fn native_enemy(
        &mut self,
        EnemyAction {
            enemy,
            model,
            source,
            metadata,
        }: EnemyAction<'_>,
        index: usize,
        execution: &resonance_content::battle_action::EnemyExecution,
        weapon_groups: &[Vec<std::sync::Arc<resonance_battle::WeaponDefinition>>],
        bindings: &mut resonance_battle::ActionDefinitions,
    ) -> Result<resonance_battle::ActionKey> {
        use resonance_battle::{AttackEvent as Event, PreparedAttack};
        use resonance_content::battle_action::{EnemyEvent, EnemyExecution};
        use std::sync::Arc;
        let body_motion = !source.profile.traits.body_motion_disabled;
        let pose = |source: resonance_content::battle_action::ActionPose| -> Result<_> {
            super::model::action_pose(model, source)
                .with_context(|| format!("missing enemy {enemy} action clip {}", source.clip))
        };
        let attack = match execution {
            EnemyExecution::LeaveArena => {
                return Ok(bindings.insert(ActionDefinition {
                    normal: None,
                    tp_cost: u16::from(metadata.tp),
                    execution: super::ActionExecution::LeaveArena,
                }));
            }
            EnemyExecution::Spell(_) => {
                anyhow::bail!("native enemy spell must refer to an actual Arte action")
            }
            EnemyExecution::Attack(attack) | EnemyExecution::Physical { attack, .. } => attack,
        };
        let mut events = vec![(0, Event::Armor(attack.armor))];
        let mut dive_landing = None;
        let mut callback_bank = None;
        if let EnemyExecution::Physical { technique, .. } = execution {
            let common = self.voices.party_table().martial_attacks.variant(
                resonance_content::battle_martial::Binding::enemy(*technique),
            )?;
            if common.skill_effects {
                let skill = attack
                    .events
                    .iter()
                    .find_map(|(_, event)| match event {
                        EnemyEvent::AuthoredCallback { skill, .. } => Some(skill),
                        _ => None,
                    })
                    .context("enemy physical action has no stored skill binding")?;
                callback_bank = Some(
                    self.skill_scenes
                        .get(skill)
                        .context("enemy action has no stored skill artwork")?
                        .bank
                        .clone(),
                );
            }
            let effect = common.effect;
            // These callbacks run after the opening blend. The shared launch
            // includes the party pose's blend, but enemy poses can differ.
            let release = |mut at: u16| {
                for (start, event) in &common.events {
                    if let resonance_content::battle_normal::Event::Pose(pose) = event
                        && *start == 0
                    {
                        at = at.saturating_sub(u16::from(pose.blend));
                    }
                }
                for (start, event) in &attack.events {
                    if let EnemyEvent::Pose(pose) = event
                        && *start < at
                    {
                        at += u16::from(if *start == 0 {
                            pose.blend
                        } else {
                            pose.blend.saturating_sub(1)
                        });
                    }
                }
                at
            };
            if let Some(landing) = common.landing
                && matches!(
                    landing.kind,
                    resonance_content::battle_martial::LandingKind::Chain { .. }
                )
            {
                dive_landing = Some((landing, common.callback_hits.get(&1).copied()));
            }
            let burst = if let Some(burst) = &common.contact_burst {
                let at = common
                    .launches
                    .first()
                    .context("missing physical arte release")?
                    .at;
                Some((release(at), burst.clone()))
            } else {
                None
            };
            let fierce_hit = common
                .fierce_fang
                .as_ref()
                .map(|recipe| (recipe.clone(), common.launches.clone()));
            const ARTE_BRAKING: f32 = 0.55;
            events.push((0, Event::Braking(ARTE_BRAKING)));
            if let Some(member) = effect {
                let bank = callback_bank.as_ref().unwrap_or(&self.techniques);
                let appearance = self.prepared.effect_member(bank, member)?;
                let origin = resonance_battle::AttackOrigin::ActorRoot;
                events.push((
                    0,
                    if callback_bank.is_some() {
                        Event::InitializedActionEffect { appearance, origin }
                    } else {
                        Event::ActionEffect { appearance, origin }
                    },
                ));
            }
            if let Some(seal) = common.seal {
                self.seal_events(common, seal, release, &mut events)?;
            }
            if let Some((at, burst)) = burst {
                events.push((at, self.contact_burst(&burst)?));
            }
            if let Some((hit, launches)) = fierce_hit {
                events.extend(self.fierce_fang_shockwaves(&hit, &launches)?);
            }
        }
        let weapons =
            if let Some(resonance_content::battle_action::EnemyBehavior::ActionWeapons {
                actions,
                ..
            }) = &source.actions.policy.behavior
            {
                match actions.get(index).context("missing enemy weapon choice")? {
                    Some(group) => weapon_groups
                        .get(usize::from(*group))
                        .context("missing enemy weapon group")?
                        .as_slice(),
                    None => model.map_or(&[][..], |model| model.weapons.as_slice()),
                }
            } else {
                model.map_or(&[][..], |model| model.weapons.as_slice())
            };
        for (at, event) in &attack.events {
            if *at > attack.duration {
                continue;
            }
            if !body_motion
                && matches!(
                    event,
                    EnemyEvent::Pose(_)
                        | EnemyEvent::PartialPose { .. }
                        | EnemyEvent::PoseKeepingParts(_)
                        | EnemyEvent::AnimationRate(_)
                )
            {
                continue;
            }
            if let EnemyEvent::Pose(pose)
            | EnemyEvent::PartialPose { pose, .. }
            | EnemyEvent::PoseKeepingParts(pose) = event
                && source.null_motions.contains(&pose.clip)
                && super::model::motion(model, pose.clip).is_none()
            {
                // An authored empty visual slot keeps the current pose.
                continue;
            }
            let event = match event {
                EnemyEvent::SkillPresentation { skill, event } => {
                    self.skill_presentation(*skill, model, event.clone())?
                }
                EnemyEvent::AuthoredCallback { skill, event } => match event.as_ref() {
                    resonance_content::battle_normal::Event::EmitProjectile {
                        definition,
                        hit,
                        feedback,
                    } => {
                        let local = self
                            .skill_scenes
                            .get(skill)
                            .context("enemy callback has no stored skill artwork")?
                            .bank
                            .clone();
                        Event::Projectile(super::martial::projectile_with_local(
                            self,
                            definition,
                            hit,
                            *feedback,
                            self.recoil,
                            Some(&local),
                        )?)
                    }
                    resonance_content::battle_normal::Event::Voice(sound) => {
                        let Some(sound) = self.voices.absolute(
                            super::model::ModelSource::Enemy(enemy),
                            *sound,
                            &mut self.sound,
                        )?
                        else {
                            continue;
                        };
                        Event::Voice {
                            sound,
                            priority: resonance_battle::VoicePriority::Action,
                        }
                    }
                    other => super::normal::movement_event(other)?,
                },
                EnemyEvent::BattlePause(duration) => Event::BattlePause(*duration),
                EnemyEvent::Effect(member) => Event::ActionEffect {
                    appearance: self.enemy_effect(enemy, *member)?,
                    origin: resonance_battle::AttackOrigin::ActorRoot,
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
                        origin: resonance_battle::AttackOrigin::Bone(
                            resonance_battle::MeleeAnchor {
                                group: None,
                                resource: weapon.primary_resource(),
                                bone: *bone,
                            },
                        ),
                    }
                }
                EnemyEvent::CommonEffect(member) => Event::InitializedEffect {
                    appearance: self.prepared.effect_member(&self.common, *member)?,
                    origin: resonance_battle::AttackOrigin::ActorAim,
                },
                EnemyEvent::ReleaseSpell { technique, slot } => {
                    let catalogue = self.enemy_arte(*technique)?;
                    let definition = self.enemy_spell(&catalogue)?;
                    let rule = self.catalogue.definition(&catalogue)?;
                    let tint = self
                        .tints
                        .and_then(|tints| tints.effect(usize::from(rule.element_index())))
                        .unwrap_or_default();
                    let member = if definition.transition_ticks > 0 {
                        rule.casting.effects.opening_member()
                    } else {
                        rule.casting.effects.members()[1]
                    };
                    let effect = Some(self.prepared.effect_member(&self.common, member.raw())?);
                    let sound = (self.sound)(super::voice::Sound::Cue(
                        if definition.transition_ticks > 0 {
                            BattleCue::StoredSpellRelease.raw()
                        } else {
                            BattleCue::SpellRelease.raw()
                        },
                    ))?;
                    Event::ReleaseSpell {
                        definition,
                        slot: *slot,
                        effect,
                        tint,
                        sound,
                    }
                }
                EnemyEvent::UseItem { item, party } => {
                    let key = self
                        .files
                        .library()
                        .context("enemy item namespace missing")?
                        .native_key::<resonance_content::items::Entry>(u32::from(*item))?;
                    let item = resonance_content::menu_data::ui_handle(
                        self.files
                            .catalogue::<resonance_content::items::Entry>()?
                            .resolve(&key)?,
                    )?;
                    let policy = self
                        .item_policies
                        .get(&item)
                        .copied()
                        .context("enemy item has no prepared benefit")?;
                    use resonance_battle::item::Effect;
                    anyhow::ensure!(
                        if *party {
                            matches!(policy.effect, Effect::Hourglass)
                        } else {
                            matches!(
                                policy.effect,
                                Effect::Recover { .. } | Effect::Revive | Effect::Buff(_)
                            )
                        },
                        "enemy item recipient scope is not prepared"
                    );
                    Event::UseItem(item)
                }
                EnemyEvent::Tint(color) => Event::Tint(*color),
                EnemyEvent::Defeat { rewards } => Event::Defeat { rewards: *rewards },
                EnemyEvent::WaitForHit { deadline } => Event::WaitForHit {
                    deadline: *deadline,
                    recovery: body_motion
                        .then(|| pose(attack.recovery_pose))
                        .transpose()?,
                },
                EnemyEvent::WaitForEffectiveHit { deadline } => Event::WaitForEffectiveHit {
                    deadline: *deadline,
                },
                EnemyEvent::ReleaseCaptured { hitstun } => {
                    Event::ReleaseCaptured { hitstun: *hitstun }
                }
                EnemyEvent::CapturedVisibility(visible) => Event::CapturedVisibility(*visible),
                EnemyEvent::CapturedForward(value) => Event::CapturedForward(*value),
                EnemyEvent::CapturedVertical(value) => Event::CapturedVertical(*value),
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
                EnemyEvent::AnimationRate(rate) => Event::AnimationRate(*rate),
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
                    if matches!(&volume, resonance_battle::MeleeVolume::Attached { anchors, .. } if anchors.is_empty())
                    {
                        continue;
                    }
                    let duration = contact.duration;
                    let definition = Arc::new(resonance_battle::MeleeDefinition {
                        hit: self.native_hit(&contact.hit, |resources, member| {
                            if let Some(bank) = &callback_bank {
                                resources.prepared.effect_member(bank, member)
                            } else {
                                resources.enemy_effect(enemy, member)
                            }
                        })?,
                        volume,
                        trail: None,
                    });
                    if matches!(event, EnemyEvent::ContinueContact(_)) {
                        let (previous_at, previous_duration) = events
                            .iter_mut()
                            .rev()
                            .find_map(|(at, event)| match event {
                                Event::Contact { duration, .. }
                                | Event::ContinueContact { duration, .. } => Some((*at, duration)),
                                _ => None,
                            })
                            .context("enemy contact continuation has no previous window")?;
                        anyhow::ensure!(
                            u32::from(previous_at) + u32::from(*previous_duration)
                                == u32::from(*at),
                            "enemy contact continuation is not contiguous"
                        );
                        // Keep the window alive through the definition update.
                        *previous_duration = at
                            .checked_add(duration)
                            .and_then(|end| end.checked_sub(previous_at))
                            .context("continued enemy contact exceeds tick range")?;
                        Event::ContinueContact {
                            definition,
                            duration,
                        }
                    } else {
                        Event::Contact {
                            definition,
                            duration,
                        }
                    }
                }
                EnemyEvent::Projectile {
                    definition,
                    hit,
                    feedback,
                } => {
                    let mut projectile = self.enemy_projectile(enemy, model, definition, hit)?;
                    if let Some(feedback) = feedback {
                        Arc::make_mut(&mut projectile).effects.contact =
                            Some(resonance_battle::ProjectileContactFeedback {
                                appearance: self
                                    .prepared
                                    .effect_member(&self.techniques, feedback.effect)?,
                                on_guard: feedback.on_guard,
                                sound: if feedback.sound == 0 {
                                    None
                                } else {
                                    (self.sound)(super::voice::Sound::Cue(feedback.sound))?
                                },
                            });
                    }
                    Event::Projectile(projectile)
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
                EnemyEvent::Forward(value) => Event::Move {
                    forward: Some(*value),
                    vertical: None,
                },
                EnemyEvent::Vertical(value) => Event::Move {
                    forward: None,
                    vertical: Some(*value),
                },
                EnemyEvent::Acceleration(value) => Event::Acceleration(*value),
                EnemyEvent::Gravity(value) => Event::Gravity(*value),
                EnemyEvent::SetPosition(value) => Event::SetPosition(value.map(f32::from)),
                EnemyEvent::PositionFromTarget { height, retreat } => Event::PositionFromTarget {
                    height: f32::from(*height),
                    retreat: f32::from(*retreat),
                },
                EnemyEvent::OffsetPosition { height, retreat } => Event::OffsetPosition {
                    height: f32::from(*height),
                    retreat: f32::from(*retreat),
                },
                EnemyEvent::TurnMotion(degrees) => Event::TurnMotion(*degrees),
                EnemyEvent::FaceTarget => Event::FaceTarget,
                EnemyEvent::SecondaryWind { enabled, duration } => Event::SecondaryWind {
                    enabled: *enabled,
                    duration: *duration,
                },
                EnemyEvent::Braking(value) => Event::Braking(*value),
                EnemyEvent::ReactionArmor(duration) => Event::ReactionArmor(*duration),
                EnemyEvent::StatUp { condition, amount } => Event::StatUp {
                    condition: *condition,
                    amount: *amount,
                },
                EnemyEvent::AfflictOpponents {
                    groups,
                    value,
                    dispel,
                } => Event::AfflictOpponents {
                    groups: groups.clone(),
                    value: *value,
                    dispel: *dispel,
                },
                EnemyEvent::Stun => Event::Stun,
                EnemyEvent::WeaponVisibility { slot, visible } => {
                    Event::WeaponVisibility(vec![(Some(*slot), *visible)])
                }
                EnemyEvent::PassThrough { enabled, duration } => Event::PassThrough {
                    enabled: *enabled,
                    duration: *duration,
                },
                EnemyEvent::Trail { slot, duration } => Event::Trail {
                    slot: *slot,
                    duration: resonance_battle::WeaponTrailDuration::Set(*duration),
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
                            resonance_battle::VoicePriority::Announcement
                        } else {
                            resonance_battle::VoicePriority::Action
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
            opening: None,
            events,
            chain_at: attack.chain_at,
            chain_retry_at: None,
            combo_input_until: None,
            recovery_pose: None,
            end_at: attack.duration,
            recovery: u16::from(attack.recovery_ticks),
            contact_recovery: attack
                .contact_recovery
                .as_ref()
                .map(|recovery| -> Result<_> {
                    Ok(resonance_battle::ContactRecovery {
                        pose: recovery
                            .pose
                            .filter(|_| body_motion)
                            .map(pose)
                            .transpose()?,
                        movement: recovery.movement,
                        braking: recovery.braking,
                        pass_through_ticks: recovery.pass_through_ticks,
                        voice: recovery
                            .voice
                            .map(|voice| (self.sound)(voice))
                            .transpose()?
                            .flatten(),
                        expressions: recovery.expressions,
                    })
                })
                .transpose()?,
        };
        if let Some((landing, hit)) = dive_landing {
            prepared.chain_at = None;
            self.finish_landing(&mut prepared, model, landing, hit.as_ref())?;
        }
        if prepared
            .events
            .iter()
            .any(|(_, event)| matches!(event, Event::ActionScene { .. }))
        {
            prepared.chain_at = None;
        }
        let key = bindings.insert(ActionDefinition {
            normal: None,
            tp_cost: u16::from(metadata.tp),
            execution: super::ActionExecution::Attack(prepared),
        });
        if let EnemyExecution::Physical { technique, .. } = execution {
            let catalogue = self.enemy_arte(*technique)?;
            let catalogue = u16::try_from(
                self.files
                    .catalogue::<resonance_content::arte::document::Entry>()?
                    .resolve(&catalogue)?,
            )?;
            self.feedback
                .action_catalogues
                .insert(key, resonance_battle::TechniqueId(catalogue));
        }
        Ok(key)
    }
    fn enemy_projectile(
        &mut self,
        enemy: u8,
        model: Option<&resonance_battle::ModelDefinition>,
        definition: &resonance_content::battle_projectile::Projectile,
        hit: &resonance_content::battle_action::ActionHit,
    ) -> Result<std::sync::Arc<resonance_battle::ProjectileDefinition>> {
        use resonance_content::battle_projectile::ProjectileOrigin;
        use std::sync::Arc;
        let bones = [
            match definition.motion.origin {
                ProjectileOrigin::Bone(bone) => Some(bone),
                _ => None,
            },
            definition
                .motion
                .bone_direction
                .map(|direction| direction.from),
            definition
                .motion
                .bone_direction
                .map(|direction| direction.to),
        ];
        if bones.iter().any(Option::is_some) {
            let count = model
                .context("enemy projectile bone binding has no body model")?
                .skeleton
                .bones
                .len();
            for bone in bones.into_iter().flatten() {
                anyhow::ensure!(
                    usize::from(bone) < count,
                    "enemy {enemy} projectile bone {bone} exceeds body model"
                );
            }
        }
        let rule = self.enemy_hit(enemy, hit)?;
        const OWNER_EFFECT_BANK: u8 = 2;
        let mut definition = definition.clone();
        // Enemy projectile birth and trail artwork belongs to its owner.
        definition.bindings.birth_effect.bank = OWNER_EFFECT_BANK;
        definition.bindings.trail_effect.bank = OWNER_EFFECT_BANK;
        let mut projectile = self.prepared.projectile(
            self.files,
            &definition,
            rule,
            &[
                (0, &self.common),
                (
                    OWNER_EFFECT_BANK,
                    self.enemy_effects
                        .get(&enemy)
                        .context("missing enemy effect bank")?,
                ),
            ],
        )?;
        Arc::make_mut(&mut projectile)
            .contact
            .as_mut()
            .context("enemy projectile has no contact")?
            .cooldown = hit.cooldown;
        Ok(projectile)
    }
    fn enemy_hit(
        &mut self,
        enemy: u8,
        source: &resonance_content::battle_action::ActionHit,
    ) -> Result<resonance_battle::HitRule> {
        self.native_hit(source, |resources, member| {
            resources.enemy_effect(enemy, member)
        })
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
