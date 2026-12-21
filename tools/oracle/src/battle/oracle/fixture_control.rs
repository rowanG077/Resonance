//! Replay the ready boundary, noncombat entry and recorded controller changes.
use super::{Binding, Case, Observation, Trace, Witness, random_inputs::Pin, secondary_body};
use crate::battle::prelude::*;
use anyhow::{Context as ContextExt, Result};
use resonance_battle::{
    ActorId, AmbientEffect, Battle, BattleClock, BattleFrame, BattleInput, ButtonInput, CameraPose,
    Control, ControlInput, ControllerPort, Effects, FixtureMotion, ModelRequest, MotionBinding,
    Pose, WeaponSlot,
};
use resonance_content::battle_profile::RecurringEffect;
use serde::Deserialize;
use serde_json::Value;

/// Reconstruct the camera and body poses at the idle boundary. The first
/// sampled body frame may already include one presentation update while
/// effects still need the complete noncombat interval.
pub(super) struct Entry<'a> {
    setup: &'a Value,
    pub initial: bool,
    pub ready: u32,
    pub updates: u32,
    pub visits: BTreeMap<u32, Visit>,
    pub ambient: Option<AmbientClock>,
    emitters: Vec<Emitter>,
    presentation: u32,
    request: u32,
    deploy: bool,
    conditions: Vec<ConditionVisit>,
}

#[derive(Deserialize)]
struct ConditionVisit {
    actor: usize,
    position: [f32; 3],
}

#[derive(Deserialize)]
pub(super) struct AmbientClock {
    pub bank: String,
    pub program: u16,
    pub interval: u16,
    counter: u16,
    pub elapsed_updates: u16,
}

impl<'a> Entry<'a> {
    pub fn admit(source: &'a Trace, request: u32, frozen: u32, max_updates: u32) -> Result<Self> {
        let setup = &source.setup;
        let initial = initial_effect_entry(setup)?;
        let ready: u32 = setup["initial_battle"].read("combat_tick")?;
        let presentation = setup["initial_battle"].read("presentation_tick")?;
        let combat: u32 = source.frames[0].read("combat_tick")?;
        let onset: u32 = source.frames[0].read("presentation_tick")?;
        (combat.checked_sub(ready) == Some(request))
            .require("source admission delay disagrees with its observed clocks")?;
        let updates = onset
            .checked_sub(presentation)
            .and_then(|n| n.checked_sub(request))
            .and_then(|n| n.checked_sub(frozen))
            .context("source presentation clock precedes its qualified combat/menu clocks")?;
        (updates <= max_updates && (updates == 0 || ready == 0))
            .require("source non-combat prelude is not an observed entry interval")?;
        let ambient: Option<AmbientClock> = setup.optional("ready_ambient_effect")?;
        if let Some(clock) = &ambient {
            let at = u32::from(clock.elapsed_updates);
            (clock.interval > 0
                && clock.counter < clock.interval
                && clock.elapsed_updates % clock.interval == clock.counter
                && at <= presentation
                && (ready != 0 || presentation == at))
                .require("source ambient phase differs from the observed ready clock")?;
        }
        let deployed: Option<bool> = setup.optional("defense_deployed")?;
        (deployed != Some(true)).require("fixture deployment must begin from its initial phase")?;
        Ok(Self {
            setup,
            initial,
            ready,
            presentation,
            request,
            updates,
            ambient,
            deploy: deployed.is_some(),
            visits: schedule(setup, presentation, updates)?,
            emitters: Emitter::admit(setup, ready == 0, initial.then_some(presentation))?,
            conditions: setup.list("ready_condition_visits")?,
        })
    }

    pub fn replay(&self) -> bool {
        !self.emitters.is_empty() || self.ambient.is_some() || !self.visits.is_empty()
    }

    pub fn restore(
        &self,
        core: &mut Battle,
        frame: &mut BattleFrame,
        trace: &mut Trace,
        secondary: &[secondary_body::Binding],
        recipient: Option<&RecipientInput>,
    ) -> Result<Vec<ModelRequest>> {
        let setup = self.setup;
        let mut sampled = Vec::new();
        if let Some(camera) = setup.get("ready_camera") {
            (camera.read::<f32>("fov_degrees")? == resonance_battle::VERTICAL_FOV_DEGREES)
                .require("recorded camera lens differs from the prepared battle")?;
            frame.camera = Some(core.restore_fixture_camera(
                CameraPose {
                    eye: camera.read("eye")?,
                    focus: camera.read("focus")?,
                    pitch: camera.read("pitch")?,
                    yaw: camera.read("yaw")?,
                    radius: camera.read("radius")?,
                },
                camera.read("pending_radius")?,
                camera.read("target_settle_remaining")?,
            )?);
        }
        let replay = self.replay();
        let initial_actors = setup["initial_battle"].rows("actors")?;
        let poses = setup.rows("ready_models")?;
        (poses.len() == frame.actors.len()).require("source ready pose count differs")?;
        for (index, pose) in poses.iter().enumerate() {
            (pose.read::<usize>("actor")? == index).require("source ready pose order differs")?;
            // A saved model can already have sampled part of its first
            // observed visit. Keep that phase separate from scene time.
            let elapsed: u32 = pose.optional("entry_updates")?.unwrap_or(self.updates);
            let secondary = secondary_body::ready(secondary, index);
            (elapsed <= self.updates
                && (elapsed == self.updates
                    || secondary.is_none() && (!replay || self.updates - elapsed == 1)))
                .require("source ready model phase exceeds the observed entry visits")?;
            let actor = ActorId::from_index(index)?;
            if recipient.is_some_and(|input| input.actor == index && input.mode.directed()) {
                let source_slot: u64 = setup["source_actor_map"][index].read("source_slot")?;
                let observed = select!(initial_actors, slot = source_slot)
                    .next()
                    .context("missing recipient")?;
                let chosen = select!(initial_actors, address = observed["target"])
                    .next()
                    .context("recipient target was not observed")?;
                let target = setup
                    .rows("source_actor_map")?
                    .iter()
                    .position(|actor| actor["source_slot"] == chosen["slot"])
                    .context("unmapped recipient target")?;
                core.restore_fixture_target(actor, ActorId::from_index(target)?)?;
            }
            let source = &setup["actors"][index];
            let observed = &mut trace.setup["actors"][index];
            core.restore_fixture_motion(actor, source.read("motion")?)?;
            frame.actors[actor].state = core.actors()[actor].clone();
            observed["motion"] = json!(FixtureMotion::observe(&core.actors()[actor]));
            if let Some(speed) = source.optional("movement_speed")? {
                core.restore_fixture_forward_speed(actor, speed)?;
                observed["movement_speed"] = json!(core.actors()[actor].movement.forward);
            }
            let ready_pose = [
                play(core, actor, pose.read("clip")?, pose_sample(pose, 0)?)?,
                ModelRequest::FixtureClock {
                    actor,
                    loop_start: pose.read("loop_start")?,
                    secondary,
                    defeated_hidden: pose.optional("defeated_hidden")?.unwrap_or(false),
                    elapsed_updates: if replay { 0 } else { elapsed },
                },
            ];
            if replay && elapsed < self.updates {
                sampled.extend_from_slice(&ready_pose);
            }
            frame.model_requests.extend(ready_pose);
        }
        if self.deploy {
            core.restore_fixture_defense_deployment()?;
        }
        Ok(sampled)
    }

    /// The condition visit uses the original placement and preceding effect
    /// tick. Restore the actor to its ready position after observing the step.
    pub fn conditions(
        &self,
        core: &mut Battle,
        frame: &mut BattleFrame,
        effects: &mut Effects,
        completed: bool,
    ) -> Result<()> {
        (self.conditions.is_empty() || (!self.replay() && !self.initial && self.updates == 0))
            .require("completed ready condition visit overlaps an entry replay")?;
        for visit in &self.conditions {
            let actor = ActorId::from_index(visit.actor)?;
            let observed = self.setup["actors"]
                .get(visit.actor)
                .context("completed ready condition actor is absent")?;
            let tick: u16 = observed.read("effect_clock")?;
            let position = if completed {
                (effects.actor_effect_ticks()[visit.actor] == tick)
                    .require("completed ready condition visit did not advance its saved clock")?;
                observed.read("position")?
            } else {
                visit
                    .position
                    .iter()
                    .all(|v| v.is_finite())
                    .require("invalid ready placement")?;
                core.restore_fixture_overlimit(actor, observed.read("overlimit_remaining")?)?;
                effects.restore_fixture_actor_clock(
                    actor,
                    tick.checked_sub(1)
                        .context("completed ready condition clock is zero")?,
                )?;
                visit.position
            };
            core.restore_fixture_placement(actor, position, None)?;
            frame.actors[actor].state = core.actors()[actor].clone();
        }
        Ok(())
    }

    pub fn advance(
        &self,
        core: &mut Battle,
        frame: &mut BattleFrame,
        effects: &mut Effects,
        mut sampled: Vec<ModelRequest>,
        ambient: Option<AmbientEffect>,
        mut births: impl FnMut(&Effects),
    ) -> Result<()> {
        // Initial entry uses the ordinary newly initialized emitter clocks.
        if !self.initial {
            for emitter in &self.emitters {
                emitter.restore(effects, frame, self.updates + self.request)?;
            }
        }
        let update = frame.update;
        let cues = std::mem::take(&mut frame.cues);
        if let Some(clock) = &self.ambient {
            effects.restore_fixture_ambient_phase(
                ambient.context("missing prepared ambient clock")?,
                clock.elapsed_updates,
                frame,
            )?;
        }
        let active = std::mem::take(&mut frame.combat_active);
        // Replay an already sampled first visit on effects alone.
        let first = u32::from(!(self.initial && self.presentation == 1));
        for elapsed in first..=self.updates {
            if elapsed > 0 {
                frame.update = frame
                    .update
                    .checked_add(1)
                    .context("entry update overflow")?;
                frame.model_requests.append(&mut sampled);
                if let Some(visit) = self.visits.get(&elapsed) {
                    visit.apply(core, frame)?;
                }
                if self.deploy {
                    core.advance_fixture_defense_deployment(frame)?;
                }
                core.advance_models(frame, BattleClock::Running, false)?;
            }
            effects.advance(frame, false)?;
            if self.initial {
                births(effects);
            }
        }
        frame.combat_active = active;
        frame.update = update;
        frame.cues = cues;
        Ok(())
    }
}

/// A visit applies placements before changing poses, independent of how
/// the two ordered streams are interleaved by the capture.
#[derive(Default)]
pub(super) struct Visit {
    placements: Vec<(usize, [f32; 3], Option<f32>)>,
    poses: Vec<(usize, u16, Pose)>,
}

pub(super) fn schedule(setup: &Value, ready: u32, updates: u32) -> Result<BTreeMap<u32, Visit>> {
    let mut schedule = BTreeMap::<u32, Visit>::new();
    for stream in ["entry_placements", "entry_model_transitions"] {
        let mut previous = None;
        for row in setup.optional_rows(stream)? {
            let at: u32 = row.read("after_updates")?;
            let actor: usize = row.read("actor")?;
            ((1..=updates).contains(&at) && previous.is_none_or(|key| key < (at, actor)))
                .require_with(|| format!("{stream} outside the noncombat prelude or unordered"))?;
            previous = Some((at, actor));
            let visit = schedule.entry(at).or_default();
            if stream == "entry_placements" {
                let position = row.read("position")?;
                let heading: Option<f32> = row.optional("heading")?.flatten();
                if let Some(heading) = heading {
                    let samples = setup.rows("entry_placement_observations")?;
                    let samples = select!(samples, presentation_tick = ready + at, actor);
                    (heading.is_finite()
                        && samples
                            .filter(|sample| {
                                observes!(
                                    sample,
                                    position = json!(position),
                                    heading = json!(heading)
                                )
                            })
                            .only()
                            .is_some())
                    .require("source entry heading differs from its observed boundary")?;
                }
                visit.placements.push((actor, position, heading));
            } else {
                visit.poses.push((
                    actor,
                    row.read("clip")?,
                    Pose {
                        end: Some(row.read("end")?),
                        loop_start: row.read("loop_start")?,
                        ..pose_sample(row, row.read("blend")?)?
                    },
                ));
            }
        }
    }
    Ok(schedule)
}

impl Visit {
    pub fn plays(&self, actor: usize, clip: u16) -> bool {
        self.poses
            .iter()
            .any(|&(id, motion, _)| id == actor && motion == clip)
    }

    pub fn apply(&self, core: &mut Battle, frame: &mut BattleFrame) -> Result<()> {
        for &(index, position, heading) in &self.placements {
            core.restore_fixture_placement(ActorId::from_index(index)?, position, heading)?;
            frame.actors[index].state = core.actors()[index].clone();
        }
        for &(index, clip, pose) in &self.poses {
            frame
                .model_requests
                .push(play(core, ActorId::from_index(index)?, clip, pose)?);
        }
        Ok(())
    }
}

fn pose_sample(row: &Value, blend: u8) -> Result<Pose> {
    Ok(Pose::new(
        row.read("frame")?,
        row.read("rate")?,
        row.read("repeat")?,
        blend,
    ))
}

fn play(core: &Battle, actor: ActorId, clip: u16, pose: Pose) -> Result<ModelRequest> {
    let body = core
        .models()
        .and_then(|models| models.definition(actor))
        .context("source pose has no prepared body")?;
    Ok(ModelRequest::Play {
        actor,
        motion: MotionBinding {
            model: body.resource,
            clip,
        },
        pose,
    })
}

/// Reconstruct effects from the first initialized source visit.
fn initial_effect_entry(setup: &Value) -> Result<bool> {
    let births = setup.get("ready_particle_births");
    let Some(lists) = setup
        .get("ready_effect_lists")
        .or_else(|| births.and_then(|_| setup.get("observed_ready_effect_lists")))
    else {
        return Ok(false);
    };
    let battle = &setup["initial_battle"];
    let completed: u16 = battle.read("presentation_tick")?;
    (completed <= 1 && battle.read::<u32>("combat_tick")? == 0)
        .require("effect entry must be an initial visit")?;
    let births = if completed == 1 {
        let births = births
            .and_then(Value::as_array)
            .context("first effect visit lacks observed births")?;
        (births.iter().all(|birth| birth["age"] == 1)
            && setup.get("ready_ambient_effect").is_none()
            && ["ready_attachment_effects", "ready_idle_effects"]
                .iter()
                .all(|key| setup[*key].as_array().is_some_and(Vec::is_empty)))
        .require("first effect visit is not a complete body-emitter observation")?;
        births.as_slice()
    } else {
        &[]
    };
    let pool: u32 = battle.read("pool")?;
    let lists = lists.as_array().context("invalid ready effect lists")?;
    (lists.len() == 4).require("pristine effect lists are incomplete")?;
    for (list, (kind, offset)) in lists.iter().zip([
        ("projectile", 0x75c40),
        ("program", 0x75ec8),
        ("particle", 0x763d8),
        ("alternate", 0x76660),
    ]) {
        let sentinel = pool
            .checked_add(offset)
            .context("effect list address overflow")?;
        let (first, last) = match (kind, births.first(), births.last()) {
            ("program", Some(birth), _) => {
                let parent: u32 = birth.read("parent")?;
                births
                    .iter()
                    .all(|birth| birth["parent"] == parent)
                    .require("first effect visit has multiple programs")?;
                let program = parent.checked_sub(0x28).context("invalid effect parent")?;
                (program, program)
            }
            ("particle", Some(first), Some(last)) => {
                (first.read("address")?, last.read("address")?)
            }
            _ => (sentinel, sentinel),
        };
        ([sentinel, first, last]
            .iter()
            .all(|address| (0x80000000..0x81800000).contains(address))
            && list["kind"] == kind
            && list.read::<u32>("sentinel")? == sentinel
            && list.read::<u32>("next")? == first
            && list.read::<u32>("previous")? == last)
            .require("initial source effect list differs from its observed births")?;
    }
    let actors = setup.rows("source_actor_map")?;
    let poses = setup.rows("ready_models")?;
    let models = setup.rows("ready_model_observations")?;
    (models.len() == actors.len() && poses.len() == actors.len())
        .require("pristine model observations are incomplete")?;
    for (index, model) in models.iter().enumerate() {
        (model.read::<usize>("actor")? == index
            && model["source_slot"] == actors[index]["source_slot"]
            && model.read::<u32>("child")? == 0
            && (0x80000000..0x81800000).contains(&model.read::<u32>("controller")?)
            && (0x80000000..0x81800000).contains(&model.read::<u32>("resource")?)
            && model["frame"] == poses[index]["frame"])
            .require("pristine source model is not bound at its observed frame")?;
    }
    Ok(true)
}

/// Attachment slots are byte indices. Passive and idle clocks carry full
/// program IDs. They share the same restoration path after binding the slot.
struct Emitter {
    actor: usize,
    slot: Option<WeaponSlot>,
    effect: RecurringEffect,
    counter: u16,
    idle: bool,
}

impl Emitter {
    fn admit(setup: &Value, initial: bool, completed: Option<u32>) -> Result<Vec<Self>> {
        let mut clocks = Vec::new();
        for field in [
            "ready_attachment_effects",
            "ready_passive_effects",
            "ready_idle_effects",
        ] {
            let rows = if completed.is_some() {
                setup.rows(field)?
            } else {
                setup.optional_rows(field)?
            };
            for row in rows {
                let counter = row.read("counter")?;
                completed
                    .is_none_or(|tick| tick == u32::from(counter))
                    .require("effect entry clock has advanced beyond its observed visits")?;
                let slot = (field == "ready_attachment_effects")
                    .then(|| row.read("slot").map(WeaponSlot))
                    .transpose()?;
                clocks.push(Self {
                    actor: row.read("actor")?,
                    slot,
                    effect: RecurringEffect {
                        program: match slot {
                            Some(slot) => u16::from(slot.0),
                            None => row.read("program")?,
                        },
                        interval: row.read("interval")?,
                    },
                    counter,
                    idle: field == "ready_idle_effects" && initial,
                });
            }
        }
        Ok(clocks)
    }

    pub fn restore(
        &self,
        effects: &mut resonance_battle::Effects,
        frame: &BattleFrame,
        delay: u32,
    ) -> Result<()> {
        let actor = ActorId::from_index(self.actor)?;
        let resource = self
            .slot
            .map(|slot| {
                frame
                    .weapons
                    .iter()
                    .find(|weapon| weapon.owner == actor && weapon.slot == Some(slot))
                    .map(|weapon| weapon.resource)
                    .context("observed carried clock has no prepared weapon")
            })
            .transpose()?;
        effects.restore_fixture_passive_phase(
            actor,
            resource,
            self.effect,
            self.counter,
            delay,
            self.idle,
        )
    }
}

/// The capture stores two polls per combat update. Technique presses begin
/// at the request. Guard and jump leads end there. Their release update must
/// still be observable even when the actor has already stopped holding.
#[derive(Clone, Copy)]
pub(super) struct Window {
    pub start: u32,
    pub end: u32,
}

impl Window {
    pub fn admit(input: &Value, delay: u32, column: &str, lead: bool) -> Result<Self> {
        let polls: u32 = input.read(column)?;
        let held = polls / 2;
        let request: u32 = input.read("request_after_updates")?;
        (polls > 0
            && polls.is_multiple_of(2)
            && request <= delay
            && request > if lead { held } else { 0 })
        .require_with(|| format!("source {column} input is outside its admission interval"))?;
        let start = if lead { request - held } else { request };
        let end = start.checked_add(held).context("input interval overflow")?;
        Ok(Self { start, end })
    }

    pub fn jump(input: &Value, delay: u32) -> Result<Self> {
        let lead = Self::admit(input, delay, "aerial_lead_polls", true)?;
        let up: u32 = input.read("aerial_up_polls")?;
        (up > 0 && up.is_multiple_of(2) && up / 2 < lead.end - lead.start)
            .require("source jump lead is not a complete input interval")?;
        Ok(Self {
            start: lead.start,
            end: lead.start + up / 2,
        })
    }

    pub fn button(self, elapsed: u32, repeat: Option<u32>) -> ButtonInput {
        let active = (self.start..self.end).contains(&elapsed);
        let phase = repeat.map(|period| elapsed.saturating_sub(self.start) % period);
        ButtonInput {
            held: active && phase.is_none_or(|tick| tick == 0),
            pressed: active && (phase == Some(0) || elapsed == self.start),
            released: elapsed == self.end || active && phase == Some(1),
        }
    }

    pub fn stick(self, elapsed: u32, control: &mut ControlInput, stick: [i8; 2]) {
        if (self.start..self.end).contains(&elapsed) {
            control.stick = stick;
            control.vertical_pressed = if elapsed == self.start {
                stick[1].signum()
            } else {
                0
            };
        }
    }

    pub fn guard(self, owner: ActorId, elapsed: u32) -> ControlInput {
        let mut control = ControlInput::neutral(owner);
        control.guard.held = true;
        control.guard.pressed = elapsed == self.start;
        if elapsed == self.end {
            control.stick = [0, -127];
            control.vertical_pressed = -1;
        }
        control
    }
}

#[derive(Deserialize)]
struct StickInterval {
    press_after_updates: u32,
    release_after_updates: u32,
    stick: [i8; 2],
}

#[derive(Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mode {
    None,
    Normal,
    Special,
    Attack,
    Stick,
}

impl Mode {
    pub fn directed(self) -> bool {
        matches!(self, Self::Attack | Self::Stick)
    }

    fn guarding(self) -> bool {
        matches!(self, Self::Normal | Self::Special)
    }

    pub fn permits(self, guard: &Value) -> bool {
        guard.is_null()
            || match guard.as_str() {
                Some("normal" | "broken") => self.guarding(),
                Some("special") => self == Self::Special,
                _ => false,
            }
    }
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Controller {
    Recipient,
    Owner,
}

#[derive(Deserialize)]
pub(super) struct RecipientInput {
    pub(super) actor: usize,
    controller: Option<Controller>,
    pub(super) mode: Mode,
    pub(super) port: u8,
    press_after_updates: Option<u32>,
    down_after_updates: Option<u32>,
    release_after_updates: u32,
    stick: Option<[i8; 2]>,
    repeat_every_updates: Option<u32>,
    #[serde(default)]
    stick_intervals: Vec<StickInterval>,
}

impl RecipientInput {
    pub(super) fn admit(case: &Case, setup: &Value) -> Result<Option<Self>> {
        let Some(input) = setup.optional::<Self>("recipient_input")? else {
            return Ok(None);
        };
        let release = input.release_after_updates;
        let mode = input.mode;
        (matches!(case.binding, Binding::Enemy { .. })
            && setup["target"] == 0
            && input.port == 0
            && release > 0
            && setup["recipient_input"]["mode"].is_string()
            && (setup["recipient_input"]
                .get("controller")
                .is_none_or(|v| v.is_null() || v.is_string()))
            && (if input.controller == Some(Controller::Owner) {
                input.actor == setup.read::<usize>("owner")?
                    && matches!(input.stick, Some([127, 0] | [-127, 0]))
                    && input.stick_intervals.is_empty()
                    && setup["recipient_input"]["source_slot"]
                        == setup["source_actor_map"][input.actor]["source_slot"]
            } else {
                input.actor == 0
            })
            && mode.directed() == input.press_after_updates.is_some()
            && input
                .press_after_updates
                .is_none_or(|press| (1..release).contains(&press))
            && (mode == Mode::Stick) == input.stick.is_some()
            && input.stick.is_none_or(|stick| {
                matches!(
                    stick,
                    [127, 0] | [-127, 0] | [0, 127] | [127, 127] | [-127, 127]
                )
            })
            && (mode == Mode::Special) == input.down_after_updates.is_some()
            && input
                .down_after_updates
                .is_none_or(|down| down > 4 && down.saturating_add(2) < release)
            && input
                .repeat_every_updates
                .is_none_or(|period| mode == Mode::Attack && period >= 2))
        .require("invalid bounded recipient input")?;
        let mut previous_release = release;
        for interval in &input.stick_intervals {
            (interval.press_after_updates >= previous_release
                && interval.press_after_updates < interval.release_after_updates
                && matches!(interval.stick, [127, 0] | [-127, 0]))
            .require("invalid bounded recipient movement interval")?;
            previous_release = interval.release_after_updates;
        }
        Ok(Some(input))
    }

    pub(super) fn apply(
        &self,
        elapsed: u32,
        core: &mut Battle,
        input: &mut BattleInput,
        trace: &mut Trace,
    ) -> Result<()> {
        let mut control = ControlInput::neutral(ActorId::from_index(self.actor)?);
        let window = Window {
            start: self.press_after_updates.unwrap_or(1),
            end: self.release_after_updates,
        };
        match self.mode {
            Mode::None => {}
            Mode::Normal | Mode::Special => control.guard = window.button(elapsed, None),
            Mode::Attack => control.attack = window.button(elapsed, self.repeat_every_updates),
            Mode::Stick => window.stick(elapsed, &mut control, self.stick.unwrap()),
        }
        if let Some(start) = self.down_after_updates {
            Window {
                start,
                end: start + 2,
            }
            .stick(elapsed, &mut control, [0, -127]);
        }
        for interval in &self.stick_intervals {
            if (interval.press_after_updates..interval.release_after_updates).contains(&elapsed) {
                control.stick = interval.stick;
            }
        }
        if self.controller != Some(Controller::Owner) {
            input.controllers.push(control);
        } else if elapsed <= self.release_after_updates {
            core.apply_fixture_enemy_stick(
                control.actor,
                control.stick[0],
                elapsed == self.release_after_updates,
                ControllerPort::from_index(usize::from(self.port))?,
            )?;
            if elapsed == self.release_after_updates {
                let actor = &core.actors()[self.actor];
                trace.setup["native_owner_input_release"] = json!({
                    "actor":self.actor,"after_updates":elapsed,
                    "position":actor.position,"heading":actor.heading,
                    "control":format!("{:?}",actor.control),
                    "forward":actor.movement.forward});
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct MenuControlChange {
    actor: usize,
    after_updates: u32,
    previous: u8,
    mode: u8,
}

#[derive(Deserialize)]
pub(super) struct MenuPrelude {
    pub(super) frozen_updates: u32,
    command_after_updates: u32,
    control_changes: Vec<MenuControlChange>,
}

impl MenuPrelude {
    pub(super) fn admit(
        case: &Case,
        setup: &Value,
        request_delay: u32,
        max_updates: u32,
    ) -> Result<Option<Self>> {
        let menu_prelude: Option<MenuPrelude> = setup.optional("menu_prelude")?;
        if let Some(menu) = &menu_prelude {
            (matches!(case.binding, Binding::Party { .. })
                && setup["input"]["button"] == "tech_menu"
                && menu.frozen_updates > 0
                && menu.frozen_updates <= max_updates
                && menu.command_after_updates > 0
                && menu.command_after_updates <= request_delay
                && menu.control_changes.iter().all(|change| {
                    change.actor == setup["owner"].as_u64().unwrap_or(u64::MAX) as usize
                        && change.after_updates < menu.command_after_updates
                        && change.previous <= 2
                        && change.mode <= 2
                }))
            .require("source menu input is outside its observed prelude")?;
        }

        Ok(menu_prelude)
    }

    pub(super) fn controls(&self, actor: usize) -> bool {
        self.control_changes
            .iter()
            .any(|change| change.actor == actor)
    }

    pub(super) fn apply(&self, elapsed: u32, core: &mut Battle) -> Result<bool> {
        let control_mode = |mode| match mode {
            0 => Control::Manual,
            1 => Control::SemiAuto,
            _ => Control::Auto,
        };
        for change in self
            .control_changes
            .iter()
            .filter(|change| change.after_updates == elapsed)
        {
            let actor = ActorId::from_index(change.actor)?;
            (core.actors()[change.actor].control == control_mode(change.previous))
                .require("source menu control change has a different initial mode")?;
            core.set_control_mode(actor, control_mode(change.mode))?;
        }
        Ok(elapsed == self.command_after_updates)
    }
}

pub(super) fn neutral_after_admission(source: &Trace) -> Result<bool> {
    let Some(capture) = source.setup.get("capture") else {
        return Ok(false);
    };
    let receipt: Value = Pin::load(capture)?;
    let Some(boundary) = receipt.get("single_action_control") else {
        return Ok(false);
    };
    validate_boundary(source, boundary)?;
    Ok(true)
}

fn validate_boundary(source: &Trace, boundary: &Value) -> Result<()> {
    let owner: usize = source.setup.read("owner")?;
    let slot: u64 = source.setup["source_actor_map"][owner].read("source_slot")?;
    let actor = source.setup["initial_battle"]
        .rows("actors")?
        .iter()
        .find(|actor| actor["slot"] == slot)
        .context("missing source owner")?;
    let address: u64 = actor.read("address")?;
    let first = source.frames.first().context("missing admitted frame")?;
    (source.setup["actors"][owner]["side"] == 1
        && observes!(
            boundary,
            source_owner = slot,
            presentation_tick = first["presentation_tick"],
            combat_tick = first["combat_tick"]
        ))
    .require("neutral controller change is not at the enemy admission boundary")?;
    let changes = boundary.rows("changes")?;
    (changes.len() == 2).require("unexpected single-action fixture changes")?;
    for (change, (offset, clear, set)) in changes
        .iter()
        .zip([(0x107c, 0x38_u8, 0_u8), (0x107d, 0xc0_u8, 0xc0_u8)])
    {
        let before: u8 = serde_json::from_value(change[2].clone())?;
        (change.as_array().is_some_and(|values| values.len() == 4)
            && change[0] == format!("{:#x}", address + offset)
            && change[1] == "B"
            && change[3] == ((before & !clear) | set))
            .require("single-action fixture changed more than neutral controller input")?;
    }
    Ok(())
}

#[test]
fn entry_visits_preserve_stream_order_and_observed_heading() -> Result<()> {
    let setup = json!({
        "entry_placements": [
            {"after_updates":1, "actor":0, "position":[0.,0.,0.], "heading":null},
            {"after_updates":1, "actor":1, "position":[1.,0.,0.], "heading":90.}
        ],
        "entry_placement_observations": [
            {"presentation_tick":4, "actor":1, "position":[1.,0.,0.], "heading":90.}
        ],
        "entry_model_transitions": [
            {"after_updates":1, "actor":1, "clip":2, "frame":0., "end":9.,
                "rate":0.5, "repeat":false, "blend":1, "loop_start":0.}
        ]
    });
    let visit = &schedule(&setup, 3, 1)?[&1];
    assert!(visit.plays(1, 2));
    assert_eq!(visit.placements[0], (0, [0.; 3], None));
    assert_eq!(visit.placements[1], (1, [1., 0., 0.], Some(90.)));
    rejects!(
        setup,
        changed,
        schedule(&changed, 3, 1),
        changed["entry_placements"][0]["actor"] = json!(1),
        changed["entry_placements"]
            .as_array_mut()
            .unwrap()
            .reverse(),
        changed["entry_placement_observations"][0]["heading"] = json!(0.),
        changed["entry_model_transitions"][0]["after_updates"] = json!(2),
    );
    Ok(())
}

#[test]
fn controller_boundary_rejects_wrong_actor_time_and_unrelated_changes() {
    let source = Trace {
        case: "enemy:46:2".into(),
        setup: json!({"owner":0,"actors":[{"side":1}],
            "source_actor_map":[{"source_slot":6}],
            "initial_battle":{"actors":[{"slot":6,"address":0x812e8480_u64}]}}),
        frames: vec![json!({"presentation_tick":89,"combat_tick":30})],
        ..Trace::default()
    };
    let boundary = json!({"source_owner":6,"presentation_tick":89,"combat_tick":30,
        "changes":[["0x812e94fc","B",218,194],["0x812e94fd","B",155,219]]});
    validate_boundary(&source, &boundary).unwrap();
    for (key, value) in [
        ("source_owner", 5),
        ("presentation_tick", 90),
        ("combat_tick", 31),
    ] {
        let mut changed = boundary.clone();
        changed[key] = json!(value);
        assert!(validate_boundary(&source, &changed).is_err());
    }
    let mut changed = boundary;
    changed["changes"][0][3] = json!(195);
    assert!(validate_boundary(&source, &changed).is_err());
}
