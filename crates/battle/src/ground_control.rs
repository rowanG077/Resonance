//! Sample player intent once. Choosing a target can then change facing before
//! the actor commits the selected movement or action.
use crate::{Actor, control::Controller};
use crate::{
    ActorId, Battle, Control, ControlInput, Cue, Rejection,
    action_selection::{ActionCandidate, GroundMotion, InputIntent},
    control::{
        Locomotion, MOVEMENT_STICK_THRESHOLD, NormalAttack, RUN_FACING_MARGIN, RUN_FLICK_THRESHOLD,
        RUN_STOP_AFTER_TICKS, WALK_FACING_MARGIN,
    },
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
            || owner.equipment.quick_turn
                && matches!(input.motion, GroundMotion::Walk | GroundMotion::Run)
    }
}

impl ControlInput {
    pub(crate) fn sample_jump(
        self,
        owner: &Actor,
        controller: &mut Controller,
        restricted: bool,
    ) -> bool {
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
        let i = actor.index();
        match self.activity(actor) {
            Idle if self.actors[i].movement.locomotion == Locomotion::Stop => Some(Stopping),
            Idle => Some(Free),
            Approaching if self.recovery_return_stopping(i) => Some(Stopping),
            Approaching if self.approach_moving(i) => Some(Pursuing),
            _ => None,
        }
    }

    pub(crate) fn sample_ground(
        &mut self,
        visit: GroundVisit,
        input: ControlInput,
        cues: &mut Vec<Cue>,
    ) {
        use GroundMotion::*;
        let actor = input.actor;
        let i = actor.index();
        let owner = &self.actors[i];
        let pursuing = visit == GroundVisit::Pursuing;
        let stopping = visit == GroundVisit::Stopping;
        let target = self.runtime[i].target;
        let mut intent = InputIntent::default();
        if !pursuing && !owner.ground_commands() {
            self.actors[i].input = intent;
            return;
        }
        if !pursuing
            && input.taunt.pressed
            && owner.equipment.taunt_enabled
            && self.unison_gauge < crate::MAX_UNISON_GAUGE
        {
            self.actors[i].input = InputIntent {
                motion: Taunt,
                ..intent
            };
            return;
        }
        let allow_normal = !pursuing && self.runtime[i].combo.history.is_empty();
        intent.action = self.player_action_candidate(input, allow_normal, cues);
        let restricted = pursuing && owner.heavy();
        if pursuing {
            // An assigned arte takes the whole edge, even if its admission fails.
            if input.assigned_arte.is_none() {
                let left = self.ground_screen_delta(i, target.index()) < 0.;
                let away = if left {
                    input.horizontal_pressed > 0
                } else {
                    input.horizontal_pressed < 0
                };
                intent.motion = match (input.guard.held, away) {
                    (true, _) if !self.pursuing_ground_normal(i) => Guard,
                    (true, _) | (_, true) => Stop,
                    _ => Idle,
                };
            }
        } else if let Some(candidate) = intent.action {
            if owner.control == Control::SemiAuto {
                let moving = &owner.movement;
                let normal = self.prepared.actions[candidate.action].normal.is_some();
                if normal && stopping {
                    let toward = crate::distance::planar_direction(
                        self.actors[target.index()].position,
                        owner.position,
                        moving.target_direction,
                    );
                    if crate::distance::dot(owner.facing_direction, toward) <= 0. {
                        intent.action = None;
                    }
                } else if !normal
                    && moving.locomotion == Locomotion::Run
                    && crate::distance::dot(owner.facing_direction, moving.target_direction) < 0.
                {
                    intent.motion = Stop;
                }
            }
        } else if input.guard.held {
            intent.motion = Guard;
        } else {
            intent.motion = self.locomotion_intent(i, input.stick[0], stopping);
        }

        let controller = self.runtime[i].control.as_mut().unwrap();
        intent.jump = input.sample_jump(&self.actors[i], controller, restricted);
        self.actors[i].input = intent;
    }

    pub(crate) fn player_action_candidate(
        &self,
        input: ControlInput,
        allow_normal: bool,
        cues: &mut Vec<Cue>,
    ) -> Option<ActionCandidate> {
        let actor = input.actor;
        if let Some(arte) = input.assigned_arte {
            let action = self.assigned_action(actor, arte)?;
            return self.project_technique_selection(actor, action, None, cues);
        }
        if !allow_normal || !input.attack.pressed {
            return None;
        }
        let i = actor.index();
        let direction = NormalAttack::from_input(input.stick, self.actors[i].airborne());
        let normal = self.controls_for(i).normals[direction as usize];
        self.action_candidate(actor, normal.action, [0., normal.reach])
            .ok()
    }

    pub(crate) fn project_technique_selection(
        &self,
        actor: ActorId,
        action: crate::ActionKey,
        selection: Option<crate::ActionKey>,
        cues: &mut Vec<Cue>,
    ) -> Option<ActionCandidate> {
        let height = self.actors[actor.index()].position[1];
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
                cues.push(Cue::Rejected { actor, reason });
                None
            }
        }
    }

    pub(crate) fn ground_screen_delta(&self, actor: usize, target: usize) -> f32 {
        let project = |i: usize| {
            let [x, _, z] = self.actors[i].position;
            self.screen_x([x, 0., z])
        };
        project(target) - project(actor)
    }
    pub(crate) fn locomotion_intent(
        &mut self,
        index: usize,
        stick: i8,
        stopping: bool,
    ) -> GroundMotion {
        let control = self.runtime[index].control.as_ref().unwrap();
        if stopping && !self.actors[index].equipment.quick_turn {
            return GroundMotion::Stop;
        }
        let running = !stopping && self.actors[index].movement.locomotion == Locomotion::Run;
        let has_direction = stick.unsigned_abs() >= MOVEMENT_STICK_THRESHOLD;
        if running && (!has_direction || control.running_left != (stick < 0)) {
            // Keep momentum for this update; the next input may reverse after braking.
            return if control.run_ticks > RUN_STOP_AFTER_TICKS {
                GroundMotion::Stop
            } else {
                GroundMotion::Walk
            };
        }
        if !has_direction {
            return GroundMotion::Idle;
        }
        let flicked = control.horizontal_delta >= RUN_FLICK_THRESHOLD;
        self.project_movement_direction(index, stick, running);
        if running || flicked {
            GroundMotion::Run
        } else {
            GroundMotion::Walk
        }
    }

    pub(crate) fn project_movement_direction(&mut self, index: usize, stick: i8, running: bool) {
        let delta = self.ground_screen_delta(index, self.runtime[index].target.index());
        let threshold = if running {
            RUN_FACING_MARGIN
        } else {
            WALK_FACING_MARGIN
        };
        let actor = &mut self.actors[index];
        if delta.abs() > threshold {
            let sign = delta.signum() * if stick < 0 { -1. } else { 1. };
            actor.movement.direction = actor.movement.target_direction.map(|value| value * sign);
        }
        actor.facing_direction = actor.movement.direction;
        self.runtime[index].control.as_mut().unwrap().running_left = stick < 0;
    }
}
