//! Display-list renderer for gameplay frames.
//!
//! The authored game is an ordered list of a few hundred draws with
//! fixed-function style materials. Each rendered frame the main world compiles
//! the visible draws of the cameras that share the scene image into a [`Frame`]:
//! sorted draw items, one record per draw, joint palettes and streamed
//! vertices. The render world uploads that data once and records one render
//! pass for scene, overlay and UI, then one for the final output conversion.
//!
//! It draws every active camera of the display without changing camera activity.
//! The renderer plugin removes Bevy's per-view visibility and camera extraction;
//! the native frame owns those tasks.
use crate::prelude::*;
use crate::weapon_geometry::Vertices;
use crate::{
    draw_order::DrawOrder,
    materials::{GeometryFrame, GeometryVertex, SurfaceKey, SurfaceRecords},
    model_asset::{Batch, Data, Draw as Primitive},
};
use bevy::{
    asset::AssetId,
    camera::{
        RenderTarget,
        primitives::{Aabb, Frustum, Sphere},
        visibility::{InheritedVisibility, NoFrustumCulling, RenderLayers},
    },
    math::Affine3A,
    mesh::{Mesh2d, Mesh3d},
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::Buffer,
};
use std::{
    ops::Range,
    sync::{Mutex, MutexGuard},
};

pub(crate) mod render;
pub(crate) use render::Drawn;

/// Producers and the frame compiler take one lock per visible run. The list
/// retains its slots between frames, including when the whole run is hidden.
#[derive(Component, Clone, Default)]
#[require(Visibility)]
pub(crate) struct Stream {
    pub pose: GlobalTransform,
    draws: Arc<Mutex<Vec<StreamDraw>>>,
}

impl Stream {
    pub(crate) fn single(draw: StreamDraw) -> Self {
        Self {
            draws: Arc::new(Mutex::new(vec![draw])),
            ..default()
        }
    }

    pub(crate) fn draws(&self) -> MutexGuard<'_, Vec<StreamDraw>> {
        self.draws.lock().unwrap()
    }
}

pub(crate) struct StreamDraw {
    pub order: DrawOrder,
    pub source: StreamMaterial,
    pub(crate) vertices: Vertices,
    revision: u64,
}

impl StreamDraw {
    pub(crate) fn new(order: DrawOrder, source: StreamMaterial) -> Self {
        Self {
            order,
            source,
            vertices: default(),
            revision: 0,
        }
    }

    pub(crate) fn update(&mut self, vertices: &mut Vertices) {
        if self.revision == 0 || self.vertices.0 != vertices.0 {
            self.revision = crate::materials::geometry_revision();
            std::mem::swap(&mut self.vertices, vertices);
        }
    }

    pub(crate) fn append_to(&self, frame: &mut GeometryFrame<GeometryVertex>) -> Range<u32> {
        frame.append(self.revision, self.vertices.iter().map(|&v| [v]))
    }

    #[cfg(test)]
    fn replace(&mut self, vertices: impl Iterator<Item = GeometryVertex>) {
        self.update(&mut Vertices(vertices.collect()));
    }
}

pub(crate) enum StreamMaterial {
    Title(Handle<crate::TitleSurface>),
    World(Handle<crate::materials::WorldSurface>),
    Sample(SceneSample),
    Glow(Handle<Image>),
}

#[derive(Default)]
pub(crate) struct GeometryStream {
    pub root: Option<Entity>,
    stream: Stream,
    scratch: Vertices,
    spare: Vec<Vertices>,
}

pub(crate) struct StreamWriter<'a> {
    root: &'a mut Option<Entity>,
    stream: &'a Stream,
    draws: MutexGuard<'a, Vec<StreamDraw>>,
    used: usize,
    scratch: &'a mut Vertices,
    spare: &'a mut Vec<Vertices>,
}

impl GeometryStream {
    pub(crate) fn record(&mut self) -> StreamWriter<'_> {
        StreamWriter {
            root: &mut self.root,
            stream: &self.stream,
            draws: self.stream.draws(),
            used: 0,
            scratch: &mut self.scratch,
            spare: &mut self.spare,
        }
    }
}

impl StreamWriter<'_> {
    pub fn publish(
        &mut self,
        surface: &Handle<crate::TitleSurface>,
        sample: Option<SceneSample>,
        order: DrawOrder,
        populate: impl FnOnce(&mut Vertices) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        // Failed generation never replaces an existing slot's geometry.
        populate(self.vertices())?;
        let source = sample.map_or_else(
            || StreamMaterial::Title(surface.clone()),
            StreamMaterial::Sample,
        );
        self.draw(order, source);
        Ok(())
    }

    pub fn vertices(&mut self) -> &mut Vertices {
        self.scratch.clear();
        self.scratch
    }

    pub fn draw(&mut self, order: DrawOrder, source: StreamMaterial) {
        if self.scratch.is_empty() {
            return;
        }
        if let Some(draw) = self.draws.get_mut(self.used) {
            draw.order = order;
            draw.source = source;
        } else {
            let mut draw = StreamDraw::new(order, source);
            draw.vertices = self.spare.pop().unwrap_or_default();
            self.draws.push(draw);
        }
        self.draws[self.used].update(self.scratch);
        self.used += 1;
    }

    pub fn submit(mut self, commands: &mut Commands, pose: GlobalTransform, bundle: impl Bundle) {
        if self.used == 0 {
            if let Some(root) = *self.root {
                commands.entity(root).insert_if_neq(Visibility::Hidden);
            }
            return;
        }
        // Release retired materials. Keep their buffers for the next burst.
        self.spare
            .extend(self.draws.drain(self.used..).map(|d| d.vertices));
        let root = *self.root.get_or_insert_with(|| commands.spawn(bundle).id());
        commands.entity(root).insert((
            Visibility::Inherited,
            Stream {
                pose,
                ..self.stream.clone()
            },
        ));
    }
}

/// The material of a 3D mesh the native frame draws.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MeshMaterial3d<M: Asset>(pub Handle<M>);
/// The material of a 2D mesh the native frame draws.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MeshMaterial2d<M: Asset>(pub Handle<M>);

/// A camera's distance fog for surfaces that take the view's fog: its color
/// and the start and end of its range.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct DistanceFog {
    pub color: Color,
    pub start: f32,
    pub end: f32,
}
impl Default for DistanceFog {
    /// Bevy's default distance fog, which the cameras used before.
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            start: 0.,
            end: 100.,
        }
    }
}

/// A 3D camera drawing into its own image, which a later camera samples, as
/// the model preview does. The native frame draws it first, with the scene.
#[derive(Component, Default)]
pub(crate) struct Offscreen;

/// An orthographic offscreen camera whose image alpha shadows world terrain.
#[derive(Component)]
pub(crate) struct ShadowCamera;

/// A CPU-drawn panel shown over the window (the performance panel, the
/// developer overlay): the window's output pass draws its image at this
/// rectangle in physical pixels (x, y, width, height); an empty one hides it.
#[derive(Component, Clone, Copy)]
pub(crate) struct Panel {
    pub image: AssetId<Image>,
    pub rect: [f32; 4],
}

/// A mesh drawn over the completed scene. Field captures use their authored UVs;
/// battle particles sample a displaced, masked half-resolution scene copy.
#[derive(Clone)]
pub(crate) struct SceneSample {
    pub mask: Option<Handle<Image>>,
    /// Left, top, width and height in mask texels. None uses the whole image.
    pub mask_region: Option<[u32; 4]>,
    pub tint: Vec4,
    pub vertex_color: bool,
    pub depth_test: bool,
}
impl SceneSample {
    pub fn model(material: &resonance_content::SceneMaterial) -> Option<Self> {
        (material.image == resonance_content::SceneImage::Capture).then(|| Self {
            vertex_color: material.vertex_color,
            ..default()
        })
    }

    pub fn pipeline(&self) -> Prepare {
        Prepare::SceneSample {
            masked: self.mask.is_some(),
            depth_test: self.depth_test,
        }
    }
}

impl Default for SceneSample {
    fn default() -> Self {
        Self {
            mask: None,
            mask_region: None,
            tint: Vec4::ONE,
            vertex_color: true,
            depth_test: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Phase {
    Scene,
    Particles,
    Captures,
}

/// The prepared pipeline key and its image slots in shader order. Empty slots
/// select the fallback image, or the source again for an unused overlay.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Material {
    key: Prepare,
    textures: [Option<AssetId<Image>>; 4],
}
impl From<&crate::materials::TitleSurface> for Material {
    fn from(s: &crate::materials::TitleSurface) -> Self {
        Self {
            key: s.into(),
            textures: [&s.color, &s.sampling, &s.multiply, &s.toon_ramp]
                .map(|texture| texture.as_ref().map(Handle::id)),
        }
    }
}

impl Material {
    fn image(key: Prepare, source: AssetId<Image>) -> Self {
        Self {
            key,
            textures: [Some(source), None, None, None],
        }
    }
    fn phase(&self) -> Phase {
        match self.key {
            Prepare::SceneSample { masked: true, .. } => Phase::Particles,
            Prepare::SceneSample { masked: false, .. } => Phase::Captures,
            _ => Phase::Scene,
        }
    }
}

/// What selects a draw's pipeline apart from its mesh and pass: preparations
/// and visible draws use the same key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Prepare {
    /// Field, battle and world surfaces: color, sampler source, multiply, toon.
    Surface(SurfaceKey),
    /// Dialogue, menu and HUD artwork: source, sampler source, frame and color masks.
    Ui(crate::field_ui::SurfaceKey),
    /// The scene image converted for presentation, under the premultiplied
    /// pause overlay when there is one (flagged in the draw's fourth parameter).
    Output,
    /// Title, boot and movie artwork: premultiplied text plus an additive
    /// pulse, with the opacity and pulse in the draw's parameters.
    Text,
    /// Frozen field image under a menu, cover color in the draw's parameters.
    Backdrop,
    /// An offscreen camera's premultiplied image and optional dissolve source.
    Composite,
    /// Title glow billboards: texture times vertex color, fourfold RGB gain,
    /// added to the scene.
    Glow,
    /// Ymir's water samples the reflection in screen space, tinted by the draw.
    Water,
    /// Copy the kept scene image under the overlay pass.
    Blit,
    /// Alpha-blend the performance panel into the output pass.
    Panel,
    Refraction {
        ripple: bool,
    },
    SceneSample {
        masked: bool,
        depth_test: bool,
    },
}

impl From<&crate::materials::TitleSurface> for Prepare {
    fn from(surface: &crate::materials::TitleSurface) -> Self {
        Self::Surface(SurfaceKey::from(surface))
    }
}

impl From<&crate::materials::WorldSurface> for Prepare {
    fn from(surface: &crate::materials::WorldSurface) -> Self {
        Self::Surface(surface.key)
    }
}

impl From<&crate::field_ui::Surface> for Prepare {
    fn from(surface: &crate::field_ui::Surface) -> Self {
        Self::Ui(surface.native().1)
    }
}

#[derive(Clone)]
pub(crate) struct Draw {
    pub entity: Entity,
    /// Static mesh identity. Streamed geometry uses its fixed native layout.
    pub mesh: Option<AssetId<Mesh>>,
    /// Index into [`Frame::materials`].
    pub material: u32,
    pub skinned: bool,
    /// Range in `vertices`, or `ui_vertices` for UI materials.
    pub geometry: Option<Range<u32>>,
    /// Slot in the coverage table region; zero masks nothing.
    pub coverage: u32,
    /// Transparent sort key of a 3D draw: the view depth Bevy's phase would
    /// sort it at, or NaN when that is its mesh's center, which only the
    /// render world knows.
    pub depth: f32,
}

/// One row of the per-frame draw table; `native_frame.wesl` `NativeDraw`.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct DrawRecord {
    pub world_from_local: [[f32; 4]; 3],
    /// Material record row, first joint matrix, mesh tag bits, reserved.
    pub ids: [u32; 4],
    pub params: [f32; 4],
}

pub(crate) struct View {
    pub clip_from_world: Mat4,
    pub view_from_world: Mat4,
    pub shadow_pass: bool,
    pub lights: Option<crate::lighting::Lights>,
    /// Linear color and start/end range of the camera's distance fog.
    pub fog: Option<([f32; 4], [f32; 2])>,
    pub draws: Range<usize>,
    /// Whether the render world still sorts the draws by depth.
    pub sort: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    Image(AssetId<Image>),
    /// A window's swap chain, by main-world entity.
    Window(Entity),
}

/// Stable order is significant. Offscreen images feed the scene, which feeds
/// the final output pass.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Destination {
    Offscreen,
    Scene,
    Output,
}

pub(crate) struct Pass {
    pub target: Target,
    /// Warm replacement field draws while the display keeps the last completed scene.
    pub retain_output: bool,
    pub samples: u32,
    pub clear: [f64; 4],
    destination: Destination,
    pub views: Range<u32>,
    /// The first overlay view: everything before it is the scene proper,
    /// which is completed in an image of its own when an effect needs it.
    pub scene_end: u32,
    /// The scene image is kept before UI for dissolves.
    pub dissolve: Option<crate::field_dissolve::NativeDissolve>,
    /// Particles that sample the completed scene before UI.
    pub particles: bool,
    pub captures: bool,
    /// Heat haze, ripples and captured meshes over the completed scene.
    pub refraction: Option<crate::field_refraction::NativeRefraction>,
    /// SMAA at the end of the scene part, after the dissolve, as Bevy runs
    /// it at the end of the last 3D camera.
    pub smaa: Option<resonance_content::menu_data::AntiAliasing>,
}

/// One rendered frame's display list. Buffers keep their capacity between frames.
#[derive(Default)]
pub(crate) struct Frame {
    pub passes: Vec<Pass>,
    pub views: Vec<View>,
    pub draws: Vec<Draw>,
    pub records: Vec<DrawRecord>,
    /// A model or canvas is admitted only after all of its visible draws bind.
    incomplete: bevy::ecs::entity::EntityHashSet,
    /// Submission order indexes both CPU draws and their immutable shader rows.
    /// Sorting this list never moves geometry or rewrites instance identities.
    order: Vec<usize>,
    pub joints: Vec<[f32; 16]>,
    pub materials: Vec<Material>,
    pub vertices: GeometryFrame<GeometryVertex>,
    pub ui_vertices: GeometryFrame<crate::field_ui::UiVertex>,
    /// Encoded coverage tables for slots one onward.
    pub coverage: Vec<u8>,
    pub title_states: Option<Buffer>,
    pub world_states: Option<Buffer>,
    shadow: Option<(AssetId<Image>, Mat4)>,
    /// Panels and their window rectangles in physical pixels, drawn last in
    /// the window's output pass.
    pub panels: Vec<Panel>,
    /// Freeze the field for this menu opening before composing its panels.
    pub capture: Option<crate::menu_backdrop::Capture>,
    /// Battle entry's copy of the completed scene part, before overlays.
    pub scene_capture: Option<crate::menu_backdrop::SceneCapture>,
}
impl Frame {
    /// Coalesce camera views directly on the frame. An offscreen camera keeps
    /// its own image while all scene views and all output views share theirs.
    fn append(&mut self, next: Pass, three_d: bool, issue: &mut &'static str) -> usize {
        let target = self.passes.iter().position(|pass| {
            pass.destination == next.destination
                && (next.destination != Destination::Offscreen || pass.target == next.target)
        });
        let Some(index) = target else {
            self.passes.push(next);
            return self.passes.len() - 1;
        };
        let pass = &mut self.passes[index];
        pass.views.end = next.views.end;
        pass.retain_output |= next.retain_output;
        pass.particles |= next.particles;
        pass.captures |= next.captures;
        if three_d {
            pass.scene_end = next.scene_end;
            // SMAA runs once, after the last 3D view.
            if pass.smaa.is_some() {
                *issue = "a later 3D camera draws over an SMAA image, smoothed once";
            }
            pass.smaa = next.smaa;
        }
        index
    }

    fn clear(&mut self) {
        self.panels.clear();
        self.capture = None;
        self.scene_capture = None;
        self.shadow = None;
        self.passes.clear();
        self.views.clear();
        self.draws.clear();
        self.records.clear();
        self.incomplete.clear();
        self.order.clear();
        self.joints.clear();
        self.materials.clear();
        self.vertices.begin();
        self.ui_vertices.begin();
        self.coverage.clear();
    }
}

/// The compiled frame, handed to the render world at extraction.
#[derive(Resource, Default)]
pub(crate) struct Source(Mutex<Frame>);

#[derive(Clone, Copy)]
struct Candidate {
    entity: Entity,
    order: isize,
    target: Option<Target>,
    destination: Destination,
}

#[derive(Resource, Default)]
struct State {
    /// Active cameras on the scene image or framebuffer, in draw order.
    candidates: Vec<Candidate>,
    /// What the last compiled frame could not draw, if anything, for how many
    /// frames in a row, and what the log last said about it.
    issue: &'static str,
    issue_frames: u32,
    reported: &'static str,
    materials: HashMap<Material, u32>,
    palettes: HashMap<(Entity, usize), u32>,
    orders: Vec<Option<DrawOrder>>,
}
/// Visibility precedes material resolution. Each unit can generate many packets
/// (a model, stream or canvas), but must reach the GPU as a whole.
#[derive(Resource, Default)]
pub(crate) struct Compiled {
    pub views: HashMap<Entity, ViewDraws>,
}

#[derive(Default)]
pub(crate) struct ViewDraws {
    pub layers: RenderLayers,
    pub three_d: bool,
    /// Scene geometry and UI that can open independently of compositing.
    pub scene: Vec<Entity>,
    pub meshes: Vec<AssetId<Mesh>>,
}

/// A script may hide a captured unit before submission. A camera temporarily
/// covering it or moving it out of the frustum does not retire that unit.
pub(crate) fn still_visible(world: &World, entity: Entity) -> bool {
    world
        .get::<InheritedVisibility>(entity)
        .is_some_and(|v| v.get())
        && world
            .get::<Batch>(entity)
            .is_none_or(|b| b.visible.contains(&true))
}

/// Per-frame counters for diagnostics and benchmarks.
#[derive(Resource, Default, Clone, Copy)]
pub(crate) struct Stats {
    pub native_scene: bool,
    pub native_output: bool,
    pub draws: usize,
    /// Rendered frames since startup, how many of them drew the scene, and
    /// how many drew scene-sampling particles.
    pub frames: u64,
    pub native_frames: u64,
    pub particle_frames: u64,
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Compile;

/// Point the native frame at its images, as the game's display does: cameras
/// drawing into `source` draw the scene, and cameras drawing into
/// `framebuffer` the output, which shows the scene through a [`crate::TitleOutput`].
pub fn set_display_targets(world: &mut World, source: Handle<Image>, framebuffer: RenderTarget) {
    let output = match &framebuffer {
        RenderTarget::Image(image) => Some(image.handle.clone()),
        _ => None,
    };
    world.insert_resource(crate::display::Targets { source, output });
    world.insert_resource(crate::Framebuffer(framebuffer));
}

/// Register a material asset the native frame draws, unless already
/// registered: each module that creates such materials and the renderer itself
/// register them, in either order.
pub(crate) fn init_material<A: Asset>(app: &mut App) {
    if !app.world().contains_resource::<Assets<A>>() {
        app.init_asset::<A>();
    }
}

pub(super) fn install(app: &mut App) {
    init_material::<crate::materials::TitleSurface>(app);
    init_material::<crate::materials::WorldSurface>(app);
    init_material::<crate::TitleOutput>(app);
    init_material::<crate::materials::TitleText>(app);
    init_material::<crate::menu_backdrop::Material>(app);
    init_material::<crate::model_preview::material::Composite>(app);
    init_material::<crate::field_view::water::Surface>(app);
    app.init_resource::<Source>()
        .init_resource::<State>()
        .init_resource::<Compiled>()
        .init_resource::<Stats>();
    app.add_systems(
        Last,
        compile
            .run_if(display_ready)
            .in_set(Compile)
            .after(crate::materials::SurfacePublication)
            .after(crate::anti_aliasing::ConfigureCameras),
    );
    render::install(app);
}

/// The frame compiler reads the display's settings; apps without the display
/// stack draw nothing.
fn display_ready(world: &World) -> bool {
    world.contains_resource::<crate::anti_aliasing::AntiAliasingSettings>()
        && world.contains_resource::<ClearColor>()
}

// A camera can name the primary window either way. Resolve it the same
// way when selecting the camera and when compiling its output.
fn target_id(target: &RenderTarget, primary: Option<Entity>) -> Option<Target> {
    use bevy::window::WindowRef;
    match target {
        RenderTarget::Image(image) => Some(Target::Image(image.handle.id())),
        RenderTarget::Window(WindowRef::Primary) => primary.map(Target::Window),
        RenderTarget::Window(WindowRef::Entity(entity)) => Some(Target::Window(*entity)),
        _ => None,
    }
}

/// Resolve each active camera once. Primary windows can still be waiting
/// for their first entity, in which case we publish visibility but no pass.
fn select_cameras(
    state: &mut State,
    content: &Content,
    source: AssetId<Image>,
    output: &RenderTarget,
) {
    state.candidates.clear();
    if content.caps.is_none() {
        return;
    }
    let primary = content.primary.single().ok();
    let framebuffer = target_id(output, primary);
    let primary_window = |target: &RenderTarget| {
        matches!(
            target,
            RenderTarget::Window(bevy::window::WindowRef::Primary)
        )
    };
    for (entity, camera, target, offscreen) in &content.cameras {
        if !camera.is_active {
            continue;
        }
        let id = target_id(target, primary);
        let destination = match (offscreen, id) {
            (true, Some(Target::Image(_))) => Destination::Offscreen,
            (true, _) => continue,
            (_, Some(Target::Image(image))) if image == source => Destination::Scene,
            (_, Some(_)) if id == framebuffer => Destination::Output,
            _ if primary_window(target) && primary_window(output) => Destination::Output,
            _ => continue,
        };
        state.candidates.push(Candidate {
            entity,
            order: camera.order,
            target: id,
            destination,
        });
    }
    // Offscreen images are sampled by later cameras, so they are drawn first,
    // and each pass's views stay contiguous.
    state
        .candidates
        .sort_by_key(|camera| (camera.destination != Destination::Offscreen, camera.order));
}

type CameraTarget = (
    Entity,
    &'static Camera,
    &'static RenderTarget,
    Has<Offscreen>,
);
type SceneCamera = (
    &'static Camera,
    &'static GlobalTransform,
    Option<&'static RenderLayers>,
    Has<Camera3d>,
    Option<&'static DistanceFog>,
    &'static Msaa,
    Option<&'static Frustum>,
    Option<&'static crate::anti_aliasing::Smaa>,
    Has<ShadowCamera>,
);
type Draw3d = (
    Entity,
    &'static Mesh3d,
    &'static InheritedVisibility,
    &'static GlobalTransform,
    Option<&'static RenderLayers>,
    Option<&'static DrawOrder>,
    (
        Option<&'static MeshMaterial3d<crate::TitleSurface>>,
        Option<&'static MeshMaterial3d<crate::materials::WorldSurface>>,
        Option<&'static MeshMaterial3d<crate::field_view::water::Surface>>,
    ),
    Option<&'static Aabb>,
    Has<NoFrustumCulling>,
);
type Draw2d = (
    Entity,
    Option<&'static Mesh2d>,
    &'static InheritedVisibility,
    Option<&'static crate::field_ui::UiCanvas>,
    &'static GlobalTransform,
    Option<&'static RenderLayers>,
    Option<&'static MeshMaterial2d<crate::TitleOutput>>,
    Option<&'static MeshMaterial2d<crate::materials::TitleText>>,
    Option<&'static MeshMaterial2d<crate::menu_backdrop::Material>>,
    Option<&'static MeshMaterial2d<crate::model_preview::material::Composite>>,
);

type Draw2dFilter = Or<(With<Mesh2d>, With<crate::field_ui::UiCanvas>)>;
type DrawLabel = (
    NameOrEntity,
    Option<&'static ChildOf>,
    Has<MeshMaterial2d<crate::materials::TitleText>>,
    Has<MeshMaterial2d<crate::menu_backdrop::Material>>,
);

impl DrawRecord {
    fn new(model: Affine3A, ids: [u32; 4], params: [f32; 4]) -> Self {
        let m = Mat4::from(model);
        Self {
            world_from_local: std::array::from_fn(|i| m.row(i).to_array()),
            ids,
            params,
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Content<'w, 's> {
    caps: Option<Res<'w, crate::anti_aliasing::AntiAliasingCapabilities>>,
    primary: Query<'w, 's, Entity, With<bevy::window::PrimaryWindow>>,
    cameras: Query<'w, 's, CameraTarget>,
    draws3d: Query<'w, 's, Draw3d>,
    models: Query<'w, 's, Model<crate::TitleSurface>>,
    world_models: Query<'w, 's, Model<crate::materials::WorldSurface>>,
    draws2d: Query<'w, 's, Draw2d, Draw2dFilter>,
    streams: Query<
        'w,
        's,
        (
            Entity,
            &'static Stream,
            &'static InheritedVisibility,
            Option<&'static RenderLayers>,
        ),
    >,
    records: Option<ResMut<'w, SurfaceRecords>>,
    titles: Res<'w, Assets<crate::TitleSurface>>,
    world: Res<'w, Assets<crate::materials::WorldSurface>>,
    outputs: Res<'w, Assets<crate::TitleOutput>>,
    texts: Res<'w, Assets<crate::materials::TitleText>>,
    backdrops: Res<'w, Assets<crate::menu_backdrop::Material>>,
    composites: Res<'w, Assets<crate::model_preview::material::Composite>>,
    waters: Res<'w, Assets<crate::field_view::water::Surface>>,
    captures: Query<'w, 's, &'static crate::menu_backdrop::Capture>,
    scene_captures: Query<'w, 's, &'static crate::menu_backdrop::SceneCapture>,
    panels: Query<'w, 's, &'static Panel>,
    /// Names for the log when an entity keeps the frame from this renderer.
    names: Query<'w, 's, DrawLabel>,
}

fn intern(materials: &mut HashMap<Material, u32>, frame: &mut Frame, material: Material) -> u32 {
    *materials.entry(material).or_insert_with(|| {
        let index = frame.materials.len() as u32;
        frame.materials.push(material);
        index
    })
}

type Model<M> = (
    Entity,
    &'static Batch<M>,
    &'static GlobalTransform,
    &'static InheritedVisibility,
    Option<&'static RenderLayers>,
    Has<NoFrustumCulling>,
);

enum Source3d<'a> {
    Title(AssetId<crate::TitleSurface>),
    World(AssetId<crate::materials::WorldSurface>),
    Glow(AssetId<Image>),
    Water(AssetId<crate::field_view::water::Surface>),
    Sample(&'a SceneSample),
    Missing,
}

#[derive(Clone, Copy)]
struct Matrices<'a> {
    root: GlobalTransform,
    data: &'a Data,
    transforms: &'a [GlobalTransform],
    tag: u32,
    no_culling: bool,
}
impl Matrices<'_> {
    fn global(self, index: usize) -> GlobalTransform {
        self.transforms.get(index).copied().unwrap_or_else(|| {
            self.root * GlobalTransform::from(Affine3A::from_mat4(self.data.nodes[index].global))
        })
    }
}

#[derive(Clone, Copy)]
enum Geometry<'a> {
    Mesh(AssetId<Mesh>, Option<&'a Aabb>),
    Model(&'a Primitive, Matrices<'a>),
    Stream(&'a StreamDraw),
}

fn in_view(
    layers: &RenderLayers,
    visible: &InheritedVisibility,
    draw: Option<&RenderLayers>,
) -> bool {
    visible.get() && layers.intersects(draw.unwrap_or(&RenderLayers::layer(0)))
}

/// Select each root once, then test each rigid primitive against the frustum.
fn models<'a, M: Asset>(
    roots: &'a Query<Model<M>>,
    layers: &RenderLayers,
    source: impl Fn(AssetId<M>) -> Source3d<'a>,
    submit: &mut impl FnMut(Entity, GlobalTransform, Option<DrawOrder>, Source3d<'a>, Geometry<'a>),
) {
    for (entity, batch, &root, visible, draw_layers, no_culling) in roots {
        if !in_view(layers, visible, draw_layers) {
            continue;
        }
        let pose = Matrices {
            root,
            data: &batch.data,
            transforms: &batch.transforms,
            tag: batch.fraction.to_bits(),
            no_culling,
        };
        for (draw, slot) in batch.draws() {
            let surface = slot
                .sample
                .as_deref()
                .map_or_else(|| source(slot.material.id()), Source3d::Sample);
            submit(
                entity,
                pose.global(draw.node),
                Some(slot.order),
                surface,
                Geometry::Model(draw, pose),
            );
        }
    }
}

/// Collect and order visible scene draws; mesh-center depths are resolved later.
fn collect_3d(
    state: &mut State,
    frame: &mut Frame,
    content: &mut Content,
    frustum: Option<&Frustum>,
    composite: bool,
    visible: &mut ViewDraws,
) -> &'static str {
    let mut unsupported = "";
    let layers = &visible.layers;
    let mut submit = |entity,
                      transform: GlobalTransform,
                      order,
                      source: Source3d<'_>,
                      geometry: Geometry<'_>| {
        let (mesh, bounds, tag) = match geometry {
            Geometry::Mesh(mesh, bounds) => (Some(mesh), bounds, 0),
            Geometry::Model(draw, pose) => (
                Some(draw.mesh.id()),
                draw.bounds
                    .as_ref()
                    .filter(|_| !pose.no_culling && draw.skin.is_none()),
                pose.tag,
            ),
            Geometry::Stream(_) => (None, None, 0),
        };
        let model = transform.affine();
        if let (Some(aabb), Some(frustum)) = (bounds, frustum) {
            let sphere = Sphere {
                center: model.transform_point3a(aabb.center),
                radius: transform.radius_vec3a(aabb.half_extents),
            };
            if !frustum.intersects_sphere(&sphere, false)
                || !frustum.intersects_obb(aabb, &model, true, false)
            {
                return;
            }
        }
        // Record dependencies even when the surface or skin cannot bind yet.
        if !matches!(source, Source3d::Water(_) | Source3d::Missing) {
            if visible.scene.last() != Some(&entity) {
                visible.scene.push(entity);
            }
            if let Some(mesh) = mesh {
                visible.meshes.push(mesh);
            }
        }
        if matches!(geometry, Geometry::Model(draw, _) if draw.morphed) {
            frame.incomplete.insert(entity);
            unsupported = "a visible mesh has morph targets";
            return;
        }
        let mut ids = [0, 0, tag, 0];
        let mut params = [0.; 4];
        let mut resolve = || {
            if let Source3d::Sample(sample) = source {
                // The validated mask rectangle fits in two words of the existing draw.
                const { assert!(resonance_formats::texture::MAX_DIMENSION <= u16::MAX as u32) };
                let [x, y, w, h] = sample.mask_region.unwrap_or_default();
                ids = [sample.vertex_color.into(), 0, x | (w << 16), y | (h << 16)];
                params = sample.tint.to_array();
                let mask = sample.mask.as_ref().map(Handle::id);
                return Some(Material {
                    key: sample.pipeline(),
                    textures: [mask, None, None, None],
                });
            }
            if let Source3d::World(world) = source {
                let surface = content.world.get(world)?;
                ids[0] = surface.row?;
                let color = surface.color.as_ref().map(Handle::id);
                let multiply = surface.multiply.as_ref().map(Handle::id);
                let shadow = frame
                    .shadow
                    .filter(|_| surface.receives_shadow())
                    .map(|s| s.0);
                return Some(Material {
                    key: Prepare::Surface(surface.key),
                    textures: [color, color, multiply, shadow],
                });
            }
            if let Source3d::Title(title) = source {
                let (row, mut material) = content
                    .records
                    .as_mut()?
                    .native(title, content.titles.get(title)?)?;
                ids[0] = row;
                if composite && let Prepare::Surface(key) = &mut material.key {
                    *key = key.for_composite();
                }
                return Some(material);
            }
            if let Source3d::Glow(glow) = source {
                return Some(Material::image(Prepare::Glow, glow));
            }
            let Source3d::Water(water) = source else {
                return None;
            };
            let (reflection, tint, size) = content.waters.get(water)?.native();
            params = tint.to_array();
            ids = [0, 0, size.x.to_bits(), size.y.to_bits()];
            Some(Material::image(Prepare::Water, reflection))
        };
        let Some(material) = resolve() else {
            frame.incomplete.insert(entity);
            unsupported = "a visible mesh has no native surface record";
            return;
        };
        let mut skinned = false;
        if let Geometry::Model(draw, pose) = geometry
            && let Some(skin) = draw.skin.as_deref()
        {
            skinned = true;
            let bindposes = &skin.inverse_bindposes;
            // Palettes are interned per layout. They remain borrowed until all
            // cameras finish, so pointer identity is local to this frame only.
            let key = (entity, std::ptr::from_ref(skin) as usize);
            if bindposes.len() < skin.joints.len() {
                frame.incomplete.insert(entity);
                unsupported = "a visible skin is missing bind poses";
                return;
            }
            ids[1] = *state.palettes.entry(key).or_insert_with(|| {
                let base = frame.joints.len() as u32;
                frame.joints.extend(
                    skin.joints
                        .iter()
                        .zip(bindposes.iter())
                        .map(|(&joint, bind)| {
                            (pose.global(joint).affine() * *bind).to_cols_array()
                        }),
                );
                base
            });
        }
        let material = intern(&mut state.materials, frame, material);
        state.orders.push(order);
        frame.records.push(DrawRecord::new(model, ids, params));
        frame.draws.push(Draw {
            entity,
            depth: f32::NAN,
            mesh,
            material,
            skinned,
            geometry: match geometry {
                Geometry::Stream(draw) => Some(draw.append_to(&mut frame.vertices)),
                _ => None,
            },
            coverage: 0,
        });
    };
    for (entity, mesh, inherited, transform, draw_layers, order, bindings, bounds, no_culling) in
        &content.draws3d
    {
        if !in_view(layers, inherited, draw_layers) {
            continue;
        }
        let source = match bindings {
            (_, Some(s), _) => Source3d::World(s.0.id()),
            (Some(s), _, _) => Source3d::Title(s.0.id()),
            (_, _, Some(s)) => Source3d::Water(s.0.id()),
            _ => Source3d::Missing,
        };
        submit(
            entity,
            *transform,
            order.copied(),
            source,
            Geometry::Mesh(mesh.0.id(), bounds.filter(|_| !no_culling)),
        );
    }
    models(&content.models, layers, Source3d::Title, &mut submit);
    models(&content.world_models, layers, Source3d::World, &mut submit);
    for (entity, stream, inherited, draw_layers) in &content.streams {
        if !in_view(layers, inherited, draw_layers) {
            continue;
        }
        for draw in stream.draws().iter() {
            let source = match &draw.source {
                StreamMaterial::Glow(texture) => Source3d::Glow(texture.id()),
                StreamMaterial::Title(material) => Source3d::Title(material.id()),
                StreamMaterial::World(material) => Source3d::World(material.id()),
                StreamMaterial::Sample(sample) => Source3d::Sample(sample),
            };
            submit(
                entity,
                stream.pose,
                Some(draw.order),
                source,
                Geometry::Stream(draw),
            );
        }
    }
    unsupported
}

/// Collect overlay draws, retaining their authored z order.
fn collect_2d(
    state: &mut State,
    frame: &mut Frame,
    content: &Content,
    scene: bool,
    visible: &mut ViewDraws,
) -> Option<Entity> {
    let mut culprit = None;
    let layers = &visible.layers;
    for (
        entity,
        mesh,
        inherited,
        canvas,
        transform,
        draw_layers,
        output,
        text,
        backdrop,
        composite,
    ) in &content.draws2d
    {
        if !in_view(layers, inherited, draw_layers) {
            continue;
        }
        if let Some(canvas) = canvas {
            let draws = canvas.draws();
            if draws.is_empty() {
                continue;
            }
            visible.scene.push(entity);
            for slot in draws.iter() {
                let (textures, key) = slot.material.native();
                let coverage = if slot.material.native_coverage(&mut frame.coverage) {
                    (frame.coverage.len() / render::COVERAGE_BYTES) as u32
                } else {
                    0
                };
                let material = Material {
                    key: Prepare::Ui(key),
                    textures: textures.map(Some),
                };
                let material = intern(&mut state.materials, frame, material);
                let pose = slot.pose.compute_affine();
                frame.records.push(DrawRecord::new(pose, [0; 4], [0.; 4]));
                frame.draws.push(Draw {
                    entity,
                    depth: slot.pose.translation.z,
                    mesh: None,
                    material,
                    skinned: false,
                    geometry: Some(slot.append_to(&mut frame.ui_vertices)),
                    coverage,
                });
            }
            continue;
        }
        let mut params = [0.; 4];
        let material = if let (Some(output), false) = (
            output.and_then(|output| content.outputs.get(&output.0)),
            scene,
        ) {
            params = output.brightness.to_array();
            params[3] = f32::from(u8::from(output.overlay.is_some()));
            let mut material = Material::image(Prepare::Output, output.source.id());
            material.textures[1] = output.overlay.as_ref().map(Handle::id);
            Some(material)
        } else if let Some(text) = text.and_then(|text| content.texts.get(&text.0)) {
            params = text.opacity_pulse.to_array();
            Some(Material::image(Prepare::Text, text.source.id()))
        } else if let Some(backdrop) =
            backdrop.and_then(|backdrop| content.backdrops.get(&backdrop.0))
        {
            // A disabled backdrop's zero alpha draws nothing.
            let Some((source, cover)) = backdrop.native() else {
                continue;
            };
            params = cover.to_array();
            Some(Material::image(Prepare::Backdrop, source))
        } else if let Some(composite) =
            composite.and_then(|composite| content.composites.get(&composite.0))
        {
            params = composite.params();
            let mut material = Material::image(Prepare::Composite, composite.image.id());
            material.textures[1] = composite.previous.as_ref().map(Handle::id);
            Some(material)
        } else {
            None
        };
        let Some(material) = material else {
            culprit = Some(entity);
            continue;
        };
        let material = intern(&mut state.materials, frame, material);
        frame
            .records
            .push(DrawRecord::new(transform.affine(), [0; 4], params));
        frame.draws.push(Draw {
            entity,
            depth: transform.translation().z,
            mesh: mesh.map(|mesh| mesh.0.id()),
            material,
            skinned: false,
            geometry: None,
            coverage: 0,
        });
    }
    culprit
}

/// All shader records, geometry and joint palette rows already have stable
/// indices. Only the submission order needs sorting within each camera.
fn finish_view(
    orders: &[Option<DrawOrder>],
    frame: &mut Frame,
    origin: Option<f32>,
) -> Range<usize> {
    let start = frame.order.len();
    let range = start..frame.draws.len();
    frame.order.extend(range.clone());
    let order = &mut frame.order[range.clone()];
    let draws = &mut frame.draws;
    if let Some(origin) = origin {
        // Unordered scene draws come first. The render world places these at
        // the depth of the mesh center once it has the actual bounds.
        let phase = |draw: &Draw| frame.materials[draw.material as usize].phase();
        order.sort_by_key(|&i| (phase(&draws[i]), orders[i - start]));
        for (rank, &index) in order.iter().enumerate() {
            let draw = &mut draws[index];
            if orders[index - start].is_some() || phase(draw) != Phase::Scene {
                draw.depth = origin + rank as f32;
            }
        }
    } else {
        order.sort_by(|&a, &b| draws[a].depth.total_cmp(&draws[b].depth));
    }
    range
}

/// Compile the selected cameras' visible draws.
#[allow(clippy::too_many_arguments)]
fn compile(
    mut state: ResMut<State>,
    mut stats: ResMut<Stats>,
    source: Res<Source>,
    targets: Option<Res<crate::display::Targets>>,
    framebuffer: Option<Res<crate::Framebuffer>>,
    clear: Res<ClearColor>,
    cameras: Query<SceneCamera>,
    dissolves: Query<crate::field_dissolve::NativeQuery>,
    refractions: Query<&crate::field_refraction::NativeRefraction>,
    lighting: crate::lighting::Sources,
    mut content: Content,
    mut compiled: ResMut<Compiled>,
) {
    let state = &mut *state;
    if let (Some(targets), Some(framebuffer)) = (&targets, &framebuffer) {
        select_cameras(state, &content, targets.source.id(), &framebuffer.0);
    }
    let _timer = crate::performance::smoothing_profile::Timer::start(6);
    let mut frame = source.0.lock().unwrap();
    frame.clear();
    *stats = Stats {
        native_scene: false,
        native_output: false,
        draws: 0,
        frames: stats.frames + 1,
        ..*stats
    };
    state.materials.clear();
    state.palettes.clear();
    if targets.is_none() || framebuffer.is_none() {
        compiled.views.clear();
        return;
    }
    // Keep each active camera's draw capacity, but never publish a retired view.
    compiled.views.retain(|entity, view| {
        view.scene.clear();
        view.meshes.clear();
        state
            .candidates
            .iter()
            .any(|candidate| candidate.entity == *entity)
            && cameras.contains(*entity)
    });
    (frame.title_states, frame.world_states) = content
        .records
        .as_ref()
        .map_or_else(Default::default, |records| records.buffers());
    let mut unsupported = "";
    let mut culprit = None;
    // A later camera that clears the shared image replaces everything before it.
    let first = state
        .candidates
        .iter()
        .rposition(|candidate| {
            candidate.destination == Destination::Scene
                && cameras
                    .get(candidate.entity)
                    .is_ok_and(|camera| !matches!(camera.0.clear_color, ClearColorConfig::None))
        })
        .unwrap_or(usize::MAX);
    // The view whose completed image the scene-sampling particles read.
    let mut sampled = None;
    let mut refracted = None;
    for index in 0..state.candidates.len() {
        let candidate = state.candidates[index];
        let Ok((camera, transform, layers, three_d, fog, msaa, frustum, smaa, shadow)) =
            cameras.get(candidate.entity)
        else {
            continue;
        };
        let visible = compiled.views.entry(candidate.entity).or_default();
        visible.layers = layers.cloned().unwrap_or_default();
        visible.three_d = three_d;
        if candidate.destination == Destination::Scene && (first == usize::MAX || index < first) {
            if first == usize::MAX {
                unsupported = "no scene camera clears the image";
            }
            // A later camera clears what this one would draw.
            continue;
        }
        let world_from_view = transform.to_matrix();
        let view_from_world = world_from_view.inverse();
        let clip_from_world = camera.clip_from_view() * view_from_world;
        if shadow
            && candidate.destination == Destination::Offscreen
            && let Some(Target::Image(image)) = candidate.target
        {
            frame.shadow = Some((image, clip_from_world));
        }
        state.orders.clear();
        let color = match camera.clear_color {
            ClearColorConfig::Custom(color) => color,
            _ => clear.0,
        };
        if three_d {
            let issue = collect_3d(
                state,
                &mut frame,
                &mut content,
                frustum,
                candidate.destination == Destination::Offscreen && !shadow && color.alpha() == 0.,
                visible,
            );
            if !issue.is_empty() {
                unsupported = issue;
            }
        } else if let Some(entity) = collect_2d(
            state,
            &mut frame,
            &content,
            candidate.destination == Destination::Scene,
            visible,
        ) {
            unsupported = "a visible 2D mesh has no native material";
            culprit = Some(entity);
        }
        // Every compiled view is listed, even one that drew nothing.
        let origin = three_d.then(|| view_from_world.row(2).w);
        let draws = finish_view(&state.orders, &mut frame, origin);
        let mut sort = false;
        let mut particles = false;
        let mut captures = false;
        for draw in &frame.draws[draws.clone()] {
            sort |= three_d && draw.depth.is_nan();
            match frame.materials[draw.material as usize].phase() {
                Phase::Particles => particles = true,
                Phase::Captures => captures = true,
                Phase::Scene => {}
            }
        }
        let view = frame.views.len() as u32;
        frame.views.push(View {
            clip_from_world,
            view_from_world,
            shadow_pass: shadow,
            lights: lighting.for_camera(candidate.entity),
            fog: fog.map(|fog| (fog.color.to_linear().to_f32_array(), [fog.start, fog.end])),
            draws,
            sort,
        });
        let Some(target) = candidate.target else {
            continue;
        };
        let dissolve = dissolves
            .get(candidate.entity)
            .ok()
            .filter(|_| candidate.destination == Destination::Scene)
            .map(|item| crate::field_dissolve::NativeDissolve::new(candidate.entity, item));

        let pass = Pass {
            target,
            retain_output: candidate.destination == Destination::Scene
                && matches!(camera.output_mode, bevy::camera::CameraOutputMode::Skip),
            samples: msaa.samples(),
            clear: color.to_linear().to_f32_array().map(f64::from),
            destination: candidate.destination,
            views: view..view + 1,
            scene_end: view + 1,
            dissolve,
            particles,
            captures,
            refraction: None,
            smaa: smaa.filter(|_| three_d).map(|smaa| smaa.0),
        };
        let index = frame.append(pass, three_d, &mut unsupported);
        if candidate.destination != Destination::Scene || !three_d {
            continue;
        }
        if particles {
            sampled = Some(view);
        }
        let camera = candidate.entity;
        if let Ok(mut refraction) = refractions.get(camera).cloned() {
            let [atlas, air, heat] = refraction.atlas.map(Some);
            let material = Material {
                key: Prepare::Refraction { ripple: false },
                textures: [atlas, air, heat, None],
            };
            refraction.material = intern(&mut state.materials, &mut frame, material);
            frame.passes[index].refraction = Some(refraction);
            refracted = Some(view);
        }
        if let Ok(capture) = content.captures.get(camera)
            && !capture.ready()
        {
            frame.capture = Some(capture.clone());
        }
        if let Ok(capture) = content.scene_captures.get(camera)
            && !capture.0.ready()
        {
            frame.scene_capture = Some(capture.clone());
        }
    }
    // Bevy refracts at the end of the field camera's own passes.
    // Stable ordering retains the first use of each offscreen image.
    frame.passes.sort_by_key(|pass| pass.destination);
    if let Some(pass) = frame
        .passes
        .iter()
        .find(|pass| pass.destination == Destination::Scene)
    {
        stats.native_scene = true;
        if sampled.is_some_and(|view| view + 1 != pass.scene_end) {
            unsupported = "a later camera draws over scene-sampling particles";
        }
        if refracted.is_some_and(|view| view + 1 != pass.scene_end) {
            unsupported = "a later camera draws over the refracted scene";
        }
    }
    state.issue_frames = if unsupported == state.issue {
        state.issue_frames.saturating_add(1)
    } else {
        0
    };
    state.issue = unsupported;
    // Content can be visible a frame before its material publishes; only an
    // issue that lasts is reported.
    if state.issue != state.reported && (state.issue.is_empty() || state.issue_frames == 30) {
        state.reported = state.issue;
        let name = |entity| {
            content
                .names
                .get(entity)
                .map(|(name, _, text, backdrop)| {
                    let kind = match (text, backdrop) {
                        (true, _) => "title text",
                        (_, true) => "menu backdrop",
                        _ => "other material",
                    };
                    format!("{name}, {kind}")
                })
                .unwrap_or_else(|_| format!("{entity}"))
        };
        match culprit {
            _ if state.issue.is_empty() => info!("Native frame renderer draws everything again"),
            Some(entity) => {
                let parent = content
                    .names
                    .get(entity)
                    .ok()
                    .and_then(|(_, parent, _, _)| parent)
                    .map(|parent| name(parent.parent()));
                warn!(
                    "Native frame renderer skips content: {} ({}, child of {})",
                    state.issue,
                    name(entity),
                    parent.as_deref().unwrap_or("nothing")
                );
            }
            None => warn!("Native frame renderer skips content: {}", state.issue),
        }
    }
    if let Some(pass) = frame
        .passes
        .last()
        .filter(|pass| pass.destination == Destination::Output)
    {
        stats.native_output = true;
        if matches!(pass.target, Target::Window(_)) {
            frame.panels.extend(
                content
                    .panels
                    .iter()
                    .filter(|panel| panel.rect[2] > 0. && panel.rect[3] > 0.)
                    .copied(),
            );
        }
    }
    if frame.passes.is_empty() {
        frame.clear();
    }
    frame.vertices.finish();
    frame.ui_vertices.finish();
    stats.draws = frame.draws.len();
    stats.native_frames += u64::from(stats.native_scene);
    stats.particle_frames +=
        u64::from(stats.native_scene && frame.passes.iter().any(|pass| pass.particles));
}
