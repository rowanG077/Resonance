//! Bind prepared enemy choices to executable battle actions.
use anyhow::{Context, Result, ensure};
use resonance_battle::{Difficulty, EnemyChoice, EnemyChoiceId, EnemyDecisionDefinition, EnemyId};
use resonance_content::battle_enemy;
use std::collections::BTreeSet;

pub fn disabled_by_flags<E, A, I>(
    rows: &[resonance_content::battle_action::EnemyAction<E, A, I>],
    flags: &BTreeSet<u16>,
) -> Vec<EnemyChoiceId> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.required_flag.is_some_and(|flag| !flags.contains(&flag)))
        .map(|(index, _)| EnemyChoiceId(index))
        .collect()
}

/// Each prepared action is paired with its minimum TP for AI selection.
pub fn definition(
    enemy: &battle_enemy::document::Key,
    source: &battle_enemy::rules::Rules,
    actions: &[(resonance_battle::ActionKey, u16)],
    difficulty: Difficulty,
    model: Option<&resonance_battle::ModelDefinition>,
    files: &resonance_content::prepared::Files,
) -> Result<EnemyDecisionDefinition> {
    let enemies = files.catalogue::<battle_enemy::document::Entry>()?;
    let policy = &source.actions.policy;
    if let Some(reason) = &policy.unsupported_reason {
        anyhow::bail!("{reason}");
    }
    ensure!(
        actions.len() == source.actions.rows.len(),
        "enemy action/decision row count differs"
    );
    if let (Some(walk), Some(model)) = (policy.walk_override, model) {
        let (clip, replacement) = walk.motion_alias;
        ensure!(
            model.motions.contains_key(&clip) && model.motions.contains_key(&replacement),
            "missing low-health walking motion"
        );
    }
    let choices = source
        .actions
        .rows
        .iter()
        .zip(actions)
        .map(|(row, &action)| {
            use resonance_content::battle_action::EnemyApproach;
            let approach = match row.approach {
                EnemyApproach::Walk => None,
                EnemyApproach::Run => Some((
                    super::model::common_motion(model, super::model::MotionRole::Run),
                    0.5,
                    source.profile.run_speed,
                )),
                EnemyApproach::Custom { clip, rate, speed } => {
                    Some((super::model::motion(model, clip), rate, speed))
                }
            };
            choice(
                row,
                action,
                approach.map(
                    |(motion, motion_rate, speed)| resonance_battle::ApproachParameters {
                        minimum: f32::from(row.approach_minimum),
                        maximum: f32::from(row.approach_range),
                        motion,
                        motion_rate,
                        speed,
                        turn_ticks: source.profile.turn_ticks,
                    },
                ),
                super::model::common_motion(
                    model.filter(|_| !source.profile.traits.body_motion_disabled),
                    if row.run_return {
                        super::model::MotionRole::Run
                    } else {
                        super::model::MotionRole::Walk
                    },
                ),
                row.run_return.then_some(source.profile.run_speed),
                enemies,
            )
        })
        .collect::<Result<_>>()?;
    Ok(EnemyDecisionDefinition {
        enemy_id: EnemyId(u32::try_from(enemies.resolve(enemy)?)?),
        engagement: *files.document(resonance_content::battle_rules::ENEMY_AI)?,
        disabled_choices: Vec::new(),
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
        walk_speed: source.profile.walk_speed,
        walk_override: policy.walk_override,
        cast_override: policy.cast_override,
        behavior: policy
            .behavior
            .as_ref()
            .map(|behavior_source| behavior(behavior_source, model, &source.null_motions))
            .transpose()?
            .flatten(),
        walk_motion: policy
            .walk_override
            .and_then(|_| super::model::common_motion(model, super::model::MotionRole::Walk)),
        run_motion: super::model::common_motion(model, super::model::MotionRole::Run),
        turn_ticks: source.profile.turn_ticks,
    })
}

fn behavior(
    source: &resonance_content::battle_action::EnemyBehavior,
    model: Option<&resonance_battle::ModelDefinition>,
    null_motions: &BTreeSet<u16>,
) -> Result<Option<resonance_battle::EnemyBehavior>> {
    use resonance_battle::EnemyBehavior;
    use resonance_content::battle_action::EnemyBehavior as Source;
    let motions = |aliases: &[(u16, u16)]| {
        aliases
            .iter()
            .map(|&(clip, target)| {
                let target = (!null_motions.contains(&target)).then_some(target);
                ensure!(
                    target.is_none_or(
                        |clip| model.is_some_and(|model| model.motions.contains_key(&clip))
                    ),
                    "missing transformed enemy motion"
                );
                Ok((clip, target))
            })
            .collect::<Result<Vec<_>>>()
    };
    Ok(Some(match source {
        Source::HealthRecoil {
            hp_percent,
            knockdown_immune,
            clear_pending_on_hit,
        } => EnemyBehavior::HealthRecoil {
            hp_percent: *hp_percent,
            knockdown_immune: *knockdown_immune,
            clear_pending_on_hit: *clear_pending_on_hit,
        },
        Source::ActionWeapons { .. } => return Ok(None),
        Source::Retreat {
            hp_percent,
            after_ticks,
        } => EnemyBehavior::Retreat {
            hp_percent: *hp_percent,
            after_ticks: *after_ticks,
        },
        Source::HealthStage {
            hp_percent,
            motion_aliases,
            release,
            initial_station,
            initial_actions,
            final_actions,
        } => EnemyBehavior::HealthStage {
            hp_percent: *hp_percent,
            motion_aliases: motions(motion_aliases)?,
            release: *release,
            initial_station: *initial_station,
            initial_actions: EnemyChoiceId(usize::from(initial_actions.start))
                ..EnemyChoiceId(usize::from(initial_actions.end)),
            final_actions: EnemyChoiceId(usize::from(final_actions.start))
                ..EnemyChoiceId(usize::from(final_actions.end)),
        },
        Source::CarriedAnimationRate { slot, rate } => EnemyBehavior::CarriedAnimationRate {
            slot: *slot,
            rate: *rate,
        },
        Source::ThreeStations {
            action,
            rearm_ticks,
            stations,
            change_at,
        } => EnemyBehavior::ThreeStations {
            action: EnemyChoiceId(usize::from(*action)),
            rearm_ticks: u64::from(*rearm_ticks),
            stations: *stations,
            change_at: u32::from(*change_at),
        },
        Source::ReplaceWeapon {
            action,
            hide_at,
            replace_at,
            source,
            destination,
            disabled_action,
        } => {
            let model = model.context("enemy weapon replacement requires a prepared body")?;
            ensure!(
                [source, destination].into_iter().all(|slot| model
                    .weapons
                    .iter()
                    .any(|weapon| weapon.slot == Some(*slot))),
                "enemy weapon replacement has an unprepared slot"
            );
            EnemyBehavior::ReplaceWeapon {
                action: EnemyChoiceId(usize::from(*action)),
                hide_at: u32::from(*hide_at),
                replace_at: u32::from(*replace_at),
                source: *source,
                destination: *destination,
                disabled_action: EnemyChoiceId(usize::from(*disabled_action)),
            }
        }
        Source::Transformation {
            reveal_hp_percent,
            revealed_bones,
            reveal_armor,
            airborne_hp_percent,
            airborne_recover_in_air,
            airborne_walk_speed,
            airborne_motions,
            hover_height,
            initial_actions,
            final_actions,
        } => {
            let model = model.context("enemy transformation requires a prepared body")?;
            EnemyBehavior::Transformation {
                reveal_hp_percent: *reveal_hp_percent,
                reveal_armor: *reveal_armor,
                airborne_recover_in_air: *airborne_recover_in_air,
                revealed_bones: revealed_bones
                    .iter()
                    .map(|name| {
                        let bone = model
                            .skeleton
                            .bones
                            .iter()
                            .position(|bone| bone.name == *name)
                            .with_context(|| format!("missing transformation bone {name}"))?;
                        Ok(u16::try_from(bone)?)
                    })
                    .collect::<Result<_>>()?,
                airborne_hp_percent: *airborne_hp_percent,
                airborne_walk_speed: *airborne_walk_speed,
                airborne_motions: motions(airborne_motions)?,
                hover_height: *hover_height,
                initial_actions: EnemyChoiceId(usize::from(initial_actions.start))
                    ..EnemyChoiceId(usize::from(initial_actions.end)),
                final_actions: EnemyChoiceId(usize::from(final_actions.start))
                    ..EnemyChoiceId(usize::from(final_actions.end)),
            }
        }
        Source::ModelParts { bone_scales } => {
            let model = model.context("enemy part overrides require a prepared body")?;
            EnemyBehavior::ModelParts {
                bone_scales: bone_scales
                    .iter()
                    .map(|(name, scale)| {
                        let bone = model
                            .skeleton
                            .bones
                            .iter()
                            .position(|bone| bone.name == *name)
                            .with_context(|| format!("missing enemy part bone {name}"))?;
                        Ok((u16::try_from(bone)?, [*scale; 3]))
                    })
                    .collect::<Result<_>>()?,
            }
        }
    }))
}

fn choice(
    row: &resonance_content::battle_action::EnemyAction<
        resonance_content::action::Key,
        resonance_content::sound::Key,
        battle_enemy::document::Key,
    >,
    (action, minimum_tp): (resonance_battle::ActionKey, u16),
    approach: Option<resonance_battle::ApproachParameters>,
    returning: Option<resonance_battle::MotionBinding>,
    return_speed: Option<f32>,
    enemies: &resonance_content::resources::Catalogue<battle_enemy::document::Entry>,
) -> Result<EnemyChoice> {
    if let Some(reason) = &row.unsupported_reason {
        anyhow::bail!("{reason}");
    }
    Ok(EnemyChoice {
        action,
        physical_arte: row.physical_arte,
        weight: row.weight,
        chain_group: row.chain_group,
        followup_chance: row.followup_chance,
        requirements: row
            .requirements
            .clone()
            .try_map(|key| Ok::<_, anyhow::Error>(u32::try_from(enemies.resolve(&key)?)?))?,
        target_policy: row.target_policy,
        target_allies: row.target_allies,
        return_to_formation: row.return_to_formation,
        returning,
        return_speed,
        guard_chance: row.guard_chance,
        range: row.range,
        tp: minimum_tp,
        approach_minimum: f32::from(row.approach_minimum),
        approach_range: f32::from(row.approach_range),
        approach,
    })
}
