//! Assembled world resources. Original archives and relocations stay in the importer.
use super::*;
use crate::{ScenePart, field::CollisionGroup};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone, Serialize)]
pub struct Package {
    pub script: String,
    /// Read-only gameplay tables are shared with each bound world and its travel state.
    pub movement: Arc<MovementParameters>,
    pub encounters: Arc<EncounterTables>,
    pub landmarks: Arc<Landmarks>,
    /// Row-major terrain, both variants prepared even before their story trigger.
    pub worlds: [Vec<TerrainTile>; 2],
    pub visuals: Visuals,
    pub rheairds_item: Option<crate::items::Key>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Visuals {
    /// Four dust sprites used by footsteps on sand and snow.
    pub dust: [String; 4],
    pub models: BTreeMap<document::ModelKey, Vec<ScenePart>>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cinematic {
    pub world: World,
    pub return_state: Option<TravelState>,
    pub sky: bool,
    pub camera_shake: Option<u32>,
    pub completion: document::cinematics::Completion,
    pub presentation: CinematicPresentation,
    /// Resource frames at 30 Hz. The native camera advances twice by 0.25
    /// on each 60 Hz world update; actor clips use the same authored clock.
    pub camera: crate::camera_motion::CameraMotion,
    /// Original archive indices, including gaps and non-actor members.
    pub actors: BTreeMap<u8, Vec<ScenePart>>,
    #[serde(default)]
    pub dialogue: Vec<CinematicDialogue>,
}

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
        requirements! {
            "invalid world cinematic duration" =>
                self.camera.duration_frames() > 0., self.camera.duration_frames() <= 18000.;
            "empty world cinematic actors" => !self.actors.is_empty();
        }
        for (&index, parts) in &self.actors {
            requirements!("invalid cinematic actor slot" =>
                (1..=9).contains(&index), !parts.is_empty()
            );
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
        requirements!("unordered cinematic dialogue" =>
            dialogue.windows(2).all(|p| p[0].tick < p[1].tick)
        );
        for line in dialogue {
            requirements!("invalid cinematic dialogue" =>
                line.tick > 0, line.tick as f32 <= last,
                (1..=255).contains(&line.duration),
                !line.text.is_empty(), line.text.len() <= 512
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TerrainTile {
    pub column: u8,
    pub row: u8,
    pub base: TileResources,
    pub alternate: Option<TileResources>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TileResources {
    pub ground: Vec<CollisionGroup>,
    /// Local world plane; the renderer supplies wrapped tile placement.
    pub parts: Vec<ScenePart>,
}

impl Package {
    /// Validate gameplay and presentation semantics against the current prepared
    /// resources. Named documents have no cooker inventory or provenance gate.
    pub fn validate_content(&self, contains: impl Fn(&str) -> bool + Copy) -> Result<()> {
        crate::library::validate_path(&self.script)?;
        ensure!(
            contains(&self.script),
            "world event dependencies are incomplete"
        );
        self.movement.validate()?;
        self.landmarks.validate()?;
        for floor in self
            .landmarks
            .worlds
            .iter()
            .flatten()
            .filter_map(|l| l.flight_floor)
        {
            requirements!("landmark flight floor exceeds the maximum altitude" =>
                floor.height + self.movement.flight_clearance <= self.movement.maximum_altitude
            );
        }
        for world in &self.worlds {
            requirements!("incomplete world terrain" => world.len() == TILE_COLUMNS * TILE_ROWS);
            for (index, tile) in world.iter().enumerate() {
                requirements!("unordered world terrain" =>
                    TileCoordinate::new(tile.column, tile.row)?.index() == index
                );
                for variant in std::iter::once(&tile.base).chain(&tile.alternate) {
                    requirements!("empty world terrain" =>
                        !variant.ground.is_empty(), !variant.parts.is_empty()
                    );
                    for group in &variant.ground {
                        group.validate()?;
                        TerrainSurface::from_index(group.surface)?;
                    }
                    for part in &variant.parts {
                        part.validate(contains)?;
                    }
                }
            }
        }
        requirements!("world sky models are missing" =>
            self.visuals
                .skies
                .iter()
                .all(|key| self.visuals.models.contains_key(key))
        );
        for path in &self.visuals.dust {
            crate::validate_asset_path(path)?;
            ensure!(contains(path), "world dust texture is missing");
        }
        for part in self.visuals.models.values().flatten() {
            part.validate(contains)?;
        }
        for scene in self.visuals.cinematics.values() {
            scene.validate(contains)?;
        }
        Ok(())
    }
}
