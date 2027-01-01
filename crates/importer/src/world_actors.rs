//! Native slots and model keys shared by Steam and the GameCube texture mod.
use anyhow::{Context, Result};
use resonance_content::overworld::document;
use symphonia_constants::WorldActorId;

/// After six individually selected actors the archive follows the native
/// selector order, including all nine riders, wake, barrier and portal.
pub fn owners() -> impl Iterator<Item = (usize, WorldActorId)> {
    use WorldActorId::*;
    let leading = [
        EnemySymbol0,
        EnemySymbol1,
        Rheaird,
        Noishe,
        Ship,
        FieldPoint,
    ];
    let remaining = WorldActorId::ALL
        .into_iter()
        .filter(|id| (RheairdExhaust.raw()..=WorldPortal.raw()).contains(&id.raw()));
    leading.into_iter().chain(remaining).enumerate()
}

pub fn source_key(original: u16) -> Result<document::ModelKey> {
    let name = WorldActorId::try_from(original)?
        .resource_name()
        .context("unnamed native world actor")?;
    document::ModelKey::new(format!("world/models/actors/{name}"))
}
