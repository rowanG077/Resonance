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
            .as_ref()
            .map(|behavior_source| behavior(behavior_source, model, &source.null_motions))
            .transpose()?
            .flatten(),
        walk_motion: policy.walk_override.and_then(|_| motion(Walk)),
        run_motion: motion(Run),
        turn_ticks: profile.turn_ticks,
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
    let id = |action: u8| EnemyChoiceId(usize::from(action));
    let choices = |range: &std::ops::Range<u8>| id(range.start)..id(range.end);
    let bones = |names: &[String]| -> Result<Vec<u16>> {
        let model = model.context("enemy transformation requires a prepared body")?;
        names
            .iter()
            .map(|name| {
                model
                    .skeleton
                    .bone(name)
                    .with_context(|| format!("missing transformation bone {name}"))
            })
            .collect()
    };
    Ok(Some(
        super::normal::bind_variants!(source, Source => EnemyBehavior;
            values []
            records [
                HealthRecoil { hp_percent, knockdown_immune, clear_pending_on_hit },
                Retreat { hp_percent, after_ticks },
                CarriedAnimationRate { slot, rate },
                HealthStage {
                    hp_percent, motion_aliases => motions(motion_aliases)?, release, initial_station,
                    initial_actions => choices(initial_actions), final_actions => choices(final_actions),
                },
                ThreeStations {
                    action => id(*action), rearm_ticks => u64::from(*rearm_ticks),
                    stations, change_at => u32::from(*change_at),
                },
                Transformation {
                    reveal_hp_percent, revealed_bones => bones(revealed_bones)?, reveal_armor,
                    airborne_hp_percent, airborne_recover_in_air, airborne_walk_speed,
                    airborne_motions => motions(airborne_motions)?, hover_height,
                    initial_actions => choices(initial_actions), final_actions => choices(final_actions),
                },
                ReplaceWeapon {
                    action => id(*action), hide_at => u32::from(*hide_at),
                    replace_at => u32::from(*replace_at),
                    source => {
                        let model = model.context("enemy weapon replacement requires a prepared body")?;
                        ensure!([source, destination].into_iter().all(|slot|
                            model.weapons.iter().any(|weapon| weapon.slot == Some(*slot))
                        ), "enemy weapon replacement has an unprepared slot");
                        *source
                    },
                    destination, disabled_action => id(*disabled_action),
                },
                ModelParts { bone_scales => {
                    let model = model.context("enemy part overrides require a prepared body")?;
                    let mut scales = Vec::new();
                    for (name, scale) in bone_scales {
                        let bone = model.skeleton.bone(name)
                            .with_context(|| format!("missing enemy part bone {name}"))?;
                        scales.push((bone, [*scale; 3]));
                    }
                    scales
                }},
            ]
            Source::ActionWeapons { .. } => return Ok(None),
        ),
    ))
}
