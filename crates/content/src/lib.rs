//! Cooked asset contracts shared by the importer and game.

// Gameplay cases use the same staged assertions in unit and integration builds.
#[cfg(any(test, feature = "test-support"))]
mod scenarios;
#[cfg(any(test, feature = "test-support"))]
pub use symphonia_script::observe;

/// Validate named rules in order, preserving each diagnostic as the root cause.
/// Terms short-circuit so a bounds check can guard a later indexed access.
#[macro_export]
macro_rules! requirements {
    ($($label:literal $(, $arg:expr)* => $($term:expr),+);+ $(;)?) => {
        $(::anyhow::ensure!($($term)&&+, $label $(, $arg)*);)+
    };
}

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
use anyhow::{Context, Result};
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
#[cfg(test)]
mod model_parts;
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
#[cfg(test)]
mod scene_clips;
#[cfg(test)]
mod scene_materials;
pub mod secondary_motion;
pub mod session;
pub mod skit;
pub mod sound;
pub mod startup;
mod text;
pub mod texture;
mod texture_timeline;
pub use texture_timeline::{TextureSequence, TextureStep};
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

#[symphonia_script::asset(Default, sparse)]
pub struct ScenePart {
    pub resource: u16,
    #[required]
    #[asset_schema(as = "crate::media::links::MeshFile")]
    pub mesh: String,
    #[asset_schema(as = "Vec<crate::media::links::Texture>")]
    pub textures: Vec<String>,
    /// One material per GLB mesh, indexed in the order of the mesh array.
    pub materials: Vec<SceneMaterial>,
    #[serde(default, skip_serializing_if = "AppearanceTextures::is_empty")]
    pub appearance: Option<AppearanceTextures>,
    pub translation: [f32; 3],
    #[asset_schema(as = "Vec<SceneClip>")]
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "SceneClip::bindings"
    )]
    pub clips: Vec<SceneClip>,
    /// Validated curves captured with this prepared scene; never serialized.
    #[serde(skip)]
    pub prepared_motions: Option<Arc<PreparedMotions>>,
    #[serde(skip)]
    pub prepared_geometry: Option<Arc<field::attachments::Geometry>>,
    /// Play the field's default clip from scene entry, independently of actors.
    pub autoplay: bool,
    /// Begin each field pose at rest, then overlay the active clips in slot order.
    pub reset_pose: bool,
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
    ) -> Result<&'a mut Self> {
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
    ) -> Result<Arc<animation::NamedMotion>> {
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
    // Field caches keep only weak links. A live clip owns its decoded source.
    source: Option<Arc<animation::NamedMotion>>,
}

type BoundMotion = (Arc<MotionInput>, Arc<animation::Motion>);

#[derive(Debug)]
pub struct PreparedMotions {
    bones: Vec<String>,
    clips: Vec<Option<(SceneClip, BoundMotion)>>,
}

/// Captured inputs are the same by identity or, after a fresh read, by content.
/// Every prepared-value cache validates reuse against its source this way.
pub fn same_bytes(a: &Arc<[u8]>, b: &Arc<[u8]>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

impl ScenePart {
    pub fn references(&self) -> impl Iterator<Item = &str> {
        std::iter::once(&self.mesh)
            .chain(&self.textures)
            .chain(self.clips.iter().map(|clip| &clip.motion))
            .map(String::as_str)
    }

    // A prepared curve belongs to both its authored request and this bone
    // order. Check the skeleton once for a bulk binding or render snapshot.
    fn retained_clips(&self) -> impl ExactSizeIterator<Item = Option<&BoundMotion>> {
        let prepared = self
            .prepared_motions
            .as_ref()
            .filter(|prepared| prepared.bones == self.bone_names);
        self.clips.iter().enumerate().map(move |(index, clip)| {
            let (request, bound) = prepared?.clips.get(index)?.as_ref()?;
            (request == clip).then_some(bound)
        })
    }

    pub(crate) fn retained_motion(&self, index: usize) -> Option<&BoundMotion> {
        self.retained_clips().nth(index).flatten()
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

    pub fn matches_skeleton(&self, skeleton: &animation::Skeleton) -> bool {
        self.bone_names.iter().eq(skeleton.names())
    }

    pub fn motion_for_skeleton(
        &self,
        index: usize,
        read: impl media::Reader,
        skeleton: &animation::Skeleton,
    ) -> Result<Arc<animation::Motion>> {
        let clip = self
            .clips
            .get(index)
            .with_context(|| format!("missing scene clip {index}"))?;
        let input = clip.capture(read)?;
        if self.matches_skeleton(skeleton)
            && let Some(motion) = self.prepared_motion(index, &input)
        {
            return Ok(motion);
        }
        Ok(Arc::new(clip.decode_for_skeleton(&input, skeleton)?))
    }

    /// Rendering consumes the exact snapshot prepared with this descriptor.
    pub fn prepared_motion_snapshot(&self) -> Option<Vec<Arc<animation::Motion>>> {
        self.retained_clips()
            .map(|clip| Some(clip?.1.clone()))
            .collect()
    }

    /// Bind required motions once for both gameplay timing and rendering.
    pub(crate) fn prepare_motions(
        &mut self,
        mut read: impl media::Reader,
        context: &str,
    ) -> Result<()> {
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
        assert_eq!(motions.len(), self.clips.len());
        if motions.is_empty() {
            self.prepared_motions = None;
            return;
        }
        self.prepared_motions = Some(Arc::new(PreparedMotions {
            bones: self.bone_names.clone(),
            clips: self
                .clips
                .iter_mut()
                .zip(motions)
                .map(|(clip, data)| {
                    data.map(|bound| {
                        clip.duration_seconds = bound.1.duration_frames / animation::FRAME_HZ;
                        (clip.clone(), bound)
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

    pub fn prepare_bones(&mut self, mesh: &[u8]) -> Result<()> {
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
#[symphonia_script::asset(omit_none, Default, PartialEq)]
pub struct AppearanceTextures {
    pub eyes: Option<usize>,
    pub mouth: Option<usize>,
    pub variant: Option<AtlasChannel>,
    pub costume: Option<usize>,
}
impl AppearanceTextures {
    fn is_empty(value: &Option<Self>) -> bool {
        value.as_ref().is_none_or(defaults::is_default)
    }
}
#[symphonia_script::asset(Copy, PartialEq, Eq)]
pub struct AtlasChannel {
    pub texture: usize,
    pub frames: u8,
}

/// UV translations at the scene's 60 Hz clock, with an optional intro.
#[symphonia_script::asset(sparse(delay_ticks))]
pub struct TextureAnimation<Texture = usize> {
    #[serde(default, skip_serializing_if = "texture_timeline::no_target")]
    pub texture: Texture,
    pub delay_ticks: u32,
    #[serde(
        default,
        rename = "loop_from",
        skip_serializing_if = "crate::defaults::is_default"
    )]
    pub loop_start: usize,
    pub sequence: TextureSequence,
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
    pub fn validate(&self) -> Result<()> {
        anyhow::ensure!(
            self.loop_start < self.sequence.ticks(),
            "invalid texture animation"
        );
        Ok(())
    }

    /// Requires an animation checked with `Self::validate`.
    pub fn offset(&self, tick: u64) -> [f32; 2] {
        let elapsed = tick.saturating_sub(u64::from(self.delay_ticks));
        let length = self.sequence.ticks() as u64;
        let start = self.loop_start as u64;
        let index = if elapsed < length {
            elapsed
        } else {
            start + (elapsed - start) % (length - start)
        };
        self.sequence.offset(index as usize)
    }
}

/// Joint maps are immutable across aliases; editors copy only when changing one.
pub type JointMap = Arc<std::collections::BTreeMap<String, Option<String>>>;

#[symphonia_script::asset(strict, sparse, Default, PartialEq)]
pub struct SceneClip {
    /// Shared authored curves, independent of the geometry and scene instance.
    #[required]
    #[asset_schema(as = "crate::media::links::Motion")]
    pub motion: String,
    /// Overrides for model-joint -> clip-joint binding; null leaves a joint at rest.
    /// Other joints bind by name, so ordinary compatible rigs need no table.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub joints: JointMap,
    #[required]
    pub resource_slot: u16,
    /// Prepared from the current motion file. Editable bindings omit this value.
    pub duration_seconds: f32,
    pub animation_resource: Option<u32>,
    /// Named hair/cloth chains that use their pose-attraction setting for this clip.
    pub pose_chains: Vec<String>,
}
impl SceneClip {
    /// One row addresses one slot. Keep declaration order for autoplay and
    /// first-match lookups. Equal joint maps share storage until edited.
    fn bindings<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<Self>, D::Error> {
        use serde::{Deserialize, de::Error};
        use std::collections::BTreeSet;
        let mut clips = Vec::<Self>::deserialize(input)?;
        let mut requests = BTreeSet::new();
        let mut joints = BTreeSet::new();
        for clip in &mut clips {
            animation::validate_reference(&clip.motion).map_err(D::Error::custom)?;
            let target = (clip.animation_resource, clip.resource_slot);
            if !requests.insert(target) {
                return Err(D::Error::custom(format!(
                    "duplicate animation request {:?}/{}",
                    target.0, target.1
                )));
            }
            if let Some(shared) = joints.get(&clip.joints) {
                clip.joints = Arc::clone(shared);
            } else {
                joints.insert(clip.joints.clone());
            }
        }
        Ok(clips)
    }

    pub(crate) fn capture(&self, mut read: impl media::Reader) -> Result<Arc<MotionInput>> {
        let reference = read.resolve(&self.motion)?.motion()?;
        let bytes = read.read(&self.motion)?;
        Ok(Arc::new(MotionInput {
            reference,
            bytes,
            source: None,
        }))
    }

    pub(crate) fn bind_captured(
        &self,
        input: Arc<MotionInput>,
        bones: &[String],
        sources: &mut MotionSources,
    ) -> Result<BoundMotion> {
        let motion = MotionSource::capture(sources, &input.reference, &input.bytes)?
            .named(&input.reference)?
            .bind_shared(bones, &self.joints)?;
        Ok((input, motion))
    }

    pub fn read_for_skeleton(
        &self,
        read: impl media::Reader,
        skeleton: &animation::Skeleton,
    ) -> Result<animation::Motion> {
        self.decode_for_skeleton(self.capture(read)?.as_ref(), skeleton)
    }

    fn decode_for_skeleton(
        &self,
        input: &MotionInput,
        skeleton: &animation::Skeleton,
    ) -> Result<animation::Motion> {
        let bones = skeleton.names().cloned().collect::<Vec<_>>();
        animation::Bank::parse(&input.bytes)?
            .named(input.reference.clip.as_deref())?
            .bind(&bones, &self.joints)
    }

    pub fn duration_ticks(&self) -> u32 {
        (self.duration_seconds * ANIMATION_HZ).round() as u32
    }

    /// The last tick of a cycle shows the final pose. Tick zero is the
    /// initial pose and does not add another frame between cycles.
    pub fn loop_tick(&self, elapsed: u32) -> u32 {
        let duration = self.duration_ticks();
        if duration > 0 && elapsed > 0 {
            1 + (elapsed - 1) % duration
        } else {
            0
        }
    }
}

/// Ordinary material recipes. Original GPU command words stay in the importer.
#[symphonia_script::asset(strict, sparse, PartialEq, Eq)]
pub struct SceneMaterial {
    pub image: SceneImage,
    pub color: Option<TextureBinding>,
    pub multiply: Option<TextureBinding>,
    #[initial(true)]
    pub vertex_color: bool,
    /// Add ambient light to baked vertex RGB before sampling the texture.
    pub additive_light: bool,
    pub blend: bool,
    /// Add the alpha-weighted source colour without dimming the background.
    pub additive: bool,
    /// Discard fragments whose sampled alpha is below this byte value.
    #[initial(1)]
    pub alpha_cutoff: u8,
    #[initial(true)]
    pub depth_write: bool,
    pub cull: CullFace,
    /// Rendering priority is independent of the mesh's position.
    #[required]
    pub draw_order: u32,
}

impl SceneMaterial {
    /// Stage indices stay tied to their UV sets even when color is absent.
    pub fn stages(&self) -> impl Iterator<Item = (usize, &TextureBinding)> {
        [self.color.as_ref(), self.multiply.as_ref()]
            .into_iter()
            .enumerate()
            .filter_map(|(index, binding)| Some((index, binding?)))
    }
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum SceneImage {
    #[default]
    Palette,
    Capture,
}
#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq, Hash)]
pub enum CullFace {
    #[default]
    Back,
    Front,
    None,
}
#[symphonia_script::asset(sparse, PartialEq, Eq)]
pub struct TextureBinding {
    #[required]
    pub texture: usize,
    pub wrap_u: TextureWrap,
    pub wrap_v: TextureWrap,
    pub nearest_min: bool,
    pub nearest_mag: bool,
    pub mipmapped: bool,
    /// The fraction (numerator, denominator) per axis by which mesh coordinates
    /// were multiplied when the texture was stored at another size. The console
    /// wraps with `coordinate & (size - 1)`, so a repeating texture whose size is
    /// not a power of two is stored as the larger image it effectively shows.
    /// Animated offsets are multiplied by the same fraction.
    #[initial(TextureBinding::unscaled())]
    pub scale: [[u32; 2]; 2],
}
impl TextureBinding {
    pub fn unscaled() -> [[u32; 2]; 2] {
        [[1; 2]; 2]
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
        check::unreadable::<TextureAnimation>(&data);
        data["interpolation"] = "legacy".into();
        check::unreadable::<TextureAnimation>(&data);
        for mode in [TextureInterpolation::Step, TextureInterpolation::Scroll] {
            data["interpolation"] = serde_json::to_value(mode).unwrap();
            let animation: TextureAnimation = serde_json::from_value(data.clone()).unwrap();
            assert_eq!(animation.is_scroll(), mode == TextureInterpolation::Scroll);
            assert_eq!(serde_json::to_value(animation).unwrap(), data);
        }
    }
}

/// Compare editable inputs at the two boundaries used at runtime. A validator
/// can fail in either the script schema or the subsequent Rust deserializer.
#[cfg(test)]
pub(crate) mod check {
    use anyhow::Result;
    use serde::{Serialize, de::DeserializeOwned};
    use serde_json::{Value, from_value, to_value};
    use symphonia_script::schema::{AssetSchema, Graph};

    /// Install a layer in declaration order. JSON literals, typed records,
    /// raw media and script changes each follow their actual publication
    /// path, without an intermediate object keyed by filename.
    macro_rules! install {
        ($files:ident; $($layer:literal { $($rows:tt)* })+) => {
            $($crate::check::install! { $files,$layer; $($rows)* })+
        };
        ($files:ident,$layer:expr; $($path:expr => $kind:ident $body:tt;)+) => {{
            let layer=$layer;
            $($crate::check::install!(@write $files,layer, &$path, $kind $body);)+
        }};
        (@write $files:ident,$layer:ident,$path:expr, json $value:tt) => {
            $files.publish($layer,$path,serde_json::json!($value))
        };
        (@write $files:ident,$layer:ident,$path:expr, value($value:expr)) => {
            $files.publish($layer,$path,$value)
        };
        (@write $files:ident,$layer:ident,$path:expr, bytes($bytes:expr)) => {
            $files.put($layer,$path,$bytes)
        };
        (@write $files:ident,$layer:ident,$path:expr, change($kind:expr,$body:expr)) => {
            $files.change($layer,$path,$kind,$body)
        };
    }
    pub(crate) use install;

    /// Exercise one admission route against independent inputs. Diagnostic
    /// fragments are matched against the complete error chain. Name the row
    /// as well as the operation so failures point back to the authored edit.
    macro_rules! cases {
        (@expect $row:expr, $result:expr, ok) => {
            $result.unwrap_or_else(|error| panic!("{} rejected: {error:#}",$row));
        };
        (@expect $row:expr, $result:expr, [$($message:expr),* $(,)?]) => {
            $crate::library::tests::observe_error($row,$result,&[$($message),*]);
        };
        ($run:expr; $($input:expr => $expected:tt);+ $(;)?) => {{
            let run=$run;
            $(
                $crate::check::cases!(@expect stringify!($input),run($input),$expected);
            )+
        }};
    }
    pub(crate) use cases;

    pub fn normalized<T: AssetSchema>(wire: Value) -> Result<Value> {
        let mut graph = Graph::default();
        let kind = graph.register::<T>();
        graph.normalize(kind, wire).map_err(anyhow::Error::msg)
    }

    pub fn decoded<T: AssetSchema + DeserializeOwned>(wire: Value) -> Result<T> {
        Ok(from_value(normalized::<T>(wire)?)?)
    }

    #[track_caller]
    pub fn compare<T: AssetSchema + Serialize + DeserializeOwned>(wire: Value) -> Result<T> {
        let direct: T = from_value(wire.clone())?;
        let admitted: T = decoded(wire)?;
        same_value(direct, &admitted)?;
        Ok(admitted)
    }

    /// A canonical asset must survive both admission routes and write back the
    /// exact same values and omitted defaults, including f32's short spelling.
    #[track_caller]
    pub fn exact<T: AssetSchema + Serialize + DeserializeOwned>(source: Value) -> Result<T> {
        let admitted: T = compare(source.clone())?;
        assert_eq!(wire(&admitted)?, source);
        Ok(admitted)
    }

    /// Compare only authored state. Derived handles, caches and diagnostics
    /// must never become part of a round trip or change a retained snapshot.
    #[track_caller]
    pub fn same_value(left: impl Serialize, right: impl Serialize) -> Result<()> {
        assert_eq!(to_value(left)?, to_value(right)?);
        Ok(())
    }

    /// Require the direct decoder to fail, independently of schema admission.
    #[track_caller]
    pub fn unreadable<T: DeserializeOwned>(input: &Value) {
        assert!(
            from_value::<T>(input.clone()).is_err(),
            "{} accepted {input}",
            std::any::type_name::<T>()
        );
    }

    #[track_caller]
    pub fn rejects<T: AssetSchema + DeserializeOwned>(wire: Value) {
        unreadable::<T>(&wire);
        assert!(
            normalized::<T>(wire.clone()).is_err(),
            "schema accepted {wire}"
        );
    }

    /// Apply each edit to a fresh copy. A new member must have an existing
    /// object parent. Array positions must exist before they can be edited.
    #[track_caller]
    pub fn changed(original: &Value, path: &str, replacement: Value) -> Value {
        let mut input = original.clone();
        if let Some(slot) = input.pointer_mut(path) {
            *slot = replacement;
        } else {
            let (parent, field) = path.rsplit_once('/').expect("field path");
            let owner = input.pointer_mut(parent).expect("missing test parent");
            assert!(owner.is_object(), "{path}");
            owner[field] = replacement;
        }
        input
    }

    #[track_caller]
    pub fn reject_changes<'a, T: DeserializeOwned>(
        original: &Value,
        cases: impl IntoIterator<Item = (&'a str, Value)>,
    ) {
        for (path, replacement) in cases {
            let input = changed(original, path, replacement);
            assert!(
                from_value::<T>(input).is_err(),
                "accepted {path} as {}",
                std::any::type_name::<T>()
            );
        }
    }

    /// Round-trip through actual JSON bytes. Callers exercising noncanonical
    /// spellings can still inspect the decoded object before reserializing it.
    pub fn round_trip<T: Serialize + DeserializeOwned>(value: &T) -> Result<T> {
        Ok(serde_json::from_slice(&serde_json::to_vec(value)?)?)
    }

    /// Round-trip through JSON text, including f32's short spelling.
    pub fn wire(value: &impl Serialize) -> Result<Value> {
        Ok(serde_json::from_slice(&serde_json::to_vec(value)?)?)
    }

    pub fn stepped<T>(
        texture: T,
        loop_start: usize,
        sequence: crate::TextureSequence,
    ) -> crate::TextureAnimation<T> {
        crate::TextureAnimation {
            interpolation: crate::TextureInterpolation::Step,
            texture,
            loop_start,
            delay_ticks: 0,
            sequence,
        }
    }

    /// Keep every other UI texture valid while changing one asset.
    pub fn images<'a>(
        base: &'a [u8],
        name: &'a str,
        replacement: Result<&'a [u8], &'static str>,
    ) -> impl Fn(&str) -> Result<&'a [u8]> {
        move |path| {
            if path == name {
                replacement.map_err(anyhow::Error::msg)
            } else {
                Ok(base)
            }
        }
    }

    pub fn texture(width: u32, height: u32) -> Result<Vec<u8>> {
        let pixels = vec![255; (width * height * 4) as usize];
        Ok(resonance_formats::ktx2::encode_levels(
            width,
            height,
            &[&pixels],
        )?)
    }

    pub fn mesh(names: &[&str]) -> Result<std::sync::Arc<[u8]>> {
        let nodes: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(index, name)| serde_json::json!({"name":name,"extras":{"resonance_bone":index}}))
            .collect();
        Ok(geometry(serde_json::json!(nodes))?.into())
    }
    pub fn geometry(nodes: Value) -> Result<Vec<u8>> {
        let scene = serde_json::json!({"asset":{"version":"2.0"},"nodes":nodes});
        resonance_formats::gltf::pack_glb(&scene, &[])
    }

    pub fn edit_glb(bytes: &[u8], edit: impl FnOnce(&mut Value)) -> Result<Vec<u8>> {
        let glb = gltf::binary::Glb::from_slice(bytes)?;
        let mut document = serde_json::from_slice(&glb.json)?;
        edit(&mut document);
        resonance_formats::gltf::pack_glb(&document, glb.bin.as_deref().unwrap())
    }
}
