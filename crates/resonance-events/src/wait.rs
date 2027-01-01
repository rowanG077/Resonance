//! Scheduler conditions and their read-only oracle snapshots. Observing a wait
//! must never poll it, mutate service state, or retain an operation token.
use crate::operation::OperationScope;
use crate::{Fork, GameWorld, Operation, OperationFork, Outcome, VoiceCompletion};
use resonance_content::{characters, costumes, sound};
use serde::Serialize;
use std::sync::atomic::Ordering;
use symphonia_script::vm::{NativeRegisters, NativeValue};

#[derive(Debug, Serialize)]
pub struct EventInstanceObservation {
    pub slot: usize,
    pub handle: i32,
    pub key: Option<u32>,
    pub program_entry: u32,
    pub pc: u32,
    pub scenario_return_stack: Option<Vec<u32>>,
    pub value_depth: usize,
    pub argument_depth: usize,
    pub expression: Option<NativeValue>,
    pub join: Option<i32>,
    pub registers: NativeRegisters,
    pub background: Option<crate::scheduler::Background>,
    pub wait: Option<WaitObservation>,
}

#[derive(Debug, Serialize)]
pub struct OperationObservation {
    id: u64,
    ready: bool,
    position: u32,
    outcome: Option<Outcome>,
    /// Current retained dialogue owners with the same operation identity.
    /// This describes the observed wait rather than the encoded instruction operand.
    dialogue_slots: Vec<u8>,
}

fn operation(op: &Operation, world: &GameWorld) -> OperationObservation {
    let progress = op.progress();
    OperationObservation {
        id: op.id(),
        ready: progress.ready,
        position: progress.position,
        outcome: progress.outcome,
        dialogue_slots: world
            .dialogue
            .iter()
            .filter_map(|(slot, dialogue)| dialogue.operation.same_token(op).then_some(*slot))
            .collect(),
    }
}

// Each condition declares its live fields, observation and readiness test together.
// Only continuations with non-serializable state need an explicit projection.
macro_rules! waits {
    (
        $world:ident;
        plain { $($kind:ident $(($($arg:ident: $ty:ty),+))? => $ready:expr,)* }
        records { $($record:ident { $($field:ident: $data:ty),+ } => $test:expr,)* }
        operations { $($op:ident),* }
    ) => {
        #[derive(Debug, Clone)]
        pub(crate) enum Wait {
            $($kind $(($($ty),+))?,)*
            $($record { $($field: $data),+ },)*
            $($op(Operation),)*
            // A satisfied service wait resumes its script on the following update.
            Service { condition: Box<Wait>, ready_at: Option<u32> },
            Camera { after: u32, live_view: bool },
            StartTransfer(Box<crate::field_exit::Transfer>),
            // These differ in control ownership or the result delivered to the VM.
            Transfer(Operation),
            ReturnZero(Operation),
            Result(Operation),
            Position(Operation, u32),
            Signal(VoiceCompletion),
            CostumeChange {
                operation: Operation, character: characters::Key,
                previous: costumes::Key, selected: costumes::Key,
            },
            Choice { result: Operation, window: Box<Wait> },
        }

        #[derive(Debug, Serialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        pub enum WaitObservation {
            $($kind $({ $($arg: $ty),+ })?,)*
            $($record { $($field: $data),+ },)*
            $($op { operation: OperationObservation },)*
            Service { condition: Box<WaitObservation>, ready_at: Option<u32> },
            Camera { after: u32 },
            AwaitTransferControl,
            Position { operation: OperationObservation, target: u32 },
            Signal { operation: OperationObservation, signalled: bool },
            CostumeChange {
                operation: OperationObservation, character: characters::Key,
                previous: costumes::Key, selected: costumes::Key,
            },
            Choice { result: OperationObservation, window: Box<WaitObservation> },
        }

        impl Wait {
            pub(crate) fn observe(&self, world: &GameWorld) -> WaitObservation {
                use WaitObservation as O;
                let snapshot = |op| operation(op, world);
                match self {
                    $(Self::$kind $(($($arg),+))? => O::$kind $({ $($arg: *$arg),+ })?,)*
                    $(Self::$record { $($field),+ } => O::$record { $($field: $field.clone()),+ },)*
                    $(Self::$op(op) => O::$op { operation: snapshot(op) },)*
                    Self::Service { condition, ready_at } => O::Service {
                        condition: Box::new(condition.observe(world)), ready_at: *ready_at,
                    },
                    Self::Camera { after, .. } => O::Camera { after: *after },
                    Self::StartTransfer(_) => O::AwaitTransferControl,
                    Self::Transfer(op) | Self::ReturnZero(op) | Self::Result(op) =>
                        O::Complete { operation: snapshot(op) },
                    Self::Position(op, target) => O::Position {
                        operation: snapshot(op), target: *target,
                    },
                    Self::Signal(voice) => O::Signal {
                        operation: snapshot(&voice.operation), signalled: voice.signal.load(Ordering::Acquire),
                    },
                    Self::CostumeChange { operation, character, previous, selected } => O::CostumeChange {
                        operation: snapshot(operation), character: character.clone(),
                        previous: previous.clone(), selected: selected.clone(),
                    },
                    Self::Choice { result, window } => O::Choice {
                        result: snapshot(result), window: Box::new(window.observe(world)),
                    },
                }
            }

            pub(crate) fn poll(&mut self, $world: &mut GameWorld) -> Result<bool, String> {
                Ok(match self {
                    $(Self::$kind $(($($arg),+))? => $ready,)*
                    $(Self::$record { $($field),+ } => $test,)*
                    Self::Service { ready_at: Some(tick), .. } => $world.tick > *tick,
                    Self::Service { condition, ready_at } => {
                        *ready_at = condition.poll($world)?.then_some($world.tick);
                        false
                    }
                    Self::Camera { after, live_view } => $world.tick > *after
                        && $world.field_camera.as_ref().is_none_or(|rig| {
                            if *live_view { rig.view_settled($world.camera.as_ref()) }
                            else { rig.settled() }
                        }),
                    Self::StartTransfer(_) => false,
                    condition => return condition.poll_operation($world),
                })
            }

            fn token(&mut self) -> Option<&mut Operation> {
                match self {
                    $(Self::$op(op) |)*
                    Self::Transfer(op) | Self::ReturnZero(op) | Self::Result(op)
                    | Self::Position(op, _) | Self::Choice { result: op, .. }
                    | Self::Signal(VoiceCompletion { operation: op, .. })
                    | Self::CostumeChange { operation: op, .. } => Some(op),
                    $(Self::$kind { .. } |)*
                    $(Self::$record { .. } |)*
                    Self::Service { .. } | Self::Camera { .. } | Self::StartTransfer(_) => None,
                }
            }
        }
    };
}

waits! {
    world;
    plain {
        Voice => world.voice.as_ref().is_none_or(|voice| match &voice.completion {
            Some(done) => done.load(Ordering::Acquire),
            None => voice.end_tick.is_some_and(|end| world.tick >= end),
        }),
        Tick(wake: u32) => world.tick >= *wake,
        ControlHandoff(wake: u32) => world.tick >= *wake,
        ControlReleased => true,
        ActorMotion(actor: i32) => !world.actor_is_moving(*actor),
        DespawnAfterMotion(actor: i32) => {
            if let Some(scene) = &mut world.skit {
                let found = scene.portraits.iter().find(|(_, p)| p.id == *actor);
                if let Some((&slot, portrait)) = found && portrait.motion.is_none() {
                    scene.portraits.remove(&slot);
                    true
                } else {
                    false
                }
            } else if world.actors.get(actor).is_some_and(|a| a.motion.is_some()) {
                false
            } else {
                world.remove_actor(*actor);
                true
            }
        },
        ActorHeading(actor: i32) => world.actors.get(actor)
            .is_none_or(|a| (a.target_heading - a.heading).abs() < 0.01),
        ActorAnimation(actor: i32) => world.actors.get(actor)
            .and_then(|a| a.animation.as_ref())
            .is_none_or(|clip| clip.reached_endpoint(world.tick, clip.script_rate())),
        // Native model time is in 30-Hz authored frames. Check the integer
        // frame in the 60-Hz pose, even for a paused final frame.
        ActorAnimationFrame(actor: i32, frame: i32) => world.actors.get(actor)
            .and_then(|a| a.animation.as_ref()).is_some_and(|clip| {
                (clip.sample(world.tick, 0, clip.duration_ticks as f32) / 2.) as i32 == *frame
            }),
    }
    records {
        SkitMedia { ready: bool, sound: Option<sound::Key>, position: Option<u32> } => {
            let scene = world.skit.as_ref().ok_or("skit media wait outside a skit")?;
            let media = scene.media.as_ref();
            if *ready {
                media.is_none_or(|m| m.ready(world.tick))
            } else if let Some(sound) = sound {
                media.is_some_and(|m| &m.sound == sound)
            } else {
                media.is_none_or(|m| m.finished(world.tick)
                    || m.ready(world.tick) && position.is_some_and(|p| m.position(world.tick) >= p))
            }
        },
        CameraPath { after: u32, channel: u8 } => world.tick > *after
            && world.field_camera.as_ref().and_then(|rig| rig.motion.as_ref())
                .is_none_or(|m| m.settled(*channel)),
        FaceAfterMotion { actor: i32, heading: f32 } => {
            let Some(actor) = world.actors.get_mut(actor) else { return Ok(true) };
            if actor.motion.is_some() {
                return Ok(false);
            }
            actor.target_heading = *heading;
            (actor.heading - *heading + 180.).rem_euclid(360.) - 180. == 0.
        },
    }
    operations { Complete, Menu, Battle, Ready }
}

impl Fork for Wait {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        let mut branch = self.clone();
        branch.detach(fork);
        branch
    }
}

impl Wait {
    /// Resume one update after the first observation of readiness.
    pub(crate) fn service(self) -> Self {
        Self::Service {
            condition: Box::new(self),
            ready_at: None,
        }
    }

    /// A choice owns its result before the nested window operation.
    fn nested(&mut self) -> Option<&mut Self> {
        match self {
            Self::Service { condition, .. } => Some(condition),
            Self::Choice { window, .. } => Some(window),
            _ => None,
        }
    }

    fn detach(&mut self, fork: &mut OperationFork) {
        if let Self::Signal(voice) = self {
            *voice = voice.fork(fork);
        } else if let Some(operation) = self.token() {
            *operation = fork.fork(operation);
        }
        if let Some(condition) = self.nested() {
            condition.detach(fork);
        }
    }

    pub(crate) fn track(&mut self, scope: &mut OperationScope) -> Result<(), String> {
        if let Some(operation) = self.token() {
            scope.track(operation)?;
        }
        if let Some(condition) = self.nested() {
            condition.track(scope)?;
        }
        Ok(())
    }

    fn poll_operation(&mut self, world: &mut GameWorld) -> Result<bool, String> {
        if let Self::Signal(voice) = self
            && voice.operation.is_pending()
            && voice.signal.load(Ordering::Acquire)
        {
            voice.operation.complete(None)?;
        }
        let operation = self.token().expect("wait has no operation");
        let progress = operation.progress();
        match progress.outcome {
            Some(Outcome::Cancelled) => Err(format!("operation {} was cancelled", operation.id())),
            Some(Outcome::Completed(_)) => match self {
                Self::Choice { window, .. } => window.poll(world),
                _ => Ok(true),
            },
            None => Ok(match self {
                Self::Ready(_) => progress.ready,
                Self::Position(_, target) => progress.ready && progress.position >= *target,
                _ => false,
            }),
        }
    }
}
