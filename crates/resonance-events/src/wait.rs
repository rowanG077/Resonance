//! Scheduler conditions and their read-only oracle snapshots. Observing a wait
//! must never poll it, mutate service state, or retain an operation token.
use crate::{GameWorld, Operation, OperationFork, Outcome};
use resonance_content::{characters, costumes, sound};
use serde::Serialize;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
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
            .filter_map(|(slot, dialogue)| (dialogue.operation.id() == op.id()).then_some(*slot))
            .collect(),
    }
}

// Every ordinary wait contributes its live form and its diagnostic fields.
// Only continuations with non-serializable state need an explicit projection.
macro_rules! waits {
    (
        plain { $($kind:ident $(($($arg:ident: $ty:ty),+))?,)* }
        records { $($record:ident { $($field:ident: $data:ty),+ },)* }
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
            Signal { operation: Operation, signal: Arc<AtomicBool> },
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
                    Self::Signal { operation, signal } => O::Signal {
                        operation: snapshot(operation), signalled: signal.load(Ordering::Acquire),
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

            fn token(&mut self) -> Option<&mut Operation> {
                match self {
                    $(Self::$op(op) |)*
                    Self::Transfer(op) | Self::ReturnZero(op) | Self::Result(op)
                    | Self::Position(op, _) | Self::Choice { result: op, .. }
                    | Self::Signal { operation: op, .. }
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
    plain {
        Voice,
        Tick(wake: u32),
        ControlHandoff(wake: u32),
        ControlReleased,
        ActorMotion(actor: i32),
        DespawnAfterMotion(actor: i32),
        ActorHeading(actor: i32),
        ActorAnimation(actor: i32),
        ActorAnimationFrame(actor: i32, frame: i32),
    }
    records {
        SkitMedia { ready: bool, sound: Option<sound::Key>, position: Option<u32> },
        CameraPath { after: u32, channel: u8 },
        FaceAfterMotion { actor: i32, heading: f32 },
    }
    operations { Complete, Menu, Battle, Ready }
}

impl Wait {
    /// Resume one update after the first observation of readiness.
    pub(crate) fn service(self) -> Self {
        Self::Service {
            condition: Box::new(self),
            ready_at: None,
        }
    }

    pub(crate) fn fork(&self, fork: &mut OperationFork) -> Self {
        let mut branch = self.clone();
        for operation in branch.operations_mut() {
            *operation = fork.fork(operation);
        }
        branch
    }

    /// Prediction must detach exactly the tokens that cancellation owns.
    /// A choice owns its result before any nested window operation.
    pub(crate) fn operations_mut(&mut self) -> impl Iterator<Item = &mut Operation> {
        let mut next = Some(self);
        std::iter::from_fn(move || {
            loop {
                match next.take()? {
                    Self::Service { condition, .. } => next = Some(condition),
                    Self::Choice { result, window } => {
                        next = Some(window);
                        return Some(result);
                    }
                    condition => return condition.token(),
                }
            }
        })
    }

    pub fn poll(&mut self, world: &mut crate::GameWorld) -> Result<bool, String> {
        let operation = match &mut *self {
            Self::Service {
                condition,
                ready_at,
            } => {
                if let Some(ready) = *ready_at {
                    return Ok(world.tick > ready);
                }
                if condition.poll(world)? {
                    *ready_at = Some(world.tick);
                }
                return Ok(false);
            }
            Self::ControlReleased => return Ok(true),
            Self::SkitMedia {
                ready,
                sound,
                position,
            } => {
                let scene = world
                    .skit
                    .as_ref()
                    .ok_or("skit media wait outside a skit")?;
                return Ok(if *ready {
                    scene.media.as_ref().is_none_or(|m| m.ready(world.tick))
                } else if let Some(sound) = sound {
                    scene.media.as_ref().is_some_and(|m| &m.sound == sound)
                } else {
                    scene.media.as_ref().is_none_or(|m| {
                        m.finished(world.tick)
                            || m.ready(world.tick)
                                && position.is_some_and(|p| m.position(world.tick) >= p)
                    })
                });
            }
            Self::Voice => {
                return Ok(world.voice.as_ref().is_none_or(|voice| {
                    if let Some(done) = &voice.completion {
                        done.load(Ordering::Acquire)
                    } else {
                        voice.end_tick.is_some_and(|end| world.tick >= end)
                    }
                }));
            }
            Self::ActorAnimation(id) => {
                return Ok(world
                    .actors
                    .get(id)
                    .and_then(|a| a.animation.as_ref())
                    .is_none_or(|a| {
                        let frame = a.elapsed(world.tick, 0);
                        if a.script_rate() < 0. {
                            frame <= 0.
                        } else {
                            frame >= a.duration_ticks as f32
                        }
                    }));
            }
            Self::ActorAnimationFrame(id, frame) => {
                // Native model time is in 30-Hz authored frames; cooked poses
                // use 60-Hz ticks. This wait tests the integer frame, including
                // a paused final frame, rather than waiting for clip completion.
                return Ok(world
                    .actors
                    .get(id)
                    .and_then(|a| a.animation.as_ref())
                    .is_some_and(|a| {
                        (a.sample(world.tick, 0, a.duration_ticks as f32) / 2.) as i32 == *frame
                    }));
            }
            Self::ActorMotion(id) => return Ok(!world.actor_is_moving(*id)),
            Self::DespawnAfterMotion(id) => {
                if let Some(scene) = &mut world.skit {
                    let Some((&slot, portrait)) = scene.portraits.iter().find(|(_, p)| p.id == *id)
                    else {
                        return Ok(false);
                    };
                    if portrait.motion.is_some() {
                        return Ok(false);
                    }
                    scene.portraits.remove(&slot);
                    return Ok(true);
                }
                if world.actors.get(id).is_some_and(|a| a.motion.is_some()) {
                    return Ok(false);
                }
                world.remove_actor(*id);
                return Ok(true);
            }
            Self::FaceAfterMotion { actor, heading } => {
                let Some(actor) = world.actors.get_mut(actor) else {
                    return Ok(true);
                };
                if actor.motion.is_some() {
                    return Ok(false);
                }
                actor.target_heading = *heading;
                return Ok((actor.heading - *heading + 180.).rem_euclid(360.) - 180. == 0.);
            }
            Self::ActorHeading(id) => {
                return Ok(world
                    .actors
                    .get(id)
                    .is_none_or(|a| (a.target_heading - a.heading).abs() < 0.01));
            }
            Self::StartTransfer(_) => return Ok(false),
            Self::Tick(wake) | Self::ControlHandoff(wake) => {
                return Ok(world.tick >= *wake);
            }
            Self::Camera { after, live_view } => {
                return Ok(world.tick > *after
                    && world.field_camera.as_ref().is_none_or(|rig| {
                        if *live_view {
                            rig.view_settled(world.camera.as_ref())
                        } else {
                            rig.settled()
                        }
                    }));
            }
            Self::CameraPath { after, channel } => {
                return Ok(world.tick > *after
                    && world
                        .field_camera
                        .as_ref()
                        .and_then(|rig| rig.motion.as_ref())
                        .is_none_or(|m| m.settled(*channel)));
            }
            Self::Signal { operation, signal } => {
                if operation.is_pending() && signal.load(Ordering::Acquire) {
                    operation.complete(None)?;
                }
                operation
            }
            condition => condition.token().expect("wait has no operation"),
        };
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
