//! World terrain and travel tables shared by cooking and gameplay.
//! Coordinates use the original world plane: horizontal X/Z followed by height.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
pub mod collision_mesh;
pub mod encounters;
pub use encounters::EncounterTables;
mod movement;
mod surface;
pub use movement::{
    CameraDistances, CollisionSettings, FlightZone, FlightZones, MountDistances, MovementParameters,
};
pub use surface::TerrainSurface;
mod position;
pub use position::{Position, TileCoordinate, World};
mod travel;
pub use travel::{MapDisplay, Mount, TravelState};
pub mod landmarks;
pub use landmarks::{
    EntryOverride, EntryPlacement, FlightFloor, Guidepost, Interaction, Landmark, Landmarks,
    Marker, PartyCharacter, ShipCameraClearance, ShopVariant,
};
mod cinematic;
pub mod document;
mod package;
pub use cinematic::*;
pub use package::{Cinematic, CinematicDialogue, Package, TerrainTile, TileResources, Visuals};

pub const TILE_COLUMNS: usize = 12;
pub const TILE_ROWS: usize = 9;
pub const TILE_SIZE: f32 = 6400.;
pub const WORLD_WIDTH: f32 = TILE_SIZE * TILE_COLUMNS as f32;
pub const WORLD_DEPTH: f32 = TILE_SIZE * TILE_ROWS as f32;
pub const AREA_COLUMNS: usize = 24;
pub const AREA_ROWS: usize = 18;
pub const SURFACES: usize = TerrainSurface::ALL.len();
pub const TERRAINS: usize = 10;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Terrain {
    Grassland,
    Road,
    Wasteland,
    Snowfield,
    Desert,
    Forest,
    DeepForest,
    Beach,
    Bridge,
    Mountains,
}
impl Terrain {
    pub const ALL: [Self; TERRAINS] = [
        Self::Grassland,
        Self::Road,
        Self::Wasteland,
        Self::Snowfield,
        Self::Desert,
        Self::Forest,
        Self::DeepForest,
        Self::Beach,
        Self::Bridge,
        Self::Mountains,
    ];

    pub fn index(self) -> usize {
        self as usize
    }
}
