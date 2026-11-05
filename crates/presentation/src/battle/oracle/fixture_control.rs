//! Replay the ready boundary, noncombat entry and recorded controller changes.
use super::{Binding, Case, Observation, Trace, Witness, random_inputs::Pin};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_battle::{
    ActorId, Battle, BattleFrame, BattleInput, Control, ControlInput, ControllerPort, ModelRequest,
    MotionBinding, Pose, WeaponSlot,
};
use resonance_content::battle_profile::RecurringEffect;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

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
            ensure!(
                (1..=updates).contains(&at) && previous.is_none_or(|key| key < (at, actor)),
                "{stream} outside the noncombat prelude or unordered"
            );
            previous = Some((at, actor));
            let visit = schedule.entry(at).or_default();
            if stream == "entry_placements" {
                let position = row.read("position")?;
                let heading: Option<f32> = row.optional("heading")?.flatten();
                if let Some(heading) = heading {
                    let samples = setup.rows("entry_placement_observations")?;
                    let samples = select!(samples, presentation_tick = ready + at, actor);
                    ensure!(
                        heading.is_finite()
                            && samples
                                .filter(|sample| observes!(
                                    sample,
                                    position = json!(position),
                                    heading = json!(heading)
                                ))
                                .only()
                                .is_some(),
                        "source entry heading differs from its observed boundary"
                    );
                }
                visit.placements.push((actor, position, heading));
            } else {
                visit.poses.push((
                    actor,
                    row.read("clip")?,
                    Pose {
                        frame: row.read("frame")?,
                        end: Some(row.read("end")?),
                        rate: row.read("rate")?,
                        repeat: row.read("repeat")?,
                        blend: row.read("blend")?,
                        loop_start: row.read("loop_start")?,
                        ..Default::default()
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

pub(super) fn play(core: &Battle, actor: ActorId, clip: u16, pose: Pose) -> Result<ModelRequest> {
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

/// Attachment slots are byte indices. Passive and idle clocks carry full
/// program IDs. They share the same restoration path after binding the slot.
pub(super) struct Emitter {
    actor: usize,
    slot: Option<WeaponSlot>,
    effect: RecurringEffect,
    counter: u16,
    idle: bool,
}

impl Emitter {
    pub fn admit(setup: &Value, initial: bool) -> Result<Vec<Self>> {
        let mut clocks = Vec::new();
        for field in [
            "ready_attachment_effects",
            "ready_passive_effects",
            "ready_idle_effects",
        ] {
            for row in setup.optional_rows(field)? {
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
                    counter: row.read("counter")?,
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

#[derive(Deserialize)]
struct StickInterval {
    press_after_updates: u32,
    release_after_updates: u32,
    stick: [i8; 2],
}

#[derive(Deserialize)]
pub(super) struct RecipientInput {
    pub(super) actor: usize,
    controller: Option<String>,
    pub(super) mode: String,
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
        let recipient_input: Option<RecipientInput> = setup.optional("recipient_input")?;
        if let Some(control) = &recipient_input {
            ensure!(
                matches!(case.binding, Binding::Enemy { .. })
                    && if control.controller.as_deref() == Some("owner") {
                        control.actor == setup.read::<usize>("owner")?
                            && control.mode == "stick"
                            && matches!(control.stick, Some([127, 0] | [-127, 0]))
                            && control.stick_intervals.is_empty()
                            && control.repeat_every_updates.is_none()
                            && setup["recipient_input"]["source_slot"]
                                == setup["source_actor_map"][control.actor]["source_slot"]
                    } else {
                        matches!(control.controller.as_deref(), None | Some("recipient"))
                            && control.actor == 0
                    }
                    && setup["target"] == 0
                    && control.port == 0
                    && matches!(
                        control.mode.as_str(),
                        "none" | "normal" | "special" | "attack" | "stick"
                    )
                    && control.release_after_updates > 0
                    && matches!(control.mode.as_str(), "attack" | "stick")
                        == control.press_after_updates.is_some()
                    && if control.mode == "stick" {
                        matches!(
                            control.stick,
                            Some([127, 0] | [-127, 0] | [0, 127] | [127, 127] | [-127, 127])
                        )
                    } else {
                        control.stick.is_none()
                    }
                    && control
                        .press_after_updates
                        .is_none_or(|press| { press > 0 && press < control.release_after_updates })
                    && (control.mode == "special") == control.down_after_updates.is_some()
                    && control.down_after_updates.is_none_or(|down| {
                        down > 4 && down.saturating_add(2) < control.release_after_updates
                    })
                    && control
                        .repeat_every_updates
                        .is_none_or(|period| { control.mode == "attack" && period >= 2 }),
                "invalid bounded recipient input"
            );
            let mut previous_release = control.release_after_updates;
            for interval in &control.stick_intervals {
                ensure!(
                    interval.press_after_updates >= previous_release
                        && interval.press_after_updates < interval.release_after_updates
                        && matches!(interval.stick, [127, 0] | [-127, 0]),
                    "invalid bounded recipient movement interval"
                );
                previous_release = interval.release_after_updates;
            }
        }

        Ok(recipient_input)
    }

    pub(super) fn apply(
        &self,
        elapsed: u32,
        core: &mut Battle,
        input: &mut BattleInput,
        trace: &mut Trace,
    ) -> Result<()> {
        let mut control = ControlInput::neutral(ActorId::from_index(self.actor)?);
        if matches!(self.mode.as_str(), "normal" | "special") {
            control.guard.held = elapsed < self.release_after_updates;
            control.guard.pressed = elapsed == 1;
            control.guard.released = elapsed == self.release_after_updates;
        }
        if let Some(press) = self.press_after_updates {
            let active = (press..self.release_after_updates).contains(&elapsed);
            if let Some(stick) = self.stick {
                if active {
                    control.stick = stick;
                    control.vertical_pressed = i8::from(elapsed == press && stick[1] > 0);
                }
            } else if let Some(period) = self.repeat_every_updates {
                let phase = elapsed.saturating_sub(press) % period;
                control.attack.held = active && phase == 0;
                control.attack.pressed = control.attack.held;
                control.attack.released =
                    active && phase == 1 || elapsed == self.release_after_updates;
            } else {
                control.attack.held = active;
                control.attack.pressed = elapsed == press;
                control.attack.released = elapsed == self.release_after_updates;
            }
        }
        if let Some(down) = self.down_after_updates
            && (down..down + 2).contains(&elapsed)
        {
            control.stick = [0, -127];
            control.vertical_pressed = if elapsed == down { -1 } else { 0 };
        }
        for interval in &self.stick_intervals {
            if (interval.press_after_updates..interval.release_after_updates).contains(&elapsed) {
                control.stick = interval.stick;
            }
        }
        if self.controller.as_deref() != Some("owner") {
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
            ensure!(
                matches!(case.binding, Binding::Party { .. })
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
                    }),
                "source menu input is outside its observed prelude"
            );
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
            ensure!(
                core.actors()[change.actor].control == control_mode(change.previous),
                "source menu control change has a different initial mode"
            );
            core.set_control_mode(actor, control_mode(change.mode))?;
        }
        Ok(elapsed == self.command_after_updates)
    }
}

pub(super) fn neutral_after_admission(source: &Trace) -> Result<bool> {
    let Some(capture) = source.setup.get("capture") else {
        return Ok(false);
    };
    let receipt: Value =
        serde_json::from_slice(&serde_json::from_value::<Pin>(capture.clone())?.read_bytes()?)?;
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
    ensure!(
        source.setup["actors"][owner]["side"] == 1
            && observes!(
                boundary,
                source_owner = slot,
                presentation_tick = first["presentation_tick"],
                combat_tick = first["combat_tick"]
            ),
        "neutral controller change is not at the enemy admission boundary"
    );
    let changes = boundary.rows("changes")?;
    ensure!(
        changes.len() == 2,
        "unexpected single-action fixture changes"
    );
    for (change, (offset, clear, set)) in changes
        .iter()
        .zip([(0x107c, 0x38_u8, 0_u8), (0x107d, 0xc0_u8, 0xc0_u8)])
    {
        let before: u8 = serde_json::from_value(change[2].clone())?;
        ensure!(
            change.as_array().is_some_and(|values| values.len() == 4)
                && change[0] == format!("{:#x}", address + offset)
                && change[1] == "B"
                && change[3] == ((before & !clear) | set),
            "single-action fixture changed more than neutral controller input"
        );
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
        events: vec![],
        assessment: Value::Null,
        incomplete_observations: vec![],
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
