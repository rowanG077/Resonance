//! Health stages retain their choices and capability changes after healing.
#[cfg(test)]
use crate::EnemyBehavior;
use crate::{ActorId, Battle, EnemyChoiceId, ModelRequest};
use State::*;
use anyhow::Result;
use resonance_content::battle_action::EnemyBehavior::{HealthStage, ReplaceWeapon, Transformation};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    #[default]
    Grounded,
    Revealed,
    Airborne,
    Shifted,
    WeaponReplaced,
}

impl ActorId {
    pub(crate) fn reveal_bones(self, bones: &[u16], visible: bool) -> ModelRequest {
        let scale = if visible { [1.; 3] } else { [0.; 3] };
        let scales = bones.iter().map(|&id| (id, scale)).collect();
        ModelRequest::BoneScales {
            actor: self,
            scales,
        }
    }
}

impl Battle {
    pub(crate) fn enemy_behavior_allows_choice(&self, owner: ActorId, row: EnemyChoiceId) -> bool {
        let i = owner.index();
        let Some(decision) = &self.prepared.actor_setup[i].enemy_decision else {
            return true;
        };
        let stage = self.runtime[i].enemy_behavior.transformation;
        match &decision.behavior {
            Some(
                Transformation {
                    initial_actions,
                    final_actions,
                    ..
                }
                | HealthStage {
                    initial_actions,
                    final_actions,
                    ..
                },
            ) => {
                let rows = if matches!(stage, Airborne | Shifted) {
                    final_actions
                } else {
                    initial_actions
                };
                rows.contains(&row)
            }
            Some(ReplaceWeapon {
                disabled_action, ..
            }) => stage != WeaponReplaced || row != *disabled_action,
            _ => true,
        }
    }

    /// Called with ordinary actor updates, after scene and hit-stop gates.
    pub(crate) fn advance_enemy_transformation(&mut self, i: usize) -> Result<()> {
        let Some(decision) = &self.prepared.actor_setup[i].enemy_decision else {
            return Ok(());
        };
        let actor = ActorId(i as u8);
        if let Some(HealthStage {
            hp_percent,
            initial_station,
            motion_aliases,
            release,
            ..
        }) = &decision.behavior
        {
            let stage = &mut self.runtime[i].enemy_behavior.transformation;
            if *stage == Shifted {
                return Ok(());
            }
            let owner = &mut self.actors[i];
            owner.take_station(initial_station);
            if owner.hp_percent() > i16::from(*hp_percent) {
                return Ok(());
            }
            // Future choices change. A committed approach or action keeps its recipe.
            *stage = Shifted;
            if !motion_aliases.is_empty() {
                let aliases = motion_aliases.iter().copied().collect();
                self.model_requests
                    .push(ModelRequest::MotionAliases { actor, aliases });
            }
            owner.movement.turning_disabled &= !release.turning;
            owner.movement.steering.push_immovable &= !release.pushing;
            if release.unison {
                self.unison.release_immunity(actor);
            }
            return Ok(());
        }
        if !matches!(decision.behavior, Some(Transformation { .. })) {
            return Ok(());
        }
        self.advance_enemy_behavior(i, false)?;
        let decision = self.prepared.actor_setup[i]
            .enemy_decision
            .as_ref()
            .unwrap();
        let Some(Transformation {
            reveal_hp_percent,
            revealed_bones,
            reveal_armor,
            airborne_hp_percent,
            airborne_recover_in_air,
            airborne_walk_speed,
            airborne_motions,
            hover_height,
            ..
        }) = &decision.behavior
        else {
            unreachable!()
        };
        // Native neutral state 3 includes walking approaches, but not running
        // approaches or returns to formation.
        let idle = self.activity(actor) == crate::Activity::Idle;
        let runtime = &mut self.runtime[i];
        let choice = runtime
            .enemy_choice
            .and_then(|id| decision.choices.get(id.0));
        let walking = runtime.task().approach().is_some()
            && (runtime.enemy_walk_override.is_some()
                || choice.is_some_and(|r| r.approach.is_none()));
        let owner = &mut self.actors[i];
        if !owner.available() || !(idle || walking) {
            return Ok(());
        }
        let health = owner.hp_percent();
        let stage = &mut runtime.enemy_behavior.transformation;
        match stage {
            Grounded if health <= i16::from(*reveal_hp_percent) => {
                self.model_requests
                    .push(actor.reveal_bones(revealed_bones, true));
                if let Some(threshold) = reveal_armor {
                    let armor = &mut owner.reaction.armor;
                    armor.base = *threshold;
                    armor.threshold = *threshold;
                }
                *stage = Revealed;
            }
            Revealed if health <= i16::from(*airborne_hp_percent) => {
                *stage = Airborne;
                runtime.enemy_walk_override = Some(*airborne_walk_speed);
                let aliases = airborne_motions.iter().copied().collect();
                self.model_requests
                    .push(ModelRequest::MotionAliases { actor, aliases });
                owner.reaction.recover_in_air |= *airborne_recover_in_air;
                owner.movement.flying = true;
                owner.movement.hover_height = *hover_height;
                owner.movement.reset_hover();
                self.refresh_enemy_choice(actor);
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActionKey, Activity,
        Side::Enemy,
        enemy_policy::tests::{opponent, restage},
        tests::{actor, cue_values},
    };
    use resonance_content::battle_action::EnemyStation;

    fn health_stage(
        hp_percent: u8,
        initial_station: EnemyStation,
        motion_aliases: Vec<(u16, Option<u16>)>,
    ) -> EnemyBehavior {
        HealthStage {
            hp_percent,
            initial_station,
            motion_aliases,
            release: RELEASE,
            initial_actions: EnemyChoiceId(0)..EnemyChoiceId(1),
            final_actions: EnemyChoiceId(1)..EnemyChoiceId(2),
        }
    }

    fn assert_stage(battle: &Battle, active: usize) {
        for i in [0, 1] {
            assert_eq!(
                battle.enemy_behavior_allows_choice(ActorId(1), EnemyChoiceId(i)),
                i == active,
                "row {i}"
            );
        }
    }

    const RELEASE: resonance_content::battle_action::StageRelease =
        resonance_content::battle_action::StageRelease {
            turning: true,
            pushing: true,
            unison: true,
        };

    #[test]
    fn anchored_health_stage_starts_at_its_station_before_entry() -> Result<()> {
        let mut enemy = actor(Enemy);
        enemy.position = [350., 0., 0.];
        enemy.movement.turning_disabled = true;

        let station = EnemyStation {
            position: [700., 0., 100.],
            heading: -90.,
        };
        let behavior = health_stage(25, station, vec![]);
        let prepared = restage(opponent(enemy, &[30, 30], behavior))?
            .with_entry_choices(&[crate::TargetPolicy::Nearest; 2])?
            .with_entry();
        assert_eq!(prepared.actors[1].position, station.position);
        assert_eq!(prepared.actors[1].heading, station.heading);
        assert_eq!(prepared.actors[1].movement.steering.home, [350., 0., 0.]);
        let mut battle = prepared.finish()?;
        for _ in 0..crate::prepare::ENTRY_RESUME_UPDATE + 1 {
            let frame = battle.idle()?;
            assert_eq!(frame.actors[1].position, station.position);
            assert_eq!(frame.actors[1].heading, station.heading);
        }
        Ok(())
    }

    #[test]
    fn health_stage_latches_without_interrupting_the_current_action() -> Result<()> {
        let owner = ActorId(1);
        for maximum_hp in [36_000, 72_000] {
            let mut enemy = actor(Enemy);
            enemy.equipment.max_hp = maximum_hp;
            enemy.hp = maximum_hp * 51 / 100;
            enemy.movement.turning_disabled = true;
            enemy.movement.steering.push_immovable = true;
            enemy.reaction.profile.can_knock_down = false;
            let station = EnemyStation {
                position: [850., 0., 0.],
                heading: -90.,
            };
            let behavior = health_stage(50, station, vec![(0, Some(30)), (1, None)]);
            let prepared = opponent(enemy, &[30, 30], behavior);
            let mut battle = prepared.finish()?;
            battle.advance_enemy_transformation(owner.index())?;
            assert_stage(&battle, 0);
            assert!(battle.actors[owner].movement.turning_disabled);
            assert_eq!(battle.actors[owner].position, [850., 0., 0.]);
            assert_eq!(battle.actors[owner].heading, -90.);

            battle
                .start_admitted_action(owner.request(ActionKey(0), ActorId(0)), &mut Vec::new())?;
            let action = *battle.actor_sequence(owner).unwrap().0;
            battle.actors[owner].hp -= 1;
            battle.advance_enemy_transformation(owner.index())?;
            assert_eq!(battle.activity(owner), Activity::Action);
            assert_eq!(battle.actor_sequence(owner).unwrap().0, &action);
            assert_stage(&battle, 1);
            let actor = &battle.actors[owner];
            assert!(!actor.movement.turning_disabled);
            assert!(!actor.movement.steering.push_immovable);
            assert!(!actor.reaction.profile.can_knock_down);
            assert!(battle.model_requests.iter().any(|request| matches!(request,
                ModelRequest::MotionAliases { actor, aliases }
                    if *actor == owner && aliases.get(&0) == Some(&Some(30))
                        && aliases.get(&1) == Some(&None)
            )));

            battle.actors[owner].hp = maximum_hp;
            battle.actors[owner].position = [200., 0., 30.];
            battle.advance_enemy_transformation(owner.index())?;
            battle.advance_enemy_behavior(owner.index(), false)?;
            assert_eq!(battle.actors[owner].position, [200., 0., 30.]);
            assert_stage(&battle, 1);
        }
        let mut enemy = actor(Enemy);
        enemy.equipment.max_hp = 1000;
        enemy.hp = 510;
        enemy.reaction.profile.can_knock_down = true;
        enemy.reaction.profile.can_launch = true;
        enemy.reaction.profile.clear_pending = false;
        let behavior = EnemyBehavior::HealthRecoil {
            hp_percent: 50,
            knockdown_immune: true,
            clear_pending_on_hit: true,
        };
        let prepared = opponent(enemy, &[30], behavior);
        let mut battle = prepared.finish()?;
        battle.advance_enemy_behavior(1, false)?;
        assert!(battle.actors[1].reaction.profile.can_knock_down);
        assert!(!battle.actors[1].reaction.profile.clear_pending);
        battle.actors[1].hp = 500;
        battle.advance_enemy_behavior(1, false)?;
        assert!(!battle.actors[1].reaction.profile.can_knock_down);
        assert!(!battle.actors[1].reaction.profile.can_launch);
        assert!(battle.actors[1].reaction.profile.clear_pending);
        battle.actors[1].hp = 1000;
        battle.advance_enemy_behavior(1, false)?;
        assert!(!battle.actors[1].reaction.profile.can_knock_down);
        assert!(battle.actors[1].reaction.profile.clear_pending);
        Ok(())
    }

    #[test]
    fn transformation_replaces_pending_choices_and_retains_running_actions() -> Result<()> {
        let owner = ActorId(1);
        for running in [false, true] {
            let mut enemy = actor(Enemy);
            enemy.hp = enemy.equipment.max_hp;
            enemy.position[0] = 500.;
            let behavior = Transformation {
                reveal_hp_percent: 75,
                revealed_bones: vec![0],
                reveal_armor: Some(1),
                airborne_recover_in_air: true,
                airborne_hp_percent: 50,
                airborne_walk_speed: 6.5,
                airborne_motions: vec![(0, Some(1))],
                hover_height: 25.,
                initial_actions: EnemyChoiceId(0)..EnemyChoiceId(1),
                final_actions: EnemyChoiceId(1)..EnemyChoiceId(2),
            };
            let mut prepared = opponent(enemy, &[30, 30], behavior);
            for choice in &mut prepared.resources.enemy_mut(1).choices {
                choice.requirements.hp_percent = None;
            }
            let mut battle = prepared.finish()?;
            assert_eq!(battle.choose_enemy_action(owner)?, Some(EnemyChoiceId(0)));
            if running {
                battle.start_admitted_action(
                    owner.request(ActionKey(0), ActorId(0)),
                    &mut Vec::new(),
                )?;
            } else {
                battle.advance_enemy_ai(owner, &mut Vec::new())?;
                assert_eq!(battle.activity(owner), Activity::Approaching);
            }

            battle.model_requests.clear();
            battle.actors[owner].hp = 50;
            battle.advance_enemy_transformation(owner.index())?;
            if running {
                resonance_content::observe!(
                    battle.runtime[owner].enemy_behavior.transformation => State::Grounded,
                    battle.activity(owner) => Activity::Action,
                    battle.actors[owner].reaction.armor.threshold => 0,
                );
                battle.set_task(owner.index(), crate::state::ActorTask::None);
                battle.advance_enemy_transformation(owner.index())?;
            }
            let scales: Vec<_> = cue_values!(
                battle.model_requests,
                ModelRequest::BoneScales { actor, scales } if *actor == owner => scales.clone()
            )
            .collect();
            assert_eq!(scales, vec![vec![(0, [0.; 3])], vec![(0, [1.; 3])]]);
            assert_eq!(battle.actors[owner].reaction.armor.threshold, 1);
            assert_eq!(battle.actors[owner].reaction.armor.base, 1);
            assert!(!battle.actors[owner].movement.flying);
            assert!(battle.enemy_behavior_allows_choice(owner, EnemyChoiceId(0)));

            battle.advance_enemy_transformation(owner.index())?;
            assert!(battle.actors[owner].movement.flying);
            assert_eq!(battle.actors[owner].movement.hover_height, 25.);
            assert_stage(&battle, 1);
            assert_eq!(battle.activity(owner), Activity::Idle);
            assert_eq!(battle.runtime[owner].enemy_choice, None);
            assert!(battle.actors[owner].reaction.recover_in_air);

            battle.actors[owner].hp = 100;
            battle.advance_enemy_transformation(owner.index())?;
            assert_eq!(battle.choose_enemy_action(owner)?, Some(EnemyChoiceId(1)));
            assert!(battle.actors[owner].movement.flying);
            assert_eq!(battle.runtime[owner].enemy_walk_override, Some(6.5));
        }
        Ok(())
    }
}
