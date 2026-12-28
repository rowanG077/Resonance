//! High-level field data. Coordinates retain the authored Z-up world space.
use crate::{ScenePart, validate_asset_path};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_constants::{ActorSelector, FieldModelId};

pub mod attachments;
pub mod collision_mesh;
pub mod document;
pub mod doors;
pub mod settings;

/// Script extension: keep an actor centred on the player while following.
pub const ANCHORED_PLAYER_BEHAVIOR: u8 = symphonia_constants::ActorBehavior::AnchoredToPlayer.raw();
/// Reserved resource range for static scenery, separate from character models.
pub const SCENERY_RESOURCE_BASE: u32 = 0x1000_0000;
/// Ordinary actor models embedded in a field archive, addressed by signed script IDs.
pub const LOCAL_MODEL_RESOURCES: std::ops::Range<u32> = 0xffee_0000..0xffef_0000;
/// Shared save-point model, addressed by the field service rather than scripts.
pub const SAVE_POINT_RESOURCE: u32 = FieldModelId::SavePoint.raw();
/// Character-specific field service animations, separate from script banks.
pub const FIELD_SERVICE_MOTION_RESOURCE_BASE: u32 = 0x2100_0000;
/// Shared automatic flight accessory (native col_wing resource).
pub const COLETTE_WINGS_RESOURCE: u32 = FieldModelId::ColetteWingsId570425344.raw();
/// Standalone script models cannot collide with automatic party model IDs.
pub const STANDALONE_MODEL_RESOURCE_BASE: u32 = 0x2400_0000;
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
#[repr(u16)]
pub enum ServiceMotion {
    OpenDoor = 20,
    PullDoor = 24,
    HoldBlock = 32,
    PushBlock = 36,
    PullBlock = 40,
    CastRing = 52,
}
impl ServiceMotion {
    pub const ALL: [Self; 6] = [
        Self::OpenDoor,
        Self::PullDoor,
        Self::HoldBlock,
        Self::PushBlock,
        Self::PullBlock,
        Self::CastRing,
    ];
}
/// Select one declared clip without conflating equal source files or different slots.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceMotionBinding {
    #[asset_schema(as = "crate::media::links::Motion")]
    pub motion: String,
    pub slot: u16,
}
impl ServiceMotionBinding {
    pub fn matches(&self, clip: &crate::SceneClip) -> bool {
        clip.motion == self.motion && clip.resource_slot == self.slot
    }
}

/// One model part's authored material orders. Actor bodies and outlines use two parts.
pub const MODEL_DRAW_SPAN: u32 = 1 << 16;

/// Field submission stages; each actor stage reserves both body and outline ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum DrawStage {
    Background = 0,
    SecondaryBackground = 1,
    Actors = 2,
    Foreground = 4,
    /// Reserved for the native late actor pass, not yet represented by field actors.
    LateActors = 5,
    TranslucentScenery = 7,
}

impl DrawStage {
    pub const fn offset(self) -> u32 {
        self as u32 * MODEL_DRAW_SPAN
    }

    pub const fn scenery(section: u16) -> Option<Self> {
        match section {
            0 => Some(Self::Background),
            10 => Some(Self::SecondaryBackground),
            12 => Some(Self::Foreground),
            2 => Some(Self::TranslucentScenery),
            _ => None,
        }
    }
}
/// Reserved script actor ID for an authored scenery section.
pub fn scenery_actor(section: u16) -> i32 {
    match section {
        0 => ActorSelector::MainScenery.raw(),
        10 => ActorSelector::SecondScenery.raw(),
        2 => ActorSelector::ThirdScenery.raw(),
        12 => ActorSelector::FourthScenery.raw(),
        _ => -((SCENERY_RESOURCE_BASE + u32::from(section)) as i32),
    }
}

/// Native field treasure models: ordinary, reinforced and bag-shaped.
pub const TREASURE_RESOURCE_BASE: u32 = 0x7fff_0100;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct CollisionGroup {
    /// Surface classification and collision query mask used by field services.
    pub surface: u32,
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<[u16; 3]>,
}

/// Ground that carries the player along a world axis until an obstacle or shore.
pub const SLIDING_SURFACE: u32 = 1 << 23;

#[derive(Clone, Copy)]
#[repr(u32)]
pub enum CollisionQuery {
    All = 0,
    Player = 1 << 19,
    Enemy = (1 << 19) | (1 << 20),
    Block = 1 << 21,
}

impl CollisionQuery {
    pub fn accepts(self, surface: u32) -> bool {
        surface & self as u32 == 0
    }
}

impl CollisionGroup {
    pub fn validate(&self) -> Result<()> {
        // Authored empty groups retain their slot and surface classification.
        ensure!(
            self.vertices.len() <= 65536,
            "invalid collision vertex count"
        );
        ensure!(
            self.triangles.len() <= 65536,
            "invalid collision triangle count"
        );
        ensure!(
            self.vertices.iter().flatten().all(|v| v.is_finite()),
            "nonfinite collision vertex"
        );
        ensure!(
            self.triangles
                .iter()
                .flatten()
                .all(|v| usize::from(*v) < self.vertices.len()),
            "collision index exceeds vertices"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldAssets {
    #[serde(skip)]
    pub joint_mappings: std::sync::Arc<BTreeMap<String, String>>,
    pub key: document::Key,
    pub ring_scenery: RingScenery,
    pub battle_music: Option<crate::music::Key>,
    pub script: String,
    /// Repeating panorama drawn behind the field scenery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panorama: Option<String>,
    /// Reflective water drawn over the authored lake bed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water: Option<FieldWater>,
    #[serde(default, skip_serializing_if = "FieldEnvironment::is_empty")]
    pub environment: FieldEnvironment,
    pub parts: Vec<ScenePart>,
    pub ground: Vec<CollisionGroup>,
    pub regions: Vec<CollisionGroup>,
    pub doors: Vec<Door>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub camera_tracks: BTreeMap<u32, crate::camera_motion::CameraMotion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texture_animations: Vec<FieldTextureAnimation>,
    #[serde(default)]
    pub actors: Vec<ActorAssets>,
    /// Explicit native selector routing; values are current model catalogue handles.
    #[serde(skip)]
    pub model_bindings: BTreeMap<u32, u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dynamic_resources: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub local_resources: BTreeSet<u32>,
    /// Geometry recipes requiring a caller texture binding before instantiation.
    pub unbound_geometry: Vec<UnboundGeometry>,
    pub contact_shadow: ContactShadow,
    pub toon_ramp: String,
    pub effects: String,
    pub blink: crate::effect::BlinkCycle,
    #[serde(default)]
    pub particles: BTreeMap<i32, crate::effect::FlutterRecipe>,
    pub overlays: BTreeMap<i32, String>,
    #[serde(default)]
    pub save_point_tutorial: Vec<crate::font::TextSpan>,
    #[serde(default)]
    pub save_point_unlock: Vec<crate::font::TextSpan>,
    #[serde(default)]
    pub save_point_no_gem: Vec<crate::font::TextSpan>,
}

/// A literal or a live rendering setting. Actor and texture targets share these inputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(from = "render_value::Authored", into = "render_value::Authored")]
pub enum RenderValue {
    Fixed(i32),
    Setting(u8),
    SettingOffset { slot: u8, offset: i32 },
}
impl RenderValue {
    pub fn resolve(&self, settings: &BTreeMap<i32, i32>) -> i32 {
        match *self {
            Self::Fixed(value) => value,
            Self::Setting(slot) => settings.get(&i32::from(slot)).copied().unwrap_or(0),
            Self::SettingOffset { slot, offset } => settings
                .get(&i32::from(slot))
                .copied()
                .unwrap_or(0)
                .wrapping_add(offset),
        }
    }
}

mod environment;
mod render_value;
pub use environment::*;

mod texture_animation;
pub use texture_animation::{
    FieldTextureAnimation, FieldTextureWave, TextureAnimationState, TextureClock, TextureControl,
    TextureMotion,
};

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct FieldWater {
    pub height: f32,
    /// Minimum and maximum XY corners in field coordinates.
    pub bounds: [[f32; 2]; 2],
    pub tint: [f32; 4],
    /// Scenery and scripted actors reflected alongside the controlled character.
    pub reflected_actors: Vec<i32>,
    /// Scenery authored solely for the reflected view, hidden in the main view.
    pub reflection_only_actors: Vec<i32>,
}

/// A scenery hinge and the standing pose used to open it before a field exit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Door {
    pub bone: u16,
    pub position: [f32; 3],
    pub approach: [f32; 3],
    pub heading: f32,
    pub pull: bool,
    pub angle: f32,
}

/// A soft textured ground quad, positioned from an animated actor joint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ContactShadow<Image = String> {
    #[asset_schema(as = "crate::media::links::ImageFile")]
    pub texture: Image,
    pub uv_size: [f32; 2],
    pub half_size: f32,
    pub height_offset: f32,
    pub alpha: u8,
    pub anchor_node: u16,
}

impl<Image: AsRef<str>> ContactShadow<Image> {
    pub fn validate(&self) -> Result<()> {
        validate_asset_path(self.texture.as_ref())?;
        ensure!(
            self.uv_size
                .iter()
                .all(|v| v.is_finite() && *v > 0. && *v <= 1.)
                && self.half_size.is_finite()
                && (0. ..=1024.).contains(&self.half_size)
                && self.height_offset.is_finite()
                && (0. ..=32.).contains(&self.height_offset),
            "invalid contact shadow recipe"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorAssets {
    pub resource: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<crate::characters::Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_resource: Option<u32>,
    pub parts: Vec<ScenePart>,
    pub collision: ModelCollision,
    /// Attachment geometry disabled when this field actor is created.
    #[serde(default)]
    pub hidden_nodes: Vec<u16>,
}

/// Actor-local geometry: native package slots 29 (floors) and 30 (solid volumes).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelCollision {
    pub floors: Vec<CollisionGroup>,
    pub solids: Vec<CollisionGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct UnboundGeometry {
    pub resource: u32,
    /// Physical scene descriptors retain meshes, draw recipes and palette requirements.
    pub scenes: Vec<String>,
}

impl FieldAssets {
    pub fn set_save_point_text(&mut self, text: settings::SavePointText) {
        self.save_point_tutorial = text.tutorial.0;
        self.save_point_unlock = text.unlock.0;
        self.save_point_no_gem = text.no_gem.0;
    }

    fn all_parts(&self) -> impl Iterator<Item = &ScenePart> {
        self.parts
            .iter()
            .chain(self.actors.iter().flat_map(|actor| &actor.parts))
    }

    fn all_parts_mut(&mut self) -> impl Iterator<Item = &mut ScenePart> {
        self.parts
            .iter_mut()
            .chain(self.actors.iter_mut().flat_map(|actor| &mut actor.parts))
    }

    pub fn references(&self) -> impl Iterator<Item = &str> {
        [
            &self.script,
            &self.contact_shadow.texture,
            &self.toon_ramp,
            &self.effects,
        ]
        .into_iter()
        .chain(self.panorama.iter())
        .chain(self.environment.textures())
        .chain(
            self.unbound_geometry
                .iter()
                .flat_map(|geometry| &geometry.scenes),
        )
        .chain(self.overlays.values())
        .chain(self.particles.values().map(|recipe| &recipe.texture))
        .map(String::as_str)
        .chain(self.all_parts().flat_map(|part| {
            std::iter::once(&part.mesh)
                .chain(&part.textures)
                .map(String::as_str)
                .chain(part.clips.iter().map(|clip| clip.motion.as_str()))
        }))
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(water) = &self.water {
            ensure!(
                water.height.is_finite()
                    && water
                        .bounds
                        .iter()
                        .flatten()
                        .chain(&water.tint)
                        .all(|v| v.is_finite())
                    && (0..2).all(|i| water.bounds[0][i] < water.bounds[1][i])
                    && water.tint[..3].iter().all(|v| *v >= 0.)
                    && (0. ..=1.).contains(&water.tint[3]),
                "invalid field water plane"
            );
        }
        self.environment.validate()?;
        for animation in &self.texture_animations {
            animation.validate()?;
        }
        for actor in &self.actors {
            for group in actor.collision.floors.iter().chain(&actor.collision.solids) {
                group.validate()?;
            }
        }
        for track in self.camera_tracks.values() {
            track.validate()?;
        }
        for actor in &self.actors {
            ensure!(
                actor.parts.len() <= 2
                    && actor.parts.iter().all(|part| {
                        part.resource < 2
                            && part.materials.iter().all(|material| {
                                material.draw_order / MODEL_DRAW_SPAN == u32::from(part.resource)
                            })
                    }),
                "field actor exceeds its body/outline draw range"
            );
        }
        for part in &self.parts {
            ensure!(
                DrawStage::scenery(part.resource).is_some_and(|stage| {
                    part.materials
                        .iter()
                        .all(|material| material.draw_order / MODEL_DRAW_SPAN == stage as u32)
                }),
                "invalid field scenery draw range; recook the field"
            );
        }
        validate_asset_path(&self.script)?;
        self.blink.validate()?;
        ensure!(self.doors.len() <= 128, "too many scenery doors");
        let mut hinges = std::collections::BTreeSet::new();
        for door in &self.doors {
            ensure!(
                hinges.insert(door.bone)
                    && self
                        .parts
                        .iter()
                        .any(|part| part.resource == 0
                            && usize::from(door.bone) < part.bone_names.len())
                    && door
                        .position
                        .iter()
                        .chain(&door.approach)
                        .all(|v| v.is_finite())
                    && (0. ..360.).contains(&door.heading)
                    && (1. ..=180.).contains(&door.angle.abs()),
                "invalid scenery door"
            );
        }
        if let Some(path) = &self.panorama {
            validate_asset_path(path)?;
        }
        let mut geometry_resources = std::collections::BTreeSet::new();
        for geometry in &self.unbound_geometry {
            ensure!(
                geometry_resources.insert(geometry.resource)
                    && !self
                        .actors
                        .iter()
                        .any(|actor| actor.resource == geometry.resource)
                    && !geometry.scenes.is_empty(),
                "duplicate or empty unbound geometry"
            );
            for scene in &geometry.scenes {
                validate_asset_path(scene)?;
            }
        }
        let shadow = &self.contact_shadow;
        validate_asset_path(&self.toon_ramp)?;
        validate_asset_path(&self.effects)?;
        ensure!(self.particles.len() <= 256, "too many particle recipes");
        settings::validate_save_point(
            &self.model_bindings,
            [
                &self.save_point_tutorial,
                &self.save_point_unlock,
                &self.save_point_no_gem,
            ],
        )?;
        for overlay in self.overlays.values() {
            validate_asset_path(overlay)?;
        }
        for recipe in self.particles.values() {
            recipe.validate()?;
        }

        shadow.validate()?;

        for group in self.ground.iter().chain(&self.regions) {
            group.validate()?;
        }
        for part in self.all_parts() {
            part.validate(|_| true)?;
        }
        for actor in &self.actors {
            ensure!(
                actor.parts.first().is_some_and(|part| actor
                    .hidden_nodes
                    .iter()
                    .all(|node| usize::from(*node) < part.bone_names.len())),
                "invalid initial actor visibility"
            );
        }
        Ok(())
    }
}

impl crate::ScenePart {
    /// Preview and battle tools can prepare a part outside an admitted library.
    /// Check the same binding as the schema without rewriting the model.
    pub(crate) fn validate_textures(&self, mut read: impl crate::media::Reader) -> Result<()> {
        for texture in &self.textures {
            crate::media::validate_reference(texture)?;
            crate::media::links::check("texture", texture, Some(&read.resolve(texture)?))?;
        }
        Ok(())
    }

    pub fn validate(&self, available: impl Fn(&str) -> bool) -> Result<()> {
        self.validate_definition(available)?;
        self.secondary_motion.prepare(&self.bone_names)?;
        ensure!(
            self.material_nodes.is_empty() || self.material_nodes.len() == self.materials.len(),
            "field material node mapping is incomplete"
        );
        ensure!(
            self.material_nodes
                .iter()
                .flatten()
                .all(|node| usize::from(*node) < self.bone_names.len()),
            "field material node index exceeds skeleton"
        );
        Ok(())
    }

    /// Metadata admission validates authored values without reading every GLB.
    pub fn validate_definition(&self, available: impl Fn(&str) -> bool) -> Result<()> {
        self.secondary_motion.validate()?;
        for clip in &self.clips {
            crate::animation::validate_reference(&clip.motion)?;
            ensure!(
                available(&clip.motion),
                "field animation is missing from dependency inventory"
            );
            self.secondary_motion
                .validate_selection(&clip.pose_chains)?;
        }
        ensure!(!self.mesh.contains('#'), "expected a model mesh path");
        crate::media::validate_reference(&self.mesh)?;
        ensure!(
            available(&self.mesh),
            "field mesh is missing from dependency inventory"
        );
        for texture in &self.textures {
            crate::media::validate_reference(texture)?;
            ensure!(
                available(texture),
                "field texture is missing from dependency inventory"
            );
        }
        ensure!(
            self.translation.iter().all(|v| v.is_finite()),
            "invalid field translation"
        );
        for material in &self.materials {
            ensure!(
                material
                    .color
                    .iter()
                    .chain(&material.multiply)
                    .all(|b| b.texture < self.textures.len()),
                "invalid field material texture"
            );
        }
        Ok(())
    }
}

/// Prepared local geometry used by field ring effects.
pub const RING_BEAM_RESOURCE: u32 = LOCAL_MODEL_RESOURCES.start;
pub const RING_BOMB_RESOURCE: u32 = LOCAL_MODEL_RESOURCES.start + 12;

/// Room scenery required by abilities that use local geometry.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RingScenery {
    #[default]
    None,
    Bomb,
    Bubble,
    Sunlight,
}
impl RingScenery {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }
}
