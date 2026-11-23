use super::*;
use crate::state::ActorTask;
use anyhow::Context;

const RETURN_TIMEOUT_TICKS: u16 = 360;
use crate::{
    CommonPose::{Idle, Returning, Stopping},
    Cue, Locomotion,
    control::{RUN_BLEND_TICKS, direction_from_heading, face},
};
const RETURN_START_DISTANCE: f32 = 45.;
const RETURN_STOP_LOOKAHEAD: f32 = 4.;
const RETURN_TARGET_DELAY: u16 = 60;
const RETURN_TARGET_DISTANCE: f32 = 60.;

/// Locomotion used when an automatic actor returns to a safe position.
#[derive(Debug, Clone, Copy)]
pub struct RecoveryReturnDefinition {
    pub speed: f32,
    pub run_speed: f32,
    pub turn_ticks: u8,
    pub disabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Moving,
    Stopping,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ReturnState {
    phase: Phase,
    elapsed: u16,
    speed: Option<f32>,
}

impl PreparedBattle {
    pub(crate) fn validate_actor_recovery_returns(&self) -> Result<()> {
        for (i, setup) in self.resources.actor_setup.iter().enumerate() {
            let Some(d) = setup.recovery_return else {
                continue;
            };
            let prepared = |a: &Actor| matches!(a.control, Auto | Enemy) || setup.control.is_some();
            ensure!(
                self.actors.get(i).is_some_and(prepared),
                "recovery return needs an automatic actor or prepared party controller"
            );
            let valid = |v: f32| v.is_finite() && v > 0.;
            ensure!(
                valid(d.speed) && valid(d.run_speed) && d.turn_ticks != 0,
                "invalid recovery return parameters"
            );
        }
        Ok(())
    }
}
impl Battle {
    pub(crate) fn recovery_return_stopping(&self, i: usize) -> bool {
        matches!(self.runtime[i].task(),ActorTask::Returning(state) if state.phase==Phase::Stopping)
    }
    fn can_return(&self, id: ActorId) -> bool {
        let i = id.index();
        matches!(self.actors[i].control, Auto | Enemy)
            && self
                .preferred_party_leader()
                .and_then(|leader| self.target(leader))
                != Some(id)
            && !self.has_pending_item(id)
            && self.pending_technique(id).is_none()
            && self.runtime[i].combo.buffered.is_none()
    }

    fn recovery_home(&mut self, owner: ActorId) -> Result<[f32; 3]> {
        let actor = &self.actors[owner.index()];
        let home = actor.movement.steering.home;
        if actor.side != Side::Party {
            return Ok(home);
        }
        let policy = self
            .companion_policy(owner)
            .context("actor has no companion policy")?;
        if policy.position != crate::companion::PositionStrategy::Frontlines {
            return self.formation_home(owner);
        }
        let target = self
            .target(owner)
            .context("recovery return requires a target")?;
        #[cfg(any(test, feature = "test-support"))]
        let mut observed = self
            .random_inputs
            .as_mut()
            .map(|inputs| inputs.positioning(self.ledger.elapsed_ticks, owner, target))
            .transpose()?
            .flatten()
            .map(Vec::into_iter);
        let home = recovery_position::clear_position(&self.actors, owner, target, || {
            #[cfg(any(test, feature = "test-support"))]
            if let Some(values) = &mut observed {
                return values.next().context("extra positioning draw");
            }
            Ok(self.random.next_u16())
        })?;
        #[cfg(any(test, feature = "test-support"))]
        ensure!(
            observed.as_ref().is_none_or(|values| values.len() == 0),
            "unused positioning draws"
        );
        Ok(home.unwrap_or(actor.movement.steering.home))
    }

    pub(crate) fn begin_recovery_return(&mut self, id: ActorId) -> Result<bool> {
        let i = id.index();
        let Some(def) = self.prepared.actor_setup[i].recovery_return else {
            return Ok(false);
        };
        if !self.can_return(id) {
            return Ok(false);
        }
        let home = self.recovery_home(id)?;
        let state = &self.runtime[i];
        let row = state
            .enemy_choice
            .and_then(|n| self.enemy_choices(id)?.get(n.0));
        let walking = state.enemy_walk_override.is_some();
        let returning = row
            .filter(|_| !walking)
            .map(|row| (row.returning, row.return_speed));
        let close = planar_gap(home, self.actors[i].position) < RETURN_START_DISTANCE;
        let staying = close || def.disabled || row.is_some_and(|r| !r.return_to_formation);
        if staying {
            self.finish_recovery_return(id);
        } else {
            self.enter_idle(id);
            if let Some((motion, _)) = returning {
                self.movement_pose(id, motion, 0.5, RUN_BLEND_TICKS, false);
            } else {
                self.request_common(id, Returning);
            }
            let m = &mut self.actors[i].movement;
            m.locomotion = if walking {
                Locomotion::Walk
            } else {
                Locomotion::Run
            };
            m.steering.home = home;
        }
        let actor = &mut self.actors[i];
        actor.movement.steering.side = if planar_length(actor.position) < DETOUR_EDGE_RADIUS {
            DetourSide::Automatic
        } else if approach_side(actor, home) == DetourSide::Left {
            DetourSide::Left
        } else {
            DetourSide::Right
        };
        // Recovery faces home even when the actor stays in place.
        let facing = self.home_direction(id, home);
        let actor = &mut self.actors[i];
        actor.movement.direction = facing;
        if !actor.movement.turning_disabled && actor.movement.hover_ready() {
            face(actor, facing, 180. / f32::from(def.turn_ticks));
            actor.facing_direction = direction_from_heading(actor.heading);
        }
        if !staying {
            let speed = returning.and_then(|(_, speed)| speed);
            let state = ReturnState {
                phase: Phase::Moving,
                elapsed: 0,
                speed,
            };
            self.set_task(i, ActorTask::Returning(state));
        }
        Ok(true)
    }

    fn home_direction(&self, id: ActorId, home: [f32; 3]) -> [f32; 3] {
        let goal = self.route(id, home, self.target(id), true);
        let actor = &self.actors[id.index()];
        planar_direction(goal, actor.position, actor.movement.direction)
    }

    /// Own movement for exactly one tick, including the tick that finishes the return.
    pub(crate) fn update_recovery_return(
        &mut self,
        id: ActorId,
        mut state: ReturnState,
        cues: &mut Vec<Cue>,
    ) -> bool {
        let i = id.index();
        if !self.actors[i].available() {
            self.set_task(i, ActorTask::None);
            return false;
        }
        let def = self.prepared.actor_setup[i].recovery_return.unwrap();
        let home = self.actors[i].movement.steering.home;
        if state.phase == Phase::Moving {
            state.elapsed = state
                .elapsed
                .saturating_add(u16::from(self.motion_ready(id)));
            self.emit_movement_effect(id, state.elapsed, cues);
            let near = state.elapsed > RETURN_TARGET_DELAY
                && self
                    .target(id)
                    .is_some_and(|t| self.body_gap(id, t) < RETURN_TARGET_DISTANCE);
            let interrupt = near || !self.can_return(id) || state.elapsed > RETURN_TIMEOUT_TICKS;
            let direction = self.home_direction(id, home);
            let actor = &mut self.actors[i];
            actor.movement.steer(direction);
            actor.movement.integrate(&mut actor.position);
            self.advance_hover(i, true);
            let actor = &mut self.actors[i];
            actor.facing_direction = actor.movement.direction;
            face(
                actor,
                actor.facing_direction,
                180. / f32::from(def.turn_ticks),
            );
            let speed = self.runtime[i]
                .enemy_walk_override
                .or(state.speed)
                .unwrap_or(def.speed);
            actor.accelerate(speed);
            let m = &mut actor.movement;
            let stop = m.forward / m.braking + RETURN_STOP_LOOKAHEAD * def.run_speed;
            if interrupt || planar_gap(home, actor.position) <= stop {
                state.phase = Phase::Stopping;
                m.locomotion = Locomotion::Stop;
                if actor.side == Side::Party || state.speed.is_some() {
                    self.request_common(id, Stopping);
                }
            }
            state.elapsed = state.elapsed.saturating_add(1);
        } else {
            let actor = &mut self.actors[i];
            let m = &mut actor.movement;
            m.integrate(&mut actor.position);
            m.brake(actor.position[1], crate::Activity::Approaching);
            if m.flying || m.fixed_height {
                m.forward = 0.;
            }
            self.advance_hover(i, false);
        }
        let actor = &self.actors[i];
        let m = &actor.movement;
        let done = m.flying || m.fixed_height || self.stop_finished(id, actor.hit_stop == 0);
        if state.phase == Phase::Stopping && m.forward == 0. && done {
            self.finish_recovery_return(id);
        } else {
            self.set_task(i, ActorTask::Returning(state));
        }
        true
    }

    fn finish_recovery_return(&mut self, id: ActorId) {
        self.enter_idle(id);
        self.request_common(id, Idle);
        self.defer_idle(id.index());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Activity;
    use crate::tests::actor;

    fn battle() -> Battle {
        let mut leader = actor(Side::Party);
        leader.position = [-500., 0., -400.];
        let mut target = actor(Side::Enemy);
        target.position = [-300., 0., 400.];
        let mut owner = actor(Side::Enemy);
        owner.control = Control::Enemy;
        owner.position = [400., 0., 0.];
        let prepared = PreparedBattle::new(
            vec![
                (leader, Default::default()),
                (target, Default::default()),
                (
                    owner,
                    crate::ActorSetup {
                        recovery_return: Some(RecoveryReturnDefinition {
                            speed: 3.,
                            run_speed: 3.,
                            turn_ticks: 8,
                            disabled: false,
                        }),
                        ..Default::default()
                    },
                ),
            ],
            Default::default(),
            1,
        )
        .unwrap();
        let mut battle = prepared.finish().unwrap();
        battle.actors[2].position = [0.; 3];
        battle
    }

    #[test]
    fn selected_enemy_action_can_stay_in_place_after_recovery() -> Result<()> {
        let mut battle = battle();
        let owner = ActorId(2);
        battle.prepared.actor_setup[2].enemy_decision = Some(crate::EnemyDecisionDefinition {
            walk_speed: 3.,
            ..crate::tests::enemy_decision(vec![crate::EnemyChoice {
                approach_range: 100.,
                ..crate::tests::enemy_choice(crate::ActionKey(0))
            }])
        });
        battle.runtime[2].enemy_choice = Some(crate::EnemyChoiceId(0));
        // A body directly on the route chooses the positive lateral detour.
        battle.actors[1].position = [200., 0., 0.];
        battle.actors[2].heading = -90.;
        let position = battle.actors[2].position;
        assert!(battle.begin_recovery_return(owner)?);
        assert_eq!(battle.actors[2].position, position);
        assert!(battle.actors[2].heading > -90.);
        battle.step(crate::BattleInput::default())?;
        assert_eq!(battle.actors[2].position, position);
        assert!(battle.actor_command_ready(ActorId(2)));
        assert_ne!(battle.activity(ActorId(2)), Activity::Approaching);

        let actor = &mut battle.actors[2];
        actor.movement.flying = true;
        actor.movement.hover_height = 50.;
        actor.position[1] = 50.;
        actor.movement.vertical = 1.;
        actor.movement.settle_hover(&mut actor.position[1]);
        actor.heading = -90.;
        let facing = crate::control::direction_from_heading(actor.heading);
        actor.facing_direction = facing;
        assert!(battle.begin_recovery_return(owner)?);
        assert_eq!(battle.actors[2].facing_direction, facing);
        let actor = &mut battle.actors[2];
        actor.movement.vertical = 1.;
        actor.movement.settle_hover(&mut actor.position[1]);
        battle.maintain_ai_idle(owner);
        assert!((battle.actors[2].heading + 90.).abs() < 0.001);
        Ok(())
    }

    #[test]
    fn return_reaches_home_and_respects_pause() -> Result<()> {
        let mut battle = battle();
        let owner = ActorId(2);
        let effect = crate::EffectAppearance {
            resource: crate::ResourceId(1),
            member: 9,
        };
        battle.prepared.actor_setup[owner.index()].movement_effect = Some((effect, 3));
        assert!(battle.begin_recovery_return(owner)?);

        let start = battle.actors[2].position;
        let frame = battle.step(crate::BattleInput::default())?;
        assert!(
            !frame
                .cues
                .iter()
                .any(|cue| matches!(cue, crate::Cue::InitializedEffect(_)))
        );
        assert_eq!(battle.actors[2].position, start);
        let paused = battle.actors[2].position;
        let frame = battle.step(crate::BattleInput {
            paused: true,
            ..Default::default()
        })?;
        assert!(
            !frame
                .cues
                .iter()
                .any(|cue| matches!(cue, crate::Cue::InitializedEffect(_)))
        );
        assert_eq!(battle.actors[2].position, paused);
        let frame = battle.step(crate::BattleInput::default())?;
        assert!(frame.cues.iter().any(|cue| matches!(cue,
            crate::Cue::InitializedEffect(request)
                if request.owner == owner && request.appearance == effect
                    && request.follow == Some(crate::EffectFollow::Actor(owner)))));
        assert_ne!(battle.actors[2].position, start);
        for _ in 0..RETURN_TIMEOUT_TICKS {
            battle.step(crate::BattleInput::default())?;
            if battle.actor_command_ready(owner) {
                break;
            }
        }
        assert!(battle.actor_command_ready(owner));
        assert!((battle.actors[2].position[0] - 400.).abs() < ARRIVAL_DISTANCE * 2.);

        for (has_stop, flying, fixed_height) in [
            (true, false, false),
            (false, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            let mut stopping = self::battle();
            stopping.actors[2].movement.flying = flying;
            stopping.actors[2].movement.fixed_height = fixed_height;
            let mut definition = crate::tests::model_definition(7, [(0, 20.), (18, 2.)]);
            definition.idle_motions = [Some(0), None];
            definition.reactions.stopping = has_stop.then_some(18);
            definition.initial = crate::Playback {
                clip: if has_stop { 18 } else { 0 },
                frame: 1.,
                rate: 0.5,
                repeat: false,
            };
            if !has_stop {
                definition.motions.remove(&18);
            }
            stopping.set_models(crate::Models::new(
                &stopping.actors,
                vec![None, None, Some(std::sync::Arc::new(definition))],
                Default::default(),
                Default::default(),
            )?);
            assert_eq!(
                stopping
                    .models()
                    .unwrap()
                    .main_motion_observation(owner)
                    .unwrap()
                    .frame,
                1.5
            );
            stopping.set_task(
                owner.index(),
                ActorTask::Returning(ReturnState {
                    phase: Phase::Stopping,
                    elapsed: 0,
                    speed: Some(3.),
                }),
            );
            stopping.step(crate::BattleInput::default())?;
            if has_stop && !flying && !fixed_height {
                assert_eq!(stopping.activity(owner), Activity::Approaching);
                let motion = stopping
                    .models()
                    .unwrap()
                    .main_motion_observation(owner)
                    .unwrap();
                assert_eq!((motion.clip, motion.frame, motion.repeat), (18, 2., false));
                stopping.step(crate::BattleInput {
                    paused: true,
                    ..Default::default()
                })?;
                assert_eq!(stopping.activity(owner), Activity::Approaching);
                assert_eq!(
                    stopping.models().unwrap().main_motion_observation(owner),
                    Some(motion)
                );
                stopping.step(crate::BattleInput::default())?;
            }
            assert_eq!(stopping.activity(owner), Activity::Recovering);
            let motion = stopping
                .models()
                .unwrap()
                .main_motion_observation(owner)
                .unwrap();
            // Without a stopping clip the idle motion is already active. Idle
            // publication turns on looping without restarting its elapsed frame.
            assert_eq!(
                (motion.clip, motion.frame, motion.repeat),
                (0, if has_stop { 0. } else { 2. }, true)
            );
            stopping.step(crate::BattleInput::default())?;
            assert_eq!(stopping.activity(owner), Activity::Idle);
            assert!(stopping.actor_command_ready(owner));
        }

        Ok(())
    }

    #[test]
    fn selected_enemy_holds_position_and_target_change_interrupts_return() -> Result<()> {
        let mut battle = battle();
        let owner = ActorId(2);
        battle.runtime[0].target = ActorId(2);
        assert!(!battle.begin_recovery_return(ActorId(2))?);
        battle.runtime[0].target = ActorId(1);
        assert!(battle.begin_recovery_return(ActorId(2))?);
        battle.step(crate::BattleInput::default())?;
        battle.runtime[0].target = ActorId(2);
        for _ in 0..8 {
            battle.step(crate::BattleInput::default())?;
            if battle.actor_command_ready(owner) {
                break;
            }
        }
        assert_eq!(battle.activity(ActorId(2)), Activity::Idle);
        assert!(battle.actor_command_ready(ActorId(2)));
        Ok(())
    }
}
