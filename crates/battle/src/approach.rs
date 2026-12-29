//! Native movement toward an action's usable range.
use crate::action_selection::GroundMotion;
use crate::state::ActorTask;
use crate::{ActionRequest, Activity, ActorId, Battle, Cue, MotionBinding};
use anyhow::{Context, Result, ensure};

/// Retreat begins braking inside the arena's physical boundary.
const RETREAT_STOP_RADIUS: f32 = 765.;

#[derive(Debug, Clone, Copy)]
pub struct ApproachParameters {
    pub minimum: f32,
    pub maximum: f32,
    pub motion: Option<MotionBinding>,
    pub motion_rate: f32,
    pub speed: f32,
    pub turn_ticks: u8,
}

#[derive(Debug, Clone, Copy)]
enum Origin {
    Ordinary,
    /// A target request can start a normal without selecting a controller arte.
    TargetRequest,
    /// A player ground command completes the outgoing locomotion visit.
    PlayerGround(crate::Locomotion),
    /// An admitted player ground command has already passed the paralysis check.
    SelectedPlayerGround,
    /// The live jump callback has already selected this airborne command.
    Jump,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Approach {
    action: crate::ActionKey,
    /// The input tick selects the finisher and its reach, even if Over Limit
    /// expires before the next actor visit.
    finisher: Option<crate::ActionKey>,
    target: ActorId,
    action_target: Option<ActorId>,
    /// A companion chose its ally and checked coverage for this specific move.
    support_action: Option<crate::ActionKey>,
    parameters: ApproachParameters,
    range_required: bool,
    /// An enemy completes its retreat independently of the forward threshold.
    retreating: bool,
    /// Keep selection separate from an immediately usable action's admission.
    entry_pending: bool,
    elapsed: u16,
    origin: Origin,
}

impl Approach {
    fn integrate_stride(self, owner: &mut crate::Actor, gap: f32) {
        let ApproachParameters {
            minimum, maximum, ..
        } = self.parameters;
        // A short authored reach can fall entirely between two ground visits.
        if matches!(self.origin, Origin::PlayerGround(_))
            && self.range_required
            && !(minimum..=maximum).contains(&gap)
            && owner.movement.forward > (gap - minimum).abs().max((gap - maximum).abs())
        {
            owner.movement.forward = (gap - minimum.midpoint(maximum)).abs();
        }
        owner.movement.integrate(&mut owner.position);
    }
}

impl Battle {
    pub(crate) fn player_ground_attack(&self, actor: ActorId, action: crate::ActionKey) -> bool {
        self.prepared.actions[action].normal.is_some()
            || self.prepared.technique(actor, action).is_some()
                && matches!(
                    self.prepared.actions[self.attack_finisher(actor, action).unwrap_or(action)]
                        .execution,
                    crate::ActionExecution::Attack(_)
                )
    }

    pub(crate) fn player_ground_approach(&self, index: usize) -> bool {
        self.runtime[index]
            .task()
            .approach()
            .is_some_and(|approach| {
                matches!(
                    approach.origin,
                    Origin::PlayerGround(_) | Origin::SelectedPlayerGround
                )
            })
    }

    pub(crate) fn pursuing_ground_normal(&self, index: usize) -> bool {
        self.runtime[index]
            .task()
            .approach()
            .is_some_and(|approach| {
                matches!(approach.origin, Origin::PlayerGround(_))
                    && self.prepared.actions[approach.action].normal.is_some()
            })
    }

    pub(crate) fn jump_approach(&self, index: usize) -> bool {
        self.runtime[index]
            .task()
            .approach()
            .is_some_and(|approach| matches!(approach.origin, Origin::Jump))
    }

    pub(crate) fn approach_jump_allowed(&self, index: usize) -> bool {
        self.runtime[index].task().approach().is_some()
    }

    pub(crate) fn approach_moving(&self, index: usize) -> bool {
        self.runtime[index]
            .task()
            .approach()
            .is_some_and(|approach| !self.approach_in_range(index, approach))
    }

    pub(crate) fn approach_within_range(&self, index: usize) -> bool {
        self.runtime[index]
            .task()
            .approach()
            .is_some_and(|approach| self.approach_in_range(index, approach))
    }

    fn approach_in_range(&self, index: usize, approach: Approach) -> bool {
        let gap = self.approach_body_gap(ActorId(index as u8), approach.target);
        let owner = &self.actors[index];
        // Retreat stops before the arena edge, independently of the later
        // physical boundary constraint. It still completes ordinary braking.
        let retreat_edge = crate::distance::length([owner.position[0], 0., owner.position[2]])
            > RETREAT_STOP_RADIUS;
        !approach.range_required
            || approach.retreating
                && (gap > approach.parameters.minimum - owner.movement.forward || retreat_edge)
            || gap >= approach.parameters.minimum && gap <= approach.parameters.maximum
    }

    /// Movement tracks the opponent while the action retains its own recipient.
    pub(crate) fn request_approach(
        &mut self,
        request: ActionRequest,
        opponent: ActorId,
        parameters: ApproachParameters,
    ) -> Result<bool> {
        let ActionRequest {
            actor,
            target: recipient,
            action,
        } = request;
        self.actor(actor)?;
        let Ok(candidate) =
            self.action_candidate(actor, action, [parameters.minimum, parameters.maximum])
        else {
            return Ok(false);
        };
        let range_required = self.approach_range_required(actor);
        self.begin_approach_from(
            ActionRequest {
                actor,
                target: opponent,
                action,
            },
            (recipient != opponent).then_some(recipient),
            ApproachParameters {
                minimum: candidate.range[0],
                maximum: candidate.range[1],
                ..parameters
            },
            range_required,
            Origin::TargetRequest,
            None,
        )
    }

    pub(crate) fn approach_range_required(&self, actor: ActorId) -> bool {
        let owner = &self.actors[actor.index()];
        owner.control != crate::Control::Manual
            && !(owner.control == crate::Control::Enemy && owner.movement.turning_disabled)
    }

    pub(crate) fn begin_approach(
        &mut self,
        request: ActionRequest,
        action_target: Option<ActorId>,
        parameters: ApproachParameters,
        range_required: bool,
    ) -> Result<bool> {
        self.begin_approach_from(
            request,
            action_target,
            parameters,
            range_required,
            Origin::Ordinary,
            None,
        )
    }

    fn begin_approach_from(
        &mut self,
        request: ActionRequest,
        action_target: Option<ActorId>,
        parameters: ApproachParameters,
        range_required: bool,
        origin: Origin,
        selection: Option<crate::ActionKey>,
    ) -> Result<bool> {
        let ActionRequest {
            actor,
            target,
            action,
        } = request;
        let owner = self.actor(actor)?;
        if self.terminal.result.is_some()
            && !(matches!(origin, Origin::Jump) && self.escape_jump_commands(actor))
            || !owner.available()
            || !matches!(
                self.activity(actor),
                Activity::Idle | Activity::Guarding | Activity::Approaching | Activity::Jumping
            )
        {
            return Ok(false);
        }
        if let Some(recipient) = action_target {
            self.actor(recipient)?;
        }
        ensure!(
            self.prepared.actions.get(action).is_some(),
            "unprepared approach action"
        );
        ensure!(
            self.actor(target)?.side != owner.side,
            "invalid approach target"
        );
        ensure!(
            parameters.minimum.is_finite()
                && parameters.maximum.is_finite()
                && parameters.minimum >= 0.
                && parameters.maximum >= 0.
                && (owner.control == crate::Control::Enemy
                    || parameters.maximum > parameters.minimum)
                && parameters.speed.is_finite()
                && parameters.speed > 0.
                && parameters.turn_ticks > 0,
            "invalid approach parameters"
        );
        let origin = if matches!(origin, Origin::Ordinary | Origin::TargetRequest)
            && matches!(
                owner.control,
                crate::Control::Manual | crate::Control::SemiAuto
            )
            && (matches!(
                owner.movement.locomotion,
                crate::Locomotion::Idle
                    | crate::Locomotion::Walk
                    | crate::Locomotion::Stop
                    | crate::Locomotion::Run
            ) || self.activity(actor) == Activity::Guarding)
            && !owner.airborne()
            && (self.prepared.actions[action].normal.is_some()
                || matches!(origin, Origin::Ordinary) && self.player_ground_attack(actor, action))
        {
            Origin::PlayerGround(owner.movement.locomotion)
        } else {
            origin
        };
        let retreating = range_required
            && owner.control == crate::Control::Enemy
            && self.approach_body_gap(actor, target) < parameters.minimum;
        let index = actor.index();
        let finisher = match selection {
            Some(selected) => (selected != action).then_some(selected),
            None => self.attack_finisher(actor, action),
        };
        self.select_weapon_trail_palette(actor, action);
        self.runtime[index].combo = Default::default();
        if let Some(control) = &mut self.runtime[index].control {
            control.attack_target = target;
            control.run_ticks = 0;
        }
        if !self.actors[index].movement.flying && !self.actors[index].airborne() {
            self.actors[index].movement.gravity = crate::movement::GRAVITY;
        }
        self.actors[index].attack_power = 100;
        self.actors[index].guard.active = false;
        self.actors[index].guard.recovery = 0;
        self.actors[index].guard.kind = crate::GuardKind::Normal;

        self.set_task(
            index,
            ActorTask::Approach(Approach {
                action,
                finisher,
                target,
                action_target,
                support_action: action_target
                    .and_then(|_| self.prepared.technique(actor, action))
                    .map(|row| self.selection_technique(actor, *row).action),
                parameters,
                range_required,
                retreating,
                // The jump movement visit already selected its command.
                entry_pending: !matches!(origin, Origin::Jump),
                elapsed: 0,
                origin,
            }),
        );
        let in_range = self.approach_within_range(index);
        self.actors[index].movement.locomotion = if in_range {
            crate::Locomotion::Action
        } else if self.runtime[index].enemy_walk_override.is_some() {
            crate::Locomotion::Walk
        } else {
            crate::Locomotion::Run
        };
        self.begin_approach_steering(actor, target)?;
        if !in_range {
            self.start_approach_motion(actor, target, parameters);
        }
        Ok(true)
    }

    fn start_approach_motion(
        &mut self,
        actor: ActorId,
        target: ActorId,
        parameters: ApproachParameters,
    ) {
        let index = actor.index();
        if matches!(
            self.actors[index].control,
            crate::Control::Auto | crate::Control::Enemy
        ) {
            let direction = crate::distance::planar_direction(
                self.actors[target.index()].position,
                self.actors[index].position,
                self.actors[index].facing_direction,
            );
            // A fresh approach starts toward its destination, not along a previous retreat.
            let direction = if self.approach_body_gap(actor, target) < parameters.minimum {
                direction.map(|value| -value)
            } else {
                direction
            };
            self.actors[index].movement.direction = direction;
            self.actors[index].facing_direction = direction;
        }
        if let Some(motion) = parameters.motion {
            let rate = self.actors[index].motion_rate(
                parameters.motion_rate,
                self.actors[index].conditions.effective(),
            );
            self.request_pose(
                actor,
                Some(motion),
                crate::Pose {
                    rate,
                    repeat: true,
                    ..Default::default()
                },
            );
        }
    }

    pub(crate) fn admit_jump_approach(
        &mut self,
        request: ActionRequest,
        parameters: ApproachParameters,
        selection: Option<crate::ActionKey>,
    ) -> Result<()> {
        self.begin_approach_from(request, None, parameters, false, Origin::Jump, selection)?;
        Ok(())
    }

    pub(crate) fn set_approach_action_target(
        &mut self,
        actor: ActorId,
        target: ActorId,
    ) -> Result<()> {
        self.actor(target)?;
        let Some(mut approach) = self.runtime[actor.index()].task().approach() else {
            anyhow::bail!("queued action has no approach");
        };
        approach.action_target = Some(target);
        self.set_task(actor.index(), ActorTask::Approach(approach));
        Ok(())
    }

    pub(crate) fn cancel_approach(&mut self, index: usize) {
        self.set_task(index, ActorTask::None);

        if self.runtime[index].control.is_some() {
            let definition = self.prepared.actor_setup[index]
                .control
                .as_ref()
                .unwrap()
                .clone();
            self.control_motion(index, &definition, crate::control::Locomotion::Stop);
        } else {
            self.enter_idle(ActorId(index as u8));
        }
    }

    /// Own the complete movement update while an action is approaching. The caller
    /// must not also run generic integration when this returns true.
    pub(crate) fn update_approach(&mut self, actor: ActorId, cues: &mut Vec<Cue>) -> Result<bool> {
        let index = actor.index();
        let Some(mut approach) = self.runtime[index].task().approach() else {
            return Ok(false);
        };
        let escape_jump = self.ordinary_escape_ending() && matches!(approach.origin, Origin::Jump);
        if self.terminal.result.is_some() && !escape_jump {
            self.cancel_approach(index);
            cues.push(Cue::Rejected {
                actor,
                reason: crate::Rejection::BattleEnding,
            });
            return Ok(false);
        }
        if !self.actors[index].available() {
            self.interrupt_actor(actor, cues);
            return Ok(false);
        }
        if self.actors[index].hit_stop > 0 {
            return Ok(true);
        }
        let item = self.has_pending_item(actor);
        if item || self.actors[index].input.motion == GroundMotion::Stop {
            let finishing_stride = !item && self.pursuing_ground_normal(index);
            if finishing_stride {
                let gap = self.approach_body_gap(actor, approach.target);
                self.move_approach(actor, approach, gap)?;
            }
            self.cancel_approach(index);
            return Ok(finishing_stride);
        }
        let owner = &self.actors[index];
        // Semi-Auto reselects normals during the run, after the outgoing
        // locomotion visit and before the attack is selected for startup.
        let running_semi = owner.control == crate::Control::SemiAuto
            && !approach.entry_pending
            && !matches!(approach.origin, Origin::Jump)
            && owner.movement.locomotion == crate::Locomotion::Run;
        if owner.side == crate::Side::Party
            && (owner.control == crate::Control::Auto || running_semi)
            && self.approach_normal(actor).is_some()
        {
            self.advance_ai_approach(actor)?;
            approach = self.runtime[index].task().approach().unwrap();
        }
        let command = self
            .queued_technique(actor)
            .filter(|pending| pending.action == approach.action);
        let support_command = command.filter(|_| {
            self.prepared
                .technique(actor, approach.action)
                .is_some_and(|row| row.capabilities.target != crate::TechniqueTarget::Enemy)
        });
        let explicit_target = command.and_then(|pending| pending.target);
        if explicit_target
            .is_some_and(|target| !self.technique_target_eligible(actor, approach.action, target))
        {
            self.clear_technique_command(actor);
            self.cancel_approach(index);
            return Ok(false);
        }
        // A validated explicit spell target can be fallen or petrified.
        // Ordinary movement still follows a live opponent.
        if let Some(target) = explicit_target.filter(|_| support_command.is_none()) {
            approach.target = target;
            self.runtime[index].set_target(target);
        } else if let Some(target) = self
            .target(actor)
            .filter(|target| self.target_available(actor, *target))
        {
            approach.target = target;
        } else if !self.actors[approach.target.index()].available() {
            self.cancel_approach(index);
            return Ok(false);
        }
        let motion_ready = self
            .models
            .as_ref()
            .is_none_or(|models| models.motion_ready_this_update(actor));
        let entry_pending = approach.entry_pending;
        approach.entry_pending = false;
        let gap = self.approach_body_gap(actor, approach.target);
        let selected = approach.finisher.unwrap_or(approach.action);
        let ordered_mid_run = matches!(approach.origin, Origin::TargetRequest) && command.is_some();
        // A weapon swap or enchantment can change the arte even during the final turn.
        // Explicit orders keep player reach, even on an Auto companion.
        if (approach.finisher.is_none() || ordered_mid_run)
            && !matches!(approach.origin, Origin::Jump)
            && matches!(
                self.actors[index].control,
                crate::Control::Auto | crate::Control::SemiAuto
            )
            && let Some(row) = self.prepared.technique(actor, selected)
        {
            let autonomous = matches!(approach.origin, Origin::TargetRequest)
                && self.actors[index].control == crate::Control::Auto
                && command.is_none();
            let effective = if approach.finisher.is_some() {
                // Retain the selected finisher, adopting its player reach once.
                approach.origin = Origin::Ordinary;
                Some(*row)
            } else if autonomous {
                self.autonomous_technique(actor, *row)
                    // A different support move needs a fresh target and coverage decision.
                    .filter(|next| approach.support_action.is_none_or(|key| next.action == key))
            } else {
                Some(self.selection_technique(actor, *row))
            };
            let Some(effective) = effective else {
                self.cancel_approach(index);
                return Ok(false);
            };
            let reach = if autonomous {
                effective.ai_range
            } else {
                effective.player_range
            };
            let range = effective.adjusted_range(&self.actors[index], reach);
            if row.capabilities.target == crate::TechniqueTarget::Enemy
                && self.prepared.actor_setup[index].uses_elemental_range(row)
                && range != [approach.parameters.minimum, approach.parameters.maximum]
            {
                [approach.parameters.minimum, approach.parameters.maximum] = range;
                if !(range[0]..=range[1]).contains(&gap) {
                    approach.range_required = true;
                    self.start_approach_motion(actor, approach.target, approach.parameters);
                }
            }
        }
        // A moving enemy chooses retreat from this visit's gap. A changing pose
        // or target can enter range before braking begins; only an already
        // admitted stopping phase keeps its retreat until it finishes facing.
        if approach.range_required && gap >= approach.parameters.minimum {
            approach.retreating = false;
        }
        approach.retreating |= approach.range_required
            && self.actors[index].control == crate::Control::Enemy
            && gap < approach.parameters.minimum;
        let mut in_range = self.approach_in_range(index, approach);
        let enemy = self.actors[index].control == crate::Control::Enemy;
        let walking = enemy
            && approach.range_required
            && (!in_range || self.actors[index].movement.locomotion == crate::Locomotion::Run);
        if enemy && entry_pending {
            // Enemy selection finishes the outgoing idle hover before approach takes over.
            self.advance_hover(index, true);
        }
        if walking && entry_pending {
            let direction = crate::distance::planar_direction(
                self.actors[approach.target.index()].position,
                self.actors[index].position,
                self.actors[index].movement.direction,
            );
            let direction = if approach.retreating {
                direction.map(|value| -value)
            } else {
                direction
            };
            let owner = &mut self.actors[index];
            owner.movement.direction = direction;
            owner.facing_direction = direction;
            crate::control::face(
                owner,
                direction,
                180. / f32::from(approach.parameters.turn_ticks),
            );
            self.set_task(index, ActorTask::Approach(approach));
            return Ok(true);
        }
        let elapsed = u32::from(approach.elapsed) + u32::from(motion_ready);
        approach.elapsed = elapsed.min(u32::from(u16::MAX)) as u16;
        self.emit_movement_effect(actor, approach.elapsed, cues);
        if !in_range
            && self.actors[index].side == crate::Side::Party
            && self.actors[index].control == crate::Control::Auto
            && let Some(policy) = self.companion_policy(actor)
            && (elapsed > u32::from(policy.positioning.approach_timeout_ticks)
                || policy.position == crate::companion::PositionStrategy::HoldPosition
                    && self.pending_technique(actor) != Some(approach.action))
        {
            // A pursuer can keep a caster inside its preferred distance forever.
            // After a failed retreat, allow the spell within its ordinary reach.
            let [minimum, maximum] = self.selection_range(actor, selected);
            if policy.position == crate::companion::PositionStrategy::HoldPosition
                || gap >= approach.parameters.minimum
                || self.prepared.casting(selected).is_none()
                || !(minimum..=maximum).contains(&gap)
            {
                self.cancel_approach(index);
                return Ok(false);
            }
            in_range = true;
        }

        if walking {
            // Finish this movement visit before admitting an action from its starting gap.
            self.move_approach(actor, approach, gap)?;
        }
        // Retreat stopping compares the visit's sampled gap with the newly
        // accelerated speed, after movement.
        let in_range = in_range
            || walking
                && approach.retreating
                && gap > approach.parameters.minimum - self.actors[index].movement.forward;
        let airborne_momentum =
            self.actors[index].airborne() && !self.actors[index].movement.flying;
        let airborne_selection = entry_pending && in_range && airborne_momentum;
        let direction = if matches!(approach.origin, Origin::SelectedPlayerGround)
            || enemy && !approach.retreating && (!approach.range_required || airborne_selection)
        {
            self.actors[index].movement.direction
        } else {
            crate::distance::planar_direction(
                self.actors[approach.target.index()].position,
                self.actors[index].position,
                self.actors[index].movement.direction,
            )
        };
        if in_range
            && (matches!(
                self.actors[index].control,
                crate::Control::Auto | crate::Control::Enemy
            ) || matches!(approach.origin, Origin::SelectedPlayerGround))
        {
            // Finish facing without chasing changes in posed bounds.
            approach.range_required = false;
        }
        self.set_task(index, ActorTask::Approach(approach));
        let mut request = ActionRequest {
            actor,
            target: approach.action_target.unwrap_or(approach.target),
            action: approach.action,
        };
        if let Origin::PlayerGround(outgoing) = approach.origin {
            let arrived =
                in_range && self.actors[index].movement.locomotion == crate::Locomotion::Run;
            if entry_pending || arrived {
                // A pursuit finishes its stride before selecting the attack. Direct
                // input selects first, then finishes the outgoing locomotion visit.
                if !entry_pending {
                    if running_semi && self.approach_normal(actor).is_some() {
                        // Finish turning on the last running stride. Selecting the
                        // normal then turns once more toward the opponent.
                        self.move_approach(actor, approach, gap)?;
                        let owner = &mut self.actors[index];
                        owner.movement.direction = direction;
                        let step = 180. / f32::from(approach.parameters.turn_ticks);
                        crate::control::face_ground(owner, direction, step, false);
                    } else {
                        let owner = &mut self.actors[index];
                        owner.movement.integrate(&mut owner.position);
                        if approach.parameters.minimum > 0. {
                            // A final retreating stride still aims the selected attack at its target.
                            owner.movement.direction = direction;
                        }
                    }
                }
                // Equipment and conditions can change while the fighter runs into range.
                if in_range
                    && let Some(reason) =
                        self.action_rejection_inner(request, Some(selected), false)?
                {
                    cues.push(Cue::Rejected { actor, reason });
                    self.enter_idle(actor);
                    return Ok(true);
                }
                let refused = in_range
                    && crate::conditions::paralysis_controller_roll(
                        &self.actors[index],
                        &mut self.random,
                    );
                if refused {
                    self.clear_technique_command(actor);
                    let remaining = self.begin_paralysis(actor, cues);
                    if entry_pending && outgoing == crate::Locomotion::Action {
                        // Guard has no outstanding locomotion visit; recoil starts immediately.
                        return Ok(self.advance_paralysis(actor, remaining));
                    }
                } else if in_range {
                    approach.origin = Origin::SelectedPlayerGround;
                    approach.range_required = false;
                    self.set_task(index, ActorTask::Approach(approach));
                    self.actors[index].movement.locomotion = crate::Locomotion::Action;
                }
                if entry_pending {
                    let owner = &mut self.actors[index];
                    if !refused && owner.control == crate::Control::SemiAuto {
                        owner.movement.direction =
                            if approach.range_required && gap < approach.parameters.minimum {
                                direction.map(|axis| -axis)
                            } else {
                                direction
                            };
                        owner.facing_direction = direction;
                    }
                    if outgoing == crate::Locomotion::Action
                        && owner.control == crate::Control::SemiAuto
                        && self.prepared.actions[approach.action].normal.is_some()
                    {
                        let step = 180. / f32::from(approach.parameters.turn_ticks);
                        crate::control::face_ground(owner, owner.facing_direction, step, false);
                        owner
                            .movement
                            .integrate_along(&mut owner.position, owner.reaction.direction);
                        owner.movement.brake(owner.position[1], Activity::Guarding);
                        return Ok(true);
                    }
                    if outgoing != crate::Locomotion::Stop && !in_range {
                        owner.movement.forward = owner
                            .run_limit(approach.parameters.speed, owner.conditions.effective());
                    }
                    approach.integrate_stride(owner, gap);
                    if outgoing == crate::Locomotion::Stop {
                        owner.movement.brake(owner.position[1], Activity::Idle);
                    }
                }
                return Ok(true);
            }
        }
        if in_range {
            self.actors[index].movement.locomotion = crate::Locomotion::Action;
            if walking {
                if enemy && approach.retreating && !self.actors[index].movement.flying {
                    self.model_requests.push(crate::ModelRequest::Common {
                        actor,
                        pose: crate::CommonPose::Stopping,
                    });
                }
                if !approach.retreating {
                    let owner = &mut self.actors[index];
                    crate::control::face(
                        owner,
                        direction,
                        180. / f32::from(approach.parameters.turn_ticks),
                    );
                    owner.movement.direction = owner.movement.target_direction;
                    owner.facing_direction = owner.movement.direction;
                }
                return Ok(true);
            }
            let normal_momentum = self.actors[index].control == crate::Control::Auto
                && self.prepared.actions[approach.action].normal.is_some();
            // Jump commands carry their flight speed into the action. Authored
            // movement events may replace it once the attack starts.
            if !enemy
                && !normal_momentum
                && !airborne_momentum
                && !matches!(
                    approach.origin,
                    Origin::PlayerGround(_) | Origin::SelectedPlayerGround
                )
            {
                self.actors[index].movement.forward = 0.;
            }
            if enemy && approach.retreating {
                // Finish coasting away before turning back toward the target.
                let owner = &mut self.actors[index];
                owner.movement.integrate(&mut owner.position);
                let stopped = if owner.movement.flying {
                    owner.movement.forward = 0.;
                    true
                } else {
                    owner
                        .movement
                        .brake(owner.position[1], Activity::Approaching)
                };
                self.advance_hover(index, false);
                let stop_finished = self.actors[index].movement.flying
                    || self
                        .models
                        .as_ref()
                        .is_none_or(|models| models.stop_finished_this_update(actor, true));
                if !stopped || !self.actors[index].movement.hover_ready() || !stop_finished {
                    return Ok(true);
                }
            } else if !self.actors[index].movement.hover_ready() {
                let owner = &mut self.actors[index];
                owner.movement.integrate(&mut owner.position);
                self.advance_hover(index, false);
                return Ok(true);
            }
            // An order received mid-run needs its own target and approach range.
            if self.pending_aerial_jump(actor, command.map(|pending| pending.action)) {
                self.begin_queued_jump(actor, selected);
                return self.update_mobility(actor, cues);
            }
            if entry_pending && self.actors[index].side == crate::Side::Party {
                return Ok(true);
            }
            let owner = &mut self.actors[index];
            let selected_normal = matches!(approach.origin, Origin::SelectedPlayerGround)
                && self.prepared.actions[approach.action].normal.is_some();
            let ready = if owner.control == crate::Control::Manual && !selected_normal
                || owner.movement.turning_disabled
                || owner.side == crate::Side::Party && owner.airborne()
            {
                true
            } else {
                owner.movement.direction = direction;
                let step = 180. / f32::from(approach.parameters.turn_ticks);
                if selected_normal {
                    crate::control::face_selected_normal(owner, direction, step)
                } else {
                    crate::control::face(owner, direction, step)
                }
            };
            if !ready || entry_pending {
                return Ok(true);
            }
            if enemy && approach.retreating {
                // Retreat finishes facing before the following visit admits the action.
                approach.retreating = false;
                self.set_task(index, ActorTask::Approach(approach));
                return Ok(true);
            }
            if let Some(command) = support_command {
                // The approach can predate the shortcut and even the switch to Auto.
                let Some(target) = self.resolve_queued_target(actor, command)? else {
                    self.clear_technique_command(actor);
                    self.cancel_approach(index);
                    return Ok(false);
                };
                request.target = target;
            }
            let rejection = self.action_rejection_inner(request, Some(selected), escape_jump)?;
            self.set_task(index, ActorTask::None);
            if let Some(reason) = rejection {
                cues.push(Cue::Rejected { actor, reason });
                self.enter_idle(actor);
                return Ok(true);
            }
            if !matches!(approach.origin, Origin::SelectedPlayerGround)
                && crate::conditions::paralysis_controller_roll(
                    &self.actors[index],
                    &mut self.random,
                )
            {
                self.clear_technique_command(actor);
                self.begin_paralysis(actor, cues);
                return Ok(true);
            }
            if self.prepared.actions[request.action].normal.is_some() {
                self.runtime[index].set_target(approach.target);
                self.runtime[index].control.as_mut().unwrap().attack_target = approach.target;
                self.runtime[index].combo = Default::default();
            }
            self.start_selected_action(request, approach.finisher, cues)?;
            // Start the replacement's traversal on its opening tick.
            if approach.finisher.is_some() && self.prepared.actor_setup[index].battle_form {
                return Ok(false);
            }
            // A jump normal holds its first swing at the selected height.
            // Direct aerial artes continue their vertical motion on that visit.
            let jump_normal = matches!(approach.origin, Origin::Jump)
                && self.prepared.actions[request.action].normal.is_some();
            let ground_arte = matches!(approach.origin, Origin::SelectedPlayerGround)
                && self.prepared.actions[request.action].normal.is_none();
            return Ok(!ground_arte
                && matches!(
                    self.prepared.actions[request.action].execution,
                    crate::ActionExecution::Attack(_)
                )
                && !self.enemy_physical_arte(actor, request.action)
                && (jump_normal
                    || !(self.actors[index].side == crate::Side::Party && airborne_momentum)));
        }
        if !walking {
            self.move_approach(actor, approach, gap)?;
        }
        Ok(true)
    }

    fn move_approach(&mut self, actor: ActorId, approach: Approach, gap: f32) -> Result<()> {
        let index = actor.index();
        let direction = crate::distance::planar_direction(
            self.actors[approach.target.index()].position,
            self.actors[index].position,
            self.actors[index].movement.direction,
        );
        let destination = if gap < approach.parameters.minimum
            && (approach.retreating || self.actors[index].control != crate::Control::Enemy)
        {
            std::array::from_fn(|axis| {
                self.actors[index].position[axis] - direction[axis] * approach.parameters.minimum
            })
        } else {
            self.actor_start_centers[approach.target.index()]
        };
        let destination = self.steer_approach(actor, approach.target, destination)?;
        let speed = self.runtime[index]
            .enemy_walk_override
            .unwrap_or(approach.parameters.speed);
        let owner = &mut self.actors[index];
        owner.movement.locomotion = if self.runtime[index].enemy_walk_override.is_some() {
            crate::Locomotion::Walk
        } else {
            crate::Locomotion::Run
        };
        let desired = crate::distance::planar_direction(destination, owner.position, direction);
        const DIRECTION_BLEND: f32 = 0.1;
        let facing = if matches!(approach.origin, Origin::PlayerGround(_))
            && owner.control == crate::Control::SemiAuto
            && approach.parameters.minimum > 0.
        {
            // A moving target can reverse the required stride while the fighter keeps facing it.
            owner.movement.direction = desired;
            direction
        } else {
            owner.movement.direction = crate::distance::normalize(std::array::from_fn(|axis| {
                owner.movement.direction[axis] * (1. - DIRECTION_BLEND)
                    + desired[axis] * DIRECTION_BLEND
            }));
            owner.movement.direction
        };
        let step = 180. / f32::from(approach.parameters.turn_ticks);
        if matches!(approach.origin, Origin::PlayerGround(_))
            && self.prepared.actions[approach.action].normal.is_some()
        {
            crate::control::face_ground(owner, facing, step, false);
        } else {
            crate::control::face(owner, facing, step);
        }
        let limit = owner.run_limit(speed, owner.conditions.effective());
        if owner.control == crate::Control::Enemy
            || matches!(approach.origin, Origin::PlayerGround(_))
        {
            approach.integrate_stride(owner, gap);
            owner.movement.forward =
                (owner.movement.forward + crate::movement::RUN_ACCELERATION).min(limit);
        } else {
            let desired_gap = approach
                .parameters
                .minimum
                .midpoint(approach.parameters.maximum);
            owner.movement.forward = (owner.movement.forward + crate::movement::RUN_ACCELERATION)
                .min(limit)
                .min((gap - desired_gap).abs());
            owner.movement.integrate(&mut owner.position);
        }
        self.advance_hover(index, true);
        Ok(())
    }

    pub(crate) fn approach_normal(&self, actor: ActorId) -> Option<crate::NormalAttack> {
        let approach = self.runtime[actor.index()].task().approach()?;
        self.prepared.actions[approach.action].normal
    }

    pub(crate) fn reselect_approach_normal(
        &mut self,
        actor: ActorId,
        selector: crate::NormalAttack,
    ) -> Result<()> {
        let index = actor.index();
        let normal = self.prepared.actor_setup[index]
            .control
            .as_ref()
            .context("approach needs controls")?
            .normals[selector as usize];
        let Some(mut approach) = self.runtime[index].task().approach() else {
            anyhow::bail!("missing approach");
        };
        let owner = &self.actors[index];
        let minimum = if owner.control == crate::Control::Auto {
            normal.minimum_reach
        } else {
            0.
        };
        approach.action = normal.action;
        [approach.parameters.minimum, approach.parameters.maximum] =
            owner.weapon_range([minimum, normal.reach]);
        self.set_task(index, ActorTask::Approach(approach));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
