//! Exercise installed scenes and authored modifications through the game.
#[macro_use]
#[path = "../common/mod.rs"]
mod common;

use common::action::{self, Action, Action::*};
use common::{scene::Scene, tech};
use resonance_content::session::SessionData;
use resonance_events::party::Party;
use resonance_game::field::{FieldEntry, FieldInput, FieldSession};
use std::sync::Arc;

mod authored_preparation;
mod characters;
mod classroom_script;
mod example_mods;
mod field_hazards;
mod overworld_assets;
mod skit_timing;
