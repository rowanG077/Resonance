use bevy::{
    prelude::*,
    render::render_resource::{
        BlendComponent, BlendFactor, BlendOperation, BlendState, CompareFunction, Face, ShaderType,
    },
};
use resonance_content::Required;
use resonance_events::effect::Blend;
mod geometry;
mod record_buffer;
mod stream;
pub(super) mod vertex;
mod world;
pub(crate) use geometry::{GeometryFrame, GeometryVertex, geometry_revision};
pub(crate) use record_buffer::RecordStats as SurfaceRecordStats;
pub(crate) use stream::Records as SurfaceRecords;
pub(crate) use stream::SurfacePublication;
pub(crate) use vertex::FLAGS as SURFACE_CHANNELS;
pub(super) use vertex::has_uv;
pub(crate) use world::WorldSurface;

#[cfg(test)]
#[path = "surface_shader_tests.rs"]
mod shader_tests;

pub(crate) fn scene_blend(
    material: &resonance_content::SceneMaterial,
    translucent: bool,
) -> Option<Blend> {
    if material.additive {
        Some(Blend::Additive)
    } else {
        (material.blend || translucent).then_some(Blend::Alpha)
    }
}

/// Each geometry mesh has one authored draw recipe, bound per scene instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MaterialSlot(pub usize);

impl MaterialSlot {
    pub fn index(self, count: usize) -> anyhow::Result<usize> {
        let index = self.0;
        (index < count)
            .require_with(|| format!("undeclared material slot {index} (count {count})"))?;
        Ok(index)
    }
}

pub(super) fn install(app: &mut App) {
    super::model_asset::install(app);
    super::gpu_prepare::install(app);
}

#[derive(Asset, TypePath, Debug, Clone)]
pub struct TitleOutput {
    pub source: Handle<Image>,
    pub brightness: Vec4,
    /// Premultiplied, encoded UI composited after scene fades and before display conversion.
    pub overlay: Option<Handle<Image>>,
}

impl TitleOutput {
    /// Assets::iter_mut marks every visited material as modified, even if its
    /// bytes are unchanged. Avoid rebuilding bindings for unchanged output.
    pub fn update(outputs: &mut Assets<Self>, edit: impl Fn(&mut Vec4)) {
        let changed: Vec<_> = outputs
            .iter()
            .filter_map(|(id, output)| {
                let mut brightness = output.brightness;
                edit(&mut brightness);
                (brightness != output.brightness).then_some((id, brightness))
            })
            .collect();
        for (id, brightness) in changed {
            outputs.get_mut(id).unwrap().brightness = brightness;
        }
    }
}

#[derive(Asset, TypePath, Debug, Clone)]
pub struct TitleText {
    pub source: Handle<Image>,
    pub opacity_pulse: Vec4,
}

/// Register scene, movie and output materials for the native renderer.
pub fn install_surface_material(app: &mut App) {
    crate::renderer::install_uploads(app);
    crate::scene::install_sampled_images(app);
    stream::install(app);
    crate::native::install(app);
}

/// Shared scenery illumination from up to two independently moving sources.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, ShaderType, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SceneryLighting {
    pub ambient: Vec4,
    pub color: Vec4,
    pub attenuation: Vec4,
    /// World-space positions; W is the light's intensity, or zero when absent.
    pub positions: [Vec4; 2],
}

impl SceneryLighting {
    pub(crate) fn lerp(self, to: Self, alpha: f32) -> Self {
        Self {
            ambient: self.ambient.lerp(to.ambient, alpha),
            color: self.color.lerp(to.color, alpha),
            attenuation: self.attenuation.lerp(to.attenuation, alpha),
            positions: std::array::from_fn(|i| self.positions[i].lerp(to.positions[i], alpha)),
        }
    }
}

/// AssetMut publishes one modification on mutable dereference. Leave unchanged
/// surfaces untouched so rendering can reuse the previous frame's GPU record.
macro_rules! update_surface {
    ($surface:ident, $($field:ident: $value:expr),+ $(,)?) => {{
        $(
            let value = $value;
            if $surface.$field != value {
                $surface.$field = value;
            }
        )+
    }};
}
pub(super) use update_surface;

// Bindings and uniforms can change without creating pipelines. Declare each
// option and its default once so every pipeline variant has a matching key.
macro_rules! scene_surface {
    (bindings { $($(#[$attr:meta])* $param:ident: $ty:ty = $init:expr,)* }
     pipeline { $($(#[$doc:meta])* $field:ident: $state:ty = $default:expr,)* }) => {
        /// Unlit scene surface with an optional second, independently mapped texture.
        #[derive(Asset, TypePath, Debug, Clone, PartialEq)]
        // Authored ordering uses direct draws rather than wide unordered batches.
        // Bound per-draw texture tracking and fit the sampler arrays on native GPUs
        // whose limits cannot accommodate Bevy's 2,048-slot desktop default.
        pub struct TitleSurface {
            $($(#[$attr])* pub $param: $ty,)*
            $($(#[$doc])* pub $field: $state,)*
        }
        impl Default for TitleSurface {
            fn default() -> Self {
                Self { $($param: $init,)* $($field: $default,)* }
            }
        }
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub struct SurfaceKey {
            world_surface: bool,
            preserve_alpha: bool,
            $($field: $state,)*
        }
        impl From<&TitleSurface> for SurfaceKey {
            fn from(material: &TitleSurface) -> Self {
                Self { world_surface: false, preserve_alpha: false, $($field: material.$field,)* }
            }
        }
    };
}

scene_surface! {
    bindings {
        color: Option<Handle<Image>> = None,
        /// Share texture pixels while selecting a separately prepared sampler.
        sampling: Option<Handle<Image>> = None,
        multiply: Option<Handle<Image>> = None,
        uv_offsets: Vec4 = Vec4::ZERO,
        uv_scales: Vec4 = Vec4::ONE,
        /// Optional pixel rectangles (left, top, width, height) in the two images.
        /// A rectangle maps local UVs to its own texels instead of the usual scale and offset.
        uv_regions: [Option<[u32; 4]>; 2] = [None; 2],
        tint: Vec4 = Vec4::ONE,
        /// Native RGB ambient bytes (64 is neutral); W enables unlit actor modulation.
        ambient_color: Vec4 = Vec4::new(64., 64., 64., 0.),
        toon_ramp: Option<Handle<Image>> = None,
        /// World-space light position and channel strength (0..255).
        field_light: Vec4 = Vec4::ZERO,
        shade_colors: [Vec4; 2] = [Vec4::ONE; 2],
        scenery_lighting: SceneryLighting = SceneryLighting::default(),
        /// Allow light from nearby effects to fall on this piece of scenery.
        local_receiver: bool = false,
        /// Extent of the field shadow within its atlas. Zero for all other draws.
        contact_shadow_uv: Vec2 = Vec2::ZERO,
        /// Scene fog: RGB color, depth start/end, and nonlinear exponent (zero is linear).
        fog_color: Vec4 = Vec4::ZERO,
        fog_range: Vec4 = Vec4::ZERO,
        /// Use the field camera's native exponential fog curve.
        field_fog: bool = false,
        /// Native ambient channels are applied before byte-quantized toon shading.
        ambient_scale: Vec3 = Vec3::ONE,
        /// Apply the ambient tint's fourfold TEV gain before the toon palette.
        ambient_modulation: bool = true,
        vertex_color: bool = true,
        additive_light: bool = false,
        /// Smallest covered alpha value, in byte units, after tinting.
        alpha_cutoff: u8 = 1,
        red_channel: bool = false,
        /// Clip body-attached battle particles at the arena floor without hiding them behind actors.
        clip_below_floor: bool = false,
    }
    pipeline {
        /// Battle dual-palette effects take RGB from `color` and alpha from `multiply`.
        multiply_alpha_only: bool = false,
        constant_color: bool = false,
        /// Clamp the texture/color product before fog and framebuffer blending.
        clamp_color: bool = false,
        /// Apply particle opacity to byte-valued vertex alpha before interpolation.
        vertex_alpha: bool = false,
        blend: Option<Blend> = None,
        depth_test: bool = true,
        /// Preserve native LEQUAL for translucent battle geometry without writes.
        depth_equal: bool = false,
        depth_write: bool = true,
        cull: resonance_content::CullFace = resonance_content::CullFace::Back,
    }
}

impl TitleSurface {
    pub(crate) fn model(
        scene: &resonance_content::ScenePart,
        material: &resonance_content::SceneMaterial,
        [color, multiply]: [Option<Handle<Image>>; 2],
    ) -> Self {
        let outline = scene.outline_color_for(material);
        Self {
            vertex_color: material.vertex_color,
            additive_light: material.additive_light,
            alpha_cutoff: material.alpha_cutoff,
            multiply,
            constant_color: outline.is_some(),
            blend: scene_blend(material, false),
            depth_write: material.depth_write,
            cull: material.cull,
            tint: outline.map_or(Vec4::ONE, |color| {
                Vec4::from_array(color.map(|c| f32::from(c) / 255.))
            }),
            ..Self::textured(color)
        }
    }

    pub fn textured(color: Option<Handle<Image>>) -> Self {
        Self {
            sampling: color.clone(),
            color,
            ..default()
        }
    }
}

/// One packed row in the native field and battle material table.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SurfaceUniform {
    uv_offsets: Vec4,
    uv_scales: Vec4,
    tint: Vec4,
    ambient_color: Vec4,
    field_light: Vec4,
    shade_colors: [Vec4; 2],
    scenery_lighting: SceneryLighting,
    fog_color: Vec4,
    fog_range: Vec4,
    alpha_cutoff: f32,
    flags: u32,
    contact_shadow_uv: Vec2,
    ambient_scale: Vec4,
}
impl From<&TitleSurface> for SurfaceUniform {
    fn from(value: &TitleSurface) -> Self {
        // Keep faded characters lit, but exclude luminous passes and overlays.
        let receiver = matches!(value.blend, None | Some(Blend::Alpha | Blend::Previous))
            && (value.toon_ramp.is_some() || (value.local_receiver && value.depth_write));
        let mut uniform = Self {
            uv_offsets: value.uv_offsets,
            uv_scales: value.uv_scales,
            tint: value.tint,
            ambient_color: value.ambient_color,
            field_light: value.field_light,
            shade_colors: value.shade_colors,
            scenery_lighting: value.scenery_lighting,
            fog_color: value.fog_color,
            fog_range: value
                .fog_range
                .truncate()
                .extend(if value.field_fog { 1. } else { 0. }),
            alpha_cutoff: f32::from(value.alpha_cutoff) / 255.,
            flags: u32::from(value.red_channel)
                | (u32::from(value.clip_below_floor) << 1)
                | (u32::from(value.vertex_color) << 2)
                | (u32::from(value.toon_ramp.is_some()) << 3)
                | (u32::from(value.additive_light) << 6)
                | (u32::from(receiver) << 9),
            contact_shadow_uv: value.contact_shadow_uv,
            ambient_scale: value.ambient_scale.extend(if value.ambient_modulation {
                1.
            } else {
                0.
            }),
        };
        // Keep the existing record layout. Region transforms use pixels so
        // the shader can clamp exactly at the first and last texel centers.
        for (i, region) in value.uv_regions.iter().enumerate() {
            if let Some([x, y, w, h]) = region {
                uniform.flags |= 1 << (7 + i);
                uniform.uv_offsets[2 * i] = *x as f32;
                uniform.uv_offsets[2 * i + 1] = *y as f32;
                uniform.uv_scales[2 * i] = *w as f32;
                uniform.uv_scales[2 * i + 1] = *h as f32;
            }
        }
        uniform
    }
}

/// Winding is decided after animation and attachment, including reflected
/// parents. Preparation must cover the same outcomes before a pose exists.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Facing {
    Authored,
    Mirrored,
    Both,
}

impl Facing {
    pub fn cull(self, authored: resonance_content::CullFace) -> resonance_content::CullFace {
        use resonance_content::CullFace::*;
        match (self, authored) {
            (Self::Both, _) => None,
            (Self::Mirrored, Back) => Front,
            (Self::Mirrored, Front) => Back,
            _ => authored,
        }
    }
}

impl SurfaceKey {
    /// Ring stations and model particles use clamped vertex alpha and draw
    /// both sides. Other actors keep the winding from their final transform.
    pub fn field(self, blend: Option<Blend>, depth_write: bool, vertex_alpha: bool) -> Self {
        Self {
            blend,
            depth_write,
            cull: if vertex_alpha {
                resonance_content::CullFace::None
            } else {
                self.cull
            },
            clamp_color: vertex_alpha,
            vertex_alpha,
            ..self
        }
    }

    /// A fading body still uses its ordinary images, tint and GPU row.
    pub fn faded(mut self) -> Self {
        self.blend = self.blend.or(Some(Blend::Alpha));
        self.depth_write = false;
        self.depth_equal = true;
        self
    }
    pub fn apply(self, mut surface: impl std::ops::DerefMut<Target = TitleSurface>) {
        update_surface!(surface,
            blend: self.blend, depth_write: self.depth_write, depth_equal:self.depth_equal, cull: self.cull,
            clamp_color: self.clamp_color, vertex_alpha: self.vertex_alpha,
        );
    }

    /// Expand per uploaded layout. Actor modes include all model particle
    /// blends, which use the non-writing, two-sided vertex alpha pass.
    pub(crate) fn field_variants(self, mut emit: impl FnMut(Self)) {
        for depth in [false, true] {
            if depth && !self.depth_write {
                continue;
            }
            let opaque = self.blend.is_none().then_some(None);
            for blend in opaque.into_iter().chain(Blend::ACTOR_MODES.map(Some)) {
                let actor = self.field(blend, depth, false);
                emit(actor);
                if self.cull != resonance_content::CullFace::None {
                    for facing in [Facing::Mirrored, Facing::Both] {
                        emit(Self {
                            cull: facing.cull(self.cull),
                            ..actor
                        });
                    }
                }
                emit(self.field(blend, depth, true));
            }
        }
    }

    pub(crate) fn for_composite(mut self) -> Self {
        self.preserve_alpha = matches!(self.blend, Some(Blend::Additive | Blend::AdditiveUnscaled));
        self
    }

    fn blend_state(self) -> Option<BlendState> {
        use BlendFactor::*;
        use BlendOperation::{Add, ReverseSubtract};
        let (src_factor, dst_factor, operation) = match self.blend? {
            Blend::Alpha | Blend::Previous => (SrcAlpha, OneMinusSrcAlpha, Add),
            Blend::Additive => (SrcAlpha, One, Add),
            Blend::DestinationColor => (Dst, OneMinusSrcAlpha, Add),
            Blend::InverseDestinationColor => (OneMinusDst, OneMinusSrcAlpha, Add),
            Blend::SourceColor => (SrcAlpha, Src, Add),
            Blend::InverseSourceColor => (SrcAlpha, OneMinusSrc, Add),
            Blend::AdditiveUnscaled => (One, One, Add),
            // GX_BM_SUBTRACT sets both factors to one, including stored alpha.
            Blend::Subtractive => (One, One, ReverseSubtract),
        };
        // Apply the same factors to color and stored alpha. Standard OVER alpha
        // would keep opaque destinations opaque, losing the translucent scene
        // alpha subsequently sampled by battle feedback.
        let color = BlendComponent {
            src_factor,
            dst_factor,
            operation,
        };
        let mut alpha = color;
        // Transparent previews are composited as premultiplied images.
        // Additive light contributes RGB without covering the background.
        if self.preserve_alpha {
            alpha.src_factor = Zero;
        }
        Some(BlendState { color, alpha })
    }
}

/// Pipeline state of a surface recipe for the native display-list renderer.
pub(crate) struct NativeSurfaceState {
    pub defs: Vec<&'static str>,
    pub cull: Option<Face>,
    pub blend: Option<BlendState>,
    pub depth_write: bool,
    pub depth_compare: CompareFunction,
}

impl SurfaceKey {
    /// The shader definitions and pipeline state this recipe draws with.
    pub(crate) fn native_state(self) -> NativeSurfaceState {
        let mut defs = Vec::new();
        for (enabled, def) in [
            (self.world_surface, "WORLD_SURFACE"),
            (self.vertex_alpha, "VERTEX_ALPHA"),
            (self.constant_color, "CONSTANT_COLOR"),
            (self.clamp_color, "CLAMP_COLOR"),
            (self.multiply_alpha_only, "MULTIPLY_ALPHA_ONLY"),
        ] {
            if enabled {
                defs.push(def);
            }
        }
        NativeSurfaceState {
            defs,
            cull: match self.cull {
                resonance_content::CullFace::Back => Some(Face::Back),
                resonance_content::CullFace::Front => Some(Face::Front),
                resonance_content::CullFace::None => None,
            },
            blend: self.blend_state(),
            depth_write: self.depth_write,
            depth_compare: if !self.depth_test {
                CompareFunction::Always
            } else if self.depth_write || self.depth_equal {
                CompareFunction::GreaterEqual
            } else {
                CompareFunction::Greater
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_flags_share_the_pipeline_and_keep_separate_uniform_bits() {
        let ordinary = TitleSurface::default();
        let key = SurfaceKey::from(&ordinary);
        for flags in 0..16 {
            let surface = TitleSurface {
                red_channel: flags & 1 != 0,
                clip_below_floor: flags & 2 != 0,
                vertex_color: flags & 4 != 0,
                toon_ramp: (flags & 8 != 0).then(Handle::default),
                ..ordinary.clone()
            };
            assert!(SurfaceKey::from(&surface) == key);
            let receiver = if flags & 8 != 0 { 512 } else { 0 };
            assert_eq!(SurfaceUniform::from(&surface).flags, flags | receiver);
        }
        let mut scenery = TitleSurface {
            local_receiver: true,
            ..ordinary
        };
        assert!(SurfaceKey::from(&scenery) == key);
        assert_ne!(SurfaceUniform::from(&scenery).flags & 512, 0);
        scenery.depth_write = false;
        assert_eq!(SurfaceUniform::from(&scenery).flags & 512, 0);
        scenery.toon_ramp = Some(Handle::default());
        scenery.blend = Some(Blend::Alpha);
        assert_ne!(SurfaceUniform::from(&scenery).flags & 512, 0);
        scenery.blend = Some(Blend::Additive);
        assert_eq!(SurfaceUniform::from(&scenery).flags & 512, 0);
    }

    #[test]
    fn field_fog_uses_the_view_without_changing_overworld_fog() {
        let mut surface = TitleSurface {
            fog_color: Vec4::new(0.2, 0.3, 0.4, 1.),
            fog_range: Vec4::new(100., 1000., 1., 0.),
            ..default()
        };
        let overworld = SurfaceUniform::from(&surface);
        assert_eq!(overworld.fog_range, surface.fog_range);
        assert_eq!(overworld.fog_color, surface.fog_color);
        surface.field_fog = true;
        let field = SurfaceUniform::from(&surface);
        resonance_content::observe!(
            field.fog_range.w => 1.,
            field.fog_range.truncate() => overworld.fog_range.truncate(),
            SurfaceUniform::from(&TitleSurface::default()).fog_range => Vec4::ZERO,
        );
    }
}

#[cfg(test)]
mod blend_tests {
    use super::*;
    use BlendFactor::{One, SrcAlpha, Zero};
    use BlendOperation::{Add, ReverseSubtract};

    fn key(mode: Blend) -> SurfaceKey {
        SurfaceKey::from(&TitleSurface {
            blend: Some(mode),
            ..default()
        })
    }
    fn state(mode: Blend) -> BlendState {
        key(mode).blend_state().unwrap()
    }

    fn component(
        src_factor: BlendFactor,
        dst_factor: BlendFactor,
        operation: BlendOperation,
    ) -> BlendComponent {
        BlendComponent {
            src_factor,
            dst_factor,
            operation,
        }
    }

    /// Evaluate color and alpha independently, using the original fragment's
    /// alpha for both channels.
    fn stored(c: BlendComponent, src: f32, dst: f32, alpha: f32) -> f32 {
        let factor = |factor| match factor {
            One => 1.,
            BlendFactor::Src => src,
            BlendFactor::OneMinusSrc => 1. - src,
            BlendFactor::Dst => dst,
            BlendFactor::OneMinusDst => 1. - dst,
            SrcAlpha => alpha,
            BlendFactor::OneMinusSrcAlpha => 1. - alpha,
            other => panic!("unexpected blend factor {other:?}"),
        };
        assert_eq!(c.operation, Add);
        src * factor(c.src_factor) + dst * factor(c.dst_factor)
    }

    #[test]
    fn actor_color_blends_preserve_per_channel_modulation() {
        let source = [0.4, 0.5, 0.6, 0.25];
        let destination = [0.2, 0.3, 0.4, 0.75];
        for (mode, expected) in [
            (Blend::DestinationColor, [0.23, 0.375, 0.54, 0.75]),
            (Blend::InverseDestinationColor, [0.47, 0.575, 0.66, 0.625]),
            (Blend::SourceColor, [0.18, 0.275, 0.39, 0.25]),
            (Blend::InverseSourceColor, [0.22, 0.275, 0.31, 0.625]),
            (Blend::AdditiveUnscaled, [0.6, 0.8, 1., 1.]),
        ] {
            let state = state(mode);
            for channel in 0..4 {
                let comp = if channel == 3 {
                    state.alpha
                } else {
                    state.color
                };
                let actual = stored(comp, source[channel], destination[channel], source[3]);
                assert!(
                    (actual - expected[channel]).abs() < 0.000001,
                    "{mode:?}, channel {channel}: {actual}"
                );
            }
        }
    }

    #[test]
    fn subtractive_surface_uses_destination_minus_source_rgba() {
        let subtract = state(Blend::Subtractive);
        assert_eq!(subtract.color, subtract.alpha);
        assert_eq!(subtract.color, component(One, One, ReverseSubtract));
        assert_ne!(key(Blend::Alpha).blend_state(), Some(subtract));
    }

    #[test]
    fn additive_preview_light_preserves_coverage_without_changing_scene_draws() {
        for blend in [Blend::Additive, Blend::AdditiveUnscaled] {
            let key = key(blend);
            let scene = state(blend);
            let preview = key.for_composite().blend_state().unwrap();
            assert_eq!(preview.color, scene.color);
            assert_eq!(scene.alpha, scene.color);
            assert_eq!(preview.alpha, component(Zero, One, Add));
        }
    }

    #[test]
    fn normal_surface_blending_retains_scene_alpha_for_feedback() {
        let normal = state(Blend::Alpha);
        assert_eq!(normal.color, BlendState::ALPHA_BLENDING.color);
        assert_eq!(normal.alpha, normal.color);
        assert_eq!(normal.alpha.operation, Add);
        // Transparent fragments leave destination alpha intact; partial opacity
        // must not force either an opaque or translucent destination opaque.
        for (source, destination, expected) in [
            (0., 0.25, 0.25),
            (0.5, 1., 0.75),
            (0.5, 0.25, 0.375),
            (1., 0.25, 1.),
        ] {
            assert_eq!(stored(normal.alpha, source, destination, source), expected);
        }
        assert_eq!(stored(BlendState::ALPHA_BLENDING.alpha, 0.5, 1., 0.5), 1.);
        // Additive surfaces accumulate; opaque surfaces overwrite.
        assert_eq!(
            SurfaceKey::from(&TitleSurface::default()).blend_state(),
            None
        );
        let additive = state(Blend::Additive);
        assert_eq!(additive.color, additive.alpha);
        assert_eq!(additive.alpha, component(SrcAlpha, One, Add));
    }
}
