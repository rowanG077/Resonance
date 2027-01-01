//! Device bindings and the fixed-update input cursor.
use super::*;
use bevy::input::{
    ButtonState,
    keyboard::{Key as Logical, KeyboardInput},
};
use resonance_content::Required;

// Keep each wire name with its physical, logical, and controller bindings.
macro_rules! bindings {
    ($($name:ident => $physical:ident, $logical:expr, $button:expr;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Key { $($name,)+ }
        impl Key {
            fn binding(self) -> (KeyCode, Logical, Option<GamepadButton>) {
                use GamepadButton::*;
                use Logical::Character;
                match self { $(Self::$name => (KeyCode::$physical, $logical, $button),)+ }
            }
        }
    };
}

bindings! {
    Left => ArrowLeft, Logical::ArrowLeft, Some(DPadLeft);
    Right => ArrowRight, Logical::ArrowRight, Some(DPadRight);
    Up => ArrowUp, Logical::ArrowUp, Some(DPadUp);
    Down => ArrowDown, Logical::ArrowDown, Some(DPadDown);
    Walk => ShiftLeft, Logical::Shift, None;
    Interact => Enter, Logical::Enter, Some(South);
    Skit => KeyZ, Character("z".into()), Some(Z);
    Cancel => Escape, Logical::Escape, Some(East);
    Menu => Tab, Logical::Tab, Some(North);
    Alternate => KeyX, Character("x".into()), Some(West);
    PreviousPage => KeyQ, Character("q".into()), Some(LeftTrigger);
    NextPage => KeyE, Character("e".into()), Some(RightTrigger);
    PageUp => PageUp, Logical::PageUp, None;
    PageDown => PageDown, Logical::PageDown, None;
    RotateLeft => BracketLeft, Character("[".into()), None;
    RotateRight => BracketRight, Character("]".into()), None;
    Start => Home, Logical::Home, Some(Start);
    Order1 => Digit1, Character("1".into()), Some(DPadLeft);
    Order2 => Digit2, Character("2".into()), Some(DPadUp);
    Order3 => Digit3, Character("3".into()), Some(DPadRight);
    CancelOrders => Digit0, Character("0".into()), Some(DPadDown);
}
impl Key {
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
pub(in crate::saves) fn send_input(
    world: &mut World,
    held: &[Key],
    keys: &[Key],
    pad: Option<Entity>,
) {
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
    steps: Arc<Vec<Step>>,
    pub(super) index: usize,
    elapsed: u32,
    pub(super) updates: u32,
    before: Option<u32>,
    /// Index the immutable scenario rather than copying the same chord each tick.
    held: Option<usize>,
    pad: Option<Entity>,
    pub(super) failed: bool,
}
impl ScenarioInput {
    pub(crate) fn complete(&self) -> bool {
        self.index == self.steps.len() && !self.failed
    }

    /// Skip completed steps and let the existing diagnostics policy decide
    /// whether a rejected step can be skipped. Captures wait for their own
    /// observer, which can run on a different schedule than native updates.
    fn resolve(&mut self, world: &mut World) -> Option<usize> {
        while let Some(step) = self.steps.get(self.index).filter(|_| !self.failed) {
            match step.input(world, self.elapsed) {
                Ok(Some(keys)) => return (!keys.is_empty()).then_some(self.index),
                Ok(None) => {}
                Err(error) => {
                    if world
                        .get_resource::<crate::diagnostics::Diagnostics>()
                        .is_none_or(|d| d.0.report("native scenario", error).is_err())
                    {
                        self.failed = true;
                        world.write_message(AppExit::error());
                        return None;
                    }
                }
            }
            self.index += 1;
            self.elapsed = 0;
        }
        None
    }

    pub(super) fn capture(&self) -> Option<&str> {
        match self.steps.get(self.index) {
            Some(Step::Capture { name }) => Some(name),
            _ => None,
        }
    }
}

pub(super) fn install_cursor(
    app: &mut App,
    steps: Arc<Vec<Step>>,
    pad: Option<Entity>,
) -> Result<()> {
    use bevy::input::{
        InputSystems,
        gamepad::{gamepad_connection_system, gamepad_event_processing_system},
        keyboard::keyboard_input_system,
    };
    // Tell the selector whether this recording drives the title or only observes it.
    let has_input = steps.iter().any(|step| !step.keys().is_empty());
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

/// Live recorders run at different schedule boundaries, but publish and
/// advance the same cursor. A failed observer must stop the application.
pub(super) fn observe_live(
    mode: &'static str,
    mut observe: impl FnMut(&mut World, &mut ScenarioInput) -> Result<()>,
) -> impl FnMut(&mut World) {
    move |world| {
        let result = world
            .resource_scope(|world, mut cursor: Mut<ScenarioInput>| observe(world, &mut cursor));
        if let Err(error) = result {
            error!("{mode} replay: {error:#}");
            world.write_message(AppExit::error());
        }
    }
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
    let observe = observe_live("Benchmark", move |world, cursor| {
        cursor.resolve(world);
        (!cursor.failed).require("benchmark replay input failed")?;
        while let Some(name) = cursor.capture() {
            let battle = world.get_resource::<crate::battle::Owner>();
            serde_json::to_writer(
                &mut markers,
                &serde_json::json!({
                    "name":name, "elapsed_seconds":crate::performance::elapsed_seconds(world).unwrap_or_else(||began.elapsed().as_secs_f64()),
                    "boundary":"fixed_post_update",
                    "updates":cursor.updates,
                    "scene":recording_scene(world)?,
                    "battle":battle.and_then(|owner| owner.replay_phase())
                        .map(|(encounter, phase, tick)| serde_json::json!({
                            "encounter":encounter, "phase":format!("{phase:?}"), "combat_tick":tick,
                        })),
                    "model_particles":battle.and_then(|owner| owner.model_particle_stats()),
                    "battle_diagnostic":battle.and_then(|owner| owner.diagnostic()),
                }),
            )?;
            markers.write_all(b"\n")?;
            // `shot*` markers add validation images at chosen points of the workload.
            if capture_workload && (name == "measure_begin" || name.starts_with("shot")) {
                use bevy::{camera::RenderTarget, render::view::screenshot::Screenshot};
                let screenshot = match &world.resource::<crate::Framebuffer>().0 {
                    RenderTarget::Image(image) => Screenshot::image(image.handle.clone()),
                    _ => Screenshot::primary_window(),
                };
                let stem = if name == "measure_begin" {
                    "workload"
                } else {
                    name
                };
                let delivery = Delivery::Required("benchmark validation image");
                world
                    .spawn(screenshot)
                    .observe(delivery.to(output.join(format!("{stem}.png"))));
            }
            cursor.index += 1;
            cursor.resolve(world);
        }
        if cursor.complete() {
            markers.flush()?;
            finish_live(world, cursor.updates, &output, &completed, None)?;
        }
        Ok(())
    });
    app.add_systems(FixedPostUpdate, observe.after(scenario_consumed));
    Ok(())
}

pub(super) fn settle_cursor(world: &mut World) -> Option<usize> {
    world.resource_scope(|world, mut input: Mut<ScenarioInput>| input.resolve(world))
}

fn scenario_input(world: &mut World) {
    world.resource_scope(|world, mut input: Mut<ScenarioInput>| {
        let next_keys = input.resolve(world);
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
            .then(|| world.resource::<Clock>().0.tick());
        if before.is_some() && scene::shattering(world, phase) {
            // Count visible time without changing held keys or consuming an edge.
            input.before = before;
            return;
        }
        if before.is_some() && (scene::polling_movie(world, phase) || !scene::ready(world, phase)) {
            input.before = None;
            return;
        }
        let held = before.and(next_keys);
        let chord = |id: Option<usize>| id.map_or(&[][..], |index| input.steps[index].keys());
        send_input(world, chord(input.held), chord(held), input.pad);
        input.held = held;
        input.before = before;
    });
}

pub(crate) fn scenario_consumed(world: &mut World) {
    let presentation = world.resource::<Clock>().0.tick();
    let accepted = world.resource::<crate::input::Controls>().accepted;
    let mut input = world.resource_mut::<ScenarioInput>();
    if let Some(before_presentation) = input.before.take() {
        input.updates += u32::from(before_presentation != presentation);
        input.elapsed += u32::from(accepted);
    }
}
