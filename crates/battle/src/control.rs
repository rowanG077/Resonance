//! Player input, action chaining and target selection.
use crate::action_selection::{BufferedAction, InputIntent};
use crate::state::ActorTask;
use crate::{ActionId, Activity, ActorId, Battle, Control, Cue, MotionBinding, PreparedBattle};
use crate::{
    ActionKey, Actor,
    BattlePhase::Combat,
    Control::{Auto, Enemy, Manual, SemiAuto},
    Side::Party,
    TechniqueId,
    action::Sequence,
    distance,
    ground_control::GroundVisit,
};
use anyhow::{Context, Result, ensure};
use std::sync::Arc;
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
const WALK_BLEND_TICKS: u8 = 3;
pub(crate) const RUN_BLEND_TICKS: u8 = 4;
const STOP_BLEND_TICKS: u8 = 8;
const AERIAL_COMBO_LIFT: f32 = 8.;
const NORMAL_LANDING_TICKS: u32 = 16;
const RUN_REVERSE_ANGLE: f32 = 135.;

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
    Stop,
    Action,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingTechnique {
    pub action: ActionKey,
    pub target: Option<ActorId>,
    pub issuer: Option<ControllerPort>,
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
        fn new(actor: ActorId, setup: &mut crate::ActorSetup, target: ActorId) -> Self {}
        combo_input: ControlInput = ControlInput::neutral(actor),
        /// Technique selected from the Tech page, independent of buffered combo input.
        pub(crate) queued_technique: Option<PendingTechnique>,
        /// Live Tech-page policy state. Prepared actions remain immutable; these
        /// flags only affect future autonomous admissions.
        pub(crate) disabled_techniques: std::collections::BTreeSet<ActionKey>
            = std::mem::take(&mut setup.disabled_techniques),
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

    pub fn from_setup(
        actor: ActorId,
        setup: &mut crate::ActorSetup,
        target: ActorId,
    ) -> Option<Self> {
        setup.control.as_ref()?;
        Some(Self::new(actor, setup, target))
    }
}

impl PreparedBattle {
    pub(crate) fn validate_actor_controls(&self) -> Result<()> {
        for (i, setup) in self.resources.actor_setup.iter().enumerate() {
            let Some(control) = &setup.control else {
                ensure!(
                    setup.disabled_techniques.is_empty(),
                    "disabled techniques require a controller"
                );
                continue;
            };
            let valid = |id: &ActorId| id.index() < self.actors.len();
            ensure!(
                i < self.actors.len() && self.targets.get(i).is_some_and(valid),
                "invalid prepared control actor"
            );
            let actor = &self.actors[i];
            ensure!(
                actor.side == Party && matches!(actor.control, Manual | SemiAuto | Auto),
                "normal controls require a party actor"
            );
            ensure!(
                actor.side != self.actors[self.targets[i].index()].side,
                "control target must be an opponent"
            );
            let (walk, run) = (control.walk_speed, control.run_speed);
            ensure!(
                control.turn_ticks != 0
                    && walk.is_finite()
                    && walk > 0.
                    && run.is_finite()
                    && run >= walk,
                "invalid prepared control movement"
            );
            for (kind, normal) in NormalAttack::ALL.into_iter().zip(control.normals) {
                ensure!(
                    normal.continuation.directions & 0x80 == 0,
                    "invalid normal continuation"
                );
                let (min, max) = (normal.minimum_reach, normal.reach);
                ensure!(
                    min.is_finite() && max.is_finite() && min >= 0. && max > min,
                    "invalid prepared normal selector"
                );
                let action = self.resources.actions.get(normal.action);
                ensure!(
                    action.is_some_and(|a| matches!(
                        a.execution,
                        crate::ActionExecution::Attack(_)
                    ) && a.tp_cost == 0
                        && a.normal == Some(kind)),
                    "normal selector needs a zero-cost attack of the matching kind"
                );
            }
            let bound = |key: &ActionKey| setup.techniques.iter().any(|row| row.action == *key);
            ensure!(
                setup.disabled_techniques.iter().all(bound),
                "disabled technique is outside the actor's prepared capacity"
            );
        }
        Ok(())
    }
}

impl Battle {
    pub(crate) fn target_selector_active(&self) -> bool {
        self.target_selector.is_some() || self.command_target.is_some()
    }

    pub(crate) fn admit_target_selector(&mut self, inputs: &[ControlInput]) {
        const TARGET_SELECT_HOLD_TICKS: u16 = 10;
        if self.phase() != Combat || self.is_paused() {
            return;
        }
        let selector = self.actor_ids().find(|&actor| {
            let owner = &self.actors[actor.index()];
            self.controller(actor)
                .is_some_and(|c| c.target_ticks >= TARGET_SELECT_HOLD_TICKS)
                && owner.available()
                && owner.time_stop == 0
                && owner.control != Auto
                && inputs.iter().any(|i| i.actor == actor && i.target.held)
        });
        self.target_selector = selector;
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
        ensure!(live.side == Party, "cannot select enemy control mode");
        let next = match live.control {
            Manual => SemiAuto,
            SemiAuto => Auto,
            Auto => Manual,
            Enemy => anyhow::bail!("cannot select enemy control mode"),
        };
        if live.control_label_ticks != 0 {
            self.set_control_mode(actor, next)?;
        }
        let live = &mut self.actors[actor.index()];
        live.control_label_ticks = 60;
        Ok(live.control)
    }

    /// Tech mode edits change only the live actor policy. The controller
    /// state, active sequence, target and RNG remain resident for the next
    /// callback visit.
    pub fn set_control_mode(&mut self, actor: ActorId, mode: Control) -> Result<()> {
        self.validate_control_mode(actor, mode)?;
        self.actors[actor.index()].control = mode;
        Ok(())
    }

    fn validate_control_mode(&self, actor: ActorId, mode: Control) -> Result<()> {
        ensure!(mode != Enemy, "Tech cannot assign enemy control");
        let i = actor.index();
        let live = self.actors.get(i).context("invalid Tech control actor")?;
        ensure!(live.side == Party, "Tech actor is not a party member");
        ensure!(
            self.phase() == Combat,
            "Tech mode edit requires active combat"
        );
        ensure!(
            self.controller(actor).is_some(),
            "Tech actor has no live controller"
        );
        let setup = self.prepared.actor_setup.get(i);
        ensure!(
            mode != Auto || setup.is_some_and(|s| s.companion.is_some()),
            "Tech Auto mode has no prepared companion policy"
        );
        Ok(())
    }

    /// Reassign formation slots without moving actor identities or interrupting
    /// their actions. Control modes and formation offsets belong to the slots.
    pub fn reorder_party(&mut self, order: &[ActorId]) -> Result<()> {
        ensure!(
            self.command_admission_allowed(),
            "party reorder requires ordinary combat"
        );
        let party = self.actors.iter().filter(|a| a.side == Party);
        let mut slots: Vec<_> = party
            .map(|a| (a.control_slot, a.control, a.movement.steering.home_offset))
            .collect();
        slots.sort_by_key(|&(port, _, _)| port.index());
        ensure!(
            (1..=crate::PARTY_CAPACITY).contains(&order.len()) && order.len() == slots.len(),
            "party reorder differs from roster"
        );
        for (slot, &actor) in order.iter().enumerate() {
            ensure!(
                !order[..slot].contains(&actor),
                "duplicate party reorder actor"
            );
            ensure!(
                slots[slot].0.index() == slot,
                "invalid party controller slots"
            );
            self.validate_control_mode(actor, slots[slot].1)?;
        }
        for (&actor, (port, mode, offset)) in order.iter().zip(slots) {
            let actor = &mut self.actors[actor.index()];
            actor.control = mode;
            actor.control_slot = port;
            actor.movement.steering.home_offset = offset;
        }
        self.remember_idle_home(order[0].index());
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

    /// Sample physical hold duration once per input frame, including paused frames.
    pub(crate) fn sample_target_holds(&mut self, inputs: &[ControlInput]) {
        for (index, state) in self.runtime.iter_mut().enumerate() {
            let Some(control) = &mut state.control else {
                continue;
            };
            let input = inputs.iter().find(|input| input.actor.index() == index);
            control.target_ticks = match input.filter(|input| input.target.held) {
                None => 0,
                Some(input) if input.target.pressed => 1,
                Some(_) => control.target_ticks.saturating_add(1),
            };
        }
    }

    pub(crate) fn validate_controls(&self, inputs: &[ControlInput]) -> Result<()> {
        let mut seen = crate::ActorSet::default();
        for input in inputs {
            let id = input.actor;
            // The prepared input binding survives the combat controller's retirement at results.
            let setup = self.prepared.actor_setup.get(id.index());
            ensure!(
                setup.is_some_and(|s| s.control.is_some()),
                "input requires a prepared player controller"
            );
            ensure!(!seen.contains(id), "duplicate battle controller input");
            seen.insert(id);
            let edges = [
                input.target_step,
                input.cast_target_step,
                input.horizontal_pressed,
                input.vertical_pressed,
            ];
            ensure!(
                edges.into_iter().all(|v| (-1..=1).contains(&v)),
                "invalid battle direction input"
            );
        }
        Ok(())
    }

    /// The caller has already checked that this actor has a controller.
    pub(crate) fn controls_for(&self, index: usize) -> &ControlDefinition {
        self.prepared.actor_setup[index]
            .control
            .as_deref()
            .expect("prepared controller")
    }

    /// Select commands for an active actor; the actor update owns movement.
    pub(crate) fn control_actor(
        &mut self,
        actor: ActorId,
        input: ControlInput,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let index = actor.index();
        // Ordinary escape retains targeting and accepts commands from an active jump.
        let escape_targeting = self.ordinary_escape_ending() && self.actors[index].side == Party;
        if !escape_targeting
            && self.phase() != Combat
            && self.terminal.result != Some(crate::BattleResult::Victory)
        {
            return Ok(());
        }
        if self.runtime[index].control.is_none() {
            return Ok(());
        }

        let target = self.runtime[index].target;
        if (!self.actors[target.index()].available() || self.target_excluded(target))
            && !self.recovering_opponent(actor, target)
            && let Some(target) = self.nearest_target(actor, None)
        {
            self.runtime[index].set_target(target);
        }
        self.runtime[index].control.as_mut().unwrap().combo_input = input;
        let visit = self.ground_visit(actor);
        if self.actors[index].control == Auto {
            if visit == Some(GroundVisit::Stopping) {
                self.actors[index].input = InputIntent::default();
            }
            if !escape_targeting
                && let Some(id) = input.assigned_arte
                && let Some(action) = self.assigned_action(actor, id)
            {
                self.with_command_cues(cues, |battle| battle.queue_technique(actor, action))?;
            }
            return Ok(());
        }
        if !escape_targeting && self.try_button_finisher(input, cues)? {
            return Ok(());
        }
        if escape_targeting {
            if self.escape_jump_commands(actor) {
                self.player_control(input, cues)?;
            }
        } else if let Some(visit) = visit {
            self.sample_ground(visit, input, cues);
        } else {
            // Jump and Guard are the only other tasks that sample player commands.
            self.player_control(input, cues)?;
        }
        if let Some((caster, technique)) = input.assigned_assist {
            self.consume_assist_input(actor, caster, technique, cues)?;
        }
        if input.target.released
            && let Some(target) = self.nearest_target(actor, Some(self.runtime[index].target))
            && let Some(changed) = self.set_player_target(actor, target, true)
        {
            cues.push(changed);
            if self.activity(actor) == Activity::Taunting {
                self.refresh_selector_facing(actor, target);
            } else if visit.is_some() {
                self.actors[index].input.face_target = true;
            }
        }
        if !escape_targeting
            && let Some(visit) = visit.filter(|visit| visit.accepts(&self.actors[index]))
        {
            if visit != GroundVisit::Free {
                self.set_task(index, ActorTask::None);
                let action = self.actors[index].input.action;
                if !action
                    .is_some_and(|candidate| self.player_ground_attack(actor, candidate.action))
                {
                    self.actors[index].movement.locomotion = Locomotion::Idle;
                }
            }
            self.execute_ground_command(actor, cues)?;
        }
        Ok(())
    }

    /// Actor actions and casts wait for the same facing rule before advancing.
    pub(crate) fn face_active_action(&mut self, actor: ActorId) -> bool {
        let i = actor.index();
        let Some((_, action)) = self.runtime[i].task().action() else {
            return true;
        };
        let Some(ticks) = self.prepared.actor_setup[i].turn_ticks() else {
            return true;
        };
        let owner = &mut self.actors[i];
        !owner.available()
            || !action.running()
            || owner.movement.turning_disabled
            || owner.side == Party && owner.airborne()
            || face(owner, owner.movement.direction, 180. / f32::from(ticks))
    }

    pub(crate) fn apply_locomotion(&mut self, i: usize, motion: Locomotion) {
        use Locomotion::*;
        let speeds = self.prepared.actor_setup[i].control.as_deref().unwrap();
        let control = self.runtime[i].control.as_mut().unwrap();
        let actor = &mut self.actors[i];
        let running_ticks = std::mem::take(&mut control.run_ticks);
        match motion {
            Walk => actor.walk(speeds.walk_speed),
            Run => {
                self.ledger.achievements[i].ran = true;
                if running_ticks == 0 {
                    actor.movement.forward = speeds.walk_speed;
                }
                actor.accelerate(speeds.run_speed);
                actor.facing_direction = actor.movement.direction;
                control.run_ticks = running_ticks.saturating_add(1);
            }
            Idle => actor.movement.forward = 0.,
            Stop => {}
            Action => unreachable!(),
        }
        self.control_motion(i, motion)
    }

    pub(crate) fn control_motion(&mut self, i: usize, motion: Locomotion) {
        use Locomotion::*;
        let previous = std::mem::replace(&mut self.actors[i].movement.locomotion, motion);
        if previous == motion || motion == Idle {
            return;
        }
        let Some(clips) = self.controls_for(i).motions else {
            return;
        };
        let actor = ActorId(i as u8);
        let rate = MOVEMENT_PLAYBACK_RATE;
        match motion {
            Walk => self.movement_pose(actor, Some(clips.walk), rate, WALK_BLEND_TICKS, true),
            Run => self.movement_pose(actor, Some(clips.run), rate, RUN_BLEND_TICKS, true),
            Stop => {
                let pose = crate::Pose {
                    rate,
                    blend: STOP_BLEND_TICKS,
                    ..Default::default()
                };
                self.request_pose(actor, Some(clips.stop), pose);
            }
            Idle | Action => unreachable!(),
        }
    }

    pub(crate) fn update_control_stop(&mut self, index: usize, already_stopping: bool) -> bool {
        if self.activity(ActorId(index as u8)) != Activity::Idle
            || self.runtime[index].control.is_none()
            || self.actors[index].movement.locomotion != Locomotion::Stop
        {
            return false;
        }
        if self.actors[index].hit_stop > 0 {
            return true;
        }
        let actor = &mut self.actors[index];
        actor.movement.integrate(&mut actor.position);
        // Entering the stop pose retains this visit's running momentum.
        let stopped = already_stopping && actor.movement.brake(actor.position[1], Activity::Idle);
        let pose_finished = self.stop_finished(ActorId(index as u8), true);
        if stopped && pose_finished {
            self.actors[index].movement.locomotion = Locomotion::Idle;
            // The completed stop binds idle, then initializes ordinary control
            // on its next visit before accepting another ground command.
            self.defer_idle(index);
            let id = ActorId(index as u8);
            self.request_common(id, crate::CommonPose::Idle);
            self.controller_mut(id).unwrap().resume_ground_input();
        }
        true
    }

    pub(crate) fn sample_ground_stick(&mut self, index: usize, stick: i8) {
        if let Some(control) = &mut self.runtime[index].control {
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
        let index = actor.index();
        let state = self.actor(actor)?;
        ensure!(
            self.phase() == Combat
                && state.side == crate::Side::Enemy
                && state.available()
                && state.movement.flying
                && self.activity(actor) == Activity::Idle
                && self.runtime[index].control.is_none()
                && matches!(stick, -127 | 0 | 127)
                && (!released || stick == 0),
            "invalid idle flying enemy input"
        );
        let definition = self.prepared.actor_setup[index]
            .enemy_decision
            .as_ref()
            .context("fixture input requires an enemy movement profile")?;
        let speed = self.runtime[index]
            .enemy_walk_override
            .unwrap_or(definition.walk_speed);
        let turn = 180. / f32::from(definition.turn_ticks);
        let walk_motion = definition.walk_motion;
        let state = &mut self.actors[index];
        let locomotion = if stick == 0 {
            Locomotion::Idle
        } else {
            Locomotion::Walk
        };
        let changed = state.movement.locomotion != locomotion;
        state.movement.locomotion = locomotion;
        state.control = if released { Enemy } else { Manual };
        state.control_slot = port;
        state.movement.forward = if stick == 0 {
            0.
        } else {
            state.walk_speed(speed, state.body.scale, state.conditions.effective())
        };
        if stick != 0 {
            let direction = [f32::from(stick.signum()), 0., 0.];
            state.movement.direction = direction;
            state.facing_direction = direction;
            // Manual flight turns even while its ordinary hover is settling.
            let heading = direction[0].atan2(direction[2]).to_degrees();
            state.heading = turn_heading(state.heading, heading, turn, false, None).0;
        }
        // Physical enemy input also selects its ordinary movement pose. Without
        // these transitions an action blends from an uninterrupted idle clock,
        // even though the fixture actually walked and returned to idle first.
        if changed {
            if locomotion == Locomotion::Walk {
                let rate = state.motion_rate(MOVEMENT_PLAYBACK_RATE, state.conditions.effective());
                self.request_pose(
                    actor,
                    walk_motion,
                    crate::Pose {
                        rate,
                        repeat: true,
                        blend: 4,
                        ..Default::default()
                    },
                );
            } else {
                self.model_requests.push(crate::ModelRequest::Common {
                    actor,
                    pose: crate::CommonPose::Idle,
                });
            }
        }
        Ok(())
    }
}

pub(crate) fn snap_heading(actor: &mut Actor, direction: [f32; 3]) {
    face(actor, direction, 0.);
}

/// Advance rendered heading toward desired facing without changing movement direction.
pub(crate) fn face(actor: &mut Actor, direction: [f32; 3], step: f32) -> bool {
    face_toward(actor, direction, step, false, None, None)
}

/// Ground movement and its selected normal share the turn already in progress.
pub(crate) fn face_ground(
    actor: &mut Actor,
    direction: [f32; 3],
    step: f32,
    locomotion: bool,
) -> bool {
    let origin = actor.movement.ground_turn_origin.unwrap_or(actor.heading);
    face_toward(actor, direction, step, locomotion, Some(origin), None)
}

pub(crate) fn face_selected_normal(actor: &mut Actor, direction: [f32; 3], step: f32) -> bool {
    if actor.control != SemiAuto {
        return face_ground(actor, direction, step, false);
    }
    // A selected normal can start one update earlier or later when its target
    // lies on the final turn step. Use the measured ground attack bearing.
    const DEGREES_PER_RADIAN: f32 = 57.295_79;
    let goal = direction[0].atan2(direction[2]) * DEGREES_PER_RADIAN;
    let origin = actor.movement.ground_turn_origin.unwrap_or(actor.heading);
    face_toward(actor, direction, step, false, Some(origin), Some(goal))
}

fn face_toward(
    actor: &mut Actor,
    direction: [f32; 3],
    step: f32,
    running: bool,
    ground_origin: Option<f32>,
    goal: Option<f32>,
) -> bool {
    if direction[0].hypot(direction[2]) <= f32::EPSILON {
        return true;
    }
    actor.facing_direction = direction;
    if step != 0. && (actor.movement.turning_disabled || !actor.movement.hover_ready()) {
        return false;
    }
    let wanted = goal.unwrap_or_else(|| direction[0].atan2(direction[2]).to_degrees());
    let (heading, ready) = turn_heading(actor.heading, wanted, step, running, ground_origin);
    actor.movement.ground_turn_origin = ground_origin.filter(|_| !ready);
    actor.heading = heading;
    ready
}

pub(crate) fn capsule_gap(actor: &Actor, target: &Actor) -> f32 {
    let gap = distance::planar_gap64(actor.position, target.position)
        - f64::from(actor.body_radius())
        - f64::from(target.body_radius());
    gap.clamp(0., f64::from(f32::MAX)) as f32
}

#[cfg(test)]
mod tests;
