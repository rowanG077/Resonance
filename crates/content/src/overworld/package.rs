//! Assembled world resources. Original archives and relocations stay in the importer.
use super::*;
use crate::{Required, ScenePart};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone, Serialize)]
pub struct Package {
    pub script: String,
    /// Read-only gameplay tables are shared with each bound world and its travel state.
    pub movement: Arc<MovementParameters>,
    pub encounters: Arc<EncounterTables>,
    pub landmarks: Arc<Landmarks>,
    /// Row-major terrain, both variants prepared even before their story trigger.
    pub worlds: Arc<[Vec<TerrainTile>; 2]>,
    pub visuals: Visuals,
    pub rheairds_item: Option<crate::items::Key>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Visuals {
    /// Four dust sprites used by footsteps on sand and snow.
    pub dust: [String; 4],
    pub models: BTreeMap<document::ModelKey, Arc<Vec<ScenePart>>>,
    /// Selectors used only by original vehicle and encounter recipes.
    pub native_actors: crate::resources::NativeBindings<document::Model>,
    /// Original normal and late-story sky models.
    pub skies: [document::ModelKey; 2],
    /// Horizon RGB values in the same order as the sky models.
    pub sky_fog_colors: [[u8; 3]; 2],
    /// Overworld cinematics selected by scenario scripts.
    #[serde(default)]
    pub cinematics: BTreeMap<document::cinematics::Key, Cinematic>,
}

/// Original archive slots (including gaps) become prepared actors. The camera
/// remains on its original 30 Hz clock, advancing twice by 0.25 per update.
pub type Cinematic = document::Presentation<crate::camera_motion::CameraMotion, Vec<ScenePart>>;
pub type TerrainTile = document::Tile<TileResources>;
pub type TileResources = document::Terrain<collision_mesh::Mesh>;

#[symphonia_script::asset(strict)]
pub struct CinematicDialogue<V = crate::sound::Key, S = crate::characters::Key> {
    pub tick: u32,
    pub duration: u16,
    pub speaker: S,
    pub voice: V,
    pub text: String,
}
impl Cinematic {
    pub fn validate(&self, contains: impl Fn(&str) -> bool + Copy) -> Result<()> {
        self.presentation.validate(&self.actors)?;
        self.camera.validate()?;
        (self.camera.duration_frames() > 0. && self.camera.duration_frames() <= 18000.)
            .require("invalid world cinematic duration")?;
        (!self.actors.is_empty()).require("empty world cinematic actors")?;
        for (&index, parts) in &self.actors {
            ((1..=9).contains(&index) && !parts.is_empty())
                .require("invalid cinematic actor slot")?;
            for part in parts {
                part.validate(contains)?;
            }
        }
        CinematicDialogue::validate_all(&self.dialogue, self.camera.duration_frames() * 2.)
    }
}

impl CinematicDialogue {
    /// Document admission uses the longest possible movie. After capture
    /// the camera supplies the exact final tick.
    pub(super) fn validate_all(dialogue: &[Self], last: f32) -> Result<()> {
        dialogue
            .windows(2)
            .all(|p| p[0].tick < p[1].tick)
            .require("unordered cinematic dialogue")?;
        for line in dialogue {
            (line.tick > 0
                && line.tick as f32 <= last
                && (1..=255).contains(&line.duration)
                && !line.text.is_empty()
                && line.text.len() <= 512)
                .require("invalid cinematic dialogue")?;
        }
        Ok(())
    }
}

impl Package {
    /// Validate gameplay and presentation semantics against the current prepared
    /// resources. Named documents have no cooker inventory or provenance gate.
    pub fn validate_content(&self, contains: impl Fn(&str) -> bool + Copy) -> Result<()> {
        crate::library::validate_path(&self.script)?;
        contains(&self.script).require("world event dependencies are incomplete")?;
        self.movement.validate()?;
        self.landmarks.validate()?;
        for floor in self
            .landmarks
            .worlds
            .iter()
            .flatten()
            .filter_map(|l| l.flight_floor)
        {
            (floor.height + self.movement.flight_clearance <= self.movement.maximum_altitude)
                .require("landmark flight floor exceeds the maximum altitude")?;
        }
        for world in self.worlds.iter() {
            (world.len() == TILE_COLUMNS * TILE_ROWS).require("incomplete world terrain")?;
            for (index, tile) in world.iter().enumerate() {
                (TileCoordinate::new(tile.column, tile.row)?.index() == index)
                    .require("unordered world terrain")?;
                for variant in tile.variants() {
                    (!variant.parts.is_empty()).require("empty world terrain")?;
                    for part in &variant.parts {
                        part.validate(contains)?;
                    }
                }
            }
        }
        self.visuals
            .skies
            .iter()
            .all(|key| self.visuals.models.contains_key(key))
            .require("world sky models are missing")?;
        for path in &self.visuals.dust {
            crate::validate_asset_path(path)?;
            contains(path).require("world dust texture is missing")?;
        }
        for part in self.visuals.models.values().flat_map(|parts| parts.iter()) {
            part.validate(contains)?;
        }
        for scene in self.visuals.cinematics.values() {
            scene.validate(contains)?;
        }
        Ok(())
    }
}
