//! Native jump, backstep and breakfall movement.

use crate::state::ActorTask;
use crate::{ActorId, Battle, CommonPose, Control, ControlInput, Cue, Locomotion};
use anyhow::{Context, Result};

const JUMP_STICK_THRESHOLD: i8 = 48;
const JUMP_CHARGE_UPDATES: u8 = 6;
const BACKSTEP_STICK_THRESHOLD: i8 = 30;
const BACKSTEP_GUARD_TICKS: u32 = 30;
const JUMP_SPEED: f32 = 20.5;
const BACKSTEP_SPEED: f32 = 11.;
const BACKSTEP_LIFT: f32 = 12.5;
const BACKSTEP_GRAVITY: f32 = -1.5;
const FLOATING_BACKSTEP_SPEED: f32 = 14.3;
const BACKSTEP_RECOVERY_UPDATE: u8 = 12;
const LANDING_TICKS: u8 = 16;
const QUICK_LANDING_TICKS: u8 = 12;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct JumpCharge(u8);
impl JumpCharge {
    pub(crate) fn sample(
        &mut self,
        control: Control,
        up: i8,
        guard: bool,
        restricted: bool,
    ) -> bool {
        if up <= JUMP_STICK_THRESHOLD || restricted {
            self.0 = 0;
        } else if control == Control::Manual || control == Control::SemiAuto && guard {
            if self.0 + 1 >= JUMP_CHARGE_UPDATES {
                self.0 = 0;
                return true;
            }
            self.0 += 1;
        }
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mobility {
    LaunchJump,
    Jump,
    LaunchBackstep,
    Backstep(u8),
    Breakfall,
    Landing(u8),
    LandBreakfall(u8),
}

use Mobility::*;

impl Mobility {
    pub(crate) fn activity(self) -> crate::Activity {
        use crate::Activity::*;
        match self {
            LaunchJump | Jump | Breakfall => Jumping,
            LaunchBackstep | Backstep(_) => Evading,
            Landing(_) | LandBreakfall(_) => Recovering,
        }
    }

    pub(crate) fn breakfall(self) -> bool {
        matches!(self, Breakfall | LandBreakfall(_))
    }
}

impl Battle {
    pub(crate) fn backstep_requested(&self, input: ControlInput) -> bool {
        if !input.guard.held {
            return false;
        }
        let delta = self.ground_screen_delta(input.actor);
        let [x, _] = input.stick;
        input.horizontal_pressed > 0 && x >= BACKSTEP_STICK_THRESHOLD && delta < 0.
            || input.horizontal_pressed < 0 && x <= -BACKSTEP_STICK_THRESHOLD && delta > 0.
    }

    pub(crate) fn pending_aerial_jump(
        &self,
        actor: ActorId,
        pending: Option<crate::ActionKey>,
    ) -> bool {
        pending.is_some_and(|action| {
            self.prepared.technique(actor, action).is_some_and(|row| {
                row.capabilities.regal_family == Some(crate::RegalArteFamily::Aerial)
            })
        })
    }

    /// Consume the mapped command after an optional falling queue attempt. Later selection may
    /// replace it before movement completes.
    fn consume_jump_command(
        &mut self,
        actor: ActorId,
        breakfall: bool,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let owner = &self.actors[actor];
        self.prepared.actor_setup[actor]
            .control
            .as_ref()
            .context("jump command needs prepared control")?;
        // Only a falling Regal family command attempts this queue. It does not roll for support
        // or candidates.
        let mut selection = None;
        if owner.movement.vertical <= 0.
            && let Some(pending) = self.queued_technique(actor)
            && self.pending_aerial_jump(actor, Some(pending.action))
        {
            if let Some(candidate) = self.project_technique_selection(
                actor,
                pending.action,
                pending.dive_selection,
                cues,
            ) {
                selection = pending.dive_selection;
                self.actors[actor].input = crate::action_selection::InputIntent {
                    action: Some(candidate),
                    ..Default::default()
                };
            }
            // Clear the queued command even after TP, condition, or height rejection.
            self.clear_technique_command(actor);
        }
        // Fresh airborne Guard is checked independently of falling. EX60 reverses both movement
        // vectors before selection.

        if let Some(candidate) = self.actors[actor].input.action
            && (!breakfall || self.actors[actor].equipment.control_ex.rebound)
        {
            let target = self.target(actor).context("jump command has no opponent")?;
            self.runtime[actor].control.as_mut().unwrap().jump_charge = Default::default();
            if breakfall {
                self.actors[actor].movement.direction =
                    self.actors[actor].movement.direction.map(|axis| -axis);
                self.actors[actor].movement.forward *= -1.;
            }
            let command = crate::approach::ApproachCommand::InFlight(candidate, selection);
            self.begin_approach(actor, target, command)?;
            let owner = &mut self.actors[actor];
            // Snap heading only. The remaining update still turns toward its retained facing
            // direction.
            let direction = owner.movement.direction;
            crate::control::snap_heading(owner, direction);
            self.runtime[actor].combo = Default::default();
            let control = self.runtime[actor].control.as_mut().unwrap();
            control.attack_target = target;
            self.actors[actor].movement.locomotion = Locomotion::Action;
        }
        Ok(())
    }

    fn consume_double_jump(&mut self, actor: ActorId) -> bool {
        let owner = &self.actors[actor];
        let edge = self.cast_inputs[owner.control_slot.index()].up_pressed;
        if !owner.equipment.control_ex.double_jump
            || owner.control_ex_state.double_jump_used
            || !edge
        {
            return false;
        }
        self.actors[actor].control_ex_state.double_jump_used = true;
        self.actors[actor].input.action = None;
        true
    }

    pub(crate) fn begin_queued_jump(&mut self, actor: ActorId, selected: crate::ActionKey) {
        let index = actor.index();
        let Some(control) = &mut self.runtime[actor].control else {
            return;
        };
        if self.actors[actor].heavy() {
            control.queued_technique = None;
            return;
        }

        if self.prepared.actor_setup[actor].battle_form
            && let Some(pending) = &mut control.queued_technique
        {
            pending.dive_selection = Some(selected);
        }
        self.set_task(index, ActorTask::Mobility(LaunchJump));
        self.actors[actor].movement.locomotion = Locomotion::Action;
    }

    /// Own movement for this update, even when recovery finishes during it.
    pub(crate) fn update_mobility(&mut self, actor: ActorId, cues: &mut Vec<Cue>) -> Result<bool> {
        let i = actor.index();
        let Some(mut phase) = self.runtime[actor].task().mobility() else {
            return Ok(false);
        };
        let owner = &self.actors[actor];
        if !owner.available() {
            self.interrupt_actor(actor, cues);
            return Ok(false);
        }
        if owner.hit_stop > 0 {
            return Ok(true);
        }
        let breakfall = phase.breakfall();
        // Breakfalls always take eight updates to complete a half turn.
        let turn = if breakfall {
            22.5
        } else {
            self.controls_for(actor).turn_step()
        };
        // A fresh Double Jump can lift the actor on the visit that selects landing.
        // Both the jump and its recovery check the floor before applying that visit's movement.
        let floor = !owner.airborne() && owner.movement.vertical <= 0.;
        let jump_landed = phase == Jump && floor;
        let recovered = phase == Landing(0) && floor;
        match phase {
            LaunchJump if owner.heavy() => {
                self.set_task(i, ActorTask::None);
                self.clear_technique_command(actor);
                return Ok(false);
            }
            LaunchJump | LaunchBackstep => {
                self.runtime[actor].combo = Default::default();
                let owner = &mut self.actors[actor];
                owner.guard.active = false;
                owner.movement.acceleration = 0.;
                if phase == LaunchJump {
                    self.launch_jump(actor);
                    cues.push(Cue::Jumped {
                        actor,
                        position: self.actors[actor].position,
                    });
                    self.set_task(i, ActorTask::Mobility(Jump));
                    // The launch pose holds its starting position for this update.
                    return Ok(true);
                }
                self.launch_backstep(actor, cues);
                phase = Backstep(0);
            }
            Jump if self.consume_double_jump(actor) => self.launch_jump(actor),
            Jump | Breakfall if !breakfall || self.runtime[actor].control.is_some() => {
                // Landing takes precedence over a fresh attack on this visit.
                if jump_landed {
                    self.actors[actor].input.action = None;
                }
                self.consume_jump_command(actor, breakfall, cues)?;
                // A queued attack can replace this task. Its controller owns further movement.
                if self.runtime[actor].task().mobility().is_none() {
                    return Ok(false);
                }
            }
            Landing(0) if recovered => {
                self.actors[actor].movement.vertical = 0.;
                self.actors[actor].control_ex_state.recover();
            }
            _ => {}
        }
        if matches!(phase, Jump | Breakfall) && self.actors[actor].movement.vertical <= 0. {
            self.request_common(actor, CommonPose::Falling);
        }
        let activity = self.activity(actor);
        let owner = &mut self.actors[actor];
        let direction = if matches!(phase, Backstep(_)) {
            owner.reaction.direction
        } else {
            owner.movement.direction
        };
        owner
            .movement
            .integrate_along(&mut owner.position, direction);
        let stopped = owner.movement.brake(owner.position[1], activity);
        crate::movement::floor(owner);
        crate::control::face(owner, owner.facing_direction, turn);
        let landed = !owner.airborne() && owner.movement.vertical <= 0.;
        let breakfall_landed = !owner.needs_landing() && owner.movement.vertical <= 0.;
        match phase {
            Jump | Breakfall if jump_landed || breakfall && breakfall_landed => {
                owner.movement.restore_gravity();
                let recovery = if owner.equipment.combo_traits.landing {
                    QUICK_LANDING_TICKS
                } else {
                    LANDING_TICKS
                };
                self.request_common(actor, CommonPose::Landing);
                if let Some(control) = &mut self.runtime[actor].control {
                    control.jump_charge = Default::default();
                }
                phase = if breakfall {
                    self.clear_special_guard(actor);
                    self.clear_special_guard_pending(actor);
                    LandBreakfall(recovery)
                } else {
                    // A free jump spends one extra update in landing recovery.
                    Landing(recovery + 1)
                };
            }
            Backstep(updates) => {
                // Winged recovery blends to idle; ordinary backsteps use the landing pose.
                if landed && updates >= BACKSTEP_RECOVERY_UPDATE {
                    let floating = self.prepared.actor_setup[actor].floating_backstep;
                    self.request_common(actor, CommonPose::BackstepRecovery { floating });
                }
                if landed && stopped {
                    self.finish_mobility(actor, false);
                    return Ok(true);
                }
                phase = Backstep(updates.saturating_add(1));
            }
            Landing(0) if recovered => {
                owner.movement.direction = owner.facing_direction;
                // Bind the idle pose, then initialize ground control on its own visit.
                self.request_common(actor, CommonPose::Idle);
                self.defer_idle(i);
                return Ok(true);
            }
            Landing(ticks) => phase = Landing(ticks.saturating_sub(1)),
            LandBreakfall(ticks) if ticks <= 1 && breakfall_landed => {
                self.finish_mobility(actor, true);
                return Ok(true);
            }
            LandBreakfall(ticks) => phase = LandBreakfall(ticks.saturating_sub(1)),
            _ => {}
        }
        self.set_task(i, ActorTask::Mobility(phase));
        Ok(true)
    }

    fn launch_jump(&mut self, actor: ActorId) {
        self.request_common(actor, CommonPose::Jump);
        let movement = &mut self.actors[actor].movement;
        movement.vertical = JUMP_SPEED;
        movement.gravity = crate::movement::GRAVITY;
    }

    fn launch_backstep(&mut self, actor: ActorId, cues: &mut Vec<Cue>) {
        self.request_common(actor, CommonPose::Backstep);
        cues.push(Cue::Backstepped { actor });
        let owner = &mut self.actors[actor];
        let direction = owner.movement.target_direction;
        owner.move_and_face(direction);
        owner.reaction.direction = direction.map(|axis| -axis);
        // Acquired wings turn the backstep hop into a faster ground slide.
        let (speed, lift, gravity) = if self.prepared.actor_setup[actor].floating_backstep {
            (FLOATING_BACKSTEP_SPEED, 0., crate::movement::GRAVITY)
        } else {
            (BACKSTEP_SPEED, BACKSTEP_LIFT, BACKSTEP_GRAVITY)
        };
        owner.movement.forward = speed;
        owner.movement.vertical = lift;
        owner.movement.gravity = gravity;
        owner.movement.turning_disabled = false;
        if owner.equipment.backstep_guard {
            owner.reaction.protection.armor(BACKSTEP_GUARD_TICKS);
        }
        crate::control::snap_heading(owner, direction);
    }

    fn finish_mobility(&mut self, actor: ActorId, breakfall: bool) {
        self.actors[actor].movement.direction = self.actors[actor].facing_direction;
        if breakfall {
            self.model_requests
                .push(crate::ModelRequest::PrimaryWeapons {
                    actor,
                    visible: true,
                });
        }
        self.enter_idle(actor);
    }
}

#[cfg(test)]
pub(crate) mod tests;
