//! Resource names for the world marker bindings.
use anyhow::{Context, Result};
use resonance_content::overworld::document;
use symphonia_constants::{SylvarantMarkerId, TetheAllaMarkerId};

fn source_name(world: usize, id: u8) -> Option<&'static str> {
    match world {
        0 => SylvarantMarkerId::try_from(id)
            .ok()
            .and_then(SylvarantMarkerId::resource_name),
        1 => TetheAllaMarkerId::try_from(id)
            .ok()
            .and_then(TetheAllaMarkerId::resource_name),
        _ => None,
    }
}
pub fn source_key(world: usize, id: u8) -> Result<document::ModelKey> {
    let name =
        source_name(world, id).context("native world marker has no maintained source name")?;
    document::ModelKey::new(format!("world/models/markers/{name}"))
}
