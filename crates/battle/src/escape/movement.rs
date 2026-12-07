//! Party escape and enemy departure share a stride and its animation.
use crate::{
    Actor, ActorId, Battle, BattlePhase, BattleResult, Cue,
    Locomotion::Run,
    Side,
    control::{RUN_BLEND_TICKS, face},
    distance::{normalize, planar_delta},
    mobility::Mobility::{Breakfall, Jump},
    state::ActorTask,
};
use anyhow::{Context, Result};

/// Living enemy departures finish outside the ordinary arena constraint.
const ENEMY_DEPARTURE_RADIUS: f32 = 900.;

fn away_from(owner: &Actor, target: [f32; 3]) -> [f32; 3] {
    let away = normalize(planar_delta(owner.position, target));
    if away != [0.; 3] {
        return away;
    }
    let [x, _, z] = owner.facing_direction;
    let back = normalize([-x, 0., -z]);
    if back == [0.; 3] { [1., 0., 0.] } else { back }
}

impl Battle {
    pub(crate) fn escape_ending_phase(&self) -> bool {
        self.phase() == BattlePhase::Ending && self.terminal.result == Some(BattleResult::Escaped)
    }

    pub(crate) fn ordinary_escape_ending(&self) -> bool {
        self.escape_ending_phase()
            && self.departure_reason() == Some(crate::DepartureReason::Escape)
    }

    pub(crate) fn escape_jump_commands(&self, actor: ActorId) -> bool {
        self.ordinary_escape_ending()
            && self.party_member(actor)
            && matches!(
                self.runtime[actor].task().mobility(),
                Some(Jump | Breakfall)
            )
    }

    /// Ordinary escape keeps active work, including jumps with pending
    /// commands. Forced escape interrupts it immediately.
    pub(crate) fn advance_escape_actor(&mut self, actor: ActorId, cues: &mut Vec<Cue>) -> bool {
        let i = actor.index();
        let owner = &self.actors[actor];
        if !self.escape_ending_phase() || owner.side != Side::Party || !owner.available() {
            return false;
        }
        let task = self.runtime[actor].task();
        let free = matches!(
            task,
            ActorTask::None
                | ActorTask::EnteringGuard
                | ActorTask::Approach(_)
                | ActorTask::Returning(_)
                | ActorTask::Escaping
        );
        if self.departure_reason() == Some(crate::DepartureReason::Escape)
            && (!free || self.jump_approach(i))
        {
            return false;
        }
        let Some(control) = &self.prepared.actor_setup[actor].control else {
            return false;
        };
        let speed = control.run_speed;
        let step = control.turn_step();
        let motion = control.motions.map(|m| m.run);
        if !matches!(task, ActorTask::Escaping) {
            let target = self
                .target(actor)
                .map_or(owner.position, |id| self.actors[id].position);
            let direction = away_from(owner, target);
            self.cancel_pending_item(actor);
            self.clear_technique_command(actor);
            self.interrupt_actor(actor, cues);
            self.enter_idle(actor);
            self.set_task(i, ActorTask::Escaping);
            let m = &mut self.actors[actor].movement;
            m.locomotion = Run;
            m.direction = direction;
        }
        self.departure_stride(actor, speed, step, motion);
        true
    }

    /// The selected row owns this actor's movement, independently of party escape.
    pub(crate) fn advance_enemy_departure(
        &mut self,
        actor: ActorId,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let i = actor.index();
        let Some((&id, s)) = self.runtime[actor].task().action() else {
            return Ok(false);
        };
        if !matches!(s.execution, crate::action::Execution::LeavingArena) {
            return Ok(false);
        }
        let owner = &self.actors[actor];
        if owner.hit_stop != 0 {
            return Ok(true);
        }
        let start = !owner.movement.steering.leaving_arena;
        let definition = if start {
            self.enemy_decision(actor)?
        } else {
            self.prepared.actor_setup[actor]
                .enemy_decision
                .as_ref()
                .context("departing enemy has no movement profile")?
        };
        let motion = definition.run_motion;
        let step = 180. / f32::from(definition.turn_ticks);
        if start {
            // Resolve the direction after earlier actors completed this visit.
            let direction = away_from(owner, self.actors[s.target].position);
            let owner = &mut self.actors[actor];
            owner.guard.active = false;
            owner.guard.recovery = 0;
            owner.movement.locomotion = Run;
            owner.movement.direction = direction;
            face(owner, direction, step);
            owner.movement.forward = 0.;
            owner.movement.steering.leaving_arena = true;
            self.movement_pose(actor, motion, 0.5, RUN_BLEND_TICKS, true);
            return Ok(true);
        }
        self.departure_stride(actor, definition.walk_speed, step, motion);
        if let Some((_, s)) = self.runtime[actor].action_mut() {
            s.age += 1;
        }
        let [x, _, z] = self.actors[actor].position;
        if x.hypot(z) >= ENEMY_DEPARTURE_RADIUS {
            self.actors[actor].availability = crate::ActorAvailability::Absent;
            self.ledger.exclude_reward(actor);
            self.set_task(i, ActorTask::None);
            cues.push(Cue::Completed { action: id });
        }
        Ok(true)
    }

    fn departure_stride(
        &mut self,
        actor: ActorId,
        speed: f32,
        step: f32,
        motion: Option<crate::MotionBinding>,
    ) {
        let i = actor.index();
        let owner = &mut self.actors[actor];
        face(owner, owner.movement.direction, step);
        owner.accelerate(speed);
        owner.movement.integrate(&mut owner.position);
        self.advance_hover(i, true);
        self.movement_pose(actor, motion, 0.5, 0, false);
    }
}
#[cfg(test)]
mod tests;
