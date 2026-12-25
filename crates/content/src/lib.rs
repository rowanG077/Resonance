//! Cooked asset contracts shared by the importer and game.
pub(crate) mod defaults;
pub mod diagnostics;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
pub mod action;
pub mod animation;
pub mod appearance;
pub mod arte;
pub mod battle_action;
pub mod battle_audio;
pub mod battle_conditions;
pub mod battle_defense_system;
pub mod battle_effect;
pub mod battle_enemy;
pub mod battle_event;
pub mod battle_formation;
pub mod battle_martial;
pub mod battle_model;
pub mod battle_motion;
pub mod battle_normal;
pub mod battle_profile;
pub mod battle_projectile;
pub mod battle_recoil;
pub mod battle_rules;
pub mod battle_scene;
pub mod battle_stage;
pub mod battle_ui;
pub mod battle_unison;
pub mod battle_victory;
pub mod battle_voice;
pub mod camera_motion;
pub mod characters;
mod collision_mesh;
pub mod cooking;
pub mod costumes;
pub mod credits;
pub mod effect;
pub mod ex_skills;
pub mod field;
pub mod field_audio;
pub mod figurine;
pub use resonance_audio::flac;
pub mod font;
pub mod foraging;
pub mod game_over;
pub mod grade;
pub mod input;
pub mod input_prompts;
pub mod items;
pub mod library;
pub mod localization;
pub mod menu;
pub mod menu_data;
pub mod model_behavior;
pub(crate) mod model_parts;
pub mod model_preview;
pub mod monster;
pub mod movie;
pub mod music;
pub mod overworld;
pub mod physical_scene;
pub mod preparation;
pub mod prepared;
pub mod random;
pub mod resources;
pub mod scenario;
pub(crate) mod scene_clips;
mod scene_materials;
pub mod secondary_motion;
pub mod session;
pub mod skit;
pub mod sound;
pub mod startup;
mod text;
pub mod texture;
mod texture_timeline;
pub mod titles;
mod ui_art;

pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 480;
/// Authored animation time unit; simulation runs at its separate NTSC cadence.
pub const ANIMATION_HZ: f32 = 60.;
/// Scene rows retained inside the full-height UI/movie framebuffer.
pub const SCENE_HEIGHT: u32 = 448;

pub use startup::boot::Sequence as BootAssets;

pub fn validate_asset_path(name: &str) -> anyhow::Result<()> {
    let path = std::path::Path::new(name);
    anyhow::ensure!(
        !name.is_empty()
            && !name.contains(['\\', ':', '#'])
            && !path.is_absolute()
            && path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
        "unsafe asset path {name}"
    );
    Ok(())
}

pub type TitleAssets = Vec<startup::Artwork>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ScenePart {
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub resource: u16,
    pub mesh: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub textures: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "scene_materials"
    )]
    pub materials: Vec<SceneMaterial>,
    #[serde(default, skip_serializing_if = "AppearanceTextures::is_empty")]
    pub appearance: Option<AppearanceTextures>,
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub translation: [f32; 3],
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "scene_clips")]
    pub clips: Vec<SceneClip>,
    /// Validated curves captured with this prepared scene; never serialized.
    #[serde(skip)]
    pub prepared_motions: Option<Arc<PreparedMotions>>,
    #[serde(skip)]
    pub prepared_geometry: Option<Arc<field::attachments::Geometry>>,
    /// Play the field's default clip from scene entry, independently of actors.
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub autoplay: bool,
    /// Begin each field pose at rest, then overlay the active clips in slot order.
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub reset_pose: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texture_animations: Vec<TextureAnimation>,
    /// Prepared from the mesh's indexed nodes; the GLB owns joint names.
    #[serde(skip)]
    pub bone_names: Vec<String>,
    /// Prepared from each mesh node's nearest indexed GLB ancestor. A node
    /// toggle hides its attached geometry without hiding skeletal children.
    #[serde(skip)]
    pub material_nodes: Vec<Vec<u16>>,
    /// Color for untextured draws in this layer's inverted outline hull.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline_color: Option<[u8; 4]>,
    #[serde(
        default,
        skip_serializing_if = "secondary_motion::Definition::is_empty"
    )]
    pub secondary_motion: secondary_motion::Definition,
}

pub(crate) type MotionSources =
    std::collections::BTreeMap<String, (Arc<[u8]>, animation::NamedMotion)>;
type PreparedClip = (SceneClip, Arc<[u8]>, Arc<animation::Motion>);

type BoundMotion = (Arc<[u8]>, Arc<animation::Motion>);

#[derive(Debug)]
pub struct PreparedMotions {
    bones: Vec<String>,
    clips: Vec<Option<PreparedClip>>,
    _sources: Vec<Arc<animation::NamedMotion>>,
}

/// Captured inputs are the same by identity or, after a fresh read, by content.
/// Every prepared-value cache validates reuse against its source this way.
pub fn same_bytes(a: &Arc<[u8]>, b: &Arc<[u8]>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

impl ScenePart {
    pub(crate) fn retained_motion(
        &self,
        index: usize,
    ) -> Option<(&Arc<[u8]>, &Arc<animation::Motion>)> {
        let prepared = self.prepared_motions.as_ref()?;
        let (clip, bytes, motion) = prepared.clips.get(index)?.as_ref()?;
        (prepared.bones == self.bone_names && self.clips.get(index) == Some(clip))
            .then_some((bytes, motion))
    }

    pub fn prepared_motion(
        &self,
        index: usize,
        bytes: &Arc<[u8]>,
    ) -> Option<Arc<animation::Motion>> {
        let (captured, motion) = self.retained_motion(index)?;
        same_bytes(captured, bytes).then(|| motion.clone())
    }

    pub fn motion_for_skeleton(
        &self,
        index: usize,
        bytes: &Arc<[u8]>,
        skeleton: &animation::Skeleton,
    ) -> anyhow::Result<Arc<animation::Motion>> {
        if skeleton
            .bones
            .iter()
            .map(|bone| &bone.name)
            .eq(&self.bone_names)
            && let Some(motion) = self.prepared_motion(index, bytes)
        {
            return Ok(motion);
        }
        let clip = self
            .clips
            .get(index)
            .ok_or_else(|| anyhow::anyhow!("missing scene clip {index}"))?;
        Ok(Arc::new(clip.decode_for_skeleton(bytes, skeleton)?))
    }

    /// Rendering consumes the exact snapshot prepared with this descriptor.
    pub fn prepared_motion_snapshot(&self) -> Option<Vec<Arc<animation::Motion>>> {
        (0..self.clips.len())
            .map(|index| {
                self.retained_motion(index)
                    .map(|(_, motion)| motion.clone())
            })
            .collect()
    }

    /// Bind required motions once for both gameplay timing and rendering.
    pub(crate) fn prepare_motions(
        &mut self,
        mut read: impl FnMut(&str) -> anyhow::Result<Arc<[u8]>>,
        context: &str,
    ) -> anyhow::Result<()> {
        use anyhow::Context;
        let mut sources = MotionSources::new();
        let mut motions = Vec::with_capacity(self.clips.len());
        for clip in &self.clips {
            let bound = clip
                .bind_captured(read(&clip.motion)?, &self.bone_names, &mut sources)
                .with_context(|| format!("{context} {}", clip.motion))?;
            motions.push(Some(bound));
        }
        self.retain_motions(motions);
        Ok(())
    }

    /// Every supplied curve has been validated against this part's bone names.
    pub(crate) fn retain_motions(&mut self, motions: Vec<Option<BoundMotion>>) {
        self.retain_motions_with_sources(motions, Vec::new());
    }

    pub(crate) fn retain_motions_with_sources(
        &mut self,
        motions: Vec<Option<BoundMotion>>,
        sources: Vec<Arc<animation::NamedMotion>>,
    ) {
        assert_eq!(motions.len(), self.clips.len());
        if motions.is_empty() {
            self.prepared_motions = None;
            return;
        }
        self.prepared_motions = Some(Arc::new(PreparedMotions {
            bones: self.bone_names.clone(),
            _sources: sources,
            clips: self
                .clips
                .iter_mut()
                .zip(motions)
                .map(|(clip, data)| {
                    data.map(|(bytes, motion)| {
                        clip.duration_seconds = motion.duration_frames / animation::FRAME_HZ;
                        (clip.clone(), bytes, motion)
                    })
                })
                .collect(),
        }));
    }

    pub(crate) fn prepare_geometry(&mut self, geometry: Arc<field::attachments::Geometry>) {
        self.bone_names = geometry.bone_names.clone();
        self.material_nodes = geometry.material_nodes.clone();
        self.prepared_geometry = Some(geometry);
    }

    pub fn prepare_bones(&mut self, mesh: &[u8]) -> anyhow::Result<()> {
        self.prepared_geometry = None;
        (self.bone_names, self.material_nodes) = animation::scene_nodes_from_glb(mesh)?;
        Ok(())
    }

    pub fn outline_color_for(&self, material: &SceneMaterial) -> Option<[u8; 4]> {
        self.outline_color
            .filter(|_| material.color.is_none() && material.multiply.is_none())
    }
}

/// Optional vertical atlas channels supplied by character model metadata.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct AppearanceTextures {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eyes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouth: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<AtlasChannel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub costume: Option<usize>,
}
impl AppearanceTextures {
    fn is_empty(value: &Option<Self>) -> bool {
        value.as_ref().is_none_or(|value| {
            value.eyes.is_none()
                && value.mouth.is_none()
                && value.variant.is_none()
                && value.costume.is_none()
        })
    }
}
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct AtlasChannel {
    pub texture: usize,
    pub frames: u8,
}

/// Sampled UV translations at the scene's 60 Hz clock, with an optional intro.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct TextureAnimation<Texture = usize> {
    #[serde(default, skip_serializing_if = "texture_timeline::no_target")]
    pub texture: Texture,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub delay_ticks: u32,
    #[serde(
        default,
        rename = "loop_from",
        skip_serializing_if = "crate::defaults::is_default"
    )]
    pub loop_start: usize,
    #[serde(rename = "sequence", with = "texture_timeline")]
    pub offsets: Vec<[f32; 2]>,
    pub interpolation: TextureInterpolation,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TextureInterpolation {
    Step,
    Scroll,
}

/// Travel between periodic UV samples, which can restart several repeats apart.
pub fn wrapped_scroll_delta(delta: f32) -> f32 {
    if delta.abs() > 0.75 {
        delta - delta.round()
    } else {
        delta
    }
}

impl<Texture> TextureAnimation<Texture> {
    pub fn is_scroll(&self) -> bool {
        self.interpolation == TextureInterpolation::Scroll
    }
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.offsets.is_empty()
                && self.offsets.len() <= 36000
                && self.loop_start < self.offsets.len()
                && self.offsets.iter().flatten().all(|v| v.is_finite()),
            "invalid texture animation"
        );
        Ok(())
    }

    /// Requires an animation checked with `Self::validate`.
    pub fn offset(&self, tick: u64) -> [f32; 2] {
        let elapsed = tick.saturating_sub(u64::from(self.delay_ticks));
        let length = self.offsets.len() as u64;
        let start = self.loop_start as u64;
        let index = if elapsed < length {
            elapsed
        } else {
            start + (elapsed - start) % (length - start)
        };
        self.offsets[index as usize]
    }
}

/// Joint maps are immutable across aliases; editors copy only when changing one.
pub type JointMap = Arc<std::collections::BTreeMap<String, Option<String>>>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneClip {
    /// Shared authored curves, independent of the geometry and scene instance.
    pub motion: String,
    /// Overrides for model-joint -> clip-joint binding; null leaves a joint at rest.
    /// Other joints bind by name, so ordinary compatible rigs need no table.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub joints: JointMap,
    pub resource_slot: u16,
    /// Prepared from the current motion file. Editable bindings omit this value.
    #[serde(default, skip_serializing_if = "SceneClip::duration_is_derived")]
    pub duration_seconds: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation_resource: Option<u32>,
    /// Named hair/cloth chains that use their pose-attraction setting for this clip.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pose_chains: Vec<String>,
}
impl SceneClip {
    pub(crate) fn bind_captured(
        &self,
        bytes: Arc<[u8]>,
        bones: &[String],
        sources: &mut MotionSources,
    ) -> anyhow::Result<BoundMotion> {
        if !sources
            .get(&self.motion)
            .is_some_and(|(old, _)| same_bytes(old, &bytes))
        {
            sources.insert(
                self.motion.clone(),
                (bytes.clone(), animation::NamedMotion::decode(&bytes)?),
            );
        }
        let motion = sources[&self.motion].1.bind_shared(bones, &self.joints)?;
        Ok((bytes, motion))
    }

    pub fn decode_for_skeleton(
        &self,
        bytes: &[u8],
        skeleton: &animation::Skeleton,
    ) -> anyhow::Result<animation::Motion> {
        self.decode_motion(
            bytes,
            &skeleton
                .bones
                .iter()
                .map(|bone| bone.name.clone())
                .collect::<Vec<_>>(),
        )
    }

    pub fn decode_motion(
        &self,
        bytes: &[u8],
        bones: &[String],
    ) -> anyhow::Result<animation::Motion> {
        animation::NamedMotion::decode(bytes)?.bind(bones, &self.joints)
    }

    fn duration_is_derived(duration: &f32) -> bool {
        *duration == 0.
    }

    pub fn duration_ticks(&self) -> u32 {
        (self.duration_seconds * ANIMATION_HZ).round() as u32
    }
}

/// Ordinary material recipes. Original GPU command words stay in the importer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct SceneMaterial {
    #[serde(default, skip_serializing_if = "SceneImage::is_palette")]
    pub image: SceneImage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<TextureBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiply: Option<TextureBinding>,
    #[serde(
        default = "defaults::enabled",
        skip_serializing_if = "defaults::is_enabled"
    )]
    pub vertex_color: bool,
    /// Add ambient light to baked vertex RGB before sampling the texture.
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub additive_light: bool,
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub blend: bool,
    /// Add the alpha-weighted source colour without dimming the background.
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub additive: bool,
    /// Discard fragments whose sampled alpha is below this byte value.
    #[serde(
        default = "default_alpha_cutoff",
        skip_serializing_if = "is_default_alpha_cutoff"
    )]
    pub alpha_cutoff: u8,
    #[serde(
        default = "defaults::enabled",
        skip_serializing_if = "defaults::is_enabled"
    )]
    pub depth_write: bool,
    #[serde(default, skip_serializing_if = "is_back_cull")]
    pub cull: CullFace,
    /// Derived from each mesh assignment in the grouped material wire.
    #[serde(skip)]
    pub draw_order: u32,
}

impl SceneMaterial {
    pub(crate) fn with_draw_order(mut self, draw_order: u32) -> Self {
        self.draw_order = draw_order;
        self
    }
}

fn default_alpha_cutoff() -> u8 {
    1
}
fn is_default_alpha_cutoff(value: &u8) -> bool {
    *value == default_alpha_cutoff()
}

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
pub enum SceneImage {
    #[default]
    Palette,
    Capture,
}
impl SceneImage {
    fn is_palette(&self) -> bool {
        *self == Self::Palette
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CullFace {
    #[default]
    Back,
    Front,
    None,
}
fn is_back_cull(cull: &CullFace) -> bool {
    *cull == CullFace::Back
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct TextureBinding {
    pub texture: usize,
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub wrap_u: TextureWrap,
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub wrap_v: TextureWrap,
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub nearest_min: bool,
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub nearest_mag: bool,
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub mipmapped: bool,
    /// The fraction (numerator, denominator) per axis by which mesh coordinates
    /// were multiplied when the texture was stored at another size. The console
    /// wraps with `coordinate & (size - 1)`, so a repeating texture whose size is
    /// not a power of two is stored as the larger image it effectively shows.
    /// Animated offsets are multiplied by the same fraction.
    #[serde(
        default = "TextureBinding::unscaled",
        skip_serializing_if = "TextureBinding::is_unscaled"
    )]
    pub scale: [[u32; 2]; 2],
}
impl TextureBinding {
    pub fn unscaled() -> [[u32; 2]; 2] {
        [[1; 2]; 2]
    }
    fn is_unscaled(scale: &[[u32; 2]; 2]) -> bool {
        *scale == Self::unscaled()
    }
    /// An authored coordinate offset in the stored image's coordinates.
    pub fn scaled(&self, offset: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|axis| offset[axis] * self.scale[axis][0] as f32 / self.scale[axis][1] as f32)
    }
}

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
pub enum TextureWrap {
    Clamp,
    #[default]
    Repeat,
    Mirror,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct CameraKey {
    pub time: f32,
    pub position: [f32; 3],
    pub target: [f32; 3],
    /// Camera-local orientation in the game's Z-up coordinates (XYZW).
    pub orientation: [f32; 4],
}

impl CameraKey {
    pub fn looking_at(time: f32, position: [f32; 3], target: [f32; 3]) -> Self {
        let forward = (glam::Vec3::from_array(target) - glam::Vec3::from_array(position))
            .try_normalize()
            .unwrap_or(glam::Vec3::Y);
        let up = if forward.cross(glam::Vec3::Z).length_squared() > 1e-8 {
            glam::Vec3::Z
        } else {
            glam::Vec3::Y
        };
        let view = glam::camera::rh::view::look_to_mat4(position.into(), forward, up);
        Self {
            time,
            position,
            target,
            orientation: glam::Quat::from_mat4(&view.inverse()).to_array(),
        }
    }

    pub fn up(&self) -> [f32; 3] {
        (glam::Quat::from_array(self.orientation) * glam::Vec3::Y).to_array()
    }
}

#[cfg(feature = "test-support")]
pub mod test_support;

pub mod options;
pub mod strategy;

#[cfg(test)]
mod battle_authoring_tests;

#[cfg(test)]
mod texture_interpolation_tests {
    use super::*;
    #[test]
    fn cooked_texture_interpolation_is_required_and_round_trips() {
        let mut data = serde_json::json!({"texture":0,"sequence":[[0.,0.],[0.125,0.]]});
        assert!(serde_json::from_value::<TextureAnimation>(data.clone()).is_err());
        data["interpolation"] = "legacy".into();
        assert!(serde_json::from_value::<TextureAnimation>(data.clone()).is_err());
        for mode in [TextureInterpolation::Step, TextureInterpolation::Scroll] {
            data["interpolation"] = serde_json::to_value(mode).unwrap();
            let animation: TextureAnimation = serde_json::from_value(data.clone()).unwrap();
            assert_eq!(animation.is_scroll(), mode == TextureInterpolation::Scroll);
            assert_eq!(serde_json::to_value(animation).unwrap(), data);
        }
    }
}
