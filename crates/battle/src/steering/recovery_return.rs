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

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ReturnState {
    Moving { elapsed: u16, speed: Option<f32> },
    Stopping,
}

impl Battle {
    pub(crate) fn recovery_return_stopping(&self, i: usize) -> bool {
        matches!(
            self.runtime[i].task(),
            ActorTask::Returning(ReturnState::Stopping)
        )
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
        let actor = &self.actors[owner];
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
        resonance_content::requirements!("unused positioning draws" =>
            observed.as_ref().is_none_or(|values| values.len() == 0)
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
            let state = ReturnState::Moving { elapsed: 0, speed };
            self.set_task(i, ActorTask::Returning(state));
        }
        Ok(true)
    }

    fn home_direction(&self, id: ActorId, home: [f32; 3]) -> [f32; 3] {
        let goal = self.route(id, home, self.target(id), true);
        let actor = &self.actors[id];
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
        if let ReturnState::Moving { elapsed, speed } = state {
            let elapsed = elapsed.saturating_add(u16::from(self.motion_ready(id)));
            self.emit_movement_effect(id, elapsed, cues);
            let near = elapsed > RETURN_TARGET_DELAY
                && self
                    .target(id)
                    .is_some_and(|t| self.body_gap(id, t) < RETURN_TARGET_DISTANCE);
            let interrupt = near || !self.can_return(id) || elapsed > RETURN_TIMEOUT_TICKS;

            let direction = self.home_direction(id, home);
            let actor = &mut self.actors[i];
            actor.movement.steer(direction);
            actor.movement.integrate(&mut actor.position);
            self.advance_hover(i, true);
            let actor = &mut self.actors[i];
            actor.facing_direction = actor.movement.direction;
            let turn = 180. / f32::from(def.turn_ticks);
            face(actor, actor.facing_direction, turn);
            let limit = self.runtime[i]
                .enemy_walk_override
                .or(speed)
                .unwrap_or(def.speed);
            actor.accelerate(limit);
            let m = &mut actor.movement;
            let stop = m.forward / m.braking + RETURN_STOP_LOOKAHEAD * def.run_speed;
            if interrupt || planar_gap(home, actor.position) <= stop {
                state = ReturnState::Stopping;
                m.locomotion = Locomotion::Stop;
                if actor.side == Side::Party || speed.is_some() {
                    self.request_common(id, Stopping);
                }
            } else {
                state = ReturnState::Moving {
                    elapsed: elapsed.saturating_add(1),
                    speed,
                };
            }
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
        if state == ReturnState::Stopping && m.forward == 0. && done {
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
    use crate::tests::scenario::Step::{Pause, Tick};
    use crate::tests::{actor, assert_cue, prepare_actors};
    const OWNER: ActorId = ActorId(2);
    fn battle() -> Battle {
        let leader = actor(Side::Party).at([-500., 0., -400.]);
        let target = actor(Side::Enemy).at([-300., 0., 400.]);
        let mut owner = actor(Side::Enemy).at([400., 0., 0.]);
        owner.control = Control::Enemy;
        let mut prepared = prepare_actors([leader, target, owner], 1);
        prepared.resources.actor_setup[OWNER].recovery_return = Some(RecoveryReturnDefinition {
            speed: 3.,
            run_speed: 3.,
            turn_ticks: 8,
            disabled: false,
        });

        let mut battle = prepared.finish().unwrap();
        battle.actors[2].position = [0.; 3];
        battle
    }

    resonance_content::scenarios! {
        setup {
            let mut battle = battle();
            let owner = OWNER;
        }
        selected_enemy_action_can_stay_in_place_after_recovery {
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
            battle.idle()?;
            assert_eq!(battle.actors[2].position, position);
            assert!(battle.actor_command_ready(OWNER));
            assert_ne!(battle.activity(OWNER), Activity::Approaching);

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
        }

        return_reaches_home_and_respects_pause {
            let effect = crate::EffectAppearance {
                resource: crate::ResourceId(1),
                member: 9,
            };
            battle.prepared.actor_setup[owner].movement_effect = Some((effect, 3));
            assert!(battle.begin_recovery_return(owner)?);

            let start = battle.actors[OWNER].position;
            for step in [Tick, Pause] {
                let frame = battle.play(step)?;
                assert_cue!(not frame.cues, Cue::InitializedEffect(_));
                assert_eq!(battle.actors[OWNER].position, start);
            }
            let frame = battle.idle()?;
            assert_cue!(frame.cues, Cue::InitializedEffect(request)
                if request.owner == owner && request.appearance == effect
                    && request.follow == Some(crate::EffectFollow::Actor(owner)));

            assert_ne!(battle.actors[2].position, start);
            battle.idle_until(usize::from(RETURN_TIMEOUT_TICKS), |b, _| {
                b.actor_command_ready(owner)
            })?;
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
                definition.initial =
                    crate::Playback::new(if has_stop { 18 } else { 0 }, 1., 0.5, false);
                if !has_stop {
                    definition.motions.remove(&18);
                }
                stopping.set_models(crate::Models::new(
                    &stopping.actors,
                    vec![None, None, Some(std::sync::Arc::new(definition))],
                    Default::default(),
                    Default::default(),
                )?);
                let pose = |b: &Battle| b.models().unwrap().main_motion_observation(owner);
                assert_eq!(pose(&stopping).unwrap().frame, 1.5);
                stopping.set_task(owner.index(), ActorTask::Returning(ReturnState::Stopping));

                stopping.idle()?;
                if has_stop && !flying && !fixed_height {
                    assert_eq!(stopping.activity(owner), Activity::Approaching);
                    let motion = pose(&stopping).unwrap();
                    assert_eq!((motion.clip, motion.frame, motion.repeat), (18, 2., false));
                    stopping.play(Pause)?;
                    assert_eq!(stopping.activity(owner), Activity::Approaching);
                    assert_eq!(pose(&stopping), Some(motion));
                    stopping.idle()?;
                }
                assert_eq!(stopping.activity(owner), Activity::Recovering);
                let motion = pose(&stopping).unwrap();
                // Without a stopping clip the idle motion is already active. Idle
                // publication turns on looping without restarting its elapsed frame.
                assert_eq!(
                    (motion.clip, motion.frame, motion.repeat),
                    (0, if has_stop { 0. } else { 2. }, true)
                );
                stopping.idle()?;
                assert_eq!(stopping.activity(owner), Activity::Idle);
                assert!(stopping.actor_command_ready(owner));
            }
        }

        selected_enemy_holds_position_and_target_change_interrupts_return {
            battle.runtime[0].target = OWNER;
            assert!(!battle.begin_recovery_return(OWNER)?);
            battle.runtime[0].target = ActorId(1);
            assert!(battle.begin_recovery_return(OWNER)?);
            battle.idle()?;
            battle.runtime[0].target = OWNER;
            battle.idle_until(8, |b, _| b.actor_command_ready(owner))?;
            assert_eq!(battle.activity(OWNER), Activity::Idle);
            assert!(battle.actor_command_ready(OWNER));
        }
    }
}
