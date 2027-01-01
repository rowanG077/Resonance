//! Scenario assembly and checkpoints shared by event unit and integration tests.
pub mod bytecode;
pub mod commands;
pub mod fixture;
pub mod formation;
mod launch;
#[path = "../../../game/tests/common/menu_party.rs"]
pub mod menu_fixture;
pub mod model;
mod timeline;

pub use commands::Operand;
pub(crate) use commands::commands;
pub(crate) use launch::{checkpoints, scene, scenes};
pub use launch::{pairs, program};
pub use timeline::{Timeline, trace};

use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
use std::sync::Arc;
use symphonia_script::Program;

#[track_caller]
pub fn runtime(
    program: Arc<Program>,
    resources: impl Into<Arc<ResourceLibrary>>,
    world: GameWorld,
) -> EventRuntime {
    scene! { from world; using resources; linked: program; }
}
