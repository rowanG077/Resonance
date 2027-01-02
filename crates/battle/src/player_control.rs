//! Apply commands after target selection. Guard and jump share ground
//! action admission, but keep their own motion and input deadlines.
use crate::prelude::*;
use crate::{
    ControlInput,
    action_selection::{ActionCandidate, GroundMotion, InputIntent},
    control::{Locomotion, Turn},
    mobility::Mobility,
};

impl Battle {
    pub(crate) fn leave_locomotion(&mut self, i: ActorId) {
        self.actors[i].movement.locomotion = Locomotion::Action;
        self.runtime[i].control.as_mut().unwrap().run_ticks = 0;
    }

    /// A special guard replaces the command outright. Ordinary approaches may
    /// still give way to a jump on this same visit.
    fn start_player_action(
        &mut self,
        actor: ActorId,
        candidate: ActionCandidate,
        guarding: bool,
    ) -> Result<bool> {
        if self.prepared.special_guard(actor) == Some(candidate.action) {
            self.start_special_guard(actor, candidate.action)?;
            return Ok(true);
        }
        if guarding {
            self.activate_counter(actor);
        }
        let command = crate::approach::ApproachCommand::Ground(candidate);
        self.begin_approach(actor, self.actors[actor].opponent(), command)?;
        Ok(false)
    }

    pub(crate) fn player_control(&mut self, input: ControlInput) -> Result<()> {
        let actor = input.actor;
        let owner = &self.actors[actor];
        if self.runtime[actor].task().mobility().is_some() {
            if self.activity(actor) == Activity::Jumping {
                let guard = owner.has_ex(Ex::AerialGuard) && input.guard.held;
                let motion = if guard {
                    GroundMotion::Guard
                } else {
                    GroundMotion::Idle
                };
                self.actors[actor].input = InputIntent {
                    motion,
                    ..Default::default()
                };
                self.actors[actor].input.action = self.player_action_candidate(input, true);
            }
            return Ok(());
        }
        if self.activity(actor) != Activity::Guarding || owner.hit_stop != 0 {
            return Ok(());
        }

        self.leave_locomotion(actor);
        let owner = &self.actors[actor];
        let commands = owner.ground_commands();
        let controller = self.runtime[actor].control.as_mut().unwrap();
        let jump = commands && input.sample_jump(owner, controller, false);
        let guard_hold = controller.guard_hold;
        if input.guard.held
            && input.vertical_pressed < 0
            && let Some(guard) = self.learned_guard(actor)
        {
            let request = actor.request(guard.action, actor);
            if self.admit_command(request, None, false).is_ok() {
                self.runtime[actor].special_guard_pending = Some(guard.catalogue);
                let owner = &mut self.actors[actor];
                owner.guard.active = false;
                owner.guard.recovery = 0;
                owner.movement.forward = 0.;
            }
            return Ok(());
        }
        let normal = self.runtime[actor].combo.history.is_empty();
        if commands && let Some(candidate) = self.player_action_candidate(input, normal) {
            self.start_player_action(actor, candidate, true)?;
        } else if commands
            && !self.actors[actor].heavy()
            && (jump || self.backstep_requested(input))
        {
            let motion = if jump {
                Mobility::LaunchJump
            } else {
                Mobility::LaunchBackstep
            };
            self.set_task(actor, ActorTask::Mobility(motion));
        } else if self.actors[actor].guard.recovery == 0
            && (!commands || !input.guard.held && (guard_hold == 0 || input.stick_active()))
        {
            self.enter_idle(actor);
        }
        Ok(())
    }

    /// Stop the sideways stride before turning back to the selected opponent.
    pub(crate) fn stop_free_run(&mut self, actor: ActorId) {
        if self.actors[actor].movement.locomotion == Locomotion::FreeRun {
            self.apply_locomotion(actor, Locomotion::Idle);
        }
    }

    /// Guard, item use and the Unison windup lock the current heading.
    pub(crate) fn finish_selector_turn(&mut self, actor: ActorId) {
        if let Some(control) = self.controller_mut(actor)
            && std::mem::take(&mut control.selector_turn_pending)
        {
            let owner = &mut self.actors[actor];
            crate::control::snap_heading(owner, owner.facing_direction);
        }
    }

    pub(crate) fn execute_ground_command(&mut self, actor: ActorId) -> Result<()> {
        let mut intent = self.actors[actor].input;
        if !self.actors[actor].needs_landing() {
            self.advance_attack_charge(actor);
            if let (None, Some(locomotion)) = (intent.action, intent.motion.locomotion()) {
                if locomotion == Locomotion::Stop {
                    intent.jump = false;
                    intent.face_target = false;
                    self.actors[actor].input = intent;
                }
                self.apply_locomotion(actor, locomotion);
            } else {
                self.stop_free_run(actor);
            }
            if intent.action.is_none()
                && intent.face_target
                && intent.motion != GroundMotion::FreeRun
            {
                self.refresh_selector_facing(actor, self.actors[actor].opponent());
            }
        }
        if let Some(candidate) = intent.action {
            if self.actors[actor].movement.hover_ready()
                && self.start_player_action(actor, candidate, false)?
            {
                return Ok(());
            }
        } else if intent.motion == GroundMotion::Guard && !intent.jump {
            self.finish_selector_turn(actor);
            self.enter_player_guard(actor);
            self.runtime[actor].control.as_mut().unwrap().guard_hold =
                crate::guard::BLOCK_RECOVERY_TICKS;
            // The pose starts at selection; blocking starts on the next visit.
            self.actors[actor].guard.active = false;
            self.set_task(actor, ActorTask::EnteringGuard);
            self.actors[actor].input = InputIntent::default();
            self.leave_locomotion(actor);
        }
        if matches!(intent.motion, GroundMotion::Idle | GroundMotion::Walk) {
            self.remember_idle_home(actor);
        }
        if intent.jump
            && (matches!(self.activity(actor), Activity::Idle | Activity::Guarding)
                || self.activity(actor) == Activity::Approaching
                    && self.runtime[actor].task().approach().is_some())
            && !self.actors[actor].heavy()
        {
            self.set_task(actor, ActorTask::Mobility(Mobility::LaunchJump));
            self.leave_locomotion(actor);
        } else if intent.motion == GroundMotion::Taunt {
            self.begin_taunt(actor);
        } else {
            self.face_ground_command(actor, intent);
        }
        Ok(())
    }

    fn face_ground_command(&mut self, actor: ActorId, intent: InputIntent) {
        let normal = intent.action.is_some_and(|candidate| {
            self.prepared.actions[candidate.action]
                .normal_attack()
                .is_some()
        }) && self.player_ground_approach(actor);
        let idle = intent.motion == GroundMotion::Idle && intent.action.is_none();
        let settling = idle && self.actors[actor].movement.ground_turn_origin.is_some();
        let controller = self.runtime[actor].control.as_mut().unwrap();
        controller.selector_turn_pending &= idle;
        // A manual normal continues its outgoing turn. Semi-Auto starts turning
        // toward the selected opponent on the following visit.
        let turns = if intent.action.is_none() {
            !idle || controller.selector_turn_pending || settling
        } else if normal {
            self.actors[actor].control == Control::Manual
        } else {
            !self.approach_within_range(actor)
        };
        if !turns {
            return;
        }
        let step = self.controls_for(actor).turn_step();
        let owner = &mut self.actors[actor];
        let direction = owner.facing_direction;
        let finished = if normal || settling || intent.motion.moving() {
            Turn::Locomotion.toward(owner, direction, step)
        } else {
            Turn::Tracking.toward(owner, direction, step)
        };
        if finished {
            self.runtime[actor]
                .control
                .as_mut()
                .unwrap()
                .selector_turn_pending = false;
        }
    }
}
