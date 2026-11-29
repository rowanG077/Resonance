//! One spatial SMAA reconstruction path for all quality presets and S2x.
//! S2x additionally preserves and reconstructs the two native MSAA samples.
//! Edge detection uses encoded color; reconstruction and averaging use linear light.
use super::AntiAliasing;
use crate::renderer::fullscreen::{self, attachment, layout};
use bevy::{
    asset::{RenderAssetUsages, embedded_asset, load_embedded_asset},
    core_pipeline::{
        FullscreenShader,
        blit::{BlitPipeline, BlitPipelineKey},
    },
    image::{ImageLoaderSettings, ToExtents},
    prelude::*,
    render::{
        RenderApp, RenderStartup,
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{sampler, texture_2d, texture_2d_multisampled, uniform_buffer},
            *,
        },
        renderer::{RenderDevice, RenderQueue},
        texture::GpuImage,
    },
};
use std::collections::HashMap;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Smaa(pub AntiAliasing);
impl Smaa {
    pub(super) fn new(mode: AntiAliasing) -> Option<Self> {
        matches!(
            mode,
            AntiAliasing::SmaaLow
                | AntiAliasing::SmaaMedium
                | AntiAliasing::SmaaHigh
                | AntiAliasing::SmaaUltra
                | AntiAliasing::SmaaS2x
        )
        .then_some(Self(mode))
    }
    fn s2x(self) -> bool {
        self.0 == AntiAliasing::SmaaS2x
    }
    fn preset(self) -> &'static str {
        match self.0 {
            AntiAliasing::SmaaLow => "SMAA_PRESET_LOW",
            AntiAliasing::SmaaMedium => "SMAA_PRESET_MEDIUM",
            AntiAliasing::SmaaHigh => "SMAA_PRESET_HIGH",
            _ => "SMAA_PRESET_ULTRA",
        }
    }
}
pub(super) fn install(app: &mut App) {
    embedded_asset!(app, "smaa.wesl");
    embedded_asset!(app, "SMAAAreaLUT.ktx2");
    embedded_asset!(app, "SMAASearchLUT.ktx2");
    embedded_asset!(app, "spatial_io.wesl");
    let server = app.world().resource::<AssetServer>();
    let load_lut = |name: &str| {
        server
            .load_builder()
            .with_settings(|settings: &mut ImageLoaderSettings| {
                settings.is_srgb = false;
                settings.asset_usage = RenderAssetUsages::RENDER_WORLD;
            })
            .load(format!(
                "embedded://resonance_presentation/anti_aliasing/{name}.ktx2"
            ))
    };
    let luts = Luts {
        area: load_lut("SMAAAreaLUT"),
        search: load_lut("SMAASearchLUT"),
    };
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .insert_resource(luts)
            .add_systems(RenderStartup, initialize);
    }
}
#[derive(Resource)]
struct Luts {
    area: Handle<Image>,
    search: Handle<Image>,
}
#[derive(Clone, Copy, ShaderType)]
struct Info {
    rt_metrics: Vec4,
    sample: u32,
}

type Pipeline = CachedRenderPipelineId;

#[derive(Clone, Copy)]
struct Pipelines {
    edge: Pipeline,
    weight: Pipeline,
    neighborhood: [Pipeline; 2],
    spatial: Option<SpatialPipelines>,
}
#[derive(Clone, Copy)]
struct SpatialPipelines {
    split: Pipeline,
    calibrate: Pipeline,
    copy: Pipeline,
}
impl Pipelines {
    fn ready(self, cache: &PipelineCache) -> bool {
        let ready = |id| cache.get_render_pipeline(id).is_some();
        ready(self.edge)
            && ready(self.weight)
            && self.neighborhood.into_iter().all(ready)
            && self
                .spatial
                .is_none_or(|p| [p.split, p.calibrate, p.copy].into_iter().all(ready))
    }
}
#[derive(Resource)]
struct State {
    shader: Handle<Shader>,
    io: Handle<Shader>,
    fullscreen: FullscreenShader,
    common: [BindGroupLayoutDescriptor; 2],
    edge: BindGroupLayoutDescriptor,
    weight: BindGroupLayoutDescriptor,
    neighborhood: BindGroupLayoutDescriptor,
    split: BindGroupLayoutDescriptor,
    sampler: Sampler,
    pipelines: HashMap<(TextureFormat, AntiAliasing), Pipelines>,
}
fn initialize(
    mut commands: Commands,
    server: Res<AssetServer>,
    device: Res<RenderDevice>,
    fullscreen: Res<FullscreenShader>,
) {
    let image = || texture_2d(TextureSampleType::Float { filterable: true });
    let samples = || texture_2d_multisampled(TextureSampleType::Float { filterable: false });
    let linear = || sampler(SamplerBindingType::Filtering);
    commands.insert_resource(State {
        shader: load_embedded_asset!(server.as_ref(), "smaa.wesl"),
        io: load_embedded_asset!(server.as_ref(), "spatial_io.wesl"),
        fullscreen: fullscreen.clone(),
        common: [false, true].map(|s2x| {
            let mut entries = vec![
                image().build(0, ShaderStages::FRAGMENT),
                uniform_buffer::<Info>(false).build(1, ShaderStages::VERTEX_FRAGMENT),
            ];
            if s2x {
                entries.push(samples().build(2, ShaderStages::FRAGMENT));
            }
            BindGroupLayoutDescriptor::new("SMAA common", &entries)
        }),
        edge: layout!("SMAA edge", linear()),
        weight: layout!("SMAA weights", image(), linear(), image(), image()),
        neighborhood: layout!("SMAA neighborhood", image(), linear()),
        split: layout!("S2x split", samples()),
        sampler: fullscreen::linear(&device),
        pipelines: HashMap::new(),
    });
}

// Detection marks the stencil and weight calculation touches just those pixels.
fn stencil(write: bool) -> DepthStencilState {
    let face = StencilFaceState {
        compare: if write {
            CompareFunction::Always
        } else {
            CompareFunction::Equal
        },
        pass_op: if write {
            StencilOperation::Replace
        } else {
            StencilOperation::Keep
        },
        ..default()
    };
    DepthStencilState {
        format: TextureFormat::Stencil8,
        depth_write_enabled: Some(false),
        depth_compare: Some(CompareFunction::Always),
        stencil: StencilState {
            front: face,
            back: face,
            read_mask: 1,
            write_mask: u32::from(write),
        },
        bias: default(),
    }
}

fn queue_pipelines(
    state: &State,
    cache: &PipelineCache,
    format: TextureFormat,
    mode: Smaa,
    blit: &BlitPipeline,
    specialized: &mut SpecializedRenderPipelines<BlitPipeline>,
) -> Pipelines {
    let queue = |def: &'static str,
                 vertex: &'static str,
                 fragment: &'static str,
                 layout: &BindGroupLayoutDescriptor,
                 target,
                 depth_stencil| {
        let mut defs = vec![def.into(), mode.preset().into()];
        if mode.s2x() {
            defs.push("SMAA_S2X".into());
        }
        if format.is_srgb() {
            defs.push("SMAA_INPUT_SRGB".into());
        }
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(format!("SMAA {:?} {def}", mode.0).into()),
            layout: vec![
                state.common[usize::from(mode.s2x())].clone(),
                layout.clone(),
            ],
            vertex: VertexState {
                shader: state.shader.clone(),
                shader_defs: defs.clone(),
                entry_point: Some(vertex.into()),
                ..default()
            },
            fragment: Some(FragmentState {
                shader: state.shader.clone(),
                shader_defs: defs,
                entry_point: Some(fragment.into()),
                targets: vec![Some(target)],
                ..default()
            }),
            depth_stencil,
            ..default()
        })
    };
    let edge = queue(
        "SMAA_EDGE_DETECTION",
        "edge_detection_vertex_main",
        "luma_edge_detection_fragment_main",
        &state.edge,
        TextureFormat::Rg8Unorm.into(),
        Some(stencil(true)),
    );
    let weight = queue(
        "SMAA_BLENDING_WEIGHT_CALCULATION",
        "blending_weight_calculation_vertex_main",
        "blending_weight_calculation_fragment_main",
        &state.weight,
        TextureFormat::Rgba8Unorm.into(),
        Some(stencil(false)),
    );
    // The second spatial result contributes exactly half, independent of
    // material transparency. Ordinary alpha blending is incorrect here.
    let neighborhood = |blend| {
        queue(
            "SMAA_NEIGHBORHOOD_BLENDING",
            "neighborhood_blending_vertex_main",
            "neighborhood_blending_fragment_main",
            &state.neighborhood,
            ColorTargetState {
                blend,
                ..format.add_srgb_suffix().into()
            },
            None,
        )
    };
    let first = neighborhood(None);
    let mut pipelines = Pipelines {
        edge,
        weight,
        neighborhood: [first; 2],
        spatial: None,
    };
    if mode.s2x() {
        let half = BlendComponent {
            src_factor: BlendFactor::Constant,
            dst_factor: BlendFactor::OneMinusConstant,
            operation: BlendOperation::Add,
        };
        pipelines.neighborhood[1] = neighborhood(Some(BlendState {
            color: half,
            alpha: half,
        }));
        let target = Some(ColorTargetState::from(format));
        let fragment = |entry: &'static str| FragmentState {
            shader: state.io.clone(),
            entry_point: Some(entry.into()),
            ..default()
        };
        pipelines.spatial = Some(SpatialPipelines {
            split: cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("S2x separate spatial samples".into()),
                layout: vec![state.split.clone()],
                vertex: state.fullscreen.to_vertex_state(),
                fragment: Some(FragmentState {
                    shader_defs: vec!["SPLIT_SAMPLES".into()],
                    targets: vec![target.clone(), target.clone()],
                    ..fragment("split_samples")
                }),
                ..default()
            }),
            calibrate: cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("S2x sample position calibration".into()),
                vertex: VertexState {
                    shader: state.io.clone(),
                    entry_point: Some("calibration_vertex".into()),
                    ..default()
                },
                fragment: Some(FragmentState {
                    targets: vec![target],
                    ..fragment("calibration_fragment")
                }),
                multisample: MultisampleState {
                    count: 2,
                    ..default()
                },
                ..default()
            }),
            copy: specialized.specialize(
                cache,
                blit,
                BlitPipelineKey {
                    target_format: format,
                    blend_state: None,
                    samples: 2,
                    source_space: None,
                },
            ),
        });
    }
    pipelines
}

/// What the native frame needs to run SMAA: its pipelines, layouts and lookup tables.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct NativeContext<'w> {
    state: Option<ResMut<'w, State>>,
    luts: Option<Res<'w, Luts>>,
    blit: Option<Res<'w, BlitPipeline>>,
    specialized: Option<ResMut<'w, SpecializedRenderPipelines<BlitPipeline>>>,
}

struct Gpu<'a> {
    device: &'a RenderDevice,
    cache: &'a PipelineCache,
    queue: &'a RenderQueue,
}
impl Gpu<'_> {
    fn uniform(&self, size: UVec2, sample: u32) -> UniformBuffer<Info> {
        let size = size.as_vec2();
        let mut uniform = UniformBuffer::from(Info {
            rt_metrics: Vec4::new(1. / size.x, 1. / size.y, size.x, size.y),
            sample,
        });
        uniform.write_buffer(self.device, self.queue);
        uniform
    }

    fn bind(
        &self,
        label: &'static str,
        layout: &BindGroupLayoutDescriptor,
        entries: &[BindGroupEntry],
    ) -> BindGroup {
        self.device
            .create_bind_group(label, &self.cache.get_bind_group_layout(layout), entries)
    }

    /// Native views feed luma thresholds (the shader re-encodes sRGB reads);
    /// sRGB views provide linear interpolation and averaging.
    fn inputs(
        &self,
        state: &State,
        source: &Texture,
        uniform: &UniformBuffer<Info>,
        calibration: Option<&TextureView>,
    ) -> Inputs {
        let format = source.format();
        let layout = &state.common[usize::from(calibration.is_some())];
        let bind = |format| {
            let color = color_view(source, format);
            let info = uniform.binding().unwrap();
            match calibration {
                None => self.bind(
                    "SMAA input",
                    layout,
                    &BindGroupEntries::sequential((&color, info)),
                ),
                Some(view) => self.bind(
                    "SMAA input",
                    layout,
                    &BindGroupEntries::sequential((&color, info, view)),
                ),
            }
        };
        Inputs {
            edges: bind(format),
            neighborhood: bind(format.add_srgb_suffix()),
        }
    }

    /// A single-mip texture for these passes. Scene-format surfaces also allow
    /// an sRGB view so reconstruction can blend in linear light.
    fn texture(
        &self,
        label: &'static str,
        size: UVec2,
        format: TextureFormat,
        samples: u32,
        srgb: bool,
    ) -> Texture {
        let mut usage = TextureUsages::RENDER_ATTACHMENT;
        if format != TextureFormat::Stencil8 {
            usage |= TextureUsages::TEXTURE_BINDING;
        }
        fullscreen::texture(
            self.device,
            label,
            size.to_extents(),
            format,
            samples,
            usage,
            srgb,
        )
    }
    fn spatial(&self, state: &State, size: UVec2, format: TextureFormat) -> Spatial {
        let target = |label, size| {
            self.texture(label, size, format, 2, true)
                .create_view(&default())
        };
        let msaa = target("S2x readable MSAA", size);
        let calibration = target("S2x measured positions", UVec2::ONE);
        let split = self.bind(
            "S2x split",
            &state.split,
            &BindGroupEntries::sequential((&msaa,)),
        );
        let colors = ["S2x sample 0", "S2x sample 1"]
            .map(|label| self.texture(label, size, format, 1, true));
        let inputs = std::array::from_fn(|i| {
            self.inputs(
                state,
                &colors[i],
                &self.uniform(size, i as u32),
                Some(&calibration),
            )
        });
        Spatial {
            calibrated: false,
            calibration,
            msaa,
            inputs,
            split,
            colors: colors.map(|texture| texture.create_view(&default())),
        }
    }
}

fn color_view(texture: &Texture, format: TextureFormat) -> TextureView {
    texture.create_view(&TextureViewDescriptor {
        format: Some(format),
        ..default()
    })
}
struct Inputs {
    edges: BindGroup,
    neighborhood: BindGroup,
}
struct Spatial {
    calibrated: bool,
    calibration: TextureView,
    msaa: TextureView,
    colors: [TextureView; 2],
    split: BindGroup,
    inputs: [Inputs; 2],
}

/// Input groups and output views rotate among a handful of textures per size.
fn cached<'a, T>(
    cache: &'a mut Vec<(TextureId, T)>,
    texture: &Texture,
    create: impl FnOnce() -> T,
) -> &'a T {
    let id = texture.id();
    let index = cache
        .iter()
        .position(|(key, _)| *key == id)
        .unwrap_or_else(|| {
            if cache.len() >= 6 {
                cache.remove(0);
            }
            cache.push((id, create()));
            cache.len() - 1
        });
    &cache[index].1
}

#[derive(Default)]
pub(crate) struct Native(Vec<NativeView>);
struct NativeView {
    size: UVec2,
    format: TextureFormat,
    mode: Smaa,
    passes: Passes,
    uniform: UniformBuffer<Info>,
    spatial: Option<Spatial>,
    inputs: Vec<(TextureId, Inputs)>,
    outputs: Vec<(TextureId, TextureView)>,
}

struct Passes {
    pipelines: Pipelines,
    edges: TextureView,
    weights: TextureView,
    stencil: TextureView,
    edge: BindGroup,
    weight: BindGroup,
    neighborhood: BindGroup,
}
impl Passes {
    fn new(
        gpu: &Gpu,
        state: &State,
        size: UVec2,
        pipelines: Pipelines,
        area: &GpuImage,
        search: &GpuImage,
    ) -> Self {
        let view = |name, format| {
            gpu.texture(name, size, format, 1, false)
                .create_view(&default())
        };
        let edges = view("SMAA edges", TextureFormat::Rg8Unorm);
        let weights = view("SMAA weights", TextureFormat::Rgba8Unorm);
        let sampler = &state.sampler;
        Self {
            edge: gpu.bind(
                "SMAA edge",
                &state.edge,
                &BindGroupEntries::sequential((sampler,)),
            ),
            weight: gpu.bind(
                "SMAA weights",
                &state.weight,
                &BindGroupEntries::sequential((
                    &edges,
                    sampler,
                    &search.texture_view,
                    &area.texture_view,
                )),
            ),
            neighborhood: gpu.bind(
                "SMAA neighborhood",
                &state.neighborhood,
                &BindGroupEntries::sequential((&weights, sampler)),
            ),
            stencil: view("SMAA stencil", TextureFormat::Stencil8),
            pipelines,
            edges,
            weights,
        }
    }

    /// Edge detection, blending weights and neighborhood blending of each input
    /// into the same sRGB destination. Only the second spatial sample loads it.
    fn reconstruct(
        &self,
        encoder: &mut CommandEncoder,
        cache: &PipelineCache,
        destination: &TextureView,
        inputs: &[Inputs],
    ) {
        let pipelines = self.pipelines;
        for (sample, input) in inputs.iter().enumerate() {
            for (target, pipeline, source, group, stencil) in [
                (
                    &self.edges,
                    pipelines.edge,
                    &input.edges,
                    &self.edge,
                    Some(LoadOp::Clear(0)),
                ),
                (
                    &self.weights,
                    pipelines.weight,
                    &input.edges,
                    &self.weight,
                    Some(LoadOp::Load),
                ),
                (
                    destination,
                    pipelines.neighborhood[sample],
                    &input.neighborhood,
                    &self.neighborhood,
                    None,
                ),
            ] {
                let average = sample == 1 && stencil.is_none();
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("SMAA reconstruction"),
                    color_attachments: &[attachment(
                        target,
                        if average {
                            LoadOp::Load
                        } else {
                            LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        },
                    )],
                    depth_stencil_attachment: stencil.map(|load| {
                        RenderPassDepthStencilAttachment {
                            view: &self.stencil,
                            depth_ops: None,
                            stencil_ops: Some(Operations {
                                load,
                                store: StoreOp::Store,
                            }),
                        }
                    }),
                    ..default()
                });
                pass.set_pipeline(cache.get_render_pipeline(pipeline).unwrap());
                pass.set_bind_group(0, source, &[]);
                pass.set_bind_group(1, group, &[]);
                if stencil.is_some() {
                    pass.set_stencil_reference(1);
                }
                if average {
                    pass.set_blend_constant(wgpu::Color {
                        r: 0.5,
                        g: 0.5,
                        b: 0.5,
                        a: 0.5,
                    });
                }
                pass.draw(0..3, 0..1);
            }
        }
    }
}

impl Native {
    /// Whether SMAA is set up to draw `mode` at `size`, S2x calibrated; modes
    /// without SMAA always are.
    #[cfg(test)]
    pub(crate) fn ready(&self, mode: AntiAliasing, size: UVec2, cache: &PipelineCache) -> bool {
        Smaa::new(mode).is_none_or(|mode| {
            self.0.iter().any(|view| {
                view.size == size
                    && view.mode == mode
                    && view.passes.pipelines.ready(cache)
                    && view.spatial.as_ref().is_none_or(|s| s.calibrated)
            })
        })
    }

    /// Until the lookup tables and pipelines are ready the caller draws
    /// without SMAA, using plain MSAA for S2x.
    fn view(
        &mut self,
        context: &mut NativeContext,
        mode: Smaa,
        images: &RenderAssets<GpuImage>,
        gpu: &Gpu,
        size: UVec2,
        format: TextureFormat,
    ) -> Option<&mut NativeView> {
        let NativeContext {
            state: Some(state),
            luts: Some(luts),
            blit: Some(blit),
            specialized: Some(specialized),
        } = context
        else {
            return None;
        };
        let (area, search) = (images.get(&luts.area)?, images.get(&luts.search)?);
        let pipelines = match state.pipelines.get(&(format, mode.0)) {
            Some(pipelines) => *pipelines,
            None => {
                let pipelines = queue_pipelines(state, gpu.cache, format, mode, blit, specialized);
                state.pipelines.insert((format, mode.0), pipelines);
                pipelines
            }
        };
        if !pipelines.ready(gpu.cache) {
            return None;
        }
        let index = self
            .0
            .iter()
            .position(|v| (v.size, v.format, v.mode) == (size, format, mode))
            .unwrap_or_else(|| {
                // A resized scene, preview and field reflection may all draw in one frame.
                if self.0.len() >= 3 {
                    self.0.remove(0);
                }
                self.0.push(NativeView {
                    size,
                    format,
                    mode,
                    passes: Passes::new(gpu, state, size, pipelines, area, search),
                    uniform: gpu.uniform(size, 0),
                    spatial: mode.s2x().then(|| gpu.spatial(state, size, format)),
                    inputs: Vec::new(),
                    outputs: Vec::new(),
                });
                self.0.len() - 1
            });
        self.0.get_mut(index)
    }
    /// Reconstruct `input` into `destination` with a regular preset, as
    /// Bevy's SMAA pass does at the end of a camera. False, with nothing
    /// recorded, while the pipelines or lookup tables are not ready.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode(
        &mut self,
        context: &mut NativeContext,
        mode: AntiAliasing,
        images: &RenderAssets<GpuImage>,
        cache: &PipelineCache,
        device: &RenderDevice,
        queue: &RenderQueue,
        encoder: &mut CommandEncoder,
        input: &Texture,
        destination: &Texture,
    ) -> bool {
        let Some(mode) = Smaa::new(mode).filter(|mode| !mode.s2x()) else {
            return false;
        };
        let size = UVec2::new(input.width(), input.height());

        let gpu = Gpu {
            device,
            cache,
            queue,
        };
        let Some(view) = self.view(context, mode, images, &gpu, size, input.format()) else {
            return false;
        };
        let input = cached(&mut view.inputs, input, || {
            gpu.inputs(context.state.as_ref().unwrap(), input, &view.uniform, None)
        });
        let destination = cached(&mut view.outputs, destination, || {
            color_view(destination, view.format.add_srgb_suffix())
        });
        view.passes
            .reconstruct(encoder, cache, destination, std::slice::from_ref(input));
        true
    }

    /// S2x: the readable two-sample image the scene part draws into instead
    /// of a resolving one, or nothing while S2x is not ready; Bevy then draws
    /// plain MSAA as well.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn s2x_target(
        &mut self,
        context: &mut NativeContext,
        images: &RenderAssets<GpuImage>,
        cache: &PipelineCache,
        device: &RenderDevice,
        queue: &RenderQueue,
        size: UVec2,
        format: TextureFormat,
    ) -> Option<TextureView> {
        let mode = Smaa::new(AntiAliasing::SmaaS2x)?;

        let gpu = Gpu {
            device,
            cache,
            queue,
        };
        let view = self.view(context, mode, images, &gpu, size, format)?;
        Some(view.spatial.as_ref()?.msaa.clone())
    }
    /// S2x, after the scene part drew into [`Self::s2x_target`]: measure the
    /// sample order once, separate both samples and reconstruct each into
    /// `destination`, the second blended at half, as `render_s2x` does.
    pub(crate) fn s2x_reconstruct(
        &mut self,
        cache: &PipelineCache,
        encoder: &mut CommandEncoder,
        destination: &Texture,
    ) {
        let size = UVec2::new(destination.width(), destination.height());
        let Some(view) = self.0.iter_mut().find(|view| {
            view.size == size && view.format == destination.format() && view.mode.s2x()
        }) else {
            return;
        };
        let spatial = view.spatial.as_mut().unwrap();
        let pipelines = view.passes.pipelines.spatial.unwrap();
        let clear = LoadOp::Clear(wgpu::Color::BLACK);
        if !spatial.calibrated {
            fullscreen::draw(
                encoder,
                "S2x calibrate sample order",
                cache.get_render_pipeline(pipelines.calibrate).unwrap(),
                [&spatial.calibration],
                clear,
                None,
            );
            spatial.calibrated = true;
        }
        fullscreen::draw(
            encoder,
            "S2x separate samples",
            cache.get_render_pipeline(pipelines.split).unwrap(),
            [&spatial.colors[0], &spatial.colors[1]],
            clear,
            Some((&spatial.split, &[])),
        );
        let destination = cached(&mut view.outputs, destination, || {
            color_view(destination, view.format.add_srgb_suffix())
        });
        view.passes
            .reconstruct(encoder, cache, destination, &spatial.inputs);
    }
}
#[cfg(test)]
mod tests;
