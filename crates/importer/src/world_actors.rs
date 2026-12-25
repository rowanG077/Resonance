//! Native slots and model keys shared by Steam and the GameCube texture mod.
use anyhow::{Context, Result};
use resonance_content::overworld::document;
use symphonia_constants::WorldActorId;

pub const OWNERS: [(usize, WorldActorId); 20] = [
    (0, WorldActorId::EnemySymbol0),
    (1, WorldActorId::EnemySymbol1),
    (2, WorldActorId::Rheaird),
    (3, WorldActorId::Noishe),
    (4, WorldActorId::Ship),
    (5, WorldActorId::FieldPoint),
    (6, WorldActorId::RheairdExhaust),
    (7, WorldActorId::RheairdRiderLloyd),
    (8, WorldActorId::RheairdRiderColette),
    (9, WorldActorId::RheairdRiderGenis),
    (10, WorldActorId::RheairdRiderRaine),
    (11, WorldActorId::RheairdRiderSheena),
    (12, WorldActorId::RheairdRiderZelos),
    (13, WorldActorId::RheairdRiderPresea),
    (14, WorldActorId::RheairdRiderRegal),
    (15, WorldActorId::RheairdRiderKratos),
    (16, WorldActorId::ShipWake),
    (17, WorldActorId::ShipTravelEffect),
    (18, WorldActorId::FlightBarrier),
    (19, WorldActorId::WorldPortal),
];

pub fn source_key(original: u16) -> Result<document::ModelKey> {
    let name = WorldActorId::try_from(original)?
        .resource_name()
        .context("unnamed native world actor")?;
    document::ModelKey::new(format!("world/models/actors/{name}"))
}
