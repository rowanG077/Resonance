//! Player input, action chaining and target selection.
use crate::MotionBinding;
#[cfg(test)]
use crate::PreparedBattle;
use crate::action_selection::{BufferedAction, InputIntent};
use crate::prelude::*;
use crate::{
    BattlePhase::Combat,
    Control::{Auto, Enemy, Manual, SemiAuto},
    Side::Party,
    TechniqueId,
    action::Sequence,
    distance,
    ground_control::GroundVisit,
};
mod combo;

/// Local input ownership, independent of party formation and character identity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ControllerPort {
    #[default]
    One,
    Two,
    Three,
    Four,
}

impl ControllerPort {
    pub const ALL: [Self; 4] = [Self::One, Self::Two, Self::Three, Self::Four];

    pub fn from_index(index: usize) -> Result<Self> {
        Self::ALL
            .get(index)
            .copied()
            .with_context(|| format!("invalid controller port {index}"))
    }

    pub const fn index(self) -> usize {
        self as usize
    }
}

pub(crate) const MOVEMENT_STICK_THRESHOLD: u8 = 30;
pub(crate) const RUN_FLICK_THRESHOLD: i16 = 15;
pub(crate) const RUN_STOP_AFTER_TICKS: u8 = 15;
pub(crate) const WALK_FACING_MARGIN: f32 = 4.;
pub(crate) const RUN_FACING_MARGIN: f32 = 8.;
const MOVEMENT_PLAYBACK_RATE: f32 = 0.5;
// Trading straight-line speed for steering keeps pursuit on the target line faster.
const FREE_RUN_SPEED_SCALE: f32 = 0.75;
const WALK_BLEND_TICKS: u8 = 3;
pub(crate) const RUN_BLEND_TICKS: u8 = 4;
const STOP_BLEND_TICKS: u8 = 8;
const AERIAL_COMBO_LIFT: f32 = 8.;
const NORMAL_LANDING_TICKS: u32 = 16;
pub(crate) const RUN_REVERSE_ANGLE: f32 = 135.;

pub use resonance_content::battle_normal::document::Role as NormalAttack;

/// Mapped buttons for one simulation update, after the user's button mapping.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ButtonInput {
    pub held: bool,
    pub pressed: bool,
    pub released: bool,
}

state_record! {
    #[derive(Debug, Clone, Copy)]
    pub struct ControlInput {
        pub fn neutral(actor: ActorId) -> Self {}
        pub actor: ActorId = actor,
        pub stick: [i8; 2],
        /// Hold to steer on the ground using both stick axes.
        pub free_run: bool,
        /// Fresh horizontal direction edge: left -1, neutral 0, right 1.
        pub horizontal_pressed: i8,
        /// Fresh vertical direction edge: down -1, neutral 0, up 1.
        pub vertical_pressed: i8,
        pub attack: ButtonInput,
        /// The held Tech button still participates in cast delay and finishers.
        pub technique: ButtonInput,
        /// A fresh assignment for this actor, resolved before the simulation step.
        pub assigned_arte: Option<TechniqueId>,
        /// A fresh command issued by this actor to an Auto-controlled teammate.
        pub assigned_assist: Option<(ActorId, TechniqueId)>,
        /// Mapped logical action 4 (Delay Spell), sampled by the caster's
        /// controller slot even when that caster is Auto-controlled.
        pub delay_spell: ButtonInput,
        pub taunt: ButtonInput,
        pub guard: ButtonInput,
        pub target: ButtonInput,
        /// One mapped navigation repeat while the target selector is open: -1/0/1.
        pub target_step: i8,
        /// Horizontal stick edge while choosing the recipient of a support spell.
        pub cast_target_step: i8,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct NormalControl {
    pub action: ActionKey,
    pub continuation: NormalContinuation,
    pub reach: f32,
    pub minimum_reach: f32,
}

impl NormalControl {
    pub fn bind(rule: &resonance_content::battle_rules::Normal, action: ActionKey) -> Self {
        Self {
            action,
            continuation: NormalContinuation {
                directions: rule.continuation.mask(),
                fallback: rule.continuation.fallback,
                buffer_aerial_input: rule.buffer_aerial_input,
            },
            reach: f32::from(rule.reach[0]),
            minimum_reach: f32::from(rule.reach[1]),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NormalContinuation {
    pub directions: u8,
    pub fallback: Option<NormalAttack>,
    pub buffer_aerial_input: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ComboWindow {
    pub opens_at: u32,
    pub retry_at: Option<u32>,
    pub ends_at: u32,
    /// Final updates of the attack timeline that discard new player inputs.
    pub closed_input_ticks: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct ControlMotions {
    pub walk: MotionBinding,
    pub run: MotionBinding,
    pub stop: MotionBinding,
    pub landing: MotionBinding,
}

#[derive(Debug, Clone)]
pub struct ControlDefinition {
    pub normals: [NormalControl; 7],
    pub walk_speed: f32,
    pub run_speed: f32,
    pub turn_ticks: u8,
    pub motions: Option<ControlMotions>,
}

impl ControlDefinition {
    pub(crate) fn approach(&self, [minimum, maximum]: [f32; 2]) -> crate::ApproachParameters {
        crate::ApproachParameters {
            minimum,
            maximum,
            motion: self.motions.map(|m| m.run),
            motion_rate: MOVEMENT_PLAYBACK_RATE,
            speed: self.run_speed,
            turn_ticks: self.turn_ticks,
        }
    }

    pub(crate) fn turn_step(&self) -> f32 {
        180. / f32::from(self.turn_ticks)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Locomotion {
    #[default]
    Idle,
    Walk,
    Run,
    FreeRun,
    Stop,
    Action,
}

impl Locomotion {
    pub(crate) fn moving(self) -> bool {
        self == Self::Walk || self.running()
    }

    pub(crate) fn running(self) -> bool {
        matches!(self, Self::Run | Self::FreeRun)
    }

    fn run_scale(self) -> f32 {
        if self == Self::FreeRun {
            FREE_RUN_SPEED_SCALE
        } else {
            1.
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingTechnique {
    pub action: ActionKey,
    pub target: Option<ActorId>,
    pub issuer: ControllerPort,
    /// The form's approach choice, including an ordinary dive, until descent.
    pub dive_selection: Option<ActionKey>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NormalState {
    Attack(NormalAttack),
    Landing,
}

impl NormalState {
    pub(crate) fn airborne(self) -> bool {
        matches!(self, Self::Attack(attack) if attack.airborne())
    }

    pub(crate) fn continuations(
        self,
        definition: &ControlDefinition,
        jump_combo: bool,
    ) -> NormalContinuation {
        use NormalAttack::*;
        match self {
            Self::Attack(attack) => definition.normals[attack as usize].continuation,
            Self::Landing if jump_combo => NormalContinuation {
                directions: (1 << Neutral as u8)
                    | (1 << Rising as u8)
                    | (1 << Thrust as u8)
                    | (1 << Low as u8),
                fallback: None,
                buffer_aerial_input: false,
            },
            Self::Landing => Default::default(),
        }
    }
}

state_record! {
    #[derive(Debug, Clone)]
    pub(crate) struct Controller {
        pub(crate) fn new(actor: ActorId, target: ActorId) -> Self {}
        combo_input: ControlInput = ControlInput::neutral(actor),
        /// Technique selected from the Tech page, independent of buffered combo input.
        pub(crate) queued_technique: Option<PendingTechnique>,
        pub(crate) attack_target: ActorId = target,
        pub(crate) jump_charge: crate::mobility::JumpCharge,
        last_horizontal: i8,
        pub(crate) horizontal_delta: i16,
        pub(crate) run_ticks: u8,
        pub(crate) guard_hold: u8,
        target_ticks: u16,
        pub(crate) running_left: bool,
        pub(crate) selector_turn_pending: bool,
    }
}

impl Controller {
    pub(crate) fn cancel_action(&mut self) {
        self.run_ticks = 0;
        self.guard_hold = 0;
        if let Some(pending) = &mut self.queued_technique {
            pending.dive_selection = None;
        }
    }

    pub(crate) fn resume_ground_input(&mut self) {
        self.cancel_action();
        self.last_horizontal = 0;
    }
}

impl ControlDefinition {
    pub(crate) fn validate(&self, actions: &crate::ActionDefinitions) -> Result<()> {
        let (walk, run) = (self.walk_speed, self.run_speed);
        (self.turn_ticks != 0 && walk.is_finite() && walk > 0. && run.is_finite() && run >= walk)
            .require("invalid prepared control movement")?;
        for (kind, normal) in NormalAttack::ALL.into_iter().zip(self.normals) {
            let (min, max) = (normal.minimum_reach, normal.reach);
            (normal.continuation.directions & 0x80 == 0).require("invalid normal continuation")?;
            (min.is_finite() && max.is_finite() && min >= 0. && max > min)
                .require("invalid prepared normal selector")?;
            actions
                .get(normal.action)
                .is_some_and(|a| {
                    matches!(a, crate::ActionDefinition::Attack(_))
                        && a.cost() == 0
                        && a.normal_attack() == Some(kind)
                })
                .require("normal selector needs a zero-cost attack of the matching kind")?;
        }
        Ok(())
    }
}

impl Battle {
    pub(crate) fn target_selector_active(&self) -> bool {
        self.target_selector.is_some() || self.command_target.is_some()
    }

    pub(crate) fn admit_target_selector(&mut self) {
        const TARGET_SELECT_HOLD_TICKS: u16 = 10;
        if self.phase() == Combat && !self.is_paused() {
            // The physical sample resets the counter to zero on release.
            self.target_selector = self.actor_ids().find(|&id| {
                let a = &self.actors[id];
                a.available()
                    && a.time_stop == 0
                    && a.control != Auto
                    && self
                        .controller(id)
                        .is_some_and(|c| c.target_ticks >= TARGET_SELECT_HOLD_TICKS)
            });
        }
    }

    /// A fighter owns at most one action. Direct queries need no global sequence scan.
    pub(crate) fn actor_sequence(&self, actor: ActorId) -> Option<&Sequence> {
        self.runtime.get(actor.index())?.task().action()
    }

    pub(crate) fn controller(&self, actor: ActorId) -> Option<&Controller> {
        self.runtime.get(actor.index())?.control.as_ref()
    }
    pub(crate) fn controller_mut(&mut self, actor: ActorId) -> Option<&mut Controller> {
        self.runtime.get_mut(actor.index())?.control.as_mut()
    }
    pub(crate) fn party_member(&self, actor: ActorId) -> bool {
        self.actors
            .get(actor.index())
            .is_some_and(|owner| owner.side == Party)
    }

    /// Start reveals the current mode. Another press before expiry also changes it.
    pub fn show_or_cycle_control_mode(&mut self, actor: ActorId) -> Result<Control> {
        let live = self.actor(actor)?;
        (live.side == Party).require("cannot select enemy control mode")?;
        let next = match live.control {
            Manual => SemiAuto,
            SemiAuto => Auto,
            Auto => Manual,
            Enemy => anyhow::bail!("cannot select enemy control mode"),
        };
        if live.control_label_ticks != 0 {
            self.set_control_mode(actor, next)?;
        }
        let live = &mut self.actors[actor];
        live.control_label_ticks = 60;
        Ok(live.control)
    }

    /// Tech mode edits change only the live actor policy. The controller
    /// state, active sequence, target and RNG remain resident for the next
    /// callback visit.
    pub fn set_control_mode(&mut self, actor: ActorId, mode: Control) -> Result<()> {
        self.validate_control_mode(actor, mode)?;
        self.actors[actor].control = mode;
        Ok(())
    }

    fn validate_control_mode(&self, actor: ActorId, mode: Control) -> Result<()> {
        (mode != Enemy).require("Tech cannot assign enemy control")?;
        let live = self
            .actors
            .get(actor.index())
            .context("invalid Tech control actor")?;
        (live.side == Party).require("Tech actor is not a party member")?;
        (self.phase() == Combat).require("Tech mode edit requires active combat")?;
        self.controller(actor)
            .is_some()
            .require("Tech actor has no live controller")?;
        let setup = self.prepared.actor_setup.get(actor.index());
        (mode != Auto || setup.is_some_and(|s| s.companion.is_some()))
            .require("Tech Auto mode has no prepared companion policy")
    }

    /// Reassign formation slots without moving actor identities or interrupting
    /// their actions. Control modes and formation offsets belong to the slots.
    pub fn reorder_party(&mut self, order: &[ActorId]) -> Result<()> {
        self.command_admission_allowed()
            .require("party reorder requires ordinary combat")?;
        let party = self.actors.iter().filter(|a| a.side == Party);
        let mut slots: Vec<_> = party
            .map(|a| (a.control_slot, a.control, a.movement.steering.home_offset))
            .collect();
        slots.sort_by_key(|&(port, _, _)| port.index());
        ((1..=crate::PARTY_CAPACITY).contains(&order.len()) && order.len() == slots.len())
            .require("party reorder differs from roster")?;
        for (slot, &actor) in order.iter().enumerate() {
            (!order[..slot].contains(&actor)).require("duplicate party reorder actor")?;
            (slots[slot].0.index() == slot).require("invalid party controller slots")?;
            self.validate_control_mode(actor, slots[slot].1)?;
        }
        for (&actor, (port, mode, offset)) in order.iter().zip(slots) {
            let actor = &mut self.actors[actor];
            actor.control = mode;
            actor.control_slot = port;
            actor.movement.steering.home_offset = offset;
        }
        self.remember_idle_home(order[0]);
        if let Some(camera) = &mut self.camera {
            camera.definition.leader = order[0];
        }
        self.unison.reorder_party(order);
        Ok(())
    }

    /// Read physical target-button hold durations without consuming input.
    pub fn target_hold_counts(&self) -> impl Iterator<Item = Option<u16>> + '_ {
        self.runtime
            .iter()
            .map(|state| state.control.as_ref().map(|control| control.target_ticks))
    }

    /// Publish one input per actor and one aggregate per physical port. These
    /// are sampled even when combat is held, before any actor callback.
    pub(crate) fn sample_controls(&mut self, inputs: &[ControlInput]) {
        self.cast_inputs.fill(Default::default());
        for state in &mut self.runtime {
            state.sample = ControlInput::neutral(state.sample.actor);
        }
        for &input in inputs {
            self.runtime[input.actor].sample = input;
            let slot = self.actors[input.actor].control_slot.index();
            let sample = &mut self.cast_inputs[slot];
            // Several actors can retain one physical slot. A filtered Auto
            // callback sample must not erase another sample of that channel.
            sample.attack |= input.attack.pressed;
            sample.attack_held |= input.attack.held;
            sample.up_pressed |= !input.free_run && input.vertical_pressed > 0;
            if input.cast_target_step != 0 {
                sample.support_step = input.cast_target_step;
            }
            sample.technique |= input.technique.held;
            sample.guard |= input.guard.held;
            sample.delay_spell |= input.delay_spell.held;
        }
        for state in &mut self.runtime {
            if let Some(c) = &mut state.control {
                let button = state.sample.target;
                c.target_ticks = match (button.held, button.pressed) {
                    (false, _) => 0,
                    (true, true) => 1,
                    _ => c.target_ticks.saturating_add(1),
                };
            }
        }
    }

    pub(crate) fn validate_controls(&self, inputs: &[ControlInput]) -> Result<()> {
        let mut seen = crate::ActorSet::default();
        for input in inputs {
            let id = input.actor;
            // The prepared input binding survives the combat controller's retirement at results.
            let setup = self.prepared.actor_setup.get(id.index());
            setup
                .is_some_and(|s| s.control.is_some())
                .require("input requires a prepared player controller")?;
            (!seen.contains(id)).require("duplicate battle controller input")?;
            seen.insert(id);
            let edges = [
                input.target_step,
                input.cast_target_step,
                input.horizontal_pressed,
                input.vertical_pressed,
            ];
            edges
                .into_iter()
                .all(|v| (-1..=1).contains(&v))
                .require("invalid battle direction input")?;
        }
        Ok(())
    }

    /// The caller has already checked that this actor has a controller.
    pub(crate) fn controls_for(&self, index: ActorId) -> &ControlDefinition {
        self.prepared.actor_setup[index]
            .control
            .as_deref()
            .expect("prepared controller")
    }

    /// Select commands for an active actor; the actor update owns movement.
    pub(crate) fn control_actor(&mut self, input: ControlInput) -> Result<()> {
        let actor = input.actor;
        // Ordinary escape retains targeting and accepts commands from an active jump.
        let escape_targeting = self.ordinary_escape_ending() && self.actors[actor].side == Party;
        if !escape_targeting
            && self.phase() != Combat
            && self.terminal.result != Some(crate::BattleResult::Victory)
        {
            return Ok(());
        }
        let Some(controller) = self.controller_mut(actor) else {
            return Ok(());
        };
        controller.combo_input = input;
        let target = self.actors[actor].opponent();
        if (!self.actors[target].available() || self.target_excluded(target))
            && !self.recovering_opponent(actor, target)
            && let Some(target) = self.nearest_target(actor, None)
        {
            self.actors[actor].set_target(target);
        }
        let visit = self.ground_visit(actor);
        if self.actors[actor].control == Auto {
            if visit == Some(GroundVisit::Stopping) {
                self.actors[actor].input = InputIntent::default();
            }
            if !escape_targeting
                && let Some(id) = input.assigned_arte
                && let Some(action) = self.assigned_action(actor, id)
            {
                self.with_command_cues(|battle| battle.queue_technique(actor, action))?;
            }
            return Ok(());
        }
        if !escape_targeting && self.try_button_finisher(input)? {
            return Ok(());
        }
        match visit {
            Some(visit) if !escape_targeting => self.sample_ground(visit, input),
            _ if !escape_targeting || self.escape_jump_commands(actor) => {
                self.player_control(input)?
            }
            _ => {}
        }
        if let Some((caster, technique)) = input.assigned_assist {
            self.consume_assist_input(actor, caster, technique)?;
        }
        if input.target.released
            && let Some(target) = self.nearest_target(actor, Some(self.actors[actor].opponent()))
            && self.set_player_target(actor, target, true)
        {
            if self.activity(actor) == Activity::Taunting {
                self.refresh_selector_facing(actor, target);
            } else if visit.is_some() {
                self.actors[actor].input.face_target = true;
            }
        }
        if !escape_targeting
            && let Some(visit) = visit.filter(|visit| visit.accepts(&self.actors[actor]))
        {
            if visit != GroundVisit::Free {
                self.set_task(actor, ActorTask::None);
                let action = self.actors[actor].input.action;
                if !action
                    .is_some_and(|candidate| self.player_ground_attack(actor, candidate.action))
                {
                    self.actors[actor].movement.locomotion = Locomotion::Idle;
                }
            }
            self.execute_ground_command(actor)?;
        }
        Ok(())
    }

    /// Actor actions and casts wait for the same facing rule before advancing.
    pub(crate) fn face_active_action(&mut self, actor: ActorId) -> bool {
        let Some((action, ticks)) = self.runtime[actor]
            .task()
            .action()
            .zip(self.prepared.actor_setup[actor].turn_ticks())
        else {
            return true;
        };

        let owner = &mut self.actors[actor];
        !owner.available()
            || !action.running()
            || owner.movement.turning_disabled
            || owner.side == Party && owner.airborne()
            || face(owner, owner.movement.direction, 180. / f32::from(ticks))
    }

    pub(crate) fn apply_locomotion(&mut self, i: ActorId, motion: Locomotion) {
        use Locomotion::*;
        let speeds = self.prepared.actor_setup[i].control.as_deref().unwrap();
        let control = self.runtime[i].control.as_mut().unwrap();
        let actor = &mut self.actors[i];
        let running_ticks = std::mem::take(&mut control.run_ticks);
        match motion {
            Walk => actor.walk(speeds.walk_speed),
            Run | FreeRun => {
                self.ledger.achievements[i].ran = true;
                if running_ticks == 0 {
                    actor.movement.forward = speeds.walk_speed;
                }
                actor.accelerate(speeds.run_speed * motion.run_scale());
                actor.facing_direction = actor.movement.direction;
                // Only consecutive strides on the target line count toward dash braking.
                control.run_ticks = if actor.movement.locomotion == motion {
                    running_ticks.saturating_add(1)
                } else {
                    1
                };
            }
            Idle => actor.movement.forward = 0.,
            Stop => {}
            Action => unreachable!(),
        }
        self.control_motion(i, motion)
    }

    pub(crate) fn control_motion(&mut self, i: ActorId, motion: Locomotion) {
        use Locomotion::*;
        let previous = std::mem::replace(&mut self.actors[i].movement.locomotion, motion);
        // A release, recovery or Auto takeover can all end a sideways stride.
        if previous == FreeRun && motion == Idle {
            self.refresh_selector_facing(i, self.actors[i].opponent());
        }
        if previous == motion || motion == Idle {
            return;
        }
        let Some(clips) = self.controls_for(i).motions else {
            return;
        };
        let actor = i;
        let rate = MOVEMENT_PLAYBACK_RATE;
        match motion {
            Walk => self.movement_pose(actor, Some(clips.walk), rate, WALK_BLEND_TICKS, true),
            Run | FreeRun => {
                let rate = rate * motion.run_scale();
                if previous.running() {
                    // Both modes use the same clip. Keep the current stride.
                    let owner = &self.actors[actor];
                    self.model_requests
                        .push(crate::ModelRequest::AnimationRate {
                            actor,
                            rate: owner.motion_rate(rate, owner.conditions.effective()),
                        });
                } else {
                    self.movement_pose(actor, Some(clips.run), rate, RUN_BLEND_TICKS, true);
                }
            }
            Stop => {
                let pose = crate::Pose::new(0., rate, false, STOP_BLEND_TICKS);
                self.request_pose(actor, Some(clips.stop), pose);
            }
            Idle | Action => unreachable!(),
        }
    }

    pub(crate) fn update_control_stop(&mut self, id: ActorId, already_stopping: bool) -> bool {
        if self.activity(id) != Activity::Idle
            || self.runtime[id].control.is_none()
            || self.actors[id].movement.locomotion != Locomotion::Stop
        {
            return false;
        }
        if self.actors[id].hit_stop > 0 {
            return true;
        }
        let actor = &mut self.actors[id];
        actor.movement.integrate(&mut actor.position);
        // Entering the stop pose retains this visit's running momentum.
        let stopped = already_stopping && actor.movement.brake(actor.position[1], Activity::Idle);
        let pose_finished = self.models.stop_finished_this_update(id, true);
        if stopped && pose_finished {
            self.actors[id].movement.locomotion = Locomotion::Idle;
            // The completed stop binds idle, then initializes ordinary control
            // on its next visit before accepting another ground command.
            self.defer_idle(id);
            self.request_common(id, crate::CommonPose::Idle);
            self.controller_mut(id).unwrap().resume_ground_input();
        }
        true
    }

    pub(crate) fn sample_ground_stick(&mut self, actor: ActorId, stick: i8) {
        if let Some(control) = &mut self.runtime[actor].control {
            control.horizontal_delta =
                (i16::from(control.last_horizontal) - i16::from(stick)).abs();
            control.last_horizontal = stick;
        }
    }
}

/// Controls and target selection use ordinary battle framing, even during a camera shot.
pub(crate) fn project_screen_x(camera: crate::CameraPose, point: [f32; 3]) -> f32 {
    let forward = distance::normalize(std::array::from_fn(|i| camera.eye[i] - camera.focus[i]));
    let right = distance::normalize([forward[2], 0., -forward[0]]);
    let scalar_dot = |a: [f32; 3], b: [f32; 3]| (a[2] * b[2]) + ((a[0] * b[0]) + (a[1] * b[1]));
    let eye_x = -scalar_dot(camera.eye, right) + scalar_dot(point, right);
    let eye_z = -scalar_dot(camera.eye, forward) + scalar_dot(point, forward);
    let angle = (0.5 * crate::VERTICAL_FOV_DEGREES).to_radians();
    let projection = (1. / angle.tan()) / (4_f32 / 3.);
    320. + (1. / -eye_z) * (eye_x * projection * 320.)
}

pub fn direction_from_heading(heading: f32) -> [f32; 3] {
    let (sin, cos) = heading.to_radians().sin_cos();
    [sin, 0., cos]
}

fn turn_heading(
    heading: f32,
    wanted: f32,
    step: f32,
    running: bool,
    ground_origin: Option<f32>,
) -> (f32, bool) {
    // Wrapping an already-normalized angle discards small differences at a turn boundary.
    let wrap = |angle: f32| {
        if (-180. ..180.).contains(&angle) {
            angle
        } else {
            (angle + 180.).rem_euclid(360.) - 180.
        }
    };
    let difference = wanted - heading;
    // At an exact half-turn, the heading where a ground turn began distinguishes
    // a fighter still finishing the previous step from one already facing away.
    let mut delta = match ground_origin {
        Some(origin) if difference.abs() == 180. => {
            if difference * (wanted - origin) > 0. {
                -difference
            } else {
                difference
            }
        }
        _ => wrap(difference),
    };
    if running && delta > RUN_REVERSE_ANGLE {
        delta -= 360.;
    }
    // Angle wrapping can round the final step just beyond its boundary.
    let ready = step == 0.
        || match ground_origin {
            Some(origin) => {
                delta.abs() < step || delta.abs() == step && delta * (wanted - origin) <= 0.
            }
            None => delta.abs() <= step + 180. * f32::EPSILON,
        };
    let turn = if ready { delta } else { delta.signum() * step };
    (wrap(heading + turn), ready)
}

#[cfg(feature = "test-support")]
impl Battle {
    /// Replay an idle flying enemy's physical stick without party action bindings.
    /// The ordinary actor update still owns movement, hovering, and collision.
    pub fn apply_fixture_enemy_stick(
        &mut self,
        actor: ActorId,
        stick: i8,
        released: bool,
        port: ControllerPort,
    ) -> Result<()> {
        let state = self.actor(actor)?;
        (self.phase() == Combat
            && state.side == crate::Side::Enemy
            && state.available()
            && state.movement.flying
            && self.activity(actor) == Activity::Idle
            && self.runtime[actor].control.is_none()
            && matches!(stick, -127 | 0 | 127)
            && (!released || stick == 0))
            .require("invalid idle flying enemy input")?;
        let definition = self.prepared.actor_setup[actor]
            .enemy_decision
            .as_ref()
            .context("fixture input requires an enemy movement profile")?;
        let speed = self.runtime[actor]
            .enemy_walk_override
            .unwrap_or(definition.walk_speed);
        let turn = 180. / f32::from(definition.turn_ticks);
        let walk_motion = definition.walk_motion;
        let state = &mut self.actors[actor];
        let moving = stick != 0;
        let locomotion = if moving {
            Locomotion::Walk
        } else {
            Locomotion::Idle
        };
        let changed = std::mem::replace(&mut state.movement.locomotion, locomotion) != locomotion;
        state.control = if released { Enemy } else { Manual };
        state.control_slot = port;
        if moving {
            let direction = [f32::from(stick.signum()), 0., 0.];
            state.movement.direction = direction;
            state.walk(speed);
            // Manual flight turns even while its ordinary hover is settling.
            let heading = direction[0].atan2(direction[2]).to_degrees();
            state.heading = turn_heading(state.heading, heading, turn, false, None).0;
        } else {
            state.movement.forward = 0.;
        }
        // An action must blend from the pose reached by physical input.
        if changed {
            if moving {
                self.movement_pose(
                    actor,
                    walk_motion,
                    MOVEMENT_PLAYBACK_RATE,
                    RUN_BLEND_TICKS,
                    true,
                );
            } else {
                self.request_common(actor, crate::CommonPose::Idle);
            }
        }
        Ok(())
    }
}

pub(crate) fn snap_heading(actor: &mut Actor, direction: [f32; 3]) {
    face(actor, direction, 0.);
}

/// Tracking starts a fresh turn. Ground commands retain the heading sampled
/// at the start of locomotion through pursuit and attack selection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turn {
    Tracking,
    Locomotion,
    Pursuit,
    SelectedNormal,
}

pub(crate) fn face(actor: &mut Actor, direction: [f32; 3], step: f32) -> bool {
    Turn::Tracking.toward(actor, direction, step)
}

impl Turn {
    pub(crate) fn toward(self, actor: &mut Actor, direction: [f32; 3], step: f32) -> bool {
        if direction[0].hypot(direction[2]) <= f32::EPSILON {
            return true;
        }
        actor.facing_direction = direction;
        let motion = &mut actor.movement;
        if step != 0. && (motion.turning_disabled || !motion.hover_ready()) {
            return false;
        }
        let origin =
            (self != Self::Tracking).then_some(motion.ground_turn_origin.unwrap_or(actor.heading));
        // Semi-Auto uses this measured bearing on the final turn step.
        let radians = direction[0].atan2(direction[2]);
        let wanted = if self == Self::SelectedNormal && actor.control == SemiAuto {
            radians * 57.295_79
        } else {
            radians.to_degrees()
        };
        let (heading, ready) = turn_heading(
            actor.heading,
            wanted,
            step,
            self == Self::Locomotion,
            origin,
        );
        motion.ground_turn_origin = origin.filter(|_| !ready);
        actor.heading = heading;
        ready
    }
}

pub(crate) fn capsule_gap(actor: &Actor, target: &Actor) -> f32 {
    let gap = distance::planar_gap64(actor.position, target.position)
        - f64::from(actor.body_radius())
        - f64::from(target.body_radius());
    gap.clamp(0., f64::from(f32::MAX)) as f32
}

#[cfg(test)]
mod tests;
