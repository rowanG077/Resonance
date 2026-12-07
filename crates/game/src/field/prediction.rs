//! One real field step in an isolated, disposable branch. No presentation service
//! receives this session: renderers sample continuous visual endpoints only.
use super::*;
use crate::simulation_memory::Arena;
use resonance_content::diagnostics::speculative;

use resonance_events::{Fork, OperationFork};

/// Separate preallocated regions for a retained endpoint and transient work.
/// Ordinary nested Rust containers use these regions through the application
/// allocator. A region is rewound only after its previous result is dropped.
pub struct PredictionBuffer {
    scene: Arena,
    scratch: Arena,
}
impl PredictionBuffer {
    pub const CAPACITY_PER_SLOT: usize = 64 * 1024 * 1024;

    pub fn new() -> Result<Self> {
        Ok(Self {
            scene: Arena::new(Self::CAPACITY_PER_SLOT)?,
            scratch: Arena::new(Self::CAPACITY_PER_SLOT)?,
        })
    }

    /// All owners in a visit share one operation graph. A held frame keeps
    /// its dependencies even when it has no drawable endpoint.
    pub fn branch<T>(
        &mut self,
        step: impl FnOnce(&mut OperationFork) -> Result<T>,
    ) -> Result<(T, OperationFork)> {
        self.execute(|| {
            let mut sources = OperationFork::default();
            Ok((step(&mut sources)?, sources))
        })?
    }

    pub fn predict(
        &mut self,
        field: &FieldSession,
        input: FieldInput,
    ) -> Result<Option<FieldSession>> {
        self.branch(|sources| field.predict_next(input, sources))
            .map(|(next, _)| next)
    }

    /// Reuse scene storage after the previous endpoint and its derived values
    /// have been dropped. Scratch work never changes scene ownership.
    pub fn execute<T>(&mut self, work: impl FnOnce() -> T) -> Result<T> {
        Ok(self.scene.run(|| speculative(work))?)
    }

    /// Reuse transient storage while the scene endpoint remains alive.
    pub fn scratch<T>(&mut self, work: impl FnOnce() -> T) -> Result<T> {
        Ok(self.scratch.run(|| speculative(work))?)
    }

    /// Retain derived presentation endpoints beside the scene endpoint.
    pub fn retain<T>(&mut self, work: impl FnOnce() -> T) -> Result<T> {
        Ok(self.scene.append(|| speculative(work))?)
    }

    pub fn used_bytes(&self) -> [usize; 2] {
        [self.scene.used(), self.scratch.used()]
    }
}

impl FieldSession {
    fn prediction_available(&self) -> bool {
        let world = &self.live.events.world;
        scene_active(world) && world.screen_request.is_none() && world.battle_request.is_none()
    }

    /// Predict with a copy of current input, never consuming the live input latch.
    /// Scene handoffs retain their committed presentation.
    pub fn predict_next(
        &self,
        input: FieldInput,
        sources: &mut OperationFork,
    ) -> Result<Option<Self>> {
        if !self.prediction_available() {
            return Ok(None);
        }
        let mut next = self.fork(sources);
        next.step(if self.menu_is_open() {
            input.for_menu_prediction()
        } else {
            input
        })?;
        Ok(next.prediction_available().then_some(next))
    }
}
