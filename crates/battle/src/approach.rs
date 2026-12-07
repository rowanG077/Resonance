//! Native movement toward an action's usable range.
use crate::action_selection::{ActionCandidate, GroundMotion};
use crate::state::ActorTask;
use crate::{
    ActionExecution::Attack,
    ActionKey, ActionRequest, Activity, Actor, ActorId, Battle,
    Control::{Auto, Enemy, Manual, SemiAuto},
    Cue, Locomotion, MotionBinding,
    Side::Party,
    TechniqueTarget,
    companion::PositionStrategy::HoldPosition,
    control::{self, PendingTechnique, Turn},
    distance,
};
use Origin::*;
use anyhow::{Context, Result};
use resonance_content::requirements;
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

impl ApproachParameters {
    fn range(self) -> [f32; 2] {
        [self.minimum, self.maximum]
    }
    fn contains(self, gap: f32) -> bool {
        (self.minimum..=self.maximum).contains(&gap)
    }
    fn turn(self) -> f32 {
        180. / f32::from(self.turn_ticks)
    }
    fn validate(self, enemy: bool) -> Result<()> {
        requirements!("invalid approach parameters" =>
            self.range().iter().all(|v| v.is_finite() && *v >= 0.),
            (enemy || self.maximum > self.minimum), self.speed.is_finite(), self.speed > 0.,
            self.turn_ticks > 0
        );
        Ok(())
    }
}

/// Player and airborne input already paid the cost of selecting a candidate.
/// Policy requests still need admission and can pin a separate spell recipient.
pub(crate) enum ApproachCommand {
    Ground(ActionCandidate),
    InFlight(ActionCandidate, Option<ActionKey>),
    Directed(ActionKey, ApproachParameters, Option<ActorId>),
}

#[derive(Debug, Clone, Copy)]
enum Origin {
    Ordinary,
    /// A target request can start a normal without selecting a controller arte.
    TargetRequest,
    /// A player ground command completes the outgoing locomotion visit.
    PlayerGround(Locomotion),
    /// An admitted player ground command has already passed the paralysis check.
    SelectedPlayerGround,
    /// The live jump callback has already selected this airborne command.
    Jump,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Approach {
    action: ActionKey,
    /// The input tick selects the finisher and its reach, even if Over Limit
    /// expires before the next actor visit.
    finisher: Option<ActionKey>,
    target: ActorId,
    action_target: Option<ActorId>,
    /// A companion chose its ally and checked coverage for this specific move.
    support_action: Option<ActionKey>,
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
    fn selected(self) -> ActionKey {
        self.finisher.unwrap_or(self.action)
    }
    fn is_ground(self) -> bool {
        matches!(self.origin, PlayerGround(_) | SelectedPlayerGround)
    }
    fn request(self, actor: ActorId) -> ActionRequest {
        actor.request(self.action, self.action_target.unwrap_or(self.target))
    }
    fn within_range(self, owner: &Actor, gap: f32) -> bool {
        // Retreat stops before the physical arena boundary, then completes normal braking.
        let [x, _, z] = owner.position;
        !self.range_required
            || self.parameters.contains(gap)
            || self.retreating
                && (gap > self.parameters.minimum - owner.movement.forward
                    || distance::length([x, 0., z]) > RETREAT_STOP_RADIUS)
    }
    fn integrate_stride(self, owner: &mut Actor, gap: f32) {
        let ApproachParameters {
            minimum, maximum, ..
        } = self.parameters;
        // A short authored reach can fall entirely between two ground visits.
        if matches!(self.origin, PlayerGround(_))
            && self.range_required
            && !(minimum..=maximum).contains(&gap)
            && owner.movement.forward > (gap - minimum).abs().max((gap - maximum).abs())
        {
            owner.movement.forward = (gap - minimum.midpoint(maximum)).abs();
        }
        owner.movement.integrate(&mut owner.position);
    }
}

fn orient(direction: [f32; 3], away: bool) -> [f32; 3] {
    if away {
        direction.map(|v| -v)
    } else {
        direction
    }
}

impl Battle {
    fn approach_for(&self, index: usize) -> Option<Approach> {
        self.runtime[index].task().approach()
    }

    pub(crate) fn player_ground_attack(&self, actor: ActorId, action: ActionKey) -> bool {
        let actions = &self.prepared.actions;
        actions[action].normal.is_some()
            || self.prepared.technique(actor, action).is_some()
                && matches!(
                    actions[self.attack_finisher(actor, action).unwrap_or(action)].execution,
                    Attack(_)
                )
    }
    pub(crate) fn player_ground_approach(&self, index: usize) -> bool {
        self.approach_for(index).is_some_and(Approach::is_ground)
    }
    pub(crate) fn pursuing_ground_normal(&self, index: usize) -> bool {
        self.approach_for(index).is_some_and(|a| {
            matches!(a.origin, PlayerGround(_)) && self.prepared.actions[a.action].normal.is_some()
        })
    }
    pub(crate) fn jump_approach(&self, index: usize) -> bool {
        matches!(self.approach_for(index).map(|a| a.origin), Some(Jump))
    }

    fn approach_range(&self, index: usize) -> Option<bool> {
        let approach = self.approach_for(index)?;
        let gap = self.approach_body_gap(ActorId(index as u8), approach.target);
        Some(approach.within_range(&self.actors[index], gap))
    }
    pub(crate) fn approach_moving(&self, index: usize) -> bool {
        self.approach_range(index) == Some(false)
    }
    pub(crate) fn approach_within_range(&self, index: usize) -> bool {
        self.approach_range(index) == Some(true)
    }

    /// Movement tracks the opponent while the action retains its own recipient.
    pub(crate) fn request_approach(
        &mut self,
        request: ActionRequest,
        opponent: ActorId,
        parameters: ApproachParameters,
    ) -> Result<bool> {
        let pinned = (request.target != opponent).then_some(request.target);
        let command = ApproachCommand::Directed(request.action, parameters, pinned);
        self.begin_approach(request.actor, opponent, command)
    }

    /// Queued and replayed orders change the live target only after movement accepts them.
    pub(crate) fn order_approach(
        &mut self,
        id: ActorId,
        target: ActorId,
        command: ApproachCommand,
    ) -> Result<bool> {
        let accepted = self.begin_approach(id, target, command)?;
        if accepted {
            self.set_decision_target(id, target)?;
        }
        Ok(accepted)
    }

    pub(crate) fn begin_approach(
        &mut self,
        actor: ActorId,
        target: ActorId,
        command: ApproachCommand,
    ) -> Result<bool> {
        use ApproachCommand::*;
        let i = actor.index();
        let owner = self.actor(actor)?;
        let (action, parameters, mut origin, action_target, selection) = match command {
            Ground(candidate) => {
                let control = self.prepared.actor_setup[actor]
                    .control
                    .as_ref()
                    .context("queued command has no controller")?;
                let p = control.approach(candidate.range);
                (candidate.action, p, Ordinary, None, None)
            }
            InFlight(candidate, selection) => {
                let p = self.controls_for(actor).approach(candidate.range);
                (candidate.action, p, Jump, None, selection)
            }
            Directed(action, mut p, recipient) => {
                let Ok(candidate) = self.action_candidate(actor, action, p.range()) else {
                    return Ok(false);
                };
                [p.minimum, p.maximum] = candidate.range;
                (candidate.action, p, TargetRequest, recipient, None)
            }
        };
        let range_required = !matches!(origin, Jump)
            && owner.control != Manual
            && !(owner.control == Enemy && owner.movement.turning_disabled);

        let activity = self.activity(actor);
        if self.terminal.result.is_some()
            && !(matches!(origin, Jump) && self.escape_jump_commands(actor))
            || !owner.available()
            || !matches!(
                activity,
                Activity::Idle | Activity::Guarding | Activity::Approaching | Activity::Jumping
            )
        {
            return Ok(false);
        }
        if let Some(recipient) = action_target {
            self.actor(recipient)?;
        }
        let definition = self
            .prepared
            .actions
            .get(action)
            .context("unprepared approach action")?;
        requirements!("invalid approach target" => self.actor(target)?.side != owner.side);
        let enemy = owner.control == Enemy;
        parameters.validate(enemy)?;
        let outgoing = owner.movement.locomotion;
        if matches!(origin, Ordinary | TargetRequest)
            && matches!(owner.control, Manual | SemiAuto)
            && (outgoing != Locomotion::Action || activity == Activity::Guarding)
            && !owner.airborne()
            && (definition.normal.is_some()
                || matches!(origin, Ordinary) && self.player_ground_attack(actor, action))
        {
            origin = PlayerGround(outgoing);
        }
        let finisher = match selection {
            Some(selected) => (selected != action).then_some(selected),
            None => self.attack_finisher(actor, action),
        };
        let gap = self.approach_body_gap(actor, target);
        let support_action = action_target
            .and_then(|_| self.prepared.technique(actor, action))
            .map(|&row| self.selection_technique(actor, row).action);
        let approach = Approach {
            action,
            finisher,
            target,
            action_target,
            support_action,
            parameters,
            range_required,
            retreating: range_required && enemy && gap < parameters.minimum,
            // The jump movement visit already selected its command.
            entry_pending: !matches!(origin, Jump),
            elapsed: 0,
            origin,
        };
        self.select_weapon_trail_palette(actor, action);
        let runtime = &mut self.runtime[actor];
        runtime.combo = Default::default();
        if let Some(control) = &mut runtime.control {
            control.attack_target = target;
            control.run_ticks = 0;
        }
        let owner = &mut self.actors[actor];
        if !owner.movement.flying && !owner.airborne() {
            owner.movement.gravity = crate::movement::GRAVITY;
        }
        owner.attack_power = 100;
        owner.guard.active = false;
        owner.guard.recovery = 0;
        owner.guard.kind = crate::GuardKind::Normal;
        let in_range = approach.within_range(owner, gap);
        owner.movement.locomotion = if in_range {
            Locomotion::Action
        } else if runtime.enemy_walk_override.is_some() {
            Locomotion::Walk
        } else {
            Locomotion::Run
        };
        self.set_task(i, ActorTask::Approach(approach));
        self.begin_approach_steering(actor, target)?;
        if !in_range {
            self.start_approach_motion(actor, approach, gap);
        }
        Ok(true)
    }

    fn start_approach_motion(&mut self, actor: ActorId, approach: Approach, gap: f32) {
        let p = approach.parameters;
        let owner = &self.actors[actor];
        if matches!(owner.control, Auto | Enemy) {
            // A fresh approach starts toward its destination, not along a previous retreat.
            let toward = distance::planar_direction(
                self.actors[approach.target].position,
                owner.position,
                owner.facing_direction,
            );
            self.actors[actor].move_and_face(orient(toward, gap < p.minimum));
        }
        self.movement_pose(
            actor,
            p.motion,
            p.motion_rate,
            crate::control::RUN_BLEND_TICKS,
            true,
        );
    }

    pub(crate) fn cancel_approach(&mut self, index: usize) {
        self.set_task(index, ActorTask::None);

        if self.runtime[index].control.is_some() {
            self.control_motion(ActorId(index as u8), Locomotion::Stop);
        } else {
            self.enter_idle(ActorId(index as u8));
        }
    }

    /// A weapon swap or enchantment can change the arte even on the last turn.
    /// Keep a finisher chosen on input and adopt player reach once if ordered mid-run.
    fn refresh_reach(&mut self, actor: ActorId, a: &mut Approach, gap: f32, ordered: bool) -> bool {
        let control = self.actors[actor].control;
        let autonomous = matches!(a.origin, TargetRequest) && control == Auto && !ordered;
        if matches!(a.origin, Jump)
            || !matches!(control, Auto | SemiAuto)
            || a.finisher.is_some() && !(matches!(a.origin, TargetRequest) && ordered)
        {
            return true;
        }
        let Some(&row) = self.prepared.technique(actor, a.selected()) else {
            return true;
        };
        let effective = if a.finisher.is_some() {
            a.origin = Ordinary;
            row
        } else if autonomous {
            let Some(next) = self.autonomous_technique(actor, row) else {
                return false;
            };
            // A different support move needs its own coverage and target decision.
            if a.support_action.is_some_and(|key| key != next.action) {
                return false;
            }
            next
        } else {
            self.selection_technique(actor, row)
        };
        if row.capabilities.target == TechniqueTarget::Enemy
            && self.prepared.actor_setup[actor].uses_elemental_range(&row)
        {
            let range = effective.approach_reach(&self.actors[actor], autonomous);
            if range != a.parameters.range() {
                [a.parameters.minimum, a.parameters.maximum] = range;
                if !a.parameters.contains(gap) {
                    a.range_required = true;
                    self.start_approach_motion(actor, *a, gap);
                }
            }
        }
        true
    }

    /// Own the complete movement update while an action is approaching.
    /// Returning true prevents a second integration in the actor loop.
    pub(crate) fn update_approach(&mut self, actor: ActorId, cues: &mut Vec<Cue>) -> Result<bool> {
        let i = actor.index();
        let Some(mut a) = self.approach_for(i) else {
            return Ok(false);
        };
        let jump = matches!(a.origin, Jump);
        let escape_jump = jump && self.ordinary_escape_ending();
        if self.terminal.result.is_some() && !escape_jump {
            self.cancel_approach(i);
            cues.push(Cue::Rejected {
                actor,
                reason: crate::Rejection::BattleEnding,
            });
            return Ok(false);
        }
        if !self.actors[actor].available() {
            self.interrupt_actor(actor, cues);
            return Ok(false);
        }
        if self.actors[actor].hit_stop > 0 {
            return Ok(true);
        }
        let item = self.has_pending_item(actor);
        if item || self.actors[actor].input.motion == GroundMotion::Stop {
            let stride = !item && self.pursuing_ground_normal(i);
            if stride {
                self.move_approach(actor, a, self.approach_body_gap(actor, a.target))?;
            }
            self.cancel_approach(i);
            return Ok(stride);
        }

        let entry = a.entry_pending;
        let owner = &self.actors[actor];
        let control = owner.control;
        let party = owner.side == Party;
        // Semi-Auto reselects normals during the run, after the outgoing
        // locomotion visit and before the attack is selected for startup.
        let running = owner.movement.locomotion == Locomotion::Run;
        let running_semi = control == SemiAuto && !entry && !jump && running;
        if party && (control == Auto || running_semi) {
            a = self.advance_ai_approach(actor)?;
        }
        let order = self
            .queued_technique(actor)
            .filter(|pending| pending.action == a.action);
        let support = order.filter(|_| {
            self.prepared
                .technique(actor, a.action)
                .is_some_and(|row| row.capabilities.target != TechniqueTarget::Enemy)
        });
        // Explicit spells can choose the fallen or petrified. Ordinary movement
        // continues to follow a live opponent, even with an allied recipient.
        let target = order.and_then(|pending| pending.target);
        if target.is_some_and(|id| !self.technique_target_eligible(actor, a.action, id)) {
            self.clear_technique_command(actor);
            self.cancel_approach(i);
            return Ok(false);
        }
        if let Some(target) = target.filter(|_| support.is_none()) {
            self.runtime[actor].set_target(target);
            a.target = target;
        } else if let Some(target) = self
            .target(actor)
            .filter(|&id| self.target_available(actor, id))
        {
            a.target = target;
        } else if !self.actors[a.target].available() {
            self.cancel_approach(i);
            return Ok(false);
        }
        let ready = self.motion_ready(actor);

        let gap = self.approach_body_gap(actor, a.target);
        if !self.refresh_reach(actor, &mut a, gap, order.is_some()) {
            self.cancel_approach(i);
            return Ok(false);
        }
        let p = a.parameters;
        let enemy = control == Enemy;

        // Re-evaluate the gap until stopping. A retreat already braking keeps
        // its direction through its last turn, even if the target has moved.
        if a.range_required && gap >= p.minimum {
            a.retreating = false;
        }
        a.retreating |= a.range_required && enemy && gap < p.minimum;
        let mut in_range = a.within_range(&self.actors[actor], gap);
        let walking = enemy && a.range_required && (!in_range || running);
        if enemy && entry {
            // Finish the outgoing idle hover before taking an enemy stride.
            self.advance_hover(i, true);
            if walking {
                let direction = orient(self.direction_to(i, a.target), a.retreating);
                let owner = &mut self.actors[actor];
                owner.move_and_face(direction);
                control::face(owner, direction, p.turn());
                self.continue_approach(i, a);
                return Ok(true);
            }
        }
        let elapsed = u32::from(a.elapsed) + u32::from(ready);
        a.elapsed = a.elapsed.saturating_add(u16::from(ready));
        self.emit_movement_effect(actor, a.elapsed, cues);
        if !in_range
            && party
            && control == Auto
            && let Some(policy) = self.companion_policy(actor)
            && (elapsed > u32::from(policy.positioning.approach_timeout_ticks)
                || policy.position == HoldPosition && order.is_none())
        {
            // A pursuer can trap a caster inside its preferred distance.
            // After a failed retreat allow the spell within its ordinary reach.
            let [min, max] = self.selection_range(actor, a.selected());
            if policy.position == HoldPosition
                || gap >= p.minimum
                || self.prepared.casting(a.selected()).is_none()
                || !(min..=max).contains(&gap)
            {
                self.cancel_approach(i);
                return Ok(false);
            }
            in_range = true;
        }
        if walking {
            // Complete the stride, then compare its original gap with the new speed.
            self.move_approach(actor, a, gap)?;
            in_range |= a.retreating && gap > p.minimum - self.actors[actor].movement.forward;
        }
        let owner = &self.actors[actor];
        let airborne = !owner.ground_commands();
        let selected_ground = matches!(a.origin, SelectedPlayerGround);
        let keep_direction = selected_ground
            || enemy && !a.retreating && (!a.range_required || entry && in_range && airborne);
        let arrived = in_range && owner.movement.locomotion == Locomotion::Run;
        // Finish facing without chasing changes in posed bounds.
        if in_range && (matches!(control, Auto | Enemy) || selected_ground) {
            a.range_required = false;
        }
        self.continue_approach(i, a);
        if let PlayerGround(outgoing) = a.origin
            && (entry || arrived)
        {
            return self.finish_player_stride(actor, a, outgoing, gap, in_range, cues);
        }
        if !in_range {
            if !walking {
                self.move_approach(actor, a, gap)?;
            }
            return Ok(true);
        }
        let direction = if keep_direction {
            self.actors[actor].movement.direction
        } else {
            self.direction_to(i, a.target)
        };
        let owner = &mut self.actors[actor];
        owner.movement.locomotion = Locomotion::Action;
        if walking {
            if !a.retreating {
                control::face(owner, direction, p.turn());
                owner.move_and_face(owner.movement.target_direction);
            } else if !owner.movement.flying {
                self.request_common(actor, crate::CommonPose::Stopping);
            }
            return Ok(true);
        }
        // Jump commands carry flight speed into the action. Its authored
        // movement events may replace the speed after admission.
        let normal = self.prepared.actions[a.action].normal.is_some();
        if !enemy && !(normal && control == Auto) && !airborne && !a.is_ground() {
            owner.movement.forward = 0.;
        }
        let retreat = enemy && a.retreating;
        if retreat || !owner.movement.hover_ready() {
            // Coast away before turning back toward the target.
            owner.movement.integrate(&mut owner.position);
            let flying = owner.movement.flying;
            let stopped = if retreat && flying {
                owner.movement.forward = 0.;
                true
            } else {
                retreat
                    && owner
                        .movement
                        .brake(owner.position[1], Activity::Approaching)
            };
            self.advance_hover(i, false);
            if !stopped
                || !self.actors[actor].movement.hover_ready()
                || !(flying || self.stop_finished(actor, true))
            {
                return Ok(true);
            }
        }
        // An order received mid-run needs its own target and approach range.
        if self.pending_aerial_jump(actor, order.map(|pending| pending.action)) {
            self.begin_queued_jump(actor, a.selected());
            return self.update_mobility(actor, cues);
        }
        if entry && party {
            return Ok(true);
        }
        let owner = &mut self.actors[actor];
        let selected_normal = selected_ground && normal;
        if !(control == Manual && !selected_normal
            || owner.movement.turning_disabled
            || party && owner.airborne())
        {
            owner.movement.direction = direction;
            let turn = if selected_normal {
                Turn::SelectedNormal
            } else {
                Turn::Tracking
            };
            if !turn.toward(owner, direction, p.turn()) {
                return Ok(true);
            }
        }
        if entry {
            return Ok(true);
        }
        if retreat {
            // Retreat finishes facing before the following visit admits the action.
            a.retreating = false;
            self.continue_approach(i, a);
            return Ok(true);
        }
        self.start_approached_action(actor, a, support, escape_jump, airborne, cues)
    }

    fn continue_approach(&mut self, i: usize, mut a: Approach) {
        a.entry_pending = false;
        self.set_task(i, ActorTask::Approach(a));
    }

    /// Pursuit finishes its stride before attack selection. Direct input
    /// selects first, then finishes the outgoing locomotion visit.
    fn finish_player_stride(
        &mut self,
        actor: ActorId,
        mut a: Approach,
        outgoing: Locomotion,
        gap: f32,
        in_range: bool,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let i = actor.index();
        let p = a.parameters;
        let semi = self.actors[actor].control == SemiAuto;
        let normal = semi && self.prepared.actions[a.action].normal.is_some();
        let direction = self.direction_to(i, a.target);
        if !a.entry_pending {
            if normal {
                // The last running stride and the chosen normal each turn once.
                self.move_approach(actor, a, gap)?;
                let owner = &mut self.actors[actor];
                owner.movement.direction = direction;
                Turn::Pursuit.toward(owner, direction, p.turn());
            } else {
                let owner = &mut self.actors[actor];
                owner.movement.integrate(&mut owner.position);
                // A final retreating stride still aims at the target.
                if p.minimum > 0. {
                    owner.movement.direction = direction;
                }
            }
        }
        // Equipment and conditions can change during pursuit.
        if in_range {
            if let Some(reason) =
                self.action_rejection_inner(a.request(actor), Some(a.selected()), false)?
            {
                cues.push(Cue::Rejected { actor, reason });
                self.enter_idle(actor);
                return Ok(true);
            }
            if let Some(remaining) = self.check_command_paralysis(actor, cues) {
                // Guard has no outstanding stride. Recoil starts immediately.
                if a.entry_pending && outgoing == Locomotion::Action {
                    return Ok(self.advance_paralysis(actor, remaining));
                }
            } else {
                a.origin = SelectedPlayerGround;
                a.range_required = false;
                self.continue_approach(i, a);
                self.actors[actor].movement.locomotion = Locomotion::Action;
            }
        }
        if !a.entry_pending {
            return Ok(true);
        }
        let owner = &mut self.actors[actor];
        if semi && (!in_range || matches!(a.origin, SelectedPlayerGround)) {
            owner.movement.direction = orient(direction, a.range_required && gap < p.minimum);
            owner.facing_direction = direction;
        }
        if normal && outgoing == Locomotion::Action {
            Turn::Pursuit.toward(owner, owner.facing_direction, p.turn());
            owner.recoil_step(Activity::Guarding);
        } else {
            if outgoing != Locomotion::Stop && !in_range {
                owner.movement.forward = owner.run_limit(p.speed, owner.conditions.effective());
            }
            a.integrate_stride(owner, gap);
            if outgoing == Locomotion::Stop {
                owner.movement.brake(owner.position[1], Activity::Idle);
            }
        }
        Ok(true)
    }

    fn start_approached_action(
        &mut self,
        actor: ActorId,
        a: Approach,
        support: Option<PendingTechnique>,
        escape_jump: bool,
        airborne: bool,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let i = actor.index();
        let mut request = a.request(actor);
        if let Some(command) = support {
            // The approach can predate the shortcut and even the switch to Auto.
            let Some(target) = self.resolve_queued_target(actor, command)? else {
                self.clear_technique_command(actor);
                self.cancel_approach(i);
                return Ok(false);
            };
            request.target = target;
        }
        let rejection = self.action_rejection_inner(request, Some(a.selected()), escape_jump)?;
        self.set_task(i, ActorTask::None);
        if let Some(reason) = rejection {
            cues.push(Cue::Rejected { actor, reason });
            self.enter_idle(actor);
            return Ok(true);
        }
        let selected = matches!(a.origin, SelectedPlayerGround);
        if !selected && self.check_command_paralysis(actor, cues).is_some() {
            return Ok(true);
        }
        let normal = self.prepared.actions[a.action].normal.is_some();
        if normal {
            let runtime = &mut self.runtime[actor];
            runtime.set_target(a.target);
            runtime.control.as_mut().unwrap().attack_target = a.target;
            runtime.combo = Default::default();
        }
        self.start_selected_action(request, a.finisher, cues)?;
        // A form's replacement starts its traversal immediately. A jump normal
        // holds its initial height while direct aerial artes keep moving.
        if a.finisher.is_some() && self.prepared.actor_setup[actor].battle_form {
            return Ok(false);
        }
        let jump_normal = matches!(a.origin, Jump) && normal;
        Ok(!(selected && !normal)
            && matches!(self.prepared.actions[a.action].execution, Attack(_))
            && !self.enemy_physical_arte(actor, a.action)
            && (jump_normal || !(self.actors[actor].side == Party && airborne)))
    }

    fn move_approach(&mut self, actor: ActorId, a: Approach, gap: f32) -> Result<()> {
        let i = actor.index();
        let direction = self.direction_to(i, a.target);
        let owner = &self.actors[actor];
        let p = a.parameters;
        let enemy = owner.control == Enemy;
        let destination = if gap < p.minimum && (a.retreating || !enemy) {
            std::array::from_fn(|axis| owner.position[axis] - direction[axis] * p.minimum)
        } else {
            self.actor_start_centers[a.target.index()]
        };
        let destination = self.steer_approach(actor, a.target, destination)?;
        let owner = &mut self.actors[actor];
        let speed = self.runtime[actor].enemy_walk_override;
        owner.movement.locomotion = if speed.is_some() {
            Locomotion::Walk
        } else {
            Locomotion::Run
        };
        let desired = distance::planar_direction(destination, owner.position, direction);
        let ground = matches!(a.origin, PlayerGround(_));
        let facing = if ground && owner.control == SemiAuto && p.minimum > 0. {
            // A stride can reverse while the fighter keeps facing its target.
            owner.movement.direction = desired;
            direction
        } else {
            owner.movement.steer(desired)
        };
        if ground && self.prepared.actions[a.action].normal.is_some() {
            Turn::Pursuit.toward(owner, facing, p.turn());
        } else {
            control::face(owner, facing, p.turn());
        }
        // Players and enemies accelerate after the stride. Companions
        // accelerate first and cap the step at their desired distance.
        if enemy || ground {
            a.integrate_stride(owner, gap);
        }
        owner.accelerate(speed.unwrap_or(p.speed));
        let movement = &mut owner.movement;
        if !enemy && !ground {
            let desired_gap = p.minimum.midpoint(p.maximum);
            movement.forward = movement.forward.min((gap - desired_gap).abs());
            movement.integrate(&mut owner.position);
        }
        self.advance_hover(i, true);
        Ok(())
    }

    pub(crate) fn check_command_paralysis(
        &mut self,
        actor: ActorId,
        cues: &mut Vec<Cue>,
    ) -> Option<u8> {
        if !crate::conditions::paralysis_controller_roll(&self.actors[actor], &mut self.random) {
            return None;
        }
        self.clear_technique_command(actor);
        Some(self.begin_paralysis(actor, cues))
    }

    #[cfg(test)]
    pub(crate) fn approach_normal(&self, actor: ActorId) -> Option<crate::NormalAttack> {
        let approach = self.approach_for(actor.index())?;
        self.prepared.actions[approach.action].normal
    }

    /// Re-evaluate the normal against the current target height and equipment.
    /// The rest of the movement visit observes the same command as the actor task.
    pub(crate) fn advance_ai_approach(&mut self, id: ActorId) -> Result<Approach> {
        let mut a = self.approach_for(id.index()).context("missing approach")?;
        let setup = &self.prepared.actor_setup[id];
        if setup.companion.is_some()
            && let Some(previous) = self.prepared.actions[a.action].normal
            && let Some(next) = self.next_approach_normal(id, previous)?
        {
            let controls = self.prepared.actor_setup[id]
                .control
                .as_ref()
                .context("approach needs controls")?;
            let normal = controls.normals[next as usize];
            let owner = &self.actors[id];
            let minimum = if owner.control == Auto {
                normal.minimum_reach
            } else {
                0.
            };
            a.action = normal.action;
            [a.parameters.minimum, a.parameters.maximum] =
                owner.weapon_range([minimum, normal.reach]);
            self.set_task(id.index(), ActorTask::Approach(a));
        }
        Ok(a)
    }
}

#[cfg(test)]
mod tests;
