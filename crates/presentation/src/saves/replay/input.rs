//! Device bindings and the fixed-update input cursor.
use super::*;
use bevy::input::{
    ButtonState,
    keyboard::{Key as Logical, KeyboardInput},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Walk,
    Interact,
    Skit,
    Cancel,
    Menu,
    Alternate,
    PreviousPage,
    NextPage,
    PageUp,
    PageDown,
    RotateLeft,
    RotateRight,
    Start,
    Order1,
    Order2,
    Order3,
    CancelOrders,
}
impl Key {
    // The logical keyboard event and controller counterpart belong to the same action.
    fn binding(self) -> (KeyCode, Logical, Option<GamepadButton>) {
        use GamepadButton::*;
        use KeyCode as Code;
        use Logical::Character;
        match self {
            Self::Left => (Code::ArrowLeft, Logical::ArrowLeft, Some(DPadLeft)),
            Self::Right => (Code::ArrowRight, Logical::ArrowRight, Some(DPadRight)),
            Self::Up => (Code::ArrowUp, Logical::ArrowUp, Some(DPadUp)),
            Self::Down => (Code::ArrowDown, Logical::ArrowDown, Some(DPadDown)),
            Self::Walk => (Code::ShiftLeft, Logical::Shift, None),
            Self::Interact => (Code::Enter, Logical::Enter, Some(South)),
            Self::Skit => (Code::KeyZ, Character("z".into()), Some(Z)),
            Self::Cancel => (Code::Escape, Logical::Escape, Some(East)),
            Self::Menu => (Code::Tab, Logical::Tab, Some(North)),
            Self::Alternate => (Code::KeyX, Character("x".into()), Some(West)),
            Self::PreviousPage => (Code::KeyQ, Character("q".into()), Some(LeftTrigger)),
            Self::NextPage => (Code::KeyE, Character("e".into()), Some(RightTrigger)),
            Self::PageUp => (Code::PageUp, Logical::PageUp, None),
            Self::PageDown => (Code::PageDown, Logical::PageDown, None),
            Self::RotateLeft => (Code::BracketLeft, Character("[".into()), None),
            Self::RotateRight => (Code::BracketRight, Character("]".into()), None),
            Self::Start => (Code::Home, Logical::Home, Some(Start)),
            Self::Order1 => (Code::Digit1, Character("1".into()), Some(DPadLeft)),
            Self::Order2 => (Code::Digit2, Character("2".into()), Some(DPadUp)),
            Self::Order3 => (Code::Digit3, Character("3".into()), Some(DPadRight)),
            Self::CancelOrders => (Code::Digit0, Character("0".into()), Some(DPadDown)),
        }
    }

    pub(super) fn button(self) -> Option<GamepadButton> {
        self.binding().2
    }

    fn event(self, state: ButtonState) -> KeyboardInput {
        let (key_code, logical_key, _) = self.binding();
        KeyboardInput {
            key_code,
            logical_key,
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }
}
pub(super) fn send_input(world: &mut World, held: &[Key], keys: &[Key], pad: Option<Entity>) {
    use bevy::input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent};
    let releases = held
        .iter()
        .filter(|key| !keys.contains(key))
        .map(|key| (key, ButtonState::Released));
    let presses = keys
        .iter()
        .filter(|key| !held.contains(key))
        .map(|key| (key, ButtonState::Pressed));
    for (key, state) in releases.chain(presses) {
        if let Some(pad) = pad {
            world.write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                pad,
                key.button().expect("validated controller key"),
                f32::from(state == ButtonState::Pressed),
            )));
        } else {
            world.write_message(key.event(state));
        }
    }
}

/// One cursor feeds raw device events immediately before each native update.
/// Recorders service capture boundaries; live probes omit those observations.
#[derive(Resource, Default)]
pub(crate) struct ScenarioInput {
    steps: Vec<Step>,
    pub(super) index: usize,
    elapsed: u32,
    pub(super) updates: u32,
    consumed: u64,
    before: Option<(u32, u64)>,
    held: Vec<Key>,
    pad: Option<Entity>,
    pub(super) failed: bool,
}
impl ScenarioInput {
    /// A native consumer accepted this fixed update. Overlapping ownership
    /// during a transition still acknowledges the input only once.
    pub(crate) fn acknowledge_input(&mut self) {
        if self
            .before
            .is_some_and(|(_, serial)| serial == self.consumed)
        {
            self.consumed += 1;
        }
    }

    pub(crate) fn complete(&self) -> bool {
        self.index == self.steps.len() && !self.failed
    }

    fn settle(&mut self, world: &World) -> Result<Option<Vec<Key>>> {
        while let Some(step) = self.steps.get(self.index) {
            if matches!(step, Step::Capture { .. } | Step::Travel { .. }) {
                return Ok(None);
            }
            if let Some(keys) = step.input(world, self.elapsed)? {
                return Ok(Some(keys.to_vec()));
            }
            self.index += 1;
            self.elapsed = 0;
        }
        Ok(None)
    }

    pub(super) fn capture(&self) -> Option<&str> {
        match self.steps.get(self.index) {
            Some(Step::Capture { name }) => Some(name),
            _ => None,
        }
    }

    fn travel(&self) -> Option<u32> {
        match self.steps.get(self.index) {
            Some(Step::Travel { map }) => Some(*map),
            _ => None,
        }
    }
}

pub(super) fn install_cursor(app: &mut App, steps: Vec<Step>, pad: Option<Entity>) -> Result<()> {
    use bevy::input::{
        InputSystems,
        gamepad::{gamepad_connection_system, gamepad_event_processing_system},
        keyboard::keyboard_input_system,
    };
    // Tell the selector whether this recording drives the title or only observes it.
    let has_input = steps.iter().any(|step| match step {
        Step::Hold { keys, .. } | Step::Wait { keys, .. } => !keys.is_empty(),
        Step::AdvanceDialogue { .. } => true,
        Step::Capture { .. } | Step::Travel { .. } => false,
    });
    if has_input && let Some(mut menu) = app.world_mut().get_resource_mut::<crate::Menu>() {
        menu.0.replay = true;
        let session = menu.0;
        if let Some(mut selector) = app.world_mut().get_resource_mut::<title::Selector>() {
            selector.restart(session)?;
        }
    }
    app.insert_resource(ScenarioInput {
        steps,
        pad,
        ..default()
    })
    // The same raw messages must not be read again by the render-frame systems.
    .configure_sets(
        PreUpdate,
        InputSystems.run_if(not(resource_exists::<ScenarioInput>)),
    )
    .add_systems(FixedPreUpdate, scenario_input.before(InputSystems))
    .add_systems(
        FixedPreUpdate,
        (
            keyboard_input_system,
            gamepad_connection_system,
            gamepad_event_processing_system.after(gamepad_connection_system),
        )
            .in_set(InputSystems),
    )
    .add_systems(FixedPostUpdate, scenario_consumed);
    Ok(())
}

/// Run the ordinary input cursor on the wall clock; capture steps only mark the stream.
pub(crate) fn install_benchmark_replay(
    app: &mut App,
    spec: &CheckpointReplay,
    output: &Path,
    completed: std::sync::Arc<AtomicBool>,
) -> Result<()> {
    use std::io::{BufWriter, Write};
    spec.validate()?;
    let mut markers = BufWriter::new(fs::File::create(output.join("markers.jsonl"))?);
    fs::write(output.join("replay.json"), serde_json::to_vec_pretty(spec)?)?;
    install_cursor(app, spec.steps.clone(), None)?;
    let output = output.to_owned();
    let began = Instant::now();
    let capture_workload = std::env::var_os("RESONANCE_BENCH_CAPTURE").is_some();
    // Service the boundary immediately after its acknowledged native update.
    // Last can observe one or more later catch-up ticks in the same render.
    app.add_systems(FixedPostUpdate, (move |world: &mut World| {
        let result = (|| -> Result<()> {
            let _ = settle_cursor(world);
            ensure!(!world.resource::<ScenarioInput>().failed, "benchmark replay input failed");
            while let Some(map) = world.resource::<ScenarioInput>().travel() {
                let mut session = world.resource_mut::<crate::new_game::Session>();
                let field = session.data().namespace.as_ref().context("missing replay library")?.native_key(map)?;
                let events = session.events_mut();
                let resources = events.resources().clone();
                events.world.request_destination(resonance_events::SceneDestination::Field {
                    field, position: [-100., -100., 0.], heading: 0.,
                }, &resources).map_err(anyhow::Error::msg)?;
                world.resource_mut::<ScenarioInput>().index += 1;
                let _ = settle_cursor(world);
            }
            while let Some(name) = world.resource::<ScenarioInput>().capture().map(str::to_owned) {
                let battle = world.get_resource::<crate::battle::Owner>();
                serde_json::to_writer(&mut markers, &serde_json::json!({
                    "name":name, "elapsed_seconds":crate::performance::elapsed_seconds(world).unwrap_or_else(||began.elapsed().as_secs_f64()),
                    "boundary":"fixed_post_update",
                    "updates":world.resource::<ScenarioInput>().updates,
                    "scene":recording_scene(world)?,
                    "battle":battle.and_then(|owner| owner.replay_phase())
                        .map(|(encounter, phase, tick)| serde_json::json!({
                            "encounter":encounter, "phase":format!("{phase:?}"), "combat_tick":tick,
                        })),
                    "model_particles":battle.and_then(|owner| owner.model_particle_stats()),
                    "battle_diagnostic":battle.and_then(|owner| owner.diagnostic()),
                }))?;
                markers.write_all(b"\n")?;
                // `shot*` markers add validation images at chosen points of the workload.
                if capture_workload && (name == "measure_begin" || name.starts_with("shot")) {
                    use bevy::{camera::RenderTarget, render::view::screenshot::{Screenshot, ScreenshotCaptured}};
                    let target = &world.resource::<crate::Framebuffer>().0;
                    let screenshot = match target {
                        RenderTarget::Image(image) => Screenshot::image(image.handle.clone()),
                        _ => Screenshot::primary_window(),
                    };
                    let path = if name == "measure_begin" {
                        output.join("workload.png")
                    } else {
                        output.join(format!("{name}.png"))
                    };
                    world.spawn(screenshot).observe(move |event: On<ScreenshotCaptured>| {
                        crate::screenshot::write(&event.image, &path, None).expect("benchmark validation image");
                    });
                }
                world.resource_mut::<ScenarioInput>().index += 1;
                let _ = settle_cursor(world);
            }
            if world.resource::<ScenarioInput>().complete() {
                markers.flush()?;
                let unprepared = world.resource::<loading::Resident>().unprepared_reads.load(Ordering::Relaxed);
                let diagnostics = world.resource::<crate::diagnostics::Diagnostics>().0.entries();
                fs::write(output.join("recording.json"), serde_json::to_vec_pretty(&serde_json::json!({
                    "complete":true, "valid":unprepared == 0 && diagnostics.is_empty(),
                    "source":"wall_clock_benchmark", "captures":"markers_only",
                    "updates":world.resource::<ScenarioInput>().updates,
                    "unprepared_reads":unprepared, "diagnostics":diagnostics,
                }))?)?;
                ensure!(unprepared == 0 && diagnostics.is_empty(), "benchmark replay reported diagnostics or unprepared reads");
                completed.store(true, Ordering::Release);
                world.write_message(AppExit::Success);
            }
            Ok(())
        })();
        if let Err(error) = result {
            error!("Benchmark replay: {error:#}");
            world.write_message(AppExit::error());
        }
    }).after(scenario_consumed));
    Ok(())
}

pub(super) fn settle_cursor(world: &mut World) -> Option<Vec<Key>> {
    world.resource_scope(|world, mut input: Mut<ScenarioInput>| {
        while !input.failed {
            match input.settle(world) {
                Ok(keys) => return keys,
                Err(error) => {
                    if world
                        .get_resource::<crate::diagnostics::Diagnostics>()
                        .is_some_and(|diagnostics| {
                            diagnostics.0.report("native scenario", error).is_ok()
                        })
                    {
                        input.index += 1;
                        input.elapsed = 0;
                    } else {
                        input.failed = true;
                        world.write_message(AppExit::error());
                    }
                }
            }
        }
        None
    })
}

fn scenario_input(world: &mut World) {
    let next_keys = settle_cursor(world);
    world.resource_scope(|world, mut input: Mut<ScenarioInput>| {
        let phase = match scene::phase(world) {
            Ok(phase) => phase,
            Err(error) => {
                error!("Native scenario lost its input owner: {error:#}");
                input.failed = true;
                world.write_message(AppExit::error());
                return;
            }
        };
        let before = (!input.complete() && !input.failed && input.capture().is_none())
            .then(|| (world.resource::<Clock>().0.tick(), input.consumed));
        if before.is_some() && scene::shattering(world, phase) {
            // Count visible time without changing held keys or consuming an edge.
            input.before = before;
            return;
        }
        let keys = if before.is_none() {
            Vec::new()
        } else if scene::ready(world, phase) {
            next_keys.unwrap_or_default()
        } else {
            input.before = None;
            return;
        };
        send_input(world, &input.held, &keys, input.pad);
        input.held = keys;
        input.before = before;
    });
}

pub(crate) fn scenario_consumed(world: &mut World) {
    let presentation = world.resource::<Clock>().0.tick();
    let mut input = world.resource_mut::<ScenarioInput>();
    if let Some((before_presentation, before_input)) = input.before.take() {
        input.updates += u32::from(before_presentation != presentation);
        input.elapsed += u32::from(input.consumed != before_input);
    }
}
