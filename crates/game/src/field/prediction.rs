//! One real field step in an isolated, disposable branch. No presentation service
//! receives this session: renderers sample continuous visual endpoints only.
use super::*;

// Like the event world's state declaration, each field names how it crosses
// the prediction boundary. All operation owners share one fork, in field order.
// Scene constructors default transient state unless an initializer is given.
macro_rules! scene_state {
    (@initial) => { Default::default() };
    (@initial $value:expr) => { $value };
    (@snapshot $source:expr, $fork:ident, copy) => { $source };
    (@snapshot $source:expr, $fork:ident, clone) => { $source.clone() };
    (@snapshot $source:expr, $fork:ident, fork) => { $source.fork_for_prediction($fork) };
    (@snapshot $source:expr, $fork:ident, optional) => {
        $source.as_ref().map(|value| value.fork_for_prediction($fork))
    };
    (@snapshot $source:expr, $fork:ident, players) => {
        $source.iter().map(|(&slot, player)| (slot, player.fork_for_prediction($fork))).collect()
    };
    (@snapshot $source:expr, $fork:ident, handle) => { $fork.fork(&$source) };
    (@snapshot $source:expr, $fork:ident, acknowledgement) => {
        $source.as_ref().map(|done| $fork.fork_flag(done))
    };
    (@snapshot $source:expr, $fork:ident, operation) => {
        $source.as_ref().map(|op| $fork.fork(op))
    };
    (@snapshot $source:expr, $fork:ident, transition) => {
        $source.as_ref().map(|value| resonance_events::FieldTransition {
            operation: $fork.fork(&value.operation),
            ..value.clone()
        })
    };
    (@constructor [] $($fields:tt)*) => {};
    (@constructor [$new:ident($($args:tt)*)] $($field:ident $(= $value:expr)?,)*) => {
        fn $new($($args)*) -> Self {
            Self { $($field: $crate::field::scene_state!(@initial $($value)?),)* }
        }
    };
    ($(#[$attr:meta])* $vis:vis struct $name:ident {
        $($(#[$doc:meta])* $scope:vis $field:ident: $ty:ty $(= $value:expr)? => $policy:ident,)*
    } $(fn $new:ident($($args:tt)*))?) => {
        $(#[$attr])*
        $vis struct $name {
            $($(#[$doc])* $scope $field: $ty,)*
        }
        impl $name {
            $crate::field::scene_state!(@constructor [$($new($($args)*))?] $($field $(= $value)?,)*);
            pub fn fork_for_prediction(&self, fork: &mut resonance_events::OperationFork) -> Self {
                Self {
                    $($field: $crate::field::scene_state!(@snapshot self.$field, fork, $policy),)*
                }
            }
        }
    };
}
pub(crate) use scene_state;

/// Separate preallocated regions for a retained endpoint and transient work.
/// Ordinary nested Rust containers use these regions through the application
/// allocator. A region is rewound only after its previous result is dropped.
pub struct PredictionBuffer {
    scene: crate::simulation_memory::Arena,
    scratch: crate::simulation_memory::Arena,
}
impl PredictionBuffer {
    pub const CAPACITY_PER_SLOT: usize = 64 * 1024 * 1024;

    pub fn new() -> Result<Self> {
        Ok(Self {
            scene: crate::simulation_memory::Arena::new(Self::CAPACITY_PER_SLOT)?,
            scratch: crate::simulation_memory::Arena::new(Self::CAPACITY_PER_SLOT)?,
        })
    }

    pub fn predict(&mut self, field: &FieldSession, input: FieldInput) -> Result<FieldPrediction> {
        self.execute(|| field.predict_next(input))?
    }

    /// Reuse scene storage after the previous endpoint and its derived values
    /// have been dropped. Scratch work never changes scene ownership.
    pub fn execute<T>(&mut self, work: impl FnOnce() -> T) -> Result<T> {
        Ok(self
            .scene
            .run(|| resonance_content::diagnostics::speculative(work))?)
    }

    /// Reuse transient storage while the scene endpoint remains alive.
    pub fn scratch<T>(&mut self, work: impl FnOnce() -> T) -> Result<T> {
        Ok(self
            .scratch
            .run(|| resonance_content::diagnostics::speculative(work))?)
    }

    /// Retain derived presentation endpoints beside the scene endpoint.
    pub fn retain<T>(&mut self, work: impl FnOnce() -> T) -> Result<T> {
        Ok(self
            .scene
            .append(|| resonance_content::diagnostics::speculative(work))?)
    }

    pub fn used_bytes(&self) -> [usize; 2] {
        [self.scene.used(), self.scratch.used()]
    }
}

/// Retain the isolated scene and the service inputs used to predict it.
/// A handoff has no drawable state but still needs dependency invalidation.
pub struct FieldPrediction {
    pub state: Option<FieldSession>,
    sources: resonance_events::OperationFork,
}
impl FieldPrediction {
    pub fn sources_unchanged(&self) -> bool {
        self.sources.sources_unchanged()
    }
}

impl FieldSession {
    fn prediction_available(&self) -> bool {
        let world = &self.events.world;
        scene_active(world) && world.screen_request.is_none() && world.battle_request.is_none()
    }

    /// Predict with a copy of current input, never consuming the live input latch.
    /// Scene handoffs retain their committed presentation.
    pub fn predict_next(&self, input: FieldInput) -> Result<FieldPrediction> {
        let mut fork = resonance_events::OperationFork::default();
        let state = if self.prediction_available() {
            let mut state = self.fork_for_prediction(&mut fork);
            state.step(if self.menu_is_open() {
                input.for_menu_prediction()
            } else {
                input
            })?;
            state.prediction_available().then_some(state)
        } else {
            None
        };
        // Retain observed service dependencies even when the next step hands off.
        Ok(FieldPrediction {
            state,
            sources: fork,
        })
    }
}
