//! Render-world half of the native frame renderer: one upload per data table,
//! one pass per target, state changes only where consecutive draws differ.
use super::{
    Destination, Draw, Frame, Material, Pass, Phase, Prepare, Source, Target as FrameTarget,
};
use crate::{
    field_dissolve::NativeScene, lighting::ENVIRONMENT_BYTES, materials::SURFACE_CHANNELS,
};
use bevy::{
    mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology, VertexBufferLayout},
    platform::collections::{HashMap, HashSet},
    prelude::*,
    render::{
        Extract, ExtractSchedule, RenderApp, RenderStartup,
        mesh::{RenderMesh, RenderMeshBufferInfo, allocator::MeshAllocator},
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{
                sampler, storage_buffer_read_only_sized, texture_2d, texture_2d_multisampled,
                uniform_buffer_sized,
            },
            *,
        },
        renderer::{RenderContext, RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue},
        texture::{FallbackImage, GpuImage, TextureCache},
    },
    shader::ShaderDefVal,
};
use std::num::NonZeroU64;

#[cfg(test)]
mod preparation_tests;
#[cfg(test)]
mod scene_sample_tests;
#[cfg(test)]
mod tests;

/// Encoded size of `field_ui::coverage::Coverage`: a count and 64 quads.
pub(super) const COVERAGE_BYTES: usize = crate::field_ui::Surface::COVERAGE_BYTES;
/// Uniform slots are padded to the largest offset alignment devices require.
const SLOT: u64 = 256;
const MAX_VIEWS: usize = 16;
// The view matrices and the environment have separate aligned dynamic offsets.
const VIEW_STRIDE: u64 = SLOT + (ENVIRONMENT_BYTES as u64).next_multiple_of(SLOT);
const COVERAGE_SLOT: u64 = (COVERAGE_BYTES as u64).next_multiple_of(SLOT);
const COVERAGE_SLOTS: u64 = 32;
const REFRACTION_BASE: u64 = MAX_VIEWS as u64 * VIEW_STRIDE;
const COVERAGE_BASE: u64 = REFRACTION_BASE + SLOT;
/// Dissolve opacity for the pass shared with `field_dissolve`.
const DISSOLVE_BASE: u64 = COVERAGE_BASE + COVERAGE_SLOTS * COVERAGE_SLOT;
const UNIFORM_BYTES: u64 = DISSOLVE_BASE + SLOT;
const DEPTH_FORMAT: TextureFormat = TextureFormat::Depth32Float;
/// Streamed vertices: position, normal, both UV sets and color as four vec4s.
const STREAM_STRIDE: u64 = 64;

#[derive(Clone, PartialEq, Eq, Hash)]
struct PipelineKey {
    mesh: Option<MeshKey>,
    fog: bool,
    target: TargetKey,
    material: Prepare,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MeshKey {
    layout: MeshVertexBufferLayoutRef,
    topology: PrimitiveTopology,
    strip_index_format: Option<IndexFormat>,
    // Only surface draws specialize the shader with these inputs.
    skinned: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct TargetKey {
    samples: u32,
    format: TextureFormat,
    depth: bool,
}

impl TargetKey {
    fn for_pass(pass: &Pass, format: TextureFormat) -> Self {
        Self {
            samples: pass.samples,
            format,
            depth: pass.destination != Destination::Output,
        }
    }

    fn image(self, material: Prepare) -> PipelineKey {
        PipelineKey {
            mesh: None,
            fog: false,
            target: self,
            material,
        }
    }
}

use crate::FrameShaders;

const REFRACTION_BYTES: u64 = size_of::<crate::field_refraction::Settings>() as u64;
const PULSE_BYTES: u64 = size_of::<crate::field_refraction::Pulse>() as u64;

/// One description drives both layout creation and binding, including the
/// non-contiguous indices required by the surface shader.
#[derive(Clone, Copy)]
enum Input {
    View(usize),
    Filter(usize),
    Repeat,
    Coverage,
    Settings,
    Pulses,
}
use Input::{Coverage, Filter, Pulses, Repeat, Settings, View as TextureSlot};

impl Input {
    fn layout(self) -> BindGroupLayoutEntryBuilder {
        match self {
            TextureSlot(_) => texture_2d(TextureSampleType::Float { filterable: true }),
            Filter(_) | Repeat => sampler(SamplerBindingType::Filtering),
            Coverage => uniform_buffer_sized(true, NonZeroU64::new(COVERAGE_BYTES as u64)),
            Settings => uniform_buffer_sized(false, NonZeroU64::new(REFRACTION_BYTES)),
            Pulses => storage_buffer_read_only_sized(false, NonZeroU64::new(PULSE_BYTES)),
        }
    }
}

fn frame_layout() -> BindGroupLayoutDescriptor {
    let uniform = |size| uniform_buffer_sized(true, NonZeroU64::new(size));
    let storage = || storage_buffer_read_only_sized(false, None);
    let entries = (
        uniform(208),
        uniform(ENVIRONMENT_BYTES as u64),
        storage(),
        storage(),
        storage(),
        storage(),
    );
    BindGroupLayoutDescriptor::new(
        "resonance/native-frame",
        &BindGroupLayoutEntries::sequential(ShaderStages::VERTEX_FRAGMENT, entries),
    )
}

fn scene_layouts() -> [BindGroupLayoutDescriptor; 2] {
    let depth = TextureSampleType::Float { filterable: false };
    [texture_2d(depth), texture_2d_multisampled(depth)].map(|depth| {
        let entries = (
            (0, TextureSlot(0).layout()),
            (1, Filter(0).layout()),
            (4, depth),
        );
        BindGroupLayoutDescriptor::new(
            "resonance/scene-sample",
            &BindGroupLayoutEntries::with_indices(ShaderStages::FRAGMENT, entries),
        )
    })
}

// Texture count, binding numbers and visibility select both halves of the GPU
// contract. The generated arrays are fixed-size even on a material cache miss.
macro_rules! material_layouts {
    ($($field:ident: $key:pat => $stage:ident, $count:literal, { $($slot:literal: $input:expr),+ };)+) => {
        struct Layouts {
            frame: BindGroupLayoutDescriptor,
            scene: [BindGroupLayoutDescriptor; 2],
            $($field: BindGroupLayoutDescriptor,)+
        }
        impl Default for Layouts {
            fn default() -> Self {
                Self {
                    frame: frame_layout(),
                    scene: scene_layouts(),
                    $($field: BindGroupLayoutDescriptor::new(
                        concat!("resonance/native-", stringify!($field)),
                        &[$($input.layout().build($slot, ShaderStages::$stage)),+],
                    ),)+
                }
            }
        }
        impl Layouts {
            fn material(&self, key: Prepare) -> (&BindGroupLayoutDescriptor, usize) {
                match key { $($key => (&self.$field, $count),)+ }
            }
            fn bind<'a>(&self, key: Prepare, resources: &Resources,
                resource: impl Fn(Input) -> BindingResource<'a>) -> BindGroup {
                let layout = resources.cache.get_bind_group_layout(self.material(key).0);
                let label = |name| match key {
                    Prepare::SceneSample { .. } => "resonance/native-scene-mask",
                    _ => name,
                };
                match key {
                    $($key => resources.device.create_bind_group(
                        label(concat!("resonance/native-", stringify!($field))),
                        &layout, &[$(BindGroupEntry { binding: $slot, resource: resource($input) }),+],
                    ),)+
                }
            }
        }
    };
}

material_layouts! {
    surface: Prepare::Surface(_) => FRAGMENT, 4, {
        0: TextureSlot(0), 1: Filter(1), 2: TextureSlot(2), 3: Filter(2),
        6: TextureSlot(3), 7: Filter(3)
    };
    ui: Prepare::Ui(_) => FRAGMENT, 4, {
        0: TextureSlot(0), 1: Filter(1), 2: TextureSlot(2), 3: Filter(2),
        4: TextureSlot(3), 5: Filter(3), 6: Coverage
    };
    output: Prepare::Output | Prepare::Composite => FRAGMENT, 2, {
        0: TextureSlot(0), 1: Filter(0), 2: TextureSlot(1), 3: Filter(1)
    };
    refraction: Prepare::Refraction { .. } => VERTEX_FRAGMENT, 3, {
        0: TextureSlot(0), 1: TextureSlot(1), 2: TextureSlot(2), 3: Repeat, 4: Settings, 5: Pulses
    };
    flat: _ => FRAGMENT, 1, { 0: TextureSlot(0), 1: Filter(0) };
}

fn binding(buffer: &Buffer, offset: u64, size: u64) -> BufferBinding<'_> {
    BufferBinding {
        buffer,
        offset,
        size: NonZeroU64::new(size),
    }
}

fn allocate(device: &RenderDevice, label: &'static str, usage: BufferUsages, size: u64) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some(label),
        size,
        usage,
        mapped_at_creation: false,
    })
}

struct Growing {
    label: &'static str,
    buffer: Buffer,
    sources: Vec<(u64, Range<u32>)>,
}
impl Growing {
    fn new(device: &RenderDevice, label: &'static str, usage: BufferUsages, capacity: u64) -> Self {
        Self {
            label,
            buffer: allocate(device, label, usage | BufferUsages::COPY_DST, capacity),
            sources: Vec::new(),
        }
    }
    /// Upload this frame's bytes, replacing the buffer when they outgrow it.
    fn write<T: bytemuck::Pod>(&mut self, resources: &Resources, data: &[T]) {
        let bytes = bytemuck::cast_slice(data);
        let size = bytes.len() as u64;
        if size > self.buffer.size() {
            self.buffer = allocate(
                &resources.device,
                self.label,
                self.buffer.usage(),
                size.next_power_of_two(),
            );
        }
        if size > 0 {
            resources.queue.write_buffer(&self.buffer, 0, bytes);
        }
    }
    fn write_stream<T: bytemuck::Pod>(
        &mut self,
        resources: &Resources,
        frame: &crate::materials::GeometryFrame<T>,
    ) -> usize {
        if self.sources == frame.sources {
            return 0;
        }
        let bytes = bytemuck::cast_slice(&frame.vertices);
        let uploaded = if bytes.len() as u64 > self.buffer.size() {
            // A replacement buffer has no retained prefix or suffix.
            self.write(resources, bytes);
            bytes.len()
        } else {
            // One copy spanning changed sources keeps small animated layers
            // from reuploading the unchanged menu around them.
            let mut changed = frame
                .sources
                .iter()
                .enumerate()
                .filter_map(|(index, source)| {
                    (self.sources.get(index) != Some(source)).then_some(source.1.clone())
                });
            if let Some(first) = changed.next() {
                let end = changed.next_back().map_or(first.end, |last| last.end);
                let stride = std::mem::size_of::<T>();
                let start = first.start as usize * stride;
                let end = end as usize * stride;
                if start < end {
                    resources
                        .queue
                        .write_buffer(&self.buffer, start as u64, &bytes[start..end]);
                }
                end - start
            } else {
                0 // Only an unused tail disappeared.
            }
        };
        self.sources.clone_from(&frame.sources);
        uploaded
    }
}

struct Buffers {
    uniforms: Buffer,
    draws: Growing,
    joints: Growing,
    vertices: Growing,
    ui_vertices: Growing,
    pulses: Growing,
    /// Bound when a record table does not exist on this device.
    empty: Buffer,
}

#[derive(Clone, Default)]
struct Target {
    color: Option<TextureView>,
    depth: Option<TextureView>,
}

// Compare GPU identities directly, including a refraction pulse buffer
// that may grow independently of the material's image handles.
struct Prepared {
    group: BindGroup,
    textures: [(TextureViewId, SamplerId); 4],
    pulses: Option<BufferId>,
}

/// Keep distinct image configurations in insertion order. A lookup reuses
/// the binding and preserves the original eviction order.
type Recent<K, V> = Vec<(K, V)>;

fn cached<K: PartialEq, V>(
    entries: &mut Recent<K, V>,
    capacity: usize,
    key: K,
    create: impl FnOnce() -> V,
) -> &mut V {
    let index = entries
        .iter()
        .position(|(id, _)| *id == key)
        .unwrap_or_else(|| {
            if entries.len() >= capacity {
                entries.remove(0);
            }
            entries.push((key, create()));
            entries.len() - 1
        });
    &mut entries[index].1
}

#[derive(Resource, Default)]
struct FrameState {
    frame: Frame,
    resolved: Vec<Option<Resolved>>,
    groups: Vec<Option<BindGroup>>,
}

/// Persistent GPU resources, independent of the frame being prepared and drawn.
#[derive(Resource)]
struct Renderer {
    layouts: Layouts,
    buffers: Buffers,
    frame_group: Option<([BufferId; 4], BindGroup)>,
    materials: HashMap<Material, Prepared>,
    pipelines: HashMap<PipelineKey, CachedRenderPipelineId>,
    targets: HashMap<AttachmentId, Target>,
    /// Scene and scratch swap after a pass that reads and redraws the scene.
    scene: Recent<(Extent3d, TextureFormat), [NativeScene; 2]>,
    /// Offscreen cameras can use other sizes and formats.
    offscreen_images: Recent<(Extent3d, TextureFormat), [NativeScene; 2]>,
    smaa: crate::anti_aliasing::NativeSmaa,
    scene_groups: Recent<(TextureViewId, TextureViewId), (BindGroup, BindGroup)>,
    linear: Sampler,
    repeating: Sampler,
    blits: Recent<TextureViewId, BindGroup>,
    /// Panel bindings, for their current textures.
    panels: Recent<TextureViewId, BindGroup>,
    nearest: Sampler,
    uniforms: Vec<u8>,
    /// Whether surface draws pass their material record row as an immediate;
    /// decided during render startup, see [`immediate_slot`].
    immediate_slot: bool,
}

/// Surface draws pass their material record row to the fragment shader as an
/// immediate, when the device has them, instead of as a flat varying. The
/// values and the arithmetic are the same; a slot that is uniform across the
/// draw lets the GPU compiler load the material record and evaluate its
/// uniform math once per draw. Devices without immediates keep the varying.
fn immediate_slot(device: &RenderDevice) -> bool {
    device.features().contains(wgpu::Features::IMMEDIATES)
        && device.limits().max_immediate_size >= IMMEDIATE_BYTES
}
const IMMEDIATE_BYTES: u32 = 4;

/// What the frame drew, for scene admission: GPU preparation reads which draws
/// and pipelines were ready.
#[derive(Resource, Default)]
pub(crate) struct Drawn {
    /// Each draw encoded this frame with the pipeline it uses.
    pub draws: Vec<(bevy::render::sync_world::MainEntity, CachedRenderPipelineId)>,
    /// Draws of the compiled frame whose pipeline is still being created.
    pub pending: usize,
    pub geometry: GeometryStats,
}

/// Actual snapshot copies and GPU uploads, including unchanged frames.
#[derive(Clone, Copy, Default, serde::Serialize)]
pub(crate) struct GeometryStats {
    pub surface_vertices: usize,
    pub ui_vertices: usize,
    pub surface_copied_vertices: usize,
    pub ui_copied_vertices: usize,
    pub surface_upload_bytes: usize,
    pub ui_upload_bytes: usize,
}

/// A draw with every GPU object it needs.
struct Resolved {
    pipeline: CachedRenderPipelineId,
    vertex_buffer: Buffer,
    indices: Option<(Buffer, IndexFormat, Range<u32>)>,
    vertex_range: Range<u32>,
}
use std::ops::Range;

pub(super) fn install(app: &mut App) {
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render
        .init_resource::<FrameState>()
        .init_resource::<Drawn>()
        .add_systems(RenderStartup, prepare_samples)
        .add_systems(ExtractSchedule, extract)
        .add_systems(RenderGraph, draw.in_set(RenderGraphSystems::Render));
}

/// Both battle depth modes are warmed before battle admission, even when the
/// first frame has no scene-sampling particles.
#[derive(Resource)]
pub(crate) struct SamplePipelines {
    battle: Vec<CachedRenderPipelineId>,
    refraction: [[CachedRenderPipelineId; 2]; 2],
}
impl SamplePipelines {
    pub fn ready(&self, cache: &PipelineCache) -> anyhow::Result<bool> {
        for &id in &self.battle {
            if !crate::gpu_prepare::pipeline(cache, id)
                .map_err(|e| anyhow::anyhow!("battle scene-sampling pipeline: {e}"))?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
fn prepare_samples(
    mut commands: Commands,
    device: Res<RenderDevice>,
    shaders: Res<FrameShaders>,
    cache: Res<PipelineCache>,
) {
    use BufferUsages as Usage;
    let buffers = {
        let storage = |label, size| Growing::new(&device, label, Usage::STORAGE, size);
        let stream = |label, stride| Growing::new(&device, label, Usage::VERTEX, stride * 16384);
        let uniform = Usage::UNIFORM | Usage::COPY_DST;
        Buffers {
            uniforms: allocate(&device, "resonance/native-uniforms", uniform, UNIFORM_BYTES),
            draws: storage("resonance/native-draws", 80 * 4096),
            joints: storage("resonance/native-joints", 64 * 4096),
            pulses: storage("resonance/native-refraction-pulses", PULSE_BYTES),
            vertices: stream("resonance/native-vertices", STREAM_STRIDE),
            ui_vertices: stream("resonance/native-ui-vertices", 60),
            empty: allocate(&device, "resonance/native-empty", Usage::STORAGE, 256),
        }
    };

    let linear = |address| {
        device.create_sampler(&SamplerDescriptor {
            address_mode_u: address,
            address_mode_v: address,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        })
    };
    let immediate_slot = immediate_slot(&device);
    if immediate_slot {
        info!("Native surface draws pass their material row as an immediate");
    }
    let mut renderer = Renderer {
        layouts: default(),
        buffers,
        frame_group: None,
        materials: default(),
        pipelines: default(),
        targets: default(),
        scene: default(),
        offscreen_images: default(),
        smaa: default(),
        scene_groups: default(),
        linear: linear(AddressMode::ClampToEdge),
        repeating: linear(AddressMode::Repeat),
        blits: default(),
        panels: default(),
        nearest: device.create_sampler(&default()),
        uniforms: default(),
        immediate_slot,
    };
    let mut prepare = |samples, material| {
        let target = TargetKey {
            samples,
            format: crate::renderer::SCENE_COLOR_FORMAT,
            depth: false,
        };
        renderer
            .pipeline(target.image(material), &shaders, &cache)
            .unwrap()
    };
    let mut ids = Vec::new();
    for samples in [1, 2] {
        for depth_test in [false, true] {
            ids.push(prepare(
                samples,
                Prepare::SceneSample {
                    masked: true,
                    depth_test,
                },
            ));
        }
    }
    ids.push(prepare(1, Prepare::Blit));
    let refraction = [1, 2].map(|samples| {
        [false, true].map(|ripple| prepare(samples, Prepare::Refraction { ripple }))
    });
    commands.insert_resource(renderer);
    commands.insert_resource(SamplePipelines {
        battle: ids,
        refraction,
    });
}

/// Whether the native frame's SMAA is set up to draw `mode` at `size`.
#[cfg(test)]
pub(crate) fn smaa_ready(
    app: &App,
    mode: resonance_content::menu_data::AntiAliasing,
    size: UVec2,
) -> bool {
    let render = app.sub_app(RenderApp).world();
    smaa(app).is_some_and(|smaa| smaa.ready(mode, size, render.resource::<PipelineCache>()))
}

#[cfg(test)]
pub(crate) fn smaa(app: &App) -> Option<&crate::anti_aliasing::NativeSmaa> {
    app.sub_app(RenderApp)
        .world()
        .get_resource::<Renderer>()
        .map(|renderer| &renderer.smaa)
}

/// Take the compiled frame; the main world reuses the previous one's storage.
fn extract(
    source: Extract<Res<Source>>,
    mut image_events: Extract<MessageReader<AssetEvent<Image>>>,
    mut invalidated: Local<HashSet<AssetId<Image>>>,
    mut renderer: ResMut<Renderer>,
    mut frame: ResMut<FrameState>,
    mut windows: Query<(
        bevy::render::sync_world::MainEntity,
        &mut bevy::render::view::ExtractedWindow,
    )>,
) {
    // Bind groups own GPU textures independently of their image assets. Release
    // both cached and per-frame references, including on frames with no draws.
    frame.groups.clear();
    frame.resolved.clear();
    invalidated.clear();
    invalidated.extend(image_events.read().filter_map(|event| match event {
        AssetEvent::Unused { id } | AssetEvent::Modified { id } => Some(*id),
        // Removed alone can mean a render-only image left the CPU world.
        // Like RenderAssets, keep its GPU resources until the last handle drops.
        _ => None,
    }));
    if !invalidated.is_empty() {
        renderer.materials.retain(|material, _| {
            !material
                .textures
                .iter()
                .flatten()
                .any(|id| invalidated.contains(id))
        });
    }
    std::mem::swap(&mut *source.0.lock().unwrap(), &mut frame.frame);
    // No camera of Bevy's targets the windows this frame draws; asking for a
    // present has Bevy acquire their swap chain textures and present them
    // after the frame's commands are submitted.
    for pass in &frame.frame.passes {
        if let FrameTarget::Window(entity) = pass.target {
            for (window, mut extracted) in &mut windows {
                if window == entity {
                    extracted.needs_initial_present = true;
                }
            }
        }
    }
}

/// Resolve image and window targets once, before preparing pipelines or
/// retiring stale attachments. Never retain a swap chain view across frames.
struct PassTarget {
    output: TextureView,
    size: Extent3d,
    key: TargetKey,
}
type AttachmentId = (u32, u32, TargetKey);
impl PassTarget {
    fn resolve(pass: &Pass, resources: &Resources) -> Option<Self> {
        let (output, size, format) = match pass.target {
            FrameTarget::Image(id) => {
                let image = resources.images.get(id)?;
                let desc = &image.texture_descriptor;
                (image.texture_view.clone(), desc.size, desc.format)
            }
            FrameTarget::Window(entity) => {
                let (_, window) = resources.windows.iter().find(|(id, _)| *id == entity)?;
                let size = Extent3d {
                    width: window.physical_width,
                    height: window.physical_height,
                    depth_or_array_layers: 1,
                };
                (
                    window.swap_chain_texture_view.clone()?,
                    size,
                    window.swap_chain_texture_view_format?,
                )
            }
        };
        Some(Self {
            output,
            size,
            key: TargetKey::for_pass(pass, format),
        })
    }

    fn id(&self) -> AttachmentId {
        (self.size.width, self.size.height, self.key)
    }

    fn texture(
        &self,
        label: &'static str,
        format: TextureFormat,
        samples: u32,
    ) -> TextureDescriptor<'static> {
        TextureDescriptor {
            label: Some(label),
            size: self.size,
            mip_level_count: 1,
            sample_count: samples,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        }
    }

    fn attachments(&self, device: &RenderDevice) -> Target {
        let TargetKey {
            samples,
            format,
            depth,
        } = self.key;
        let texture = |label, format| {
            let mut spec = self.texture(label, format, samples);
            // Scene-sampling particles read the depth image.
            spec.usage |= TextureUsages::TEXTURE_BINDING;
            device.create_texture(&spec).create_view(&default())
        };
        Target {
            color: (samples > 1).then(|| texture("resonance/native-color", format)),
            depth: depth.then(|| texture("resonance/native-depth", DEPTH_FORMAT)),
        }
    }

    /// A screenshot redirects its target into a capture texture, which Bevy
    /// afterwards copies to the image or swap chain and reads back.
    fn redirect(
        &mut self,
        pass: &Pass,
        resources: &Resources,
        textures: &mut TextureCache,
        encoder: &mut CommandEncoder,
    ) {
        use bevy::camera::NormalizedRenderTarget as RenderTarget;
        let capture = resources
            .attachments
            .iter()
            .find_map(|(target, attachment)| {
                let target = match target {
                    RenderTarget::Image(image) => FrameTarget::Image(image.handle.id()),
                    RenderTarget::Window(window) if attachment.view.id() != self.output.id() => {
                        FrameTarget::Window(window.entity())
                    }
                    _ => return None,
                };
                (pass.target == target).then_some(&attachment.view)
            });
        if pass.retain_output {
            // Give screenshots the retained frame while the replacement renders offscreen.
            if let Some(view) = capture.filter(|capture| capture.id() != self.output.id()) {
                let device = resources.device.wgpu_device();
                wgpu::util::TextureBlitter::new(device, view.texture().format()).copy(
                    device,
                    encoder,
                    &self.output,
                    view,
                );
            }
            let spec = self.texture("resonance/field-warmup", self.key.format, 1);
            self.output = textures.get(&resources.device, spec).default_view;
        } else if let Some(capture) = capture {
            self.output = capture.clone();
        }
    }
}

/// A flat quad's vertex attributes: position, uv and, when the mesh has
/// them, colors, whose alpha the menu backdrop applies.
fn flat_layout(
    mesh: Option<&MeshKey>,
    masked: bool,
    names: &mut Vec<&'static str>,
) -> Option<VertexBufferLayout> {
    let Some(mesh) = mesh else {
        names.push("VERTEX_COLORS");
        return Some(streamed_layout());
    };
    let mut attributes = vec![
        Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
        Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
    ];
    if masked {
        attributes.push(Mesh::ATTRIBUTE_NORMAL.at_shader_location(1));
    }
    if mesh.layout.0.contains(Mesh::ATTRIBUTE_COLOR) {
        attributes.push(Mesh::ATTRIBUTE_COLOR.at_shader_location(5));
        names.push("VERTEX_COLORS");
    }
    mesh.layout.0.get_layout(&attributes).ok()
}

fn defs(names: &[&'static str]) -> Vec<ShaderDefVal> {
    let mut defs: Vec<ShaderDefVal> = names.iter().map(|name| (*name).into()).collect();
    defs.push(ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 1));
    defs
}

// The same attributes and locations drive both mesh and streamed draws.
const CHANNELS: [(bevy::mesh::MeshVertexAttribute, u64, u32, &str); 4] = [
    (Mesh::ATTRIBUTE_NORMAL, 16, 1, "VERTEX_NORMALS"),
    (Mesh::ATTRIBUTE_UV_0, 32, 2, "VERTEX_UVS_A"),
    (Mesh::ATTRIBUTE_UV_1, 40, 3, "VERTEX_UVS_B"),
    (Mesh::ATTRIBUTE_COLOR, 48, 5, "VERTEX_COLORS"),
];

fn streamed_layout() -> VertexBufferLayout {
    let mut attributes = vec![VertexAttribute {
        format: VertexFormat::Float32x3,
        offset: 0,
        shader_location: 0,
    }];
    for (attribute, offset, shader_location, _) in CHANNELS {
        attributes.push(VertexAttribute {
            format: attribute.format,
            offset,
            shader_location,
        });
    }
    VertexBufferLayout {
        array_stride: STREAM_STRIDE,
        step_mode: VertexStepMode::Vertex,
        attributes,
    }
}

impl MeshKey {
    fn surface_layout(&self, names: &mut Vec<&'static str>) -> Option<VertexBufferLayout> {
        let layout = &self.layout.0;
        let mut attributes = vec![Mesh::ATTRIBUTE_POSITION.at_shader_location(0)];
        for (attr, _, location, def) in CHANNELS {
            if layout.contains(attr) {
                attributes.push(attr.at_shader_location(location));
                names.push(def);
            }
        }
        if self.skinned {
            attributes.push(Mesh::ATTRIBUTE_JOINT_INDEX.at_shader_location(6));
            attributes.push(Mesh::ATTRIBUTE_JOINT_WEIGHT.at_shader_location(7));
            names.push("SKINNED");
        }
        if layout.contains(SURFACE_CHANNELS) {
            attributes.push(SURFACE_CHANNELS.at_shader_location(8));
            names.push("SURFACE_LAYOUT");
        }
        layout.get_layout(&attributes).ok()
    }
}

impl Renderer {
    fn pipeline(
        &mut self,
        key: PipelineKey,
        shaders: &FrameShaders,
        cache: &PipelineCache,
    ) -> Option<CachedRenderPipelineId> {
        if let Some(id) = self.pipelines.get(&key) {
            return Some(*id);
        }
        let TargetKey {
            samples,
            format,
            depth,
        } = key.target;
        let mut primitive = PrimitiveState::default();
        if let Some(mesh) = &key.mesh {
            primitive.topology = mesh.topology;
            primitive.strip_index_format = mesh.strip_index_format;
        }

        let mut layout = vec![
            self.layouts.frame.clone(),
            self.layouts.material(key.material).0.clone(),
        ];
        let mut shader = &shaders.flat;
        let mut vertex = None;
        let mut entries = ["vertex", "fragment"];
        let mut names = Vec::new();
        let mut buffers = Vec::new();
        let mut immediate_size = 0;
        let mut depth_test = None;
        let alpha = Some(BlendState::ALPHA_BLENDING);
        let premultiplied = Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        // Ordered by the display list, like the overlay art.
        let overlay = (false, CompareFunction::Always);
        let reads_scene = matches!(
            key.material,
            Prepare::Refraction { .. } | Prepare::SceneSample { .. }
        );
        if reads_scene {
            names.push("NATIVE_SCENE");
            layout.push(self.layouts.scene[usize::from(samples > 1)].clone());
        }
        let (label, blend) = match key.material {
            Prepare::Refraction { ripple } => {
                shader = &shaders.refraction;
                if ripple {
                    entries = ["quad_vertex", "quad_fragment"];
                } else {
                    vertex = Some(&shaders.fullscreen);
                    entries[0] = "fullscreen_vertex_shader";
                }
                ("refraction", ripple.then_some(BlendState::ALPHA_BLENDING))
            }
            Prepare::SceneSample { masked, depth_test } => {
                if masked {
                    names.push("MASKED_SCENE");
                }
                if depth_test {
                    names.push("DEPTH_TEST");
                }
                shader = &shaders.scene_sample;
                buffers.push(flat_layout(key.mesh.as_ref(), masked, &mut names)?);
                primitive.cull_mode = (!masked).then_some(Face::Back);
                ("scene-sample", alpha)
            }
            Prepare::Surface(material) => {
                let state = material.native_state();
                names = state.defs;
                if key.fog {
                    names.push("DISTANCE_FOG");
                }
                buffers.push(if let Some(mesh) = &key.mesh {
                    mesh.surface_layout(&mut names)?
                } else {
                    names.extend(CHANNELS.map(|(_, _, _, name)| name));
                    streamed_layout()
                });
                if self.immediate_slot {
                    names.push("NATIVE_IMMEDIATE_SLOT");
                    immediate_size = IMMEDIATE_BYTES;
                }
                vertex = Some(&shaders.surface_vertex);
                shader = &shaders.surface_fragment;
                primitive.cull_mode = state.cull;
                depth_test = Some((state.depth_write, state.depth_compare));
                ("surface", state.blend)
            }
            Prepare::Ui(material) => {
                let state = material.native_state(samples);
                shader = &shaders.ui;
                names = state.defs;
                buffers.push(state.layout);
                // Ordered overlay art must not be clipped by the scene's depth.
                depth_test = Some(overlay);
                ("ui", Some(state.blend))
            }
            Prepare::Blit | Prepare::Panel => {
                vertex = Some(&shaders.fullscreen);
                entries = ["fullscreen_vertex_shader", "blit"];
                depth_test = depth.then_some(overlay);
                if key.material == Prepare::Panel {
                    ("panel", alpha)
                } else {
                    ("blit", None)
                }
            }
            flat => {
                buffers.push(flat_layout(key.mesh.as_ref(), false, &mut names)?);
                depth_test = match flat {
                    Prepare::Glow | Prepare::Water => {
                        Some((flat == Prepare::Water, CompareFunction::Greater))
                    }
                    Prepare::Output => None,
                    _ => depth.then_some(overlay),
                };
                let (entry, blend) = match flat {
                    Prepare::Text => ("text", premultiplied),
                    Prepare::Backdrop => ("backdrop", alpha),
                    Prepare::Composite => ("composite", premultiplied),
                    Prepare::Glow => (
                        "glow",
                        Some(BlendState {
                            color: BlendComponent {
                                src_factor: BlendFactor::SrcAlpha,
                                dst_factor: BlendFactor::One,
                                operation: BlendOperation::Add,
                            },
                            alpha: BlendComponent::OVER,
                        }),
                    ),
                    Prepare::Water => ("water", alpha),
                    _ => ("output", None),
                };
                entries[1] = entry;
                (entry, blend)
            }
        };
        if reads_scene && samples > 1 {
            names.push("MULTISAMPLED_DEPTH");
        }
        let shader_defs = defs(&names);
        let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(format!("resonance/native-{label}").into()),
            layout,
            primitive,
            immediate_size,
            vertex: VertexState {
                shader: vertex.unwrap_or(shader).clone(),
                shader_defs: shader_defs.clone(),
                entry_point: Some(entries[0].into()),
                buffers,
                ..default()
            },
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(entries[1].into()),
                shader_defs: if key.material == Prepare::Output {
                    defs(&[])
                } else {
                    shader_defs
                },
                targets: vec![Some(ColorTargetState {
                    format,
                    blend,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            multisample: MultisampleState {
                count: if reads_scene { 1 } else { samples },
                ..default()
            },
            depth_stencil: depth_test.map(|(write, compare)| DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: default(),
                bias: default(),
            }),
            ..default()
        });
        self.pipelines.insert(key, id);
        Some(id)
    }

    fn image_pipeline<'r>(
        &mut self,
        resources: &'r Resources,
        key: PipelineKey,
    ) -> Option<&'r RenderPipeline> {
        let id = self.pipeline(key, &resources.shaders, &resources.cache)?;
        resources.cache.get_render_pipeline(id)
    }

    fn image_group(
        &mut self,
        resources: &Resources,
        view: &TextureView,
        panel: bool,
    ) -> &BindGroup {
        let (entries, label) = if panel {
            (&mut self.panels, "resonance/native-panel")
        } else {
            (&mut self.blits, "resonance/native-blit")
        };
        let device = &resources.device;
        cached(entries, 4, view.id(), || {
            device.create_bind_group(
                label,
                &resources.cache.get_bind_group_layout(&self.layouts.flat),
                &BindGroupEntries::sequential((view, &self.nearest)),
            )
        })
    }

    /// The material's textures as a bind group, rebuilt when a view changes.
    fn material(&mut self, material: &Material, resources: &Resources) -> Option<BindGroup> {
        let Resources {
            images, fallback, ..
        } = resources;
        let uniforms = &self.buffers.uniforms;
        let pulses = &self.buffers.pulses.buffer;
        let (_, used) = self.layouts.material(material.key);
        let mut slots = [&fallback.d2; 4];
        for i in 0..used {
            if let Some(id) = material.textures[i] {
                slots[i] = images.get(id)?;
            } else if used == 2 && i == 1 {
                // Without an overlay the shader ignores the second texture.
                slots[i] = slots[0];
            }
        }
        let textures = slots.map(|s| (s.texture_view.id(), s.sampler.id()));
        let refracting = matches!(material.key, Prepare::Refraction { .. });
        let pulse_id = refracting.then(|| pulses.id());
        if let Some(prepared) = self.materials.get(material)
            && prepared.textures == textures
            && prepared.pulses == pulse_id
        {
            return Some(prepared.group.clone());
        }

        use BindingResource as Resource;
        let group = self
            .layouts
            .bind(material.key, resources, |input| match input {
                TextureSlot(i) => Resource::TextureView(&slots[i].texture_view),
                Filter(i) => Resource::Sampler(&slots[i].sampler),
                Repeat => Resource::Sampler(&self.repeating),
                Coverage => {
                    Resource::Buffer(binding(uniforms, COVERAGE_BASE, COVERAGE_BYTES as u64))
                }
                Settings => Resource::Buffer(binding(uniforms, REFRACTION_BASE, REFRACTION_BYTES)),
                Pulses => Resource::Buffer(pulses.as_entire_buffer_binding()),
            });
        self.materials.insert(
            *material,
            Prepared {
                group: group.clone(),
                textures,
                pulses: pulse_id,
            },
        );
        Some(group)
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Resources<'w, 's> {
    shaders: Res<'w, FrameShaders>,
    samples: Res<'w, SamplePipelines>,
    device: Res<'w, RenderDevice>,
    queue: Res<'w, RenderQueue>,
    cache: Res<'w, PipelineCache>,
    images: Res<'w, RenderAssets<GpuImage>>,
    meshes: Res<'w, RenderAssets<RenderMesh>>,
    allocator: Res<'w, MeshAllocator>,
    fallback: Res<'w, FallbackImage>,
    attachments: Res<'w, bevy::render::view::ViewTargetAttachments>,
    windows: Query<
        'w,
        's,
        (
            bevy::render::sync_world::MainEntity,
            &'static bevy::render::view::ExtractedWindow,
        ),
    >,
}

#[derive(bevy::ecs::system::SystemParam)]
struct Effects<'w> {
    history: Option<ResMut<'w, crate::field_dissolve::SceneHistory>>,
    dissolve: Option<Res<'w, crate::field_dissolve::Pipeline>>,
    refraction_ready: Option<Res<'w, crate::field_refraction::Ready>>,
    smaa: crate::anti_aliasing::NativeSmaaContext<'w>,
}

fn draw(
    mut renderer: ResMut<Renderer>,
    mut state: ResMut<FrameState>,
    resources: Resources,
    mut effects: Effects,
    mut drawn: ResMut<Drawn>,
    mut textures: ResMut<TextureCache>,
    mut targets: Local<Vec<Option<PassTarget>>>,
    mut context: RenderContext,
) {
    drawn.draws.clear();
    drawn.pending = 0;
    drawn.geometry = default();
    let state = &mut *state;
    targets.extend(
        state
            .frame
            .passes
            .iter()
            .map(|pass| PassTarget::resolve(pass, &resources)),
    );
    if !state.frame.passes.iter().any(|pass| pass.smaa.is_some()) {
        renderer.smaa = default();
    }
    // Preserve all configurations in this frame, including offscreen cameras,
    // but release obsolete resolution/MSAA attachments before allocating more.
    let renderer = &mut *renderer;
    renderer
        .targets
        .retain(|id, _| targets.iter().flatten().any(|target| target.id() == *id));
    renderer.scene_groups.retain(|((_, depth), _)| {
        renderer
            .targets
            .values()
            .filter_map(|target| target.depth.as_ref())
            .any(|view| view.id() == *depth)
    });
    if state.frame.passes.is_empty() {
        return;
    }
    sort(&mut state.frame, &resources.meshes);
    let [surface_upload_bytes, ui_upload_bytes] = upload_frame(renderer, &state.frame, &resources);
    drawn.geometry = GeometryStats {
        surface_vertices: state.frame.vertices.vertices.len(),
        ui_vertices: state.frame.ui_vertices.vertices.len(),
        surface_copied_vertices: state.frame.vertices.copied_vertices,
        ui_copied_vertices: state.frame.ui_vertices.copied_vertices,
        surface_upload_bytes,
        ui_upload_bytes,
    };
    prepare_draws(renderer, state, &targets, &resources, &mut drawn);
    let recording = Recording {
        state,
        cache: &resources.cache,
        frame_group: renderer.frame_group.as_ref().unwrap().1.clone(),
        immediate: renderer.immediate_slot,
    };
    let encoder = context.command_encoder();
    for (pass, target) in state.frame.passes.iter().zip(targets.drain(..)) {
        let Some(mut target) = target else { continue };
        target.redirect(pass, &resources, &mut textures, encoder);
        recording.draw_pass(renderer, pass, &target, &resources, &mut effects, encoder);
    }
}

fn upload_frame(renderer: &mut Renderer, frame: &Frame, resources: &Resources) -> [usize; 2] {
    let Resources {
        device,
        queue,
        cache,
        ..
    } = resources;
    let buffers = &mut renderer.buffers;
    // One upload per table.
    let data = &mut renderer.uniforms;
    data.clear();
    data.resize(frame.views.len().min(MAX_VIEWS) * VIEW_STRIDE as usize, 0);
    for (bytes, view) in data
        .chunks_exact_mut(VIEW_STRIDE as usize)
        .zip(&frame.views)
    {
        bytes[..64].copy_from_slice(bytemuck::cast_slice(&view.clip_from_world.to_cols_array()));
        bytes[64..128].copy_from_slice(bytemuck::cast_slice(&view.view_from_world.to_cols_array()));
        if let Some((_, projection)) = frame.shadow {
            bytes[128..192].copy_from_slice(bytemuck::cast_slice(&projection.to_cols_array()));
        }
        bytes[192..196].copy_from_slice(&u32::from(view.shadow_pass).to_ne_bytes());
        bytes[196..200].copy_from_slice(&u32::from(view.lights.is_some()).to_ne_bytes());
        let environment = &mut bytes[SLOT as usize..];
        if let Some((color, range)) = view.fog {
            environment[..16].copy_from_slice(bytemuck::cast_slice(&color));
            environment[16..24].copy_from_slice(bytemuck::cast_slice(&range));
        }
        if let Some(lights) = &view.lights {
            lights.write(environment);
        }
    }
    if let Some(effect) = frame
        .passes
        .iter()
        .find_map(|pass| pass.refraction.as_ref())
    {
        let settings = bytemuck::bytes_of(&effect.settings);
        data.resize(REFRACTION_BASE as usize, 0);
        data.extend_from_slice(settings);
        buffers.pulses.write(resources, &effect.pulses);
    }
    // Views and coverage tables go up as one copy: every separate write
    // is a copy command of its own, and on Honeykrisp each one consumes
    // command memory that a busy frame then reallocates in the kernel.
    let tables = frame.coverage.as_chunks::<COVERAGE_BYTES>().0;
    let used = tables.len().min(COVERAGE_SLOTS as usize - 1);
    if used > 0 {
        let first = (COVERAGE_BASE + COVERAGE_SLOT) as usize;
        data.resize(first + used * COVERAGE_SLOT as usize, 0);
        for (slot, table) in data[first..]
            .chunks_exact_mut(COVERAGE_SLOT as usize)
            .zip(tables)
        {
            slot[..COVERAGE_BYTES].copy_from_slice(table);
        }
    }
    queue.write_buffer(&buffers.uniforms, 0, data);
    buffers.draws.write(resources, &frame.records);
    buffers.joints.write(resources, &frame.joints);
    let uploaded = [
        buffers.vertices.write_stream(resources, &frame.vertices),
        buffers
            .ui_vertices
            .write_stream(resources, &frame.ui_vertices),
    ];

    let title = frame.title_states.as_ref().unwrap_or(&buffers.empty);
    let world = frame.world_states.as_ref().unwrap_or(&buffers.empty);
    // The device's uniform and sampler allocations cannot change. Only
    // growing tables and independently published records need invalidation.
    let identity = [
        buffers.draws.buffer.id(),
        buffers.joints.buffer.id(),
        title.id(),
        world.id(),
    ];
    if renderer
        .frame_group
        .as_ref()
        .is_none_or(|(current, _)| *current != identity)
    {
        let group = device.create_bind_group(
            "resonance/native-frame",
            &cache.get_bind_group_layout(&renderer.layouts.frame),
            &BindGroupEntries::sequential((
                binding(&buffers.uniforms, 0, 208),
                binding(&buffers.uniforms, 0, ENVIRONMENT_BYTES as u64),
                buffers.draws.buffer.as_entire_buffer_binding(),
                buffers.joints.buffer.as_entire_buffer_binding(),
                title.as_entire_buffer_binding(),
                world.as_entire_buffer_binding(),
            )),
        );
        renderer.frame_group = Some((identity, group));
    }
    uploaded
}

fn prepare_draws(
    renderer: &mut Renderer,
    state: &mut FrameState,
    targets: &[Option<PassTarget>],
    resources: &Resources,
    drawn: &mut Drawn,
) {
    let FrameState {
        frame,
        groups,
        resolved,
        ..
    } = state;

    // Materials once per frame, then every draw's pipeline and geometry.
    groups.clear();
    for material in &frame.materials {
        groups.push(renderer.material(material, resources));
    }
    resolved.clear();
    resolved.resize_with(frame.draws.len(), || None);
    for (pass, target) in frame.passes.iter().zip(targets) {
        let Some(target) = target else { continue };
        for view in &frame.views[pass.views.start as usize..pass.views.end as usize] {
            for &index in &frame.order[view.draws.clone()] {
                let draw = &frame.draws[index];
                resolved[index] = resolve(
                    renderer,
                    draw,
                    &frame.materials[draw.material as usize],
                    view.fog.is_some(),
                    target.key,
                    resources,
                );
            }
        }
    }

    // A model or canvas is a single admission unit even when several textures or
    // pipelines contribute to it. Drop partial observations until all groups bind.
    for &index in &frame.order {
        let draw = &frame.draws[index];
        let (Some(item), Some(_)) = (&resolved[index], &groups[draw.material as usize]) else {
            frame.incomplete.insert(draw.entity);
            continue;
        };
        if matches!(
            crate::gpu_prepare::pipeline(&resources.cache, item.pipeline),
            Ok(false)
        ) {
            drawn.pending += 1;
        }
        drawn.draws.push((draw.entity.into(), item.pipeline));
    }
    if !frame.incomplete.is_empty() {
        drawn
            .draws
            .retain(|(entity, _)| !frame.incomplete.contains(&entity.id()));
    }
}

/// Immutable frame bindings are shared by every scene, effect and overlay pass.
struct Recording<'a> {
    state: &'a FrameState,
    cache: &'a PipelineCache,
    frame_group: BindGroup,
    immediate: bool,
}
impl Recording<'_> {
    fn blit(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &RenderPipeline, group: &BindGroup) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.frame_group, &[0, SLOT as u32]);
        pass.set_bind_group(1, group, &[]);
        pass.draw(0..3, 0..1);
    }

    fn draw_pass(
        &self,
        renderer: &mut Renderer,
        pass: &Pass,
        target: &PassTarget,
        resources: &Resources,
        effects: &mut Effects,
        encoder: &mut CommandEncoder,
    ) {
        let Resources {
            device,
            queue,
            cache,
            images,
            ..
        } = resources;
        let Effects {
            history,
            dissolve,
            refraction_ready,
            smaa,
        } = effects;
        let attachments = renderer
            .targets
            .entry(target.id())
            .or_insert_with(|| target.attachments(device))
            .clone();
        let depth = &attachments.depth;
        let PassTarget { output, size, key } = target;
        let format = &key.format;
        let state = self.state;
        let frame = &state.frame;
        let [r, g, b, a] = pass.clear;
        let clear = wgpu::Color { r, g, b, a };
        let dissolving = match (&pass.dissolve, history.as_mut()) {
            // Nothing reads the kept scene before the next update, so the
            // overlay is drawn in the scene pass instead of a second one.
            (Some(effect), Some(history)) if !effect.keep && effect.opacity.x == 0. => {
                history.invalidate();
                None
            }
            (Some(effect), Some(history)) => Some((effect, history)),
            _ => None,
        };
        let sampling = pass.particles || pass.captures;
        let refraction = resources.samples.refraction[usize::from(pass.samples > 1)]
            .map(|id| cache.get_render_pipeline(id));
        let ready = dissolve
            .as_ref()
            .is_some_and(|pipeline| pipeline.ready(cache))
            && refraction.iter().all(Option::is_some);
        if ready
            && pass.destination == Destination::Scene
            && let Some(signal) = refraction_ready.as_deref()
        {
            signal.mark();
        }
        let refracting = pass
            .refraction
            .as_ref()
            .filter(|effect| ready && state.groups[effect.material as usize].is_some());
        let split = pass.scene_end;
        // Both captures read the scene before any overlay, including the menu itself.
        let capturing = frame
            .scene_capture
            .as_ref()
            .filter(|_| pass.destination == Destination::Scene);
        let menu_capture = frame
            .capture
            .as_ref()
            .filter(|_| pass.destination == Destination::Scene);
        let flashback = pass
            .dissolve
            .as_ref()
            .and_then(|effect| effect.flashback)
            .and_then(|mask| images.get(mask));
        if flashback.is_none()
            && dissolving.is_none()
            && menu_capture.is_none()
            && !sampling
            && refracting.is_none()
            && pass.smaa.is_none()
            && capturing.is_none()
        {
            let mut render_pass =
                attachments.begin(encoder, "resonance/native", output, clear, false);
            self.views(&mut render_pass, pass.views.clone(), Phase::Scene);
            if matches!(pass.target, FrameTarget::Window(_)) {
                self.draw_panels(renderer, target, resources, &mut render_pass);
            }
            return;
        }
        let target_key = TargetKey {
            samples: 1,
            format: *format,
            depth: false,
        };
        let copy = renderer.image_pipeline(resources, target_key.image(Prepare::Blit));
        // Scene first, into an image of its own that an effect reads or keeps.
        let (pool, capacity) = if pass.destination == Destination::Offscreen {
            (&mut renderer.offscreen_images, 4)
        } else {
            (&mut renderer.scene, 1)
        };
        let [scene, scratch] = cached(pool, capacity, (*size, *format), || {
            std::array::from_fn(|_| NativeScene::new(device, *size, *format))
        });
        // SMAA S2x draws the scene part into a readable two-sample image and
        // reconstructs both samples into the scene image, before the
        // post-processing below. Until S2x is ready the frame draws plain MSAA.
        let s2x = (pass.smaa == Some(resonance_content::menu_data::AntiAliasing::SmaaS2x)
            && pass.samples == 2)
            .then(|| {
                renderer.smaa.s2x_target(
                    smaa,
                    images,
                    cache,
                    device,
                    queue,
                    UVec2::new(size.width, size.height),
                    *format,
                )
            })
            .flatten();
        {
            // Particles and refraction read the scene's depth after its pass.
            let keep_depth = sampling || refracting.is_some();
            let image = s2x.as_ref().unwrap_or(&scene.view);
            let single;
            let target = if s2x.is_some() {
                single = Target {
                    color: None,
                    depth: depth.clone(),
                };
                &single
            } else {
                &attachments
            };
            let mut render_pass =
                target.begin(encoder, "resonance/native-scene", image, clear, keep_depth);
            self.views(&mut render_pass, pass.views.start..split, Phase::Scene);
        }
        if s2x.is_some() {
            renderer
                .smaa
                .s2x_reconstruct(cache, encoder, &scene.texture);
        }
        // Each effect reads one completed scene. Battle samples precede field
        // refraction; field captured meshes then read the same pre-refraction image.
        for (phase, present) in [
            (Phase::Particles, pass.particles),
            (Phase::Captures, pass.captures || refracting.is_some()),
        ] {
            let Some(depth) = depth.as_ref().filter(|_| present) else {
                continue;
            };
            let effect = refracting.filter(|_| phase == Phase::Captures);
            if effect.is_none() && copy.is_none() {
                continue;
            }
            let identity = (scene.view.id(), depth.id());
            let (group, flat) = &*cached(&mut renderer.scene_groups, 4, identity, || {
                let scene_group = device.create_bind_group(
                    "resonance/native-scene-sample",
                    &cache.get_bind_group_layout(
                        &renderer.layouts.scene[usize::from(pass.samples > 1)],
                    ),
                    &BindGroupEntries::with_indices((
                        (0, &scene.view),
                        (1, &renderer.linear),
                        (4, depth),
                    )),
                );
                let flat = device.create_bind_group(
                    "resonance/native-scene-copy",
                    &cache.get_bind_group_layout(&renderer.layouts.flat),
                    &BindGroupEntries::sequential((&scene.view, &renderer.linear)),
                );
                (scene_group, flat)
            });
            {
                let mut render_pass = Target::default().begin(
                    encoder,
                    "resonance/native-scene-effects",
                    &scratch.view,
                    default(),
                    false,
                );
                if let Some(effect) = effect {
                    render_pass.set_bind_group(0, &self.frame_group, &[0, SLOT as u32]);
                    render_pass.set_bind_group(
                        1,
                        state.groups[effect.material as usize].as_ref().unwrap(),
                        &[],
                    );
                    render_pass.set_bind_group(2, group, &[]);
                    render_pass.set_pipeline(refraction[0].unwrap());
                    render_pass.draw(0..3, 0..1);
                    render_pass.set_pipeline(refraction[1].unwrap());
                    render_pass.draw(0..6, 0..effect.pulses.len() as u32);
                } else {
                    self.blit(&mut render_pass, copy.unwrap(), flat);
                    render_pass.set_bind_group(2, group, &[]);
                }
                self.views(&mut render_pass, pass.views.start..split, phase);
            }
            std::mem::swap(scene, scratch);
        }
        if let (Some(mask), Some(pipeline)) = (flashback, dissolve.as_deref())
            && pipeline.apply_flashback(
                cache,
                device,
                encoder,
                &scene.view,
                &mask.texture_view,
                &scratch.view,
            )
        {
            std::mem::swap(scene, scratch);
        }
        // Scripts may retire actors under a fade before requesting battle;
        // the shatter keeps the last visible scene.
        if let (Some(capture), Some((effect, history))) = (capturing, &dissolving)
            && effect.fading_out()
            && let Some(kept) = history.valid_texture()
        {
            capture.0.copy_native(kept, images, encoder);
        }
        let uniforms = &renderer.buffers.uniforms;
        let current = match (dissolve.as_deref(), dissolving) {
            (Some(pipeline), Some((effect, history))) => {
                if effect.opacity.x != 0. {
                    queue.write_buffer(
                        uniforms,
                        DISSOLVE_BASE,
                        bytemuck::cast_slice(&effect.opacity.to_array()),
                    );
                }
                let view = history.native(
                    effect,
                    scene,
                    device,
                    cache,
                    pipeline,
                    encoder,
                    uniforms,
                    DISSOLVE_BASE as u32,
                );
                let texture = if view.id() == scene.view.id() {
                    scene.texture.clone()
                } else {
                    history.kept_texture().unwrap().clone()
                };
                (view, texture)
            }
            _ => (scene.view.clone(), scene.texture.clone()),
        };
        // Then SMAA, after the dissolve.
        let current = if let Some(mode) = pass.smaa
            && renderer.smaa.encode(
                smaa,
                mode,
                images,
                cache,
                device,
                queue,
                encoder,
                &current.1,
                &scratch.texture,
            ) {
            (scratch.view.clone(), scratch.texture.clone())
        } else {
            current
        };
        // Bevy copies the field camera's image once its passes are done.
        for capture in [menu_capture, capturing.map(|c| &c.0)]
            .into_iter()
            .flatten()
        {
            capture.copy_native(&current.1, images, encoder);
        }
        // Then the kept image and the overlay views into the shared target.
        let key = key.image(Prepare::Blit);
        let blit = renderer.image_pipeline(resources, key);
        let group = renderer.image_group(resources, &current.0, false);
        let mut render_pass = attachments.begin(
            encoder,
            "resonance/native-overlay",
            output,
            wgpu::Color::BLACK,
            false,
        );
        if let Some(blit) = blit {
            self.blit(&mut render_pass, blit, group);
        }
        self.views(&mut render_pass, split..pass.views.end, Phase::Scene);
    }

    fn draw_panels(
        &self,
        renderer: &mut Renderer,
        target: &PassTarget,
        resources: &Resources,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) {
        let frame = &self.state.frame;
        if frame.panels.is_empty() {
            return;
        }
        let size = target.size;
        let key = target.key.image(Prepare::Panel);
        let Some(ready) = renderer.image_pipeline(resources, key) else {
            return;
        };
        for panel in &frame.panels {
            let Some(image) = resources.images.get(panel.image) else {
                continue;
            };
            let group = renderer.image_group(resources, &image.texture_view, true);
            let [x, y, width, height] = panel.rect;
            let (right, bottom) = (size.width as f32, size.height as f32);
            let (x, y) = (x.min(right), y.min(bottom));
            let (width, height) = (width.min(right - x), height.min(bottom - y));
            if width > 0. && height > 0. {
                render_pass.set_viewport(x, y, width, height, 0., 1.);
                self.blit(render_pass, ready, group);
            }
        }
    }
}

/// Finish the transparent sort of 3D views: draws without an authored order
/// sort at the view depth of their mesh's AABB center, as in Bevy's phase.
fn sort(frame: &mut Frame, meshes: &RenderAssets<RenderMesh>) {
    for view in &frame.views {
        if !view.sort {
            continue;
        }
        let row = view.view_from_world.row(2);
        let draws = &mut frame.draws;
        let order = &mut frame.order[view.draws.clone()];
        for &index in order.iter() {
            let draw = &mut draws[index];
            let record = &frame.records[index];
            if draw.depth.is_nan() {
                let center = draw
                    .mesh
                    .and_then(|id| meshes.get(id))
                    .map_or(Vec3::ZERO, |mesh| mesh.aabb_center)
                    .extend(1.);
                let [x, y, z] = record
                    .world_from_local
                    .map(|r| Vec4::from_array(r).dot(center));
                draw.depth = row.dot(Vec4::new(x, y, z, 1.));
            }
        }
        order.sort_by(|&a, &b| draws[a].depth.total_cmp(&draws[b].depth));
    }
}

impl Target {
    /// Multisampled targets resolve into `resolve` and keep nothing else; depth
    /// outlives its pass only for an effect that reads it.
    fn begin<'a>(
        &self,
        encoder: &'a mut CommandEncoder,
        label: &'static str,
        resolve: &TextureView,
        clear: wgpu::Color,
        keep_depth: bool,
    ) -> wgpu::RenderPass<'a> {
        let Self { color, depth } = self;
        let store = |keep| {
            if keep {
                StoreOp::Store
            } else {
                StoreOp::Discard
            }
        };
        encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: color.as_ref().unwrap_or(resolve),
                depth_slice: None,
                resolve_target: color.as_ref().map(|_| &**resolve),
                ops: Operations {
                    load: LoadOp::Clear(clear),
                    store: store(color.is_none()),
                },
            })],
            depth_stencil_attachment: depth.as_ref().map(|view| RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(0.),
                    store: store(keep_depth),
                }),
                stencil_ops: None,
            }),
            ..default()
        })
    }
}

impl Recording<'_> {
    /// Record the draws of consecutive views, changing state only where it differs.
    fn views(&self, render_pass: &mut wgpu::RenderPass<'_>, views: Range<u32>, phase: Phase) {
        let FrameState {
            frame,
            resolved,
            groups,
            ..
        } = self.state;
        let mut pipeline = None;
        let mut material = None;
        let mut vertices = None;
        let mut indices = None;
        let mut slot = None;
        // Resolution always uses non-indexed triangle lists for streamed geometry.
        // Even differently displaced particles can share a draw when these inputs
        // are identical, since their offsets live in the vertices.
        let stream = |i: usize| {
            let draw = &frame.draws[i];
            let range = draw.geometry.as_ref()?;
            let item = resolved[i].as_ref()?;
            let key = (
                draw.material,
                draw.coverage,
                item.pipeline,
                item.vertex_buffer.id(),
                &frame.records[i],
            );
            range.len().is_multiple_of(3).then_some((key, range))
        };
        for view_index in views {
            let view = &frame.views[view_index as usize];
            let offset = (view_index as u64 * VIEW_STRIDE) as u32;
            render_pass.set_bind_group(0, &self.frame_group, &[offset, offset + SLOT as u32]);
            let mut draw_indices = frame.order[view.draws.clone()]
                .iter()
                .copied()
                .filter(|&index| {
                    frame.materials[frame.draws[index].material as usize].phase() == phase
                })
                .peekable();
            while let Some(index) = draw_indices.next() {
                let draw = &frame.draws[index];
                let (Some(item), Some(group)) = (&resolved[index], &groups[draw.material as usize])
                else {
                    continue;
                };
                let Some(ready) = self.cache.get_render_pipeline(item.pipeline) else {
                    continue;
                };
                if pipeline.replace(item.pipeline) != Some(item.pipeline) {
                    render_pass.set_pipeline(ready);
                    // Immediates need not survive a layout without them.
                    slot = None;
                }
                // The same record row the vertex shader reads for this instance.
                let key = frame.materials[draw.material as usize].key;
                if self.immediate && matches!(key, Prepare::Surface(_)) {
                    let row = frame.records[index].ids[0];
                    if slot.replace(row) != Some(row) {
                        render_pass.set_immediates(0, bytemuck::bytes_of(&row));
                    }
                }
                let binding = (draw.material, draw.coverage);
                if material.replace(binding) != Some(binding) {
                    let offset = matches!(key, Prepare::Ui(_))
                        .then(|| (u64::from(draw.coverage) * COVERAGE_SLOT) as u32);
                    render_pass.set_bind_group(1, group, offset.as_slice());
                }
                let id = item.vertex_buffer.id();
                if vertices.replace(id) != Some(id) {
                    render_pass.set_vertex_buffer(0, *item.vertex_buffer.slice(..));
                }
                let instance = index as u32;
                let instances = instance..instance + 1;
                match &item.indices {
                    Some((buffer, format, range)) => {
                        if indices.replace(buffer.id()) != Some(buffer.id()) {
                            render_pass.set_index_buffer(*buffer.slice(..), *format);
                        }
                        render_pass.draw_indexed(
                            range.clone(),
                            item.vertex_range.start as i32,
                            instances,
                        );
                    }
                    None => {
                        let mut end = item.vertex_range.end;
                        if let Some((batch, _)) = stream(index) {
                            while let Some(&next) = draw_indices.peek()
                                && let Some((key, range)) = stream(next)
                                && range.start == end
                                && key == batch
                            {
                                end = range.end;
                                draw_indices.next();
                            }
                        }
                        render_pass.draw(item.vertex_range.start..end, instances);
                    }
                }
            }
        }
    }
}
/// Material and geometry needed to select the same pipeline during scene
/// preparation and live drawing. Dynamic geometry needs no mesh asset.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct DrawRecipe {
    pub mesh: Option<AssetId<Mesh>>,
    material: Prepare,
    fog: bool,
    skinned: bool,
}
impl DrawRecipe {
    pub fn new(
        mesh: impl Into<Option<AssetId<Mesh>>>,
        material: impl Into<Prepare>,
        fog: bool,
    ) -> Self {
        Self {
            mesh: mesh.into(),
            material: material.into(),
            fog,
            // A standalone request follows the vertex attributes. A model
            // also knows whether this primitive actually binds a skin.
            skinned: true,
        }
    }

    pub fn model(draw: &crate::model_asset::Draw, material: Prepare, fog: bool) -> Self {
        Self {
            skinned: draw.skin.is_some(),
            ..Self::new(draw.mesh.id(), material, fog)
        }
    }

    fn key(
        self,
        meshes: &RenderAssets<RenderMesh>,
        target: TargetKey,
    ) -> Option<(PipelineKey, Option<&RenderMesh>)> {
        let Self {
            mesh,
            material,
            fog,
            skinned,
        } = self;
        let mesh = match mesh {
            Some(id) => Some(meshes.get(id)?),
            None => None,
        };
        let surface = matches!(material, Prepare::Surface(_));
        let sampled = matches!(material, Prepare::SceneSample { .. });
        let key = PipelineKey {
            fog: surface && fog,
            mesh: mesh.map(|mesh| MeshKey {
                layout: mesh.layout.clone(),
                topology: mesh.primitive_topology(),
                skinned: surface
                    && skinned
                    && mesh.layout.0.contains(Mesh::ATTRIBUTE_JOINT_INDEX)
                    && mesh.layout.0.contains(Mesh::ATTRIBUTE_JOINT_WEIGHT),
                strip_index_format: match mesh.primitive_topology() {
                    PrimitiveTopology::LineStrip | PrimitiveTopology::TriangleStrip => {
                        mesh.index_format()
                    }
                    _ => None,
                },
            }),
            target: TargetKey {
                samples: if sampled {
                    if target.samples > 1 { 2 } else { 1 }
                } else {
                    target.samples
                },
                depth: target.depth && !sampled,
                ..target
            },
            material,
        };
        Some((key, mesh))
    }
}

/// Resolve pending recipes after upload. Many meshes have the same vertex
/// layout: specialize a field's possible actor/particle passes once per layout,
/// while every requested mesh still participates in upload readiness.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Preparer<'w> {
    renderer: ResMut<'w, Renderer>,
    frame: Res<'w, FrameState>,
    shaders: Res<'w, FrameShaders>,
}

impl Preparer<'_> {
    pub(crate) fn prepare(
        &mut self,
        report: &mut crate::gpu_prepare::Report,
        observer: &crate::gpu_prepare::Observer,
    ) {
        use crate::gpu_prepare::Request;
        let scene_samples = self
            .frame
            .frame
            .passes
            .iter()
            .find(|pass| pass.destination == Destination::Scene)
            .map_or(1, |pass| pass.samples);
        let mut layouts = HashMap::<PipelineKey, bool>::default();
        report.requests.retain(|&request| {
            let (recipe, samples) = match request {
                Request::Exact(recipe, samples) => (recipe, samples.unwrap_or(scene_samples)),
                Request::FieldModel(recipe, samples) => (recipe, samples),
            };
            let target = TargetKey {
                samples,
                format: crate::renderer::SCENE_COLOR_FORMAT,
                depth: true,
            };
            let Some((key, _)) = recipe.key(&observer.meshes, target) else {
                return true;
            };
            let mut queue = |key| match self.renderer.pipeline(key, &self.shaders, &observer.cache)
            {
                Some(id) => {
                    report.pipelines.insert(id);
                    false
                }
                None => true,
            };
            if let Request::FieldModel(..) = request {
                let Prepare::Surface(base) = key.material else {
                    unreachable!("field model surface")
                };
                *layouts.entry(key).or_insert_with_key(|layout| {
                    let mut pending = false;
                    base.field_variants(|surface| {
                        pending |= queue(PipelineKey {
                            material: Prepare::Surface(surface),
                            ..layout.clone()
                        });
                    });
                    pending
                })
            } else {
                queue(key)
            }
        });
    }
}

fn resolve(
    renderer: &mut Renderer,
    draw: &Draw,
    material: &Material,
    fog: bool,
    target: TargetKey,
    resources: &Resources,
) -> Option<Resolved> {
    let Resources {
        meshes,
        allocator,
        shaders,
        cache,
        ..
    } = resources;
    let recipe = DrawRecipe {
        mesh: draw.mesh,
        material: material.key,
        fog,
        skinned: draw.skinned,
    };
    let (key, mesh) = recipe.key(meshes, target)?;
    let pipeline = renderer.pipeline(key, shaders, cache)?;
    if let Some(range) = &draw.geometry {
        let stream = if matches!(material.key, Prepare::Ui(_)) {
            &renderer.buffers.ui_vertices
        } else {
            &renderer.buffers.vertices
        };
        return Some(Resolved {
            pipeline,
            vertex_buffer: stream.buffer.clone(),
            indices: None,
            vertex_range: range.clone(),
        });
    }
    let mesh = mesh?;
    let mesh_id = draw.mesh?;
    let slice = allocator.mesh_vertex_slice(&mesh_id)?;
    let vertex_buffer = slice.buffer.clone();
    let first_vertex = slice.range.start;
    let indices = match mesh.buffer_info {
        RenderMeshBufferInfo::Indexed {
            count,
            index_format,
        } => {
            let slice = allocator.mesh_index_slice(&mesh_id)?;
            Some((
                slice.buffer.clone(),
                index_format,
                slice.range.start..slice.range.start + count,
            ))
        }
        RenderMeshBufferInfo::NonIndexed => None,
    };
    Some(Resolved {
        pipeline,
        vertex_buffer,
        indices,
        vertex_range: first_vertex..first_vertex + mesh.vertex_count,
    })
}
