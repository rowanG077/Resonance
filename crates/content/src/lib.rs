//! Cooked asset contracts shared by the importer and game.

// Keep table order and the list used for validation, iteration and lookups
// in lockstep. Explicit discriminants (native IDs) need not be consecutive.
macro_rules! asset_choices {
    // Associate menu labels or native selectors with their actual cases.
    (mapped $method:ident -> $value:ty;
        $(#[$attr:meta])* pub enum $name:ident {
            $($(#[$variant_attr:meta])* $variant:ident => $label:literal),+ $(,)?
        }
    ) => {
        asset_choices! {
            $(#[$attr])* pub enum $name { $($(#[$variant_attr])* $variant),+ }
        }
        impl $name {
            pub fn $method(self) -> $value {
                match self { $(Self::$variant => $label),+ }
            }
        }
    };
    // When the same cases are visible to scripts, use the Rust discriminants
    // and names for their tags. Serde naming applies only to the asset format.
    (script; $(#[$attr:meta])* pub enum $name:ident { $($variant:ident),+ $(,)? }) => {
        asset_choices! { $(#[$attr])* pub enum $name { $($variant),+ } }
        impl $name {
            pub const SCRIPT_VARIANTS: &'static [symphonia_script::authored::NativeVariant] = &[
                $(symphonia_script::authored::NativeVariant {
                    name: stringify!($variant), tag: Self::$variant as i32, payload: &[],
                }),+
            ];
        }
    };
    (
        $(#[$attr:meta])*
        pub enum $name:ident {
            $($(#[$variant_attr:meta])* $variant:ident $(= $id:literal)?),+ $(,)?
        }
    ) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize,
                 symphonia_script::AssetSchema)]
        $(#[$attr])*
        pub enum $name {
            $($(#[$variant_attr])* $variant $(= $id)?),+
        }
        impl $name {
            pub const ALL: [Self; [$(stringify!($variant)),+].len()] = [$(Self::$variant),+];
        }
    };
}

// A resource's normal entry is named after its family. An explicit filename
// handles shared directories and families with a different wire name.
macro_rules! resource_paths {
    ($family:literal, $root:literal) => {
        resource_paths!($family, $root, concat!($family, ".jsonc"));
    };
    ($family:literal, $root:literal, $entry:expr) => {
        const FAMILY: &'static str = $family;
        const ROOT: &'static str = $root;
        const ENTRY: &'static str = $entry;
    };
    ($record:ident as $key:ident; $($paths:tt)+) => {
        pub type $key = $crate::resources::Key<$record>;
        impl $crate::resources::Resource for $record {
            resource_paths!($($paths)+);
        }
    };
}

pub(crate) mod defaults;
pub mod diagnostics;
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
pub mod media;
pub mod menu;
pub mod menu_data;
pub mod menu_screen;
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

pub use resonance_formats::validate_asset_path;

/// A non-empty region fully contained in the declared atlas.
fn contains_rect([width, height]: [u32; 2], [x, y, w, h]: [u32; 4]) -> bool {
    w > 0
        && h > 0
        && x.checked_add(w).is_some_and(|right| right <= width)
        && y.checked_add(h).is_some_and(|bottom| bottom <= height)
}

/// One component of a SymphoniaScript module or entry name.
fn script_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        && bytes.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

pub type TitleAssets = Vec<startup::Artwork>;

#[symphonia_script::asset(omit_none)]
pub struct ScenePart {
    #[serde(default, skip_serializing_if = "defaults::is_default")]
    pub resource: u16,
    #[asset_schema(as = "crate::media::links::MeshFile")]
    pub mesh: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[asset_schema(as = "Vec<crate::media::links::Texture>")]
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
    pub outline_color: Option<[u8; 4]>,
    #[serde(
        default,
        skip_serializing_if = "secondary_motion::Definition::is_empty"
    )]
    pub secondary_motion: secondary_motion::Definition,
}

/// A preparation owns parsed GLBs for as long as it needs to bind their clips.
/// A new capture of the same path can contain different bytes.
pub type MotionSources = std::collections::BTreeMap<media::StorageKey, MotionSource>;

pub struct MotionSource {
    bytes: Arc<[u8]>,
    pub bank: animation::Bank,
    clips: std::collections::BTreeMap<Option<String>, Arc<animation::NamedMotion>>,
}

impl MotionSource {
    pub fn capture<'a>(
        sources: &'a mut MotionSources,
        reference: &animation::MotionRef,
        bytes: &Arc<[u8]>,
    ) -> anyhow::Result<&'a mut Self> {
        let file = &reference.source;
        if !sources
            .get(file)
            .is_some_and(|source| same_bytes(&source.bytes, bytes))
        {
            sources.insert(
                file.clone(),
                Self {
                    bytes: bytes.clone(),
                    bank: animation::Bank::parse(bytes)?,
                    clips: Default::default(),
                },
            );
        }
        Ok(sources.get_mut(file).unwrap())
    }

    pub fn named(
        &mut self,
        reference: &animation::MotionRef,
    ) -> anyhow::Result<Arc<animation::NamedMotion>> {
        if let Some(clip) = self.clips.get(&reference.clip) {
            return Ok(clip.clone());
        }
        let clip = Arc::new(self.bank.named(reference.clip.as_deref())?);
        self.clips.insert(reference.clip.clone(), clip.clone());
        Ok(clip)
    }
}
/// Public names stay on SceneClip for gameplay bindings. The selected clip
/// and GLB together identify the input to a prepared motion.
#[derive(Debug, Clone)]
pub(crate) struct MotionInput {
    reference: animation::MotionRef,
    bytes: Arc<[u8]>,
}

type PreparedClip = (SceneClip, MotionInput, Arc<animation::Motion>);

type BoundMotion = (MotionInput, Arc<animation::Motion>);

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
    ) -> Option<(&MotionInput, &Arc<animation::Motion>)> {
        let prepared = self.prepared_motions.as_ref()?;
        let (clip, input, motion) = prepared.clips.get(index)?.as_ref()?;
        (prepared.bones == self.bone_names && self.clips.get(index) == Some(clip))
            .then_some((input, motion))
    }

    pub(crate) fn prepared_motion(
        &self,
        index: usize,
        input: &MotionInput,
    ) -> Option<Arc<animation::Motion>> {
        let (captured, motion) = self.retained_motion(index)?;
        (captured.reference == input.reference && same_bytes(&captured.bytes, &input.bytes))
            .then(|| motion.clone())
    }

    pub fn motion_for_skeleton(
        &self,
        index: usize,
        read: impl media::Reader,
        skeleton: &animation::Skeleton,
    ) -> anyhow::Result<Arc<animation::Motion>> {
        let clip = self
            .clips
            .get(index)
            .ok_or_else(|| anyhow::anyhow!("missing scene clip {index}"))?;
        let input = clip.capture(read)?;
        if skeleton
            .bones
            .iter()
            .map(|bone| &bone.name)
            .eq(&self.bone_names)
            && let Some(motion) = self.prepared_motion(index, &input)
        {
            return Ok(motion);
        }
        Ok(Arc::new(clip.decode_for_skeleton(&input, skeleton)?))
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
        mut read: impl media::Reader,
        context: &str,
    ) -> anyhow::Result<()> {
        use anyhow::Context;
        let mut sources = MotionSources::new();
        let mut motions = Vec::with_capacity(self.clips.len());
        for clip in &self.clips {
            let bound = clip
                .capture(&mut read)
                .and_then(|input| clip.bind_captured(input, &self.bone_names, &mut sources))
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
                    data.map(|(input, motion)| {
                        clip.duration_seconds = motion.duration_frames / animation::FRAME_HZ;
                        (clip.clone(), input, motion)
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
#[symphonia_script::asset(omit_none)]
pub struct AppearanceTextures {
    pub eyes: Option<usize>,
    pub mouth: Option<usize>,
    pub variant: Option<AtlasChannel>,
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
#[symphonia_script::asset(Copy, PartialEq, Eq)]
pub struct AtlasChannel {
    pub texture: usize,
    pub frames: u8,
}

/// Sampled UV translations at the scene's 60 Hz clock, with an optional intro.
#[symphonia_script::asset]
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

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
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

#[symphonia_script::asset(omit_none, strict, PartialEq)]
pub struct SceneClip {
    /// Shared authored curves, independent of the geometry and scene instance.
    #[asset_schema(as = "crate::media::links::Motion")]
    pub motion: String,
    /// Overrides for model-joint -> clip-joint binding; null leaves a joint at rest.
    /// Other joints bind by name, so ordinary compatible rigs need no table.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub joints: JointMap,
    pub resource_slot: u16,
    /// Prepared from the current motion file. Editable bindings omit this value.
    #[serde(default, skip_serializing_if = "SceneClip::duration_is_derived")]
    pub duration_seconds: f32,
    pub animation_resource: Option<u32>,
    /// Named hair/cloth chains that use their pose-attraction setting for this clip.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pose_chains: Vec<String>,
}
impl SceneClip {
    pub(crate) fn capture(&self, mut read: impl media::Reader) -> anyhow::Result<MotionInput> {
        let reference = read.resolve(&self.motion)?.motion()?;
        let bytes = read.read(&self.motion)?;
        Ok(MotionInput { reference, bytes })
    }

    pub(crate) fn bind_captured(
        &self,
        input: MotionInput,
        bones: &[String],
        sources: &mut MotionSources,
    ) -> anyhow::Result<BoundMotion> {
        let motion = MotionSource::capture(sources, &input.reference, &input.bytes)?
            .named(&input.reference)?
            .bind_shared(bones, &self.joints)?;
        Ok((input, motion))
    }

    pub fn read_for_skeleton(
        &self,
        read: impl media::Reader,
        skeleton: &animation::Skeleton,
    ) -> anyhow::Result<animation::Motion> {
        self.decode_for_skeleton(&self.capture(read)?, skeleton)
    }

    fn decode_for_skeleton(
        &self,
        input: &MotionInput,
        skeleton: &animation::Skeleton,
    ) -> anyhow::Result<animation::Motion> {
        let bones = skeleton
            .bones
            .iter()
            .map(|bone| bone.name.clone())
            .collect::<Vec<_>>();
        animation::Bank::parse(&input.bytes)?
            .named(input.reference.clip.as_deref())?
            .bind(&bones, &self.joints)
    }

    fn duration_is_derived(duration: &f32) -> bool {
        *duration == 0.
    }

    pub fn duration_ticks(&self) -> u32 {
        (self.duration_seconds * ANIMATION_HZ).round() as u32
    }
}

/// Ordinary material recipes. Original GPU command words stay in the importer.
#[symphonia_script::asset(omit_none, PartialEq, Eq)]
pub struct SceneMaterial {
    #[serde(default, skip_serializing_if = "SceneImage::is_palette")]
    pub image: SceneImage,
    pub color: Option<TextureBinding>,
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

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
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

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq, Hash)]
pub enum CullFace {
    #[default]
    Back,
    Front,
    None,
}
fn is_back_cull(cull: &CullFace) -> bool {
    *cull == CullFace::Back
}

#[symphonia_script::asset(PartialEq, Eq)]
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

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum TextureWrap {
    Clamp,
    #[default]
    Repeat,
    Mirror,
}

#[symphonia_script::asset]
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
