//! Bind prepared enemy choices to executable battle actions.
use anyhow::{Context, Result, ensure};
use resonance_battle::{Difficulty, EnemyChoice, EnemyChoiceId, EnemyDecisionDefinition, EnemyId};
use resonance_content::requirements;
use resonance_content::{battle_action as rule, battle_enemy};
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
    weapons: impl FnOnce(rule::EnemyWeapons) -> Result<resonance_battle::EnemyWeapons>,
) -> Result<EnemyDecisionDefinition> {
    let enemies = files.catalogue::<battle_enemy::document::Entry>()?;
    let policy = &source.actions.policy;
    if let Some(reason) = &policy.unsupported_reason {
        anyhow::bail!("{reason}");
    }
    requirements!("enemy action/decision row count differs" =>
        actions.len() == source.actions.rows.len()
    );
    if let (Some(walk), Some(model)) = (policy.walk_override, model) {
        let (clip, replacement) = walk.motion_alias;
        requirements!("missing low-health walking motion" =>
            model.motions.contains_key(&clip), model.motions.contains_key(&replacement)
        );
    }
    use resonance_content::battle_action::EnemyApproach;
    let profile = &source.profile;
    let motion = |role| super::model::common_motion(model, role);
    use super::model::MotionRole::{Run, Walk};
    let mut choices = Vec::with_capacity(actions.len());
    for (row, &(action, minimum_tp)) in source.actions.rows.iter().zip(actions) {
        let approach = match row.approach {
            EnemyApproach::Walk => None,
            EnemyApproach::Run => Some((motion(Run), 0.5, profile.run_speed)),
            EnemyApproach::Custom { clip, rate, speed } => {
                Some((super::model::motion(model, clip), rate, speed))
            }
        };
        let returning = (!profile.traits.body_motion_disabled)
            .then(|| motion(if row.run_return { Run } else { Walk }))
            .flatten();
        let approach_minimum = f32::from(row.approach_minimum);
        let approach_range = f32::from(row.approach_range);
        if let Some(reason) = &row.unsupported_reason {
            anyhow::bail!("{reason}");
        }
        choices.push(EnemyChoice {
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
        walk_speed: profile.walk_speed,
        walk_override: policy.walk_override,
        cast_override: policy.cast_override,
        behavior: policy
            .behavior
            .clone()
            .map(|behavior| {
                if let rule::EnemyBehavior::ReplaceWeapon {
                    source,
                    destination,
                    ..
                } = &behavior
                {
                    let model =
                        model.context("enemy weapon replacement requires a prepared body")?;
                    requirements!("enemy weapon replacement has an unprepared slot" =>
                        [source, destination].into_iter().all(|slot| model
                            .weapons
                            .iter()
                            .any(|weapon| weapon.slot == Some(*slot)))
                    );
                }
                behavior.try_map(
                    |clip| {
                        let target = (!source.null_motions.contains(&clip)).then_some(clip);
                        ensure!(
                            target
                                .is_none_or(|clip| model
                                    .is_some_and(|model| model.motions.contains_key(&clip))),
                            "missing transformed enemy motion"
                        );
                        Ok(target)
                    },
                    |parts| {
                        let model =
                            model.context("enemy part overrides require a prepared body")?;
                        parts
                            .into_iter()
                            .map(|(name, scale)| {
                                let bone = model
                                    .skeleton
                                    .bone(&name)
                                    .with_context(|| format!("missing enemy part bone {name}"))?;
                                Ok((bone, [scale; 3]))
                            })
                            .collect()
                    },
                    |names| {
                        let model =
                            model.context("enemy transformation requires a prepared body")?;
                        names
                            .into_iter()
                            .map(|name| {
                                model
                                    .skeleton
                                    .bone(&name)
                                    .with_context(|| format!("missing transformation bone {name}"))
                            })
                            .collect()
                    },
                    weapons,
                )
            })
            .transpose()?,
        walk_motion: motion(Walk),
        run_motion: motion(Run),
        turn_ticks: profile.turn_ticks,
    })
}
