//! Prepared, animated catalogue models. Loading belongs to the paused menu.
use crate::native::MeshMaterial2d;
#[cfg(test)]
use crate::native::MeshMaterial3d;
use crate::sparse_animation::affine::Pose;
use crate::{
    draw_order::{DrawOrder, Layer},
    field_view::visibility as visible_when,
    gpu_prepare as gpu,
};
use resonance_content::requirements;
pub(super) mod material;
mod motion;
mod prediction;
mod residency;
mod source;
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::{
    camera::{
        RenderTarget,
        visibility::{NoFrustumCulling, RenderLayers},
    },
    ecs::system::SystemParam,
    prelude::*,
    render::{extract_resource::ExtractResourcePlugin, sync_world::MainEntity},
};
use material::{Composite, Surface};
use resonance_content::model_behavior::{PoseOverrides, PreparedBehavior};
use resonance_content::model_preview::{ModelPreview, PreviewPart};
use resonance_events::effect::Blend;
use resonance_game::menu::Menu;
use resonance_game::menu::preview::PreviewId;
pub(super) use source::register;
use std::{
    sync::{Arc, atomic::Ordering},
    time::Instant,
};
type Pending = crate::loading::Task<source::Prepared>;
const LAYER: usize = 29;

pub(super) fn install(app: &mut App) {
    crate::native::init_material::<Composite>(app);
    let shared = gpu::Shared::new(app.world());
    app.insert_resource(shared)
        .init_resource::<gpu::Capture>()
        .add_plugins(ExtractResourcePlugin::<gpu::Capture>::default())
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (layout, prepare, residency::sync)
                .chain()
                .after(crate::field_view::FieldPreparation),
        )
        .add_systems(
            PostUpdate,
            (animate, motion::apply, prediction::present)
                .chain()
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
                .before(bevy::transform::TransformSystems::Propagate),
        );
    app.get_sub_app_mut(bevy::render::RenderApp)
        .unwrap()
        .add_systems(
            bevy::render::Render,
            gpu::capture_submitted.in_set(bevy::render::RenderSystems::Cleanup),
        );
}

/// Readback must composite a completed offscreen pose, even with pipelined rendering.
pub(super) fn synchronize_capture(app: &mut App) -> Result<()> {
    let snapshot = |world: &World| {
        let session = world.get_resource::<crate::new_game::Session>()?;
        let menu = session.menu()?;
        let preview = menu.preview()?;
        Some((
            session.events.tick(),
            menu.tick,
            preview.id.clone(),
            preview.animation_tick,
        ))
    };
    let Some(expected) = snapshot(app.world()) else {
        return Ok(());
    };
    let completed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    app.world_mut().resource_mut::<gpu::Capture>().0 = Some(completed.clone());
    let started = Instant::now();
    while !completed.load(Ordering::Acquire) {
        requirements!("preview render fence timed out" => started.elapsed().as_secs() < 10);
        app.update();
        crate::playthrough::check_exit(app)?;
        requirements!("preview advanced during readback" =>
            snapshot(app.world()).as_ref() == Some(&expected)
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    app.world_mut().resource_mut::<gpu::Capture>().0 = None;
    Ok(())
}

struct Part {
    attached_to: Option<String>,
    additive: bool,
    art: crate::model_asset::Part,
    toon: Option<Handle<Image>>,
    root: Option<Entity>,
    materials: Vec<Handle<Surface>>,
    clip: Option<usize>,
    binding: crate::sparse_animation::Binding,
    /// Otherwise visible draws and the ancestor joints with visibility keys.
    animated_draws: Vec<(Entity, Vec<usize>)>,
}
impl Part {
    fn new(
        spec: &PreviewPart,
        source: crate::model_asset::Source,
        toon: Option<Handle<Image>>,
    ) -> Self {
        Self {
            art: crate::model_asset::Part::new(spec.scene.clone(), source),
            attached_to: spec.attached_to.clone(),
            additive: spec.additive,
            toon,
            root: None,
            materials: Vec::new(),
            clip: None,
            binding: default(),
            animated_draws: Vec::new(),
        }
    }

    /// Resolve the preview clock to authored 30-Hz frames for both pose evaluators.
    fn animation_sample<'a>(
        &'a self,
        preview: &resonance_game::menu::preview::Preview,
    ) -> Option<(&'a resonance_content::animation::Motion, f32)> {
        let index = self.clip?;
        let motion = &self.art.motions[index];
        let tick = preview.sample(self.art.spec.clips[index].duration_ticks());
        let frame =
            tick as f32 * resonance_content::animation::FRAME_HZ / resonance_content::ANIMATION_HZ;
        Some((motion, frame.min(motion.duration_frames)))
    }

    fn update_visibility(
        &self,
        preview: &resonance_game::menu::preview::Preview,
        visibility: &mut Query<&mut Visibility>,
        shared: &gpu::Shared,
    ) -> Result<()> {
        let sample = self.animation_sample(preview);
        for (entity, joints) in &self.animated_draws {
            let hidden = sample.is_some_and(|(motion, frame)| {
                motion
                    .tracks
                    .iter()
                    .any(|track| joints.contains(&usize::from(track.bone)) && track.hidden(frame))
            });
            let desired = visible_when(!hidden);
            if visibility.get_mut(*entity)?.set_if_neq(desired) {
                let mut report = shared.0.lock().unwrap();
                let draw = MainEntity::from(*entity);
                if hidden {
                    report.expected.remove(&draw);
                    report.pending.remove(&draw);
                } else {
                    report.expected.insert(draw);
                    if report.submitted && !report.completed.load(Ordering::Acquire) {
                        report.restart_submission(true);
                    }
                }
            }
        }
        Ok(())
    }

    /// The committed pose and its disposable endpoint use the prepared model's
    /// coordinates, animation and behavior. The caller retains sampling storage.
    fn sample_pose(
        &self,
        preview: &resonance_game::menu::preview::Preview,
        model: &ModelPreview,
        overrides: &PoseOverrides,
        index: usize,
        poses: &mut Vec<Pose>,
    ) -> Result<Transform> {
        requirements!("behavior references a missing preview part" =>
            overrides
                .scales
                .keys()
                .all(|node| usize::from(node.part) < model.parts.len())
        );
        self.binding
            .sample_poses(self.animation_sample(preview), poses)?;
        for (node, scale) in &overrides.scales {
            if usize::from(node.part) == index {
                let pose = poses
                    .get_mut(usize::from(node.bone))
                    .context("behavior references a missing bound node")?;
                *pose = pose.with_scale(Vec3::from_array(*scale));
            }
        }
        Ok(if self.attached_to.is_some() {
            // Carried models share their parent bones' Z-up coordinates.
            Transform::IDENTITY
        } else {
            Transform::from_translation(preview_translation(overrides, model.elevation))
                .with_rotation(Quat::from_rotation_z(preview.yaw.to_radians()))
                .with_scale(Vec3::splat(model.scale))
        })
    }
}
#[derive(Resource)]
struct Viewer {
    camera: Entity,
    quad: Entity,
    composite: Handle<Composite>,
    record: Option<Record>,
    requested: Option<PreviewId>,
    job: Option<Pending>,
    parts: Vec<Part>,
    /// Keep shared asset handles alive while the next preview acquires its own.
    retired: Vec<Part>,
    started: Instant,
    status: PreviewStatus,
    behavior: Option<PreparedBehavior>,
    behavior_tick: Option<u32>,
    overrides: PoseOverrides,
    prediction: prediction::Cache,
    dormant: Option<residency::Dormant>,
}

impl Viewer {
    fn roots(&self) -> impl Iterator<Item = Entity> + '_ {
        self.parts
            .iter()
            .filter(|p| p.attached_to.is_none())
            .filter_map(|p| p.root)
    }
    fn activate(&self, commands: &mut Commands, active: bool) {
        commands.entity(self.quad).insert(visible_when(active));
        commands
            .entity(self.camera)
            .entry::<Camera>()
            .and_modify(move |mut camera| camera.is_active = active);
    }
    fn release(&mut self, commands: &mut Commands, shared: &gpu::Shared) {
        self.job = None;
        self.behavior = None;
        self.behavior_tick = None;
        self.overrides = default();
        self.prediction = default();
        for part in self.parts.drain(..) {
            if let Some(root) = part.root {
                commands.entity(root).try_despawn();
            }
        }
        self.retired.clear();
        self.dormant = None;
        self.activate(commands, false);
        *shared.0.lock().unwrap() = default();
    }
}

/// A translated catalogue can redirect the same entry to another model.
pub(super) fn reset(world: &mut World) {
    world.try_resource_scope(|world, mut viewer: Mut<Viewer>| {
        world.resource::<source::Source>().reset();
        let shared = world.resource::<gpu::Shared>().clone();
        viewer.release(&mut world.commands(), &shared);
        viewer.requested = None;
        viewer.record = None;
        viewer.status = PreviewStatus::Loading;
    });
}

#[derive(Debug, PartialEq, Eq)]
enum PreviewStatus {
    Loading,
    Ready,
    Unavailable,
}
#[derive(Clone)]
struct Record {
    id: PreviewId,
    key: resonance_content::model_preview::Key,
    preview: Arc<ModelPreview>,
}

/// Capture the requested preview and its submitted-draw preparation fence.
pub(super) fn diagnostic(world: &World) -> Option<serde_json::Value> {
    let viewer = world.get_resource::<Viewer>()?;
    let record = viewer.record.as_ref()?;
    let preview = world
        .get_resource::<crate::new_game::Session>()?
        .menu()?
        .preview()?;
    let shared = world.get_resource::<gpu::Shared>()?.0.lock().unwrap();
    Some(serde_json::json!({
        "requested_id": preview.id,
        "retained_id": record.id,
        "document": record.key.entry_path(),
        "status": format!("{:?}", viewer.status),
        "animation_tick": preview.animation_tick,
        "opacity": preview.opacity,
        "page_fade": preview.page_fade,
        "yaw": preview.yaw,
        "distance": preview.distance,
        "parts": viewer.parts.iter().zip(&record.preview.parts).map(|(part,spec)| serde_json::json!({
            "mesh": part.art.spec.mesh, "ready": part.root.is_some(),
            "materials": part.materials.len(), "animation_slot": spec.animation,
            "animation_duration_ticks": part.clip.map(|i| part.art.spec.clips[i].duration_ticks()),
            "animation_sample_ticks": part.clip.map(|i| preview.sample(part.art.spec.clips[i].duration_ticks())),
        })).collect::<Vec<_>>(),
        "draws": {
            "armed": shared.armed, "expected": shared.expected.len(),
            "pending": shared.pending.len(), "submitted": shared.submitted,
            "completed": shared.completed.load(Ordering::Acquire), "error": shared.error,
        },
    }))
}

type State<'w> = Option<ResMut<'w, crate::new_game::Session>>;
#[derive(SystemParam)]
struct AssetsForPreview<'w> {
    models: crate::model_asset::ModelAssets<'w>,
    surfaces: ResMut<'w, Assets<Surface>>,
    composites: ResMut<'w, Assets<Composite>>,
}
/// Loading and playback use the same failure path. Only an optional model
/// can be skipped, and menu ownership is released before its resources.
#[derive(SystemParam)]
struct Controller<'w, 's> {
    commands: Commands<'w, 's>,
    viewer: ResMut<'w, Viewer>,
    shared: Res<'w, gpu::Shared>,
    failures: crate::field_view::Failures<'w, 's>,
}
impl Controller<'_, '_> {
    fn run(
        mut self,
        mut state: State,
        update: impl FnOnce(&mut Viewer, &mut State, &mut Commands, &gpu::Shared) -> Result<()>,
    ) {
        if let Err(error) = update(
            &mut self.viewer,
            &mut state,
            &mut self.commands,
            &self.shared,
        ) {
            self.fail(error, state.as_deref_mut().and_then(|s| s.menu_mut()));
        }
    }

    fn fail(&mut self, error: anyhow::Error, menu: Option<&mut Menu>) {
        if !self.failures.skip("model preview", error) {
            return;
        }
        if let Some(menu) = menu {
            menu.busy = false;
        }
        self.viewer.status = PreviewStatus::Unavailable;
        self.viewer.release(&mut self.commands, &self.shared);
    }
}

/// Both model books and scripted party scenes composite a transparent 3D
/// camera onto a 2D menu quad. The camera and quad keep their own poses.
#[derive(SystemParam)]
pub(super) struct CompositeTargets<'w> {
    images: ResMut<'w, Assets<Image>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    pub composites: ResMut<'w, Assets<Composite>>,
}

impl CompositeTargets<'_> {
    pub fn spawn(
        &mut self,
        commands: &mut Commands,
        pixels: UVec2,
        layer: usize,
        camera: impl Bundle,
        size: Vec2,
        quad: impl Bundle,
    ) -> (Entity, Entity, Handle<Composite>) {
        let image = self.images.add(crate::menu_backdrop::linear_target(pixels));
        let camera = commands
            .spawn((
                Camera3d::default(),
                Msaa::Off,
                RenderLayers::layer(layer),
                RenderTarget::Image(image.clone().into()),
                crate::native::Offscreen,
                camera,
            ))
            .id();
        let composite = self.composites.add(Composite { image, ..default() });
        let quad = commands
            .spawn((
                Mesh2d(self.meshes.add(Rectangle::from_size(size))),
                MeshMaterial2d(composite.clone()),
                quad,
            ))
            .id();
        (camera, quad, composite)
    }
}

fn setup(
    mut commands: Commands,
    display: Option<Res<crate::display::Display>>,
    mut targets: CompositeTargets,
) {
    let size = display.map_or_else(crate::Resolution::default, |d| d.0);
    let rect = Vec2::new(640., 480.);
    let camera = Camera {
        order: -10,
        is_active: false,
        clear_color: Color::NONE.into(),
        ..default()
    };
    let transform = Transform::from_xyz(0., 0., crate::field_ui::model_preview_depth())
        .with_scale((size.ui_size() / rect).extend(1.));
    let (camera, quad, composite) = targets.spawn(
        &mut commands,
        UVec2::new(size.width, size.scene_height()),
        LAYER,
        (camera, preview_projection(size), Transform::default()),
        rect,
        (transform, Visibility::Hidden),
    );
    commands.insert_resource(Viewer {
        camera,
        quad,
        composite,
        record: None,
        requested: None,
        job: None,
        parts: Vec::new(),
        retired: Vec::new(),
        started: Instant::now(),
        status: PreviewStatus::Loading,
        behavior: None,
        behavior_tick: None,
        overrides: PoseOverrides::default(),
        prediction: Default::default(),
        dormant: None,
    });
}

fn preview_projection(size: crate::Resolution) -> Projection {
    crate::camera::perspective(
        15.834_f32.to_radians(),
        10. / 7.,
        100.,
        10000.,
        crate::camera::Framing::Preview(size.ui_size() / Vec2::new(640., 480.)),
    )
}

fn layout(
    display: Res<crate::display::Display>,
    viewer: Res<Viewer>,
    mut images: ResMut<Assets<Image>>,
    composites: Res<Assets<Composite>>,
    mut projections: Query<&mut Projection>,
    mut transforms: Query<&mut Transform>,
) {
    if !display.is_changed() {
        return;
    }
    let size = display.0;
    let image = &composites.get(&viewer.composite).unwrap().image;
    let mut target = images.get_mut(image).unwrap();
    if target.size() != UVec2::new(size.width, size.scene_height()) {
        target.resize(bevy::render::render_resource::Extent3d {
            width: size.width,
            height: size.scene_height(),
            depth_or_array_layers: 1,
        });
    }
    *projections.get_mut(viewer.camera).unwrap() = preview_projection(size);
    transforms.get_mut(viewer.quad).unwrap().scale =
        (size.ui_size() / Vec2::new(640., 480.)).extend(1.);
}

#[allow(clippy::too_many_arguments)]
fn prepare(
    controller: Controller,
    state: State,
    mut assets: AssetsForPreview,
    source: Res<source::Source>,
    resident: Option<Res<crate::loading::Resident>>,
    instances: Query<&crate::model_asset::Instance>,
    children: Query<&Children>,
    nodes: Query<(&Name, &Transform, &ChildOf)>,
) {
    let server = assets.models.server.clone();
    controller.run(state,|viewer,state,commands,shared| {
        let Some(menu) = state.as_deref().and_then(|s|s.menu()).filter(|m| m.preview().is_some()) else {
            // Reopening a scripted preview must prepare its selected source again.
            if viewer.behavior.take().is_some() || viewer.status == PreviewStatus::Unavailable {
                viewer.requested = None;
            }
            viewer.behavior_tick = None;
            viewer.activate(commands,false);
            return Ok(());
        };
        let selected = menu.preview().unwrap();
        let same_selection = viewer.requested.as_ref() == Some(&selected.id);
        if same_selection && viewer.status == PreviewStatus::Unavailable {
            if menu.busy {
                state.as_deref_mut().and_then(|s|s.menu_mut()).unwrap().busy = false;
            }
            return Ok(());
        }
        viewer.activate(commands,true);
        if same_selection && viewer.status == PreviewStatus::Ready {
            return Ok(());
        }
        let menu = state.as_deref_mut().and_then(|s|s.menu_mut()).unwrap();
        let selected = menu.preview().unwrap();
        if !same_selection {
            let model = selected.model.clone();
            viewer.requested = Some(selected.id.clone());
            viewer.status = PreviewStatus::Loading;
            menu.busy = true;
            viewer.behavior = None;
            viewer.behavior_tick = None;
            for root in viewer.roots() {
                commands.entity(root).despawn();
            }
            viewer.retired = std::mem::take(&mut viewer.parts);
            let library = resident
                .as_ref()
                .context("missing scene content")?
                .files.get().context("missing scene content")?
                .library()
                .context("preview requires a named library")?
                .clone();
            viewer.job = Some(source.prepare(&model, library)?);
            viewer.started = Instant::now();
            *shared.0.lock().unwrap() = Default::default();
            assets
                .composites
                .get_mut(&viewer.composite)
                .unwrap()
                .opacity = 0.;
        }
        if let Some(job) = &viewer.job
            && let Some(result) = job.poll()?
        {
            let prepared = result?;
            let record = Record {
                id: viewer.requested.as_ref().unwrap().clone(),
                key: prepared.key,
                preview: prepared.model,
            };
            viewer.overrides = evaluate_behavior(prepared.behavior.as_ref(), menu)?;
            viewer.behavior = prepared.behavior;
            viewer.behavior_tick = Some(menu.tick);
            viewer.record = Some(record.clone());
            let path = source.install(prepared.files);
            viewer.job = None;
            viewer.parts = record
                .preview
                .parts
                .iter()
                .map(|spec|{
                    let source=crate::model_asset::Source::load(&spec.scene,&server,None,&path,true);
                    let toon=(spec.scene.outline_color.is_none() && spec.scene.materials.iter().any(|m|m.color.is_some()))
                        .then(||crate::model_asset::linear_image(&server,path(resonance_content::model_preview::document::TOON_RAMP),None));
                    Part::new(spec,source,toon)
                })
                .collect();
        }
        if viewer.job.is_some() {
            ensure!(
                viewer.started.elapsed().as_secs() < 60,
                "model preview preparation timed out for {:?}",
                viewer.requested
            );
            return Ok(());
        }
        let record = viewer.record.clone().unwrap();
        for (index, part) in viewer.parts.iter_mut().enumerate() {
            if part.root.is_some() || !part.art.resolve(&mut assets.models)? {
                continue;
            }
            if let Some(toon)=&part.toon
                && !crate::field_view::image_ready(&server,&assets.models.images,toon)? {
                continue;
            }
            part.instantiate(commands, &mut assets, &record, index, shared)?;
        }
        if !viewer.parts.is_empty()
            && viewer.parts.iter().all(|p| p.root.is_some())
            && let Ok(primary) = instances.get(viewer.parts[0].root.unwrap())
        {
            for part in &viewer.parts {
                if let Some(bone) = &part.attached_to {
                    let (parent, _) = primary
                        .joint(bone)
                        .with_context(|| format!("preview bone {bone} was not instantiated"))?;
                    commands.entity(part.root.unwrap()).insert(ChildOf(parent));
                }
            }
            let mut report = shared.0.lock().unwrap();
            report.expected.insert(viewer.quad.into());
            report.armed = true;
            if let Some(error) = &report.error {
                anyhow::bail!("preview pipeline failed: {error}");
            }
            if report.completed.load(Ordering::Acquire) {
                viewer.status = PreviewStatus::Ready;
                viewer.retired.clear();
                menu.busy = false;
                assets
                    .composites
                    .get_mut(&viewer.composite)
                    .unwrap()
                    .opacity = 1.;
            }
        }
        if viewer.status!=PreviewStatus::Ready && viewer.started.elapsed().as_secs()>=60{
            let report=shared.0.lock().unwrap();
            let mut loading=Vec::new();
            let mut pending=Vec::new();
            for p in &viewer.parts{
                let state=server.get_load_state(p.art.source.gltf.id());
                loading.push((&p.art.spec.mesh,p.root,p.root.is_some(),state));
                let Some(root)=p.root else{continue};
                for entity in children.iter_descendants(root){
                    if report.pending.contains(&entity.into()) {
                        pending.push(nodes.get(entity).map_or("unnamed",|(name,_,_)|name.as_str()));
                    }
                }
            }
            anyhow::bail!("model preview preparation timed out for {:?}: parts {loading:?}; pending draws {pending:?}",record.id);
        }
        Ok(())
    });
}

impl Part {
    fn instantiate(
        &mut self,
        commands: &mut Commands,
        assets: &mut AssetsForPreview,
        record: &Record,
        part: usize,
        shared: &gpu::Shared,
    ) -> Result<()> {
        let spec = &record.preview.parts[part];
        let light = preview_light(Vec3::new(0., 0., record.preview.elevation));
        self.materials = self.art.materials(|i, material, mut base| {
            base.uv_offsets = Vec4::from_array(spec.uv_offsets.get(i).copied().unwrap_or_default());
            if material.color.is_some() {
                base.toon_ramp = self.toon.clone();
            }
            base.field_light = light;
            base.shade_colors = [49., 66.].map(|v| Vec3::splat(v / 255.).extend(1.));
            assets.surfaces.add(base)
        });
        self.clip = spec.selected_clip()?.map(|(index, _)| index);
        let (root, instance) = self.art.spawn(
            commands,
            (
                Visibility::Inherited,
                RenderLayers::layer(LAYER),
                Transform::default(),
            ),
        );
        self.root = Some(root);
        let scene = &self.art.spec;
        if scene.secondary_motion.has_active_chains() {
            let rig = crate::secondary_motion::Rig::new(root, scene, &instance)
                .context("preview secondary-motion rig is incomplete")?;
            commands.entity(root).insert(rig);
        }
        self.binding = instance.binding(scene.bone_names.len())?;
        let animated = self
            .art
            .motions
            .iter()
            .flat_map(|motion| &motion.tracks)
            .filter(|track| track.nodes.iter().any(|node| node.visibility.is_some()))
            .map(|track| usize::from(track.bone))
            .collect::<std::collections::BTreeSet<_>>();
        for &entity in &instance.nodes {
            commands
                .entity(entity)
                .insert((RenderLayers::layer(LAYER), NoFrustumCulling));
        }
        let mut report = shared.0.lock().unwrap();
        instance.bind_materials(commands, &self.materials, |mut draw, node, i| {
            let entity = draw.id();
            let hidden = self.attached_to.is_none()
                && self
                    .art
                    .hides_material(i, |name| record.preview.hidden_geometry.contains(name));
            let order = DrawOrder(Layer::Scene(scene.materials[i].draw_order), 0, 0);
            draw.insert((order, visible_when(!hidden)));
            if !hidden {
                if !animated.is_empty() {
                    let joints = instance
                        .data
                        .bone_chain(&instance.data.nodes[node])
                        .filter(|joint| animated.contains(joint))
                        .collect::<Vec<_>>();
                    if !joints.is_empty() {
                        self.animated_draws.push((entity, joints));
                    }
                }
                report.expected.insert(MainEntity::from(entity));
            }
        });
        if part == 0 {
            commands.entity(root).insert(instance);
        }
        Ok(())
    }
}

fn animate(
    controller: Controller,
    state: State,
    mut transforms: Query<&mut Transform>,
    mut visibility: Query<&mut Visibility>,
    mut affine: ResMut<crate::sparse_animation::affine::Locals>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut poses: Local<Vec<Pose>>,
) {
    controller.run(state, |viewer, state, _, shared| {
        let Some(menu) = state.as_deref().and_then(|s| s.menu()) else {
            return Ok(());
        };
        let Some(preview) = menu.preview() else {
            return Ok(());
        };
        if viewer.parts.is_empty() {
            return Ok(());
        }
        let model = &viewer.record.as_ref().unwrap().preview;
        if viewer.behavior_tick != Some(menu.tick) {
            viewer.overrides = evaluate_behavior(viewer.behavior.as_ref(), menu)?;
            viewer.behavior_tick = Some(menu.tick);
        }
        let translation = preview_translation(&viewer.overrides, model.elevation);
        *transforms
            .get_mut(viewer.camera)
            .context("preview camera is missing")? = preview_camera(preview);
        // Each ready part must be sampled before dynamics initialize, even while
        // another part is still loading.
        for (index, part) in viewer.parts.iter().enumerate() {
            let Some(root) = part.root else { continue };
            for (index, handle) in part.materials.iter().enumerate() {
                let surface = &mut surfaces
                    .get_mut(handle)
                    .context("prepared preview material is missing")?;
                surface.field_light = preview_light(translation);
                let material = &part.art.spec.materials[index];
                surface.tint.w =
                    f32::from(preview.opacity) / 255. * part.art.outline_tint(material).w;
                // Keep cutouts sharp once the preview has finished fading in.
                surface.blend = if part.additive {
                    Some(Blend::Additive)
                } else {
                    crate::materials::scene_blend(
                        material,
                        surface.tint.w < 1. || material.alpha_cutoff <= 1,
                    )
                };
            }
            let root_pose =
                part.sample_pose(preview, model, &viewer.overrides, index, &mut poses)?;
            part.update_visibility(preview, &mut visibility, shared)?;
            *transforms.get_mut(root)? = root_pose;
            for (&(entity, rest), &pose) in part.binding.0.iter().zip(poses.iter()) {
                let mut local = rest;
                affine.set(entity, &mut local, pose);
                transforms.get_mut(entity)?.set_if_neq(local);
            }
        }
        Ok(())
    });
}

fn evaluate_behavior(
    behavior: Option<&PreparedBehavior>,
    menu: &resonance_game::menu::Menu,
) -> Result<PoseOverrides> {
    let Some(behavior) = behavior else {
        return Ok(PoseOverrides::default());
    };
    let checkpoint = menu
        .checkpoint
        .as_ref()
        .context("preview behavior has no checkpoint flags")?;
    behavior.evaluate(|flag| checkpoint.progress().event_flags.contains(&flag))
}

fn preview_camera(preview: &resonance_game::menu::preview::Preview) -> Transform {
    let distance = preview.distance;
    let slide = 16 - i32::from(preview.page_fade) * 316 / 256;
    let target = Vec3::new(
        -distance * 4.8_f32.to_radians().sin() + (slide / 4 - 16) as f32,
        0.,
        distance * 6.4_f32.to_radians().sin(),
    );
    let eye = target
        + Vec3::new(
            0.,
            -distance * 15_f32.to_radians().cos(),
            distance * 15_f32.to_radians().sin(),
        );
    Transform::from_translation(eye).looking_at(target, Vec3::Z)
}

fn preview_translation(pose: &PoseOverrides, elevation: f32) -> Vec3 {
    pose.translation
        .map_or(Vec3::new(0., 0., elevation), Vec3::from_array)
}

fn preview_light(translation: Vec3) -> Vec4 {
    (translation + Vec3::new(-600., -600., 1400.)).extend(192.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sparse_animation::Binding, test_support::TestApp};
    use resonance_content::observe;

    use resonance_content::animation::{Motion, NodeTrack, Track, Transform as Trs};
    use resonance_game::menu::preview::Preview;

    pub(super) fn setup_world(display: Option<crate::display::Display>) -> World {
        let mut world = World::new();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<Composite>>();
        if let Some(display) = display {
            world.insert_resource(display);
        }
        world.run_once(setup);
        world
    }

    fn model(parts: Vec<PreviewPart>) -> ModelPreview {
        ModelPreview {
            scale: 1.,
            elevation: 0.,
            parts,
            hidden_geometry: vec![],
            behavior: None,
        }
    }

    fn selection() -> Result<Preview> {
        Ok(Preview {
            id: PreviewId::Monster(resonance_content::monster::Key::new("monsters/test")?),
            model: resonance_content::model_preview::Key::new("models/previews/test")?,
            yaw: 0.,
            distance: 1.,
            animation_tick: 0,
            opacity: 255,
            page_fade: 0,
        })
    }

    fn track(nodes: impl IntoIterator<Item = NodeTrack>) -> Arc<Motion> {
        Arc::new(Motion {
            duration_frames: 30.,
            tracks: vec![Track {
                bone: 0,
                nodes: nodes.into_iter().map(Arc::new).collect(),
            }],
        })
    }

    fn animated(spec: &PreviewPart, binding: Binding, motion: Arc<Motion>) -> Part {
        let mut part = Part::new(spec, default(), None);
        part.binding = binding;
        part.art.motions.push(motion);
        part
    }

    #[test]
    fn viewport_margins_reveal_models_without_moving_the_authored_view() {
        let mut world = setup_world(Some(crate::display::Display(crate::Resolution::default())));
        let (camera, quad, composite) = {
            let viewer = world.resource::<Viewer>();
            (viewer.camera, viewer.quad, viewer.composite.clone())
        };
        let image = world.asset(&composite).image.clone();
        let baseline = world.component::<Projection>(camera).get_clip_from_view();
        // This point is past the authored right edge but inside a wider display.
        let point = Vec3::new(225., 20., -1000.);
        let original = baseline.project_point3(point).truncate() * Vec2::new(320., 240.);
        assert!(original.x > 320. && original.x < 400.);
        for resolution in [
            "1280x720",
            "1920x1080",
            "2560x1080",
            "480x640",
            "640x640",
            "1080x1920",
            "800x600",
            "640x480",
        ] {
            let size: crate::Resolution = resolution.parse().unwrap();
            world.resource_mut::<crate::display::Display>().0 = size;
            world.run_once(layout);
            let canvas = size.ui_size();
            let scale = world.component::<Transform>(quad).scale;
            let projection = world.component::<Projection>(camera).get_clip_from_view();
            let projected = projection.project_point3(point).truncate() * canvas * 0.5;
            observe! { resolution;
                world.asset(&composite).image => image;
                world.asset(&image).size() => UVec2::new(size.width, size.scene_height());
                scale => (canvas / Vec2::new(640., 480.)).extend(1.);
                projected.abs_diff_eq(original, 0.0001), "model moved";
            }
            if size.aspect() > 4. / 3. {
                assert!(projected.x < canvas.x * 0.5, "display margin is clipped");
            } else if size.aspect() == 4. / 3. {
                assert_eq!(projection, baseline, "authored framing changed");
            }
        }
    }

    #[test]
    fn preview_poses_use_prepared_coordinates_and_thirty_hz_frames() -> Result<()> {
        use resonance_content::animation::{Channel, Interpolation};
        let motion = track([NodeTrack {
            visibility: Some(Box::new(Channel {
                interpolation: Interpolation::Step,
                times: vec![0., 0.25],
                values: vec![[0.], [1.]],
            })),
            translation: Some(Channel {
                interpolation: Interpolation::Linear,
                times: vec![0., 1.],
                values: vec![[0.; 3], [30., 0., 0.]],
            }),
            ..NodeTrack::new(Trs::default())
        }]);
        let spec: PreviewPart = serde_json::from_value(serde_json::json!({
            "resource":1,"mesh":"test.glb","textures":[],"materials":[],
                "translation":[0.,0.,0.],"autoplay":false,"texture_animations":[],
                "clips":[{"motion":"test.motion","resource_slot":0,"duration_seconds":1.}],
            "animation":0,"attached_to":null,"additive":false
        }))?;
        let mut part = animated(
            &spec,
            Binding(vec![(Entity::PLACEHOLDER, Transform::IDENTITY)]),
            motion,
        );
        part.clip = Some(0);
        let mut world = World::new();
        let draw = world.spawn(Visibility::Inherited).id();
        part.animated_draws.push((draw, vec![0]));
        let shared = gpu::Shared::default();
        shared.0.lock().unwrap().expected.insert(draw.into());
        let mut visibility =
            bevy::ecs::system::SystemState::<Query<&mut Visibility>>::new(&mut world);
        let catalogue = model(vec![spec]);
        // Named model documents can replace the catalogue's initial placement.
        let mut prepared = catalogue.clone();
        prepared.scale = 2.;
        prepared.elevation = 80.;
        let mut poses = Vec::new();
        for (tick, expected) in [(0, 0.), (1, 0.5), (21, 10.5), (60, 30.), (61, 0.5)] {
            let preview = Preview {
                yaw: 90.,
                animation_tick: tick,
                ..selection()?
            };
            for clip in [Some(0), None, Some(0)] {
                part.clip = clip;
                part.update_visibility(
                    &preview,
                    &mut visibility.get_mut(&mut world).unwrap(),
                    &shared,
                )?;
                let visible = clip.is_none() || expected >= 7.5;
                observe! { format_args!("tick {tick}, clip {clip:?}");
                    *world.component::<Visibility>(draw) == Visibility::Inherited => visible;
                    shared.0.lock().unwrap().expected.contains(&draw.into()) => visible;
                }
            }
            for attached in [false, true] {
                part.attached_to = attached.then(|| "hand".into());
                let root =
                    part.sample_pose(&preview, &prepared, &Default::default(), 0, &mut poses)?;
                assert_eq!(poses[0].global().translation(), Vec3::X * expected);
                if attached {
                    assert_eq!(root, Transform::IDENTITY);
                } else {
                    assert_eq!(root.translation, Vec3::Z * 80.);
                    assert_eq!(root.scale, Vec3::splat(2.));
                    assert!((root.rotation * Vec3::X).abs_diff_eq(Vec3::Y, 0.00001));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn failed_preview_releases_the_menu_and_hides_its_view_unless_paranoid() {
        for paranoid in [false, true] {
            let selected = PreviewId::Monster(
                resonance_content::monster::Key::new("monsters/preview-test").unwrap(),
            );
            let mut world = setup_world(None);
            world.init_resource::<Messages<AppExit>>();
            world.init_resource::<gpu::Shared>();
            let diagnostics = resonance_content::diagnostics::Diagnostics::new(paranoid);
            world.insert_resource(crate::diagnostics::Diagnostics(diagnostics.clone()));
            world.resource_mut::<Viewer>().record = Some(Record {
                id: selected.clone(),
                key: resonance_content::model_preview::Key::new("models/previews/test").unwrap(),
                preview: Arc::new(model(Vec::new())),
            });
            let mut menu =
                resonance_game::menu::Menu::new(resonance_game::menu::Page::Monsters, None, false);
            menu.busy = true;
            let (camera, quad) = {
                let viewer = world.resource::<Viewer>();
                (viewer.camera, viewer.quad)
            };
            world.get_mut::<Camera>(camera).unwrap().is_active = true;
            *world.get_mut::<Visibility>(quad).unwrap() = Visibility::Inherited;
            world.resource::<gpu::Shared>().0.lock().unwrap().armed = true;
            let busy = world.run_once(move |mut controller: Controller| {
                controller.fail(
                    anyhow::anyhow!("preview texture failed to load"),
                    Some(&mut menu),
                );
                menu.busy
            });
            let viewer = world.resource::<Viewer>();
            let shown = visible_when(paranoid);
            observe! { format_args!("paranoid {paranoid}");
                !world.resource::<Messages<AppExit>>().is_empty() => paranoid;
                busy => paranoid;
                world.component::<Camera>(camera).is_active => paranoid;
                *world.component::<Visibility>(quad) => shown;
                world.resource::<gpu::Shared>().0.lock().unwrap().armed => paranoid;
                viewer.status == PreviewStatus::Unavailable => !paranoid;
                viewer.record.as_ref().unwrap().id => selected;
                diagnostics.entries()[0].message.contains("preview texture failed");
            }
        }
    }

    #[test]
    fn indexed_behavior_scales_reset_body_and_outline_without_an_animation() -> Result<()> {
        use resonance_content::model_behavior::Node;
        let mut world = World::new();
        let rest = Transform::from_xyz(1., 2., 3.);
        let entities: [[Entity; 2]; 2] = std::array::from_fn(|_| {
            std::array::from_fn(|_| world.spawn((Name::new("repeated"), rest)).id())
        });
        let spec: PreviewPart = serde_json::from_value(serde_json::json!({
            "mesh":"test.glb", "clips":[{"motion":"test.motion","resource_slot":0,"duration_seconds":1.}]
        }))?;
        let model = model(vec![spec.clone(); 2]);
        let preview = selection()?;
        let affine = track([
            NodeTrack::new(Trs {
                translation: [20.; 3],
                ..default()
            }),
            NodeTrack::new(Trs::default()),
        ]);
        let mut parts = entities.map(|nodes| {
            animated(
                &spec,
                Binding(nodes.map(|entity| (entity, rest)).into()),
                affine.clone(),
            )
        });
        let mut poses = Vec::new();
        for hidden in [true, false, true] {
            for (index, part) in parts.iter_mut().enumerate() {
                part.clip = hidden.then_some(0);
                let mut overrides = PoseOverrides::default();
                let node = |bone| Node {
                    part: index as u16,
                    bone,
                };
                if hidden {
                    overrides.scales.insert(node(0), [0.; 3]);
                }
                part.sample_pose(&preview, &model, &overrides, index, &mut poses)?;
                let expected = if hidden {
                    Transform::from_translation(Vec3::splat(20.)).with_scale(Vec3::ZERO)
                } else {
                    rest
                };
                observe! {format_args!("preview part {index}, hidden {hidden}");
                    poses[0].global()=>GlobalTransform::from(expected);
                    poses[1]=>Pose::from(rest);
                }
                overrides.scales.insert(node(2), [1.; 3]);
                assert!(
                    part.sample_pose(&preview, &model, &overrides, index, &mut poses)
                        .is_err()
                );
            }
        }
        let translated = PoseOverrides {
            translation: Some([10., 20., -80.]),
            ..Default::default()
        };
        let translation = preview_translation(&translated, 0.);
        observe! { "behavior translation";
            translation => Vec3::new(10., 20., -80.);
            preview_light(translation).truncate() - translation => Vec3::new(-600., -600., 1400.);
            preview_translation(&PoseOverrides::default(), 0.) => Vec3::ZERO;
        }
        Ok(())
    }
}
