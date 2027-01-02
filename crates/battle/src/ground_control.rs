//! Sample player intent once. Choosing a target can then change facing before
//! the actor commits the selected movement or action.
use crate::control::Controller;
use crate::prelude::*;
use crate::{
    ControlInput, Rejection,
    action_selection::{ActionCandidate, GroundMotion, InputIntent},
    control::{
        Locomotion, MOVEMENT_STICK_THRESHOLD, NormalAttack, RUN_FACING_MARGIN, RUN_FLICK_THRESHOLD,
        RUN_REVERSE_ANGLE, RUN_STOP_AFTER_TICKS, WALK_FACING_MARGIN,
    },
    distance,
};

/// A stop or pursuit continues until a fresh input takes ownership of movement.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GroundVisit {
    Free,
    Stopping,
    Pursuing,
}

impl GroundVisit {
    pub(crate) fn accepts(self, owner: &Actor) -> bool {
        let input = owner.input;
        self == Self::Free
            || input.action.is_some()
            || input.jump
            || input.motion == GroundMotion::Guard
            || owner.has_ex(Ex::QuickTurn) && input.motion.moving()
    }
}

impl ControlInput {
    pub(crate) fn stick_active(self) -> bool {
        let [x, y] = self.stick.map(f32::from);
        let tilt = if self.free_run {
            x.hypot(y)
        } else {
            x.abs().max(y.abs())
        };
        tilt >= f32::from(MOVEMENT_STICK_THRESHOLD)
    }

    pub(crate) fn sample_jump(
        self,
        owner: &Actor,
        controller: &mut Controller,
        restricted: bool,
    ) -> bool {
        if self.free_run {
            controller.jump_charge = Default::default();
            return false;
        }
        self.assigned_arte.is_none()
            && controller.jump_charge.sample(
                owner.control,
                self.stick[1],
                self.guard.held,
                restricted,
            )
    }
}

impl Battle {
    pub(crate) fn ground_visit(&self, actor: ActorId) -> Option<GroundVisit> {
        use crate::Activity::*;
        use GroundVisit::*;
        match self.activity(actor) {
            Idle if self.actors[actor].movement.locomotion == Locomotion::Stop => Some(Stopping),
            Idle => Some(Free),
            Approaching if self.recovery_return_stopping(actor) => Some(Stopping),
            Approaching if self.approach_moving(actor) => Some(Pursuing),
            _ => None,
        }
    }

    pub(crate) fn sample_ground(&mut self, visit: GroundVisit, input: ControlInput) {
        use GroundMotion::*;
        let actor = input.actor;
        let owner = &self.actors[actor];
        let pursuing = visit == GroundVisit::Pursuing;
        let stopping = visit == GroundVisit::Stopping;
        let target = self.actors[actor].opponent();
        let mut intent = InputIntent::default();
        if !pursuing && !owner.ground_commands() {
            self.actors[actor].input = intent;
            return;
        }
        if !pursuing
            && input.taunt.pressed
            && owner.has_ex(Ex::Taunt)
            && self.unison_gauge < crate::MAX_UNISON_GAUGE
        {
            self.actors[actor].input = InputIntent {
                motion: Taunt,
                ..intent
            };
            return;
        }
        let allow_normal = !pursuing && self.runtime[actor].combo.history.is_empty();
        intent.action = self.player_action_candidate(input, allow_normal);
        let owner = &self.actors[actor];
        let restricted = pursuing && owner.heavy();
        if pursuing {
            // An assigned arte takes the whole edge, even if its admission fails.
            if input.assigned_arte.is_none() {
                let left = self.ground_screen_delta(actor) < 0.;
                let away = input.horizontal_pressed != 0 && left == (input.horizontal_pressed > 0);
                intent.motion = match (input.guard.held, away) {
                    (true, _) if !self.pursuing_ground_normal(actor) => Guard,
                    (true, _) | (_, true) => Stop,
                    _ => Idle,
                };
            }
        } else if let Some(candidate) = intent.action {
            if owner.control == Control::SemiAuto {
                let moving = &owner.movement;
                let normal = self.prepared.actions[candidate.action]
                    .normal_attack()
                    .is_some();
                if normal && stopping {
                    let toward = distance::planar_direction(
                        self.actors[target].position,
                        owner.position,
                        moving.target_direction,
                    );
                    if distance::dot(owner.facing_direction, toward) <= 0. {
                        intent.action = None;
                    }
                } else if !normal
                    && moving.locomotion == Locomotion::Run
                    && distance::dot(owner.facing_direction, moving.target_direction) < 0.
                {
                    intent.motion = Stop;
                }
            }
        } else if input.guard.held {
            intent.motion = Guard;
        } else {
            intent.motion = self.locomotion_intent(input, stopping);
        }

        let controller = self.runtime[actor].control.as_mut().unwrap();
        intent.jump = input.sample_jump(&self.actors[actor], controller, restricted);
        self.actors[actor].input = intent;
    }

    pub(crate) fn player_action_candidate(
        &mut self,
        input: ControlInput,
        allow_normal: bool,
    ) -> Option<ActionCandidate> {
        let actor = input.actor;
        if let Some(arte) = input.assigned_arte {
            let action = self.assigned_action(actor, arte)?;
            return self.project_technique_selection(actor, action, None);
        }
        if !allow_normal || !input.attack.pressed {
            return None;
        }
        let direction = NormalAttack::from_input(input.stick, self.actors[actor].airborne());
        let normal = self.controls_for(actor).normals[direction as usize];
        self.approach_candidate(actor, normal.action, [0., normal.reach], false, None)
            .ok()
    }

    pub(crate) fn project_technique_selection(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
        selection: Option<crate::ActionKey>,
    ) -> Option<ActionCandidate> {
        let height = self.actors[actor].position[1];
        let result = self
            .learned_technique(actor, action)
            .filter(|_| self.player_arte_height_allows(actor, action, height))
            .filter(|_| {
                selection.is_none_or(|selected| {
                    selected == action || self.player_arte_height_allows(actor, selected, height)
                })
            })
            .ok_or(Rejection::Unavailable)
            .and_then(|row| {
                let range = self.selection_technique(actor, row).player_range;
                self.approach_candidate(actor, action, range, false, selection)
            });
        match result {
            Ok(candidate) => Some(candidate),
            Err(reason) => {
                self.cues.push(Cue::Rejected { actor, reason });
                None
            }
        }
    }

    pub(crate) fn ground_screen_delta(&self, actor: ActorId) -> f32 {
        let project = |id: ActorId| {
            let [x, _, z] = self.actors[id].position;
            self.screen_x([x, 0., z])
        };
        project(self.actors[actor].opponent()) - project(actor)
    }

    fn free_run_direction(&self, stick: [i8; 2]) -> [f32; 3] {
        let [right, up] = stick.map(f32::from);
        // Use the ordinary view just like target selection. With no camera,
        // screen right is +X and pushing up moves away from the viewer along -Z.
        let back = [0., 0., 1.];
        let [x, _, z] = self.camera.as_ref().map_or(back, |camera| {
            let pose = camera.frame();
            distance::planar_direction(pose.eye, pose.focus, back)
        });
        distance::normalize([z * right - x * up, 0., -x * right - z * up])
    }

    // Sharp cuts restart acceleration, including when returning to the target line.
    // A sustained line dash must brake before reversing into a free run.
    fn steer_run(
        &mut self,
        index: ActorId,
        direction: [f32; 3],
        motion: GroundMotion,
    ) -> GroundMotion {
        let owner = &mut self.actors[index];
        if distance::dot(owner.movement.direction, direction) < RUN_REVERSE_ANGLE.to_radians().cos()
        {
            let control = self.runtime[index].control.as_mut().unwrap();
            if owner.movement.locomotion == Locomotion::Run
                && control.run_ticks > RUN_STOP_AFTER_TICKS
            {
                return GroundMotion::Stop;
            }
            control.run_ticks = 0;
        }
        owner.move_and_face(direction);
        motion
    }

    fn locomotion_intent(&mut self, input: ControlInput, stopping: bool) -> GroundMotion {
        use GroundMotion::*;
        let index = input.actor;
        let control = self.controller(index).unwrap();
        let owner = &self.actors[index];
        if stopping && !owner.has_ex(Ex::QuickTurn) {
            return Stop;
        }
        if input.free_run && input.stick_active() {
            let direction = self.free_run_direction(input.stick);
            return self.steer_run(index, direction, FreeRun);
        }
        let running = !stopping && owner.movement.locomotion == Locomotion::Run;
        let stick = input.stick[0];
        let has_direction = stick.unsigned_abs() >= MOVEMENT_STICK_THRESHOLD;
        let left = stick < 0;
        if running && (!has_direction || control.running_left != left) {
            // Keep momentum for this update, before reversing after braking.
            return if control.run_ticks > RUN_STOP_AFTER_TICKS {
                Stop
            } else {
                Walk
            };
        }
        if !has_direction {
            return Idle;
        }
        let run = running || control.horizontal_delta >= RUN_FLICK_THRESHOLD;
        let delta = self.ground_screen_delta(index);
        let sign = delta.signum() * if left { -1. } else { 1. };
        self.runtime[index].control.as_mut().unwrap().running_left = left;
        if owner.movement.locomotion == Locomotion::FreeRun {
            // The cached bearing predates the last sideways stride.
            let toward = self.direction_to(index, owner.opponent());
            return self.steer_run(index, toward.map(|v| v * sign), Run);
        }
        let threshold = if running {
            RUN_FACING_MARGIN
        } else {
            WALK_FACING_MARGIN
        };
        let actor = &mut self.actors[index];
        if delta.abs() > threshold {
            actor.movement.direction = actor.movement.target_direction.map(|v| v * sign);
        }
        actor.facing_direction = actor.movement.direction;
        if run { Run } else { Walk }
    }
}
