//! Bind each AI choice to its executable action in the same row.
use super::{EnemyAction, battle_enemy};
use crate::battle::{
    encounter::{EnemyInput, resources::Resources},
    model,
};
use crate::prelude::*;
use resonance_battle::{
    Difficulty, EnemyChoice, EnemyChoiceId, EnemyDecisionDefinition, EnemyId, ModelDefinition,
    WeaponDefinition,
};
use resonance_content::battle_action as rule;

impl Resources<'_> {
    pub(in crate::battle) fn enemy_decision(
        &mut self,
        input: &EnemyInput,
        model: Option<&ModelDefinition>,
        weapon_groups: Vec<Vec<Arc<WeaponDefinition>>>,
        difficulty: Difficulty,
        flags: &BTreeSet<u16>,
    ) -> Result<EnemyDecisionDefinition> {
        let source = &input.definition;
        let enemy = input.slot;
        let files = self.files;
        let enemies = files.catalogue::<battle_enemy::document::Entry>()?;
        let resolve = |key: &_| -> Result<u32> { Ok(enemies.resolve(key)?.try_into()?) };
        let policy = &source.actions.policy;
        if let Some(reason) = &policy.unsupported_reason {
            anyhow::bail!("{reason}");
        }
        if let (Some(walk), Some(model)) = (policy.walk_override, model) {
            let (clip, replacement) = walk.motion_alias;
            (model.motions.contains_key(&clip) && model.motions.contains_key(&replacement))
                .require("missing low-health walking motion")?;
        }
        use resonance_content::battle_action::EnemyApproach;
        let profile = &source.profile;
        use model::MotionRole::{Run, Walk};
        let walk = model::common_motion(model, Walk);
        let run = model::common_motion(model, Run);
        let mut choices = Vec::with_capacity(source.actions.rows.len());
        let mut disabled_choices = Vec::new();
        for (index, row) in source.actions.rows.iter().enumerate() {
            let (action, minimum_tp) = self.enemy_action(
                EnemyAction {
                    enemy,
                    index,
                    model,
                    source,
                    metadata: row,
                },
                &weapon_groups,
            )?;
            if row.required_flag.is_some_and(|flag| !flags.contains(&flag)) {
                disabled_choices.push(EnemyChoiceId(index));
            }
            let approach = match row.approach {
                EnemyApproach::Walk => None,
                EnemyApproach::Run => Some((run, 0.5, profile.run_speed)),
                EnemyApproach::Custom { clip, rate, speed } => {
                    Some((model::motion(model, clip), rate, speed))
                }
            };
            let returning = (!profile.traits.body_motion_disabled)
                .then_some(if row.run_return { run } else { walk })
                .flatten();
            let approach_minimum = f32::from(row.approach_minimum);
            let approach_range = f32::from(row.approach_range);
            choices.push(EnemyChoice {
                action,
                physical_arte: row.physical_arte,
                weight: row.weight,
                chain_group: row.chain_group,
                followup_chance: row.followup_chance,
                requirements: row.requirements.clone().try_map(|key| resolve(&key))?,
                target_policy: row.target_policy,
                target_allies: row.target_allies,
                return_to_formation: row.return_to_formation,
                returning,
                return_speed: row.run_return.then_some(profile.run_speed),
                guard_chance: row.guard_chance,
                range: row.range,
                tp: minimum_tp,
                approach_minimum,
                approach_range,
                approach: approach.map(|(motion, motion_rate, speed)| {
                    resonance_battle::ApproachParameters {
                        minimum: approach_minimum,
                        maximum: approach_range,
                        motion,
                        motion_rate,
                        speed,
                        turn_ticks: profile.turn_ticks,
                    }
                }),
            });
        }
        Ok(EnemyDecisionDefinition {
            enemy_id: EnemyId(resolve(&input.resource.key)?),
            engagement: *files.document(resonance_content::battle_rules::ENEMY_AI)?,
            disabled_choices,
            strategy: source
                .target_strategy
                .context("unsupported enemy target strategy")?,
            difficulty,
            choices,
            back_row: policy
                .back_row
                .iter()
                .map(|row| (EnemyChoiceId(usize::from(row.action)), row.weight))
                .collect(),
            walk_speed: profile.walk_speed,
            walk_override: policy.walk_override,
            cast_override: policy.cast_override,
            behavior: self.enemy_behavior(input, model, weapon_groups)?,
            walk_motion: walk,
            run_motion: run,
            turn_ticks: profile.turn_ticks,
        })
    }

    fn enemy_behavior(
        &mut self,
        input: &EnemyInput,
        model: Option<&ModelDefinition>,
        weapon_groups: Vec<Vec<Arc<WeaponDefinition>>>,
    ) -> Result<Option<resonance_battle::EnemyBehavior>> {
        let rules = &input.definition;
        let Some(behavior) = rules.actions.policy.behavior.clone() else {
            return Ok(None);
        };
        if let rule::EnemyBehavior::ReplaceWeapon {
            source,
            destination,
            ..
        } = &behavior
        {
            let model = model.context("enemy weapon replacement requires a prepared body")?;
            for &slot in [source, destination] {
                model
                    .weapons
                    .iter()
                    .any(|w| w.slot == Some(slot))
                    .require("enemy weapon replacement has an unprepared slot")?;
            }
        }
        let bone = |model: &ModelDefinition, name: &str, role: &str| {
            model
                .skeleton
                .bone(name)
                .with_context(|| format!("missing {role} bone {name}"))
        };
        behavior
            .try_map(
                |clip| {
                    if rules.null_motions.contains(&clip) {
                        Ok(None)
                    } else {
                        model::motion(model, clip)
                            .map(|binding| Some(binding.clip))
                            .context("missing transformed enemy motion")
                    }
                },
                |parts| {
                    let model = model.context("enemy part overrides require a prepared body")?;
                    parts
                        .into_iter()
                        .map(|(name, scale)| Ok((bone(model, &name, "enemy part")?, [scale; 3])))
                        .collect()
                },
                |names| {
                    let model = model.context("enemy transformation requires a prepared body")?;
                    names
                        .into_iter()
                        .map(|name| bone(model, &name, "transformation"))
                        .collect()
                },
                |set: rule::EnemyWeapons| {
                    let model = model.context("missing enemy weapon model")?;
                    let art = input
                        .model
                        .as_ref()
                        .context("missing enemy weapon artwork")?;
                    let slots = &art.body.attachments;
                    let anchor = |slot| -> Result<_> {
                        let bone = *slots
                            .get(&slot)
                            .context("missing enemy weapon effect attachment")?;
                        Ok(model.body_anchor(bone))
                    };
                    Ok(resonance_battle::EnemyWeapons {
                        groups: weapon_groups,
                        actions: set.actions,
                        idle_group: set.idle_group,
                        effect: self.enemy_effect(input.slot, set.effect)?,
                        anchors: set.anchors.into_iter().map(anchor).collect::<Result<_>>()?,
                        drop_on_hurt: set
                            .drop_on_hurt
                            .map(|drop| anchor(drop.slot.0).map(|bone| (drop, bone)))
                            .transpose()?,
                    })
                },
            )
            .map(Some)
    }
}
