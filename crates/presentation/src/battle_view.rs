//! Prepared battle geometry drawn from gameplay poses and scene-owned particles.
//! Model matrices already map cooked Z-up bones into battle Y-up coordinates.
use crate::native::MeshMaterial3d;
use resonance_content::requirements;
use resonance_events::effect::Blend;
use resonance_game::battle::encounter::{RenderEffect, RenderInstances, RenderModel, RenderTrail};
mod effects;
#[cfg(test)]
pub(crate) mod fixtures;
pub(super) mod interpolation;
pub(crate) mod menu_actor;
mod model_particles;
pub(super) mod preview;
pub(super) use model_particles::Stats as ModelParticleStats;
mod accessories;
mod resident_models;
pub(crate) mod shadows;
mod stage_color;
pub(crate) mod startup;
mod trails;
use crate::{
    draw_order::{ActorLayer, DrawOrder, Layer},
    gpu_prepare as gpu,
    materials::TitleSurface,
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::{
    camera::{
        RenderTarget,
        visibility::{NoCpuCulling, NoFrustumCulling, RenderLayers},
    },
    ecs::system::SystemParam,
    gltf::Gltf,
    mesh::skinning::SkinnedMesh,
    prelude::*,
    render::render_resource::{TextureFormat, TextureUsages},
};
pub(crate) use effects::resident::ResidentBindings;
pub(crate) use resident_models::ResidentModels;

use effects::ModelStyle;
use resonance_battle::{ActorId, BattleFrame, ModelMaterial, ParticleId, ResourceId};
use resonance_content::{
    animation::{Matrix, Skeleton},
    battle_profile::WeaponStyle,
    battle_stage::{self, Stage},
    diagnostics::Diagnostics,
    model_preview::PreviewPart,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, atomic::Ordering},
};

pub(super) const LAYER: usize = 26;
// Scene cloning runs after these commands, so budget queued roots rather than enqueue time.
const PREPARATION_ROOTS_PER_UPDATE: usize = 64;

fn model_uv(rectangle: [i16; 4], offset: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|axis| {
        if rectangle[axis + 2] > 0 {
            (f32::from(rectangle[axis]) + offset[axis]) / f32::from(rectangle[axis + 2])
        } else {
            0.
        }
    })
}
fn weapon_layer(
    actor: usize,
    slot: Option<resonance_battle::WeaponSlot>,
    style: Option<WeaponStyle>,
    overlay: bool,
) -> Layer {
    // Secondary body layers draw after carried weapons within the same actor layer.
    let slot = slot.map_or(u8::MAX, |slot| slot.0);
    Layer::Actor(
        actor,
        if style.is_some_and(|style| style.before_body) {
            ActorLayer::BackWeapon(slot, overlay)
        } else {
            ActorLayer::FrontWeapon(slot, overlay)
        },
    )
}

fn apply_weapon_style(surface: &mut TitleSurface, style: Option<WeaponStyle>) {
    if let Some(style) = style {
        if !style.toon {
            surface.toon_ramp = None;
        }
        surface.depth_equal = true;
        if style.additive {
            surface.blend = Some(Blend::Additive);
            surface.depth_write = false;
            surface.cull = resonance_content::CullFace::None;
        }
    }
}

/// Actor and independent attachment ranks in a single camera-depth order.
/// The frame sampler owns both buffers so animation reuses them on every draw.
#[derive(Default)]
struct ActorOrder {
    ranks: Vec<usize>,
    actors: usize,
    depths: Vec<(usize, f32)>,
}
impl ActorOrder {
    fn preview(ranks: Vec<usize>) -> Self {
        Self {
            actors: ranks.len(),
            ranks,
            ..default()
        }
    }

    fn sort(
        &mut self,
        frame: &BattleFrame,
        independent: impl Iterator<Item = [f32; 3]>,
    ) -> Result<()> {
        let camera = frame.camera.context("battle frame has no camera")?;
        let direction = Vec3::from_array(camera.focus) - Vec3::from_array(camera.eye);
        self.actors = frame.actors.len();
        self.depths.clear();
        let centers = frame
            .actors
            .iter()
            .map(|a| a.target_center())
            .chain(independent);
        self.depths.extend(
            centers
                .enumerate()
                .map(|(index, point)| (index, Vec3::from_array(point).dot(direction))),
        );
        // Later actors precede earlier actors when depths are equal.
        self.depths
            .sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
        self.ranks.resize(self.depths.len(), 0);
        for (rank, &(index, _)) in self.depths.iter().enumerate() {
            self.ranks[index] = rank;
        }
        Ok(())
    }

    fn effect(&self, actor: Option<ActorId>, after: bool) -> Result<Layer> {
        Ok(if let Some(actor) = actor {
            Layer::Actor(
                self.get(actor)?,
                if after {
                    ActorLayer::Front
                } else {
                    ActorLayer::Behind
                },
            )
        } else {
            Layer::Effects
        })
    }

    fn independent(&self, index: usize) -> Result<usize> {
        self.ranks[self.actors..]
            .get(index)
            .copied()
            .context("battle draw references a missing independent model")
    }

    fn get(&self, actor: ActorId) -> Result<usize> {
        self.ranks[..self.actors]
            .get(actor.index())
            .copied()
            .context("battle draw references a missing actor")
    }
}

#[derive(Resource, Clone, Default)]
pub(super) struct Warmup(Arc<Mutex<Report>>);

#[derive(Default)]
struct Report {
    diagnostics: Option<Diagnostics>,
    draws: gpu::Report,
    frame_ready: bool,
}

impl Report {
    fn tolerant(&self) -> bool {
        self.diagnostics.as_ref().is_some_and(|d| !d.paranoid())
    }

    fn recover(&mut self) {
        if self.tolerant()
            && let Some(error) = self.draws.error.take()
        {
            // The policy has already selected recovery; report cannot return Err here.
            let _ = self
                .diagnostics
                .as_ref()
                .unwrap()
                .report("battle GPU", anyhow::anyhow!(error));
        }
    }

    fn disarm(&mut self) {
        self.frame_ready = false;
        self.draws.armed = false;
    }

    fn check(&self) -> Result<()> {
        if let Some(error) = &self.draws.error {
            anyhow::bail!("{error}");
        }
        Ok(())
    }
}

pub(super) fn install(app: &mut App) {
    let warmup = Warmup(gpu::owner(
        app.world(),
        |report: &mut Report| &mut report.draws,
        rendered,
    ));
    app.insert_resource(warmup)
        .add_systems(Last, capture_frame.after(crate::native::Compile));
}

// Admission follows the real initial frame, including visible model effects,
// dialogue and HUD. Hidden variants still join the report's pipeline/upload gate.
fn capture_frame(
    shared: Res<Warmup>,
    compiled: Res<crate::native::Compiled>,
    cameras: Query<(Entity, &RenderLayers), With<Camera>>,
    layers: Query<&RenderLayers>,
) {
    let mut report = shared.0.lock().unwrap();
    if report.frame_ready && !report.draws.submitted {
        let layer = RenderLayers::layer(LAYER);
        // Wait until a battle camera has been compiled. Its visibility list
        // includes draws that are still waiting for their material records.
        if !cameras.iter().any(|(entity, layers)| {
            layers.intersects(&layer) && compiled.views.contains_key(&entity)
        }) {
            return;
        }
        report.draws.expected = compiled
            .views
            .values()
            .flatten()
            .filter(|entity| layers.get(**entity).is_ok_and(|l| l.intersects(&layer)))
            .map(|entity| (*entity).into())
            .collect();
        // A later clearing camera can still cover the whole battle during entry.
        report.draws.armed = !report.draws.expected.is_empty();
    }
}

#[cfg(test)]
pub(crate) fn check_entry_frame(world: &mut World) -> Result<()> {
    use bevy::render::sync_world::MainEntity;
    use std::collections::HashSet;
    let layer = RenderLayers::layer(LAYER);
    // Visibility is established before resolving materials into GPU draws.
    let expected: HashSet<MainEntity> = world
        .resource::<crate::native::Compiled>()
        .views
        .values()
        .flatten()
        .filter(|entity| {
            world
                .get::<RenderLayers>(**entity)
                .is_some_and(|layers| layers.intersects(&layer))
        })
        .map(|entity| (*entity).into())
        .collect();
    let report = world.resource::<Warmup>().0.lock().unwrap();
    requirements! {
        "battle admitted before GPU completion" =>
            report.draws.completed.load(Ordering::Acquire), report.draws.submitted;
        "battle admitted with unfinished pipelines or draws" =>
            report.draws.requests.is_empty(), report.draws.pending.is_empty();
    }
    ensure!(
        expected == report.draws.expected,
        "entry fence omitted visible draws: current={}, captured={}",
        expected.len(),
        report.draws.expected.len(),
    );
    requirements! {
        "entry check missed playable models" =>
            expected
                .iter()
                .any(|e| world.get::<SkinnedMesh>(e.id()).is_some());
        "entry check missed the HUD" =>
            expected
                .iter()
                .any(|e| world.get::<crate::field_ui::UiGeometry>(e.id()).is_some());
    }
    Ok(())
}

fn rendered(report: &mut Report, observer: &gpu::Observer) {
    let scene_sample = observer
        .samples
        .as_deref()
        .expect("native sample pipelines");
    let resident = observer.resident.as_deref().expect("battle residency");
    report.recover();
    if !report.draws.armed || report.draws.error.is_some() {
        return;
    }
    match scene_sample.ready(&observer.cache) {
        Ok(true) => {}
        Ok(false) => return,
        Err(error) => {
            report.draws.error = Some(error.to_string());
            return;
        }
    }
    let diagnostics = report.diagnostics.clone();
    let policy = diagnostics.as_ref().map(|d| (d, "battle draw pipeline"));
    if report.draws.submitted {
        observer.watch(&mut report.draws, policy);
    } else {
        observer.render(&mut report.draws, policy);
    }
    let unprepared_reads = resident.unprepared_reads.load(Ordering::Relaxed);
    if unprepared_reads != 0 && report.draws.error.is_none() {
        report.draws.error = Some(format!(
            "battle attempted an undeclared asset read ({unprepared_reads})"
        ));
    }
    report.recover();
}

#[derive(SystemParam)]
pub(super) struct AssetsForView<'w> {
    pub images: ResMut<'w, Assets<Image>>,
    pub surfaces: ResMut<'w, Assets<TitleSurface>>,
    pub meshes: ResMut<'w, Assets<Mesh>>,
    pub gltfs: Res<'w, Assets<Gltf>>,
    pub scenes: Res<'w, Assets<WorldAsset>>,
    pub inverse_bindposes: Res<'w, Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
    model_bindings: Option<Res<'w, ResidentModels>>,
    effect_bindings: Option<Res<'w, ResidentBindings>>,
    geometry_mesh: Res<'w, crate::materials::GeometryMesh>,
}

/// A static suffix after the nearest sampled bone. Applying global matrices
/// directly also preserves singular (hidden) bones and affine/sheared keys.
#[derive(Clone, Copy, Default)]
struct Joint {
    bone: Option<usize>,
    suffix: Mat4,
}

impl Joint {
    fn animated(node: &crate::model_asset::Node, offset: usize) -> Self {
        Self {
            bone: node.bone.map(|index| index + offset),
            suffix: node.suffix,
        }
    }

    fn sample(self, world: Mat4, bones: &[Matrix]) -> Result<GlobalTransform> {
        let bone = self.bone.map_or(Ok(Mat4::IDENTITY), |index| {
            bones
                .get(index)
                .map(Mat4::from_cols_array_2d)
                .context("battle draw bone outside sampled pose")
        })?;
        ensure!(bone.is_finite(), "invalid battle draw bone matrix");
        let matrix = world * bone * self.suffix;
        ensure!(matrix.is_finite(), "invalid battle model transform");
        Ok(GlobalTransform::from(bevy::math::Affine3A::from_mat4(
            matrix,
        )))
    }
}

/// Both fixed instances and particle templates load the same source assets.
#[derive(Clone)]
struct PartSource {
    spec: Arc<PreviewPart>,
    files: crate::model_asset::Source,
}

struct Part {
    source: PartSource,
    root: Option<Entity>,
    nodes: Vec<(Entity, Joint)>,
    /// Each draw has its own nearest bone even when it shares a material slot.
    draws: Vec<MeshDraw>,
    materials: Vec<Handle<TitleSurface>>,
    resident_materials: Vec<resident_models::Lease>,
    faded: Vec<Handle<TitleSurface>>,
    disabled: bool,
}
struct MeshDraw {
    entity: Entity,
    slot: usize,
    bone: Option<u16>,
    suppressed: bool,
}
impl MeshDraw {
    fn bind(
        mut draw: bevy::ecs::system::EntityCommands,
        slot: usize,
        bone: Option<u16>,
        suppressed: bool,
    ) -> Self {
        // This is a fixed mesh mask, independent of animated visibility. Suppress
        // only its own layer, preserving child anchors and skinning transforms.
        if suppressed {
            draw.insert(RenderLayers::none());
        }
        Self {
            entity: draw.id(),
            slot,
            bone,
            suppressed,
        }
    }
}
struct Instance {
    key: Option<Key>,
    parts: Vec<Part>,
}
impl Instance {
    fn hide(&self, commands: &mut Commands) {
        for part in &self.parts {
            part.visible(commands, false);
        }
    }
}

fn bone_effect_groups(skeleton: &Skeleton) -> [Vec<usize>; 16] {
    let mut groups: [Vec<usize>; 16] = std::array::from_fn(|_| Vec::new());
    for (index, bone) in skeleton.bones.iter().enumerate() {
        let name = bone.name.as_bytes();
        if name
            .get(..2)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"ef"))
            && let Some(digits) = name.get(2..4).and_then(|v| std::str::from_utf8(v).ok())
            && let Ok(group) = usize::from_str_radix(digits, 16)
            && let Some(bones) = groups.get_mut(group)
        {
            bones.push(index);
        }
    }
    groups
}

struct Model {
    bone_count: usize,
    effect_groups: [Vec<usize>; 16],
    shadow_bounds: shadows::Bounds,
    target_anchor: Option<resonance_game::battle::encounter::TargetAnchor>,
    lit: bool,
    texture_channels: Vec<resonance_content::AtlasChannel>,
    weapon_style: Option<WeaponStyle>,
    suppressed_nodes: BTreeSet<usize>,
    instances: Vec<Instance>,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Actor(ActorId),
    Weapon(ActorId, Option<resonance_battle::WeaponSlot>),
    Independent(usize),
    Accessory(ActorId, u8, bool),
}

#[derive(Clone, Copy)]
enum TextureFrame<'a> {
    Offset(Option<(usize, [f32; 2])>),
    Body {
        layers: [u8; 4],
        tick: u64,
        next: Option<(u64, f32)>,
    },
    Scenery {
        animations: &'a [battle_stage::TextureAnimation],
        tick: u64,
        next: (u64, f32),
        fog: Option<&'a battle_stage::Fog>,
        distance: f32,
    },
}

#[derive(Clone, Copy)]
struct Appearance<'a> {
    color: [u8; 4],
    outline: Option<[u8; 4]>,
    light: Option<[f32; 3]>,
    depth_write: bool,
    material: ModelMaterial,
    texture: TextureFrame<'a>,
}

impl Appearance<'_> {
    fn new(color: [u8; 4], material: ModelMaterial) -> Self {
        Self {
            color,
            material,
            outline: None,
            light: None,
            depth_write: true,
            texture: TextureFrame::Offset(None),
        }
    }

    fn fog(self) -> Option<(Vec4, Vec4)> {
        let TextureFrame::Scenery { fog, distance, .. } = self.texture else {
            return None;
        };
        let Some(fog) = fog else {
            return Some((Vec4::ZERO, Vec4::ZERO));
        };
        let mut color = fog.color;
        // Truncate each light channel to a whole percentage before tinting fog.
        for (channel, light) in color[..3].iter_mut().zip(self.color) {
            let percent = (u16::from(light) * 100 / 64) as u8;
            *channel = (u16::from(*channel) * u16::from(percent) / 100) as u8;
        }
        Some((
            Vec4::new(distance + fog.start, distance + fog.end, 2., 0.),
            Vec4::from_array(color.map(|v| f32::from(v) / 255.)),
        ))
    }
}

impl TextureFrame<'_> {
    fn offsets(
        self,
        spec: &PreviewPart,
        index: usize,
        channels: &[resonance_content::AtlasChannel],
        current: Vec4,
    ) -> Vec4 {
        if let Self::Offset(None) = self {
            return current;
        }
        let material = &spec.scene.materials[index];
        let mut uv = if matches!(self, Self::Scenery { .. }) {
            [0.; 4]
        } else {
            spec.uv_offsets.get(index).copied().unwrap_or_default()
        };
        for (binding, uv) in [&material.color, &material.multiply]
            .into_iter()
            .zip(uv.chunks_exact_mut(2))
        {
            let Some(binding) = binding else { continue };
            match self {
                Self::Offset(Some((texture, scroll))) if binding.texture == texture => {
                    uv[0] += scroll[0];
                    uv[1] += scroll[1];
                }
                Self::Offset(_) => {}
                Self::Body { layers, tick, next } => {
                    if let Some(animation) = spec
                        .scene
                        .texture_animations
                        .iter()
                        .find(|a| a.texture == binding.texture)
                    {
                        let mut offset = animation.offset(tick);
                        if animation.is_scroll()
                            && let Some((tick, alpha)) = next
                        {
                            let to = animation.offset(tick);
                            offset = std::array::from_fn(|i| {
                                offset[i]
                                    + resonance_content::wrapped_scroll_delta(to[i] - offset[i])
                                        * alpha
                            });
                        }
                        let [u, v] = binding.scaled(offset);
                        uv[0] += u;
                        uv[1] += v;
                    }
                    for (layer, channel) in channels.iter().enumerate() {
                        if binding.texture == channel.texture {
                            uv[1] += (1. / f32::from(channel.frames)) * f32::from(layers[layer]);
                        }
                    }
                }
                Self::Scenery {
                    animations,
                    tick,
                    next,
                    ..
                } => {
                    let Some(animation) = animations.iter().find(|a| a.texture == binding.texture)
                    else {
                        continue;
                    };
                    let from = animation.offset(tick);
                    let offset =
                        if matches!(animation.motion, battle_stage::TextureMotion::Scroll { .. }) {
                            let to = animation.offset(next.0);
                            std::array::from_fn(|i| from[i] + (to[i] - from[i]) * next.1)
                        } else {
                            from
                        };
                    uv.copy_from_slice(&binding.scaled(offset));
                }
            }
        }
        Vec4::from_array(uv)
    }
}

#[derive(Clone)]
struct SceneryClock {
    pose: u64,
    uv: u64,
    tint: stage_color::State,
}

impl SceneryClock {
    fn advance(&mut self, frame: &BattleFrame) {
        self.tint.advance(frame.clock, &frame.cues);
        self.tint.advance_unison(frame.clock, frame.unison.as_ref());
        if !frame.clock.paused() {
            self.pose += 1;
            // Hourglass stops arena texture motion independently of clips and fades.
            if frame.hourglass_remaining == 0 {
                self.uv += 1;
            }
        }
    }
}

pub(super) struct View {
    diagnostics: Diagnostics,
    stage: Stage,
    activation_feedback: crate::field_dissolve::ActivationFeedback,
    scenery: Vec<(u8, Part)>,
    scenery_models: BTreeMap<u8, resonance_game::battle::stage::Model>,
    scenery_clock: SceneryClock,
    scenery_alpha: BTreeMap<u8, u8>,
    models: BTreeMap<ResourceId, Model>,
    accessories: Vec<accessories::State>,
    effects: effects::Effects,
    trails: trails::Trails,
    toon: Handle<Image>,
    sampled: crate::scene::SampledImages,
    camera: Option<Entity>,
    warmup: Option<Warmup>,
    prepared: bool,
    active: bool,
    held_pose: Vec<(Entity, GlobalTransform)>,
    sampling: interpolation::Cache,
}

fn actor_visible(frame: &BattleFrame, actor: ActorId) -> bool {
    frame
        .unison
        .as_ref()
        .is_none_or(|unison| !unison.hidden.contains(actor))
}

fn shadow_bounds<'a>(
    models: &'a BTreeMap<ResourceId, Model>,
    model: &resonance_battle::ModelFrame,
) -> Result<Option<&'a shadows::Bounds>> {
    let body = models.get(&model.resource).context("missing shadow body")?;
    let instance = body
        .instances
        .iter()
        .find(|instance| instance.key == Some(Key::Actor(model.actor)))
        .context("missing shadow body instance")?;
    Ok(instance
        .parts
        .iter()
        .any(|part| !part.disabled && part.source.spec.scene.outline_color.is_none())
        .then_some(&body.shadow_bounds))
}

impl View {
    pub(crate) fn stage_color(&self) -> [u8; 4] {
        self.scenery_clock.tint.color()
    }

    pub fn target_anchor(&self, frame: &BattleFrame, actor: ActorId) -> Option<[f32; 3]> {
        let model = frame
            .models
            .iter()
            .find(|model| model.actor == actor && model.visible && actor_visible(frame, actor))?;
        let anchor = self.models.get(&model.resource)?.target_anchor?;
        let actor = frame.actors.get(actor.index())?;
        let Some(bone) = anchor.bone else {
            return Some(std::array::from_fn(|axis| {
                actor.position[axis] + actor.body.center_offset[axis] * actor.body.scale * 2.
            }));
        };
        let bone = model.bones.get(usize::from(bone))?;
        let origin = (Mat4::from_cols_array_2d(&model.world) * Mat4::from_cols_array_2d(bone))
            .transform_point3(Vec3::ZERO);
        let offset = Quat::from_rotation_y(actor.heading.to_radians())
            * (Vec3::from_array(anchor.offset) * actor.body.scale);
        Some((origin + offset).to_array())
    }

    pub fn body_center(&self, frame: &BattleFrame, actor: ActorId) -> Option<[f32; 3]> {
        let model = frame
            .models
            .iter()
            .find(|model| model.actor == actor && model.visible && actor_visible(frame, actor))?;
        shadow_bounds(&self.models, model)
            .ok()??
            .center(Mat4::from_cols_array_2d(&model.world), &model.bones)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn load_with_diagnostics(
        stage: Stage,
        scenery_models: BTreeMap<u8, resonance_game::battle::stage::Model>,
        models: Vec<RenderModel>,
        accessories: Vec<resonance_game::battle::encounter::ModelAccessory>,
        toon: Handle<Image>,
        effect_banks: Vec<RenderEffect>,
        trail_assets: Vec<RenderTrail>,
        files: &resonance_content::prepared::Files,
        server: &AssetServer,
        common: Option<&resonance_game::battle::encounter::Common>,
        diagnostics: Diagnostics,
        sampled: crate::scene::SampledImages,
    ) -> Result<Self> {
        let stage_valid = diagnostics
            .attempt("battle stage", stage.validate())?
            .is_some();
        let scenery = stage
            .layers
            .iter()
            .enumerate()
            .filter(|_| stage_valid)
            .map(|(slot, layer)| {
                Ok((
                    u8::try_from(slot)?,
                    PartSource::load(layer.model.clone(), server, None).instance(),
                ))
            })
            .collect::<Result<_>>()?;
        let (prepared, particles) = Model::load(models, server, &diagnostics, None)?;
        let mut effects = effects::Effects::load(
            effect_banks,
            accessories
                .iter()
                .find(|wing| wing.sparkle_texture().is_some()),
            server,
            common,
            diagnostics.clone(),
        )?;
        effects.models = particles;
        Ok(Self {
            scenery_clock: SceneryClock {
                pose: 0,
                uv: 0,
                tint: stage_color::State::new(stage.color),
            },
            activation_feedback: Default::default(),
            stage,
            scenery,
            scenery_models,
            scenery_alpha: BTreeMap::new(),
            models: prepared,
            accessories: accessories
                .into_iter()
                .map(accessories::State::new)
                .collect(),
            effects,
            trails: trails::Trails::load(trail_assets, files, server, common, diagnostics.clone())?,
            diagnostics,
            toon,
            sampled,
            camera: None,
            warmup: None,
            prepared: false,
            active: false,
            held_pose: Vec::new(),
            sampling: Default::default(),
        })
    }
}

impl Model {
    /// Playable actors use the same material, skeleton and instance checks in
    /// menu portraits as they do in a live encounter.
    fn load(
        models: Vec<RenderModel>,
        server: &AssetServer,
        diagnostics: &Diagnostics,
        loads: Option<&crate::loading::LoadTasks>,
    ) -> Result<(BTreeMap<ResourceId, Self>, model_particles::Pool)> {
        let mut prepared = BTreeMap::new();
        let mut particles = model_particles::Pool::default();
        for model in models {
            let resource = model.resource;
            let result = (|| -> Result<()> {
                model.skeleton.validate()?;
                requirements!("invalid battle texture channels" =>
                    model.texture_channels.len() <= 4,
                    model.texture_channels.iter().all(|c| c.frames > 0)
                );
                ensure!(
                    !matches!(model.instances, RenderInstances::Fixed(0))
                        && !model.parts.is_empty(),
                    "empty battle model {}",
                    model.resource
                );
                let bones = model.skeleton.bones.len();
                requirements!("duplicate battle render resource {resource}" =>
                    !prepared.contains_key(&resource), !particles.contains(resource)
                );
                let fixed = matches!(model.instances, RenderInstances::Fixed(_));
                let load = |part: PreviewPart| -> Result<Option<PartSource>> {
                    let valid = PartSource::validate(&part, fixed.then_some(bones));
                    let name = format!("battle model part {}", part.scene.mesh);
                    Ok(diagnostics
                        .attempt(&name, valid)?
                        .map(|_| PartSource::load(part, server, loads)))
                };
                // Templates are not fixed actors. They never need shadow bounds,
                // target anchors, effect groups or fixed instance slots.
                let RenderInstances::Fixed(count) = model.instances else {
                    return particles.load(model, load);
                };
                let parts = model
                    .parts
                    .into_iter()
                    .filter_map(|part| load(part).transpose())
                    .collect::<Result<Vec<_>>>()?;
                let instances = (0..count)
                    .map(|_| Instance {
                        key: None,
                        parts: parts.iter().cloned().map(PartSource::instance).collect(),
                    })
                    .collect();
                prepared.insert(
                    model.resource,
                    Model {
                        bone_count: bones,
                        effect_groups: bone_effect_groups(&model.skeleton),
                        shadow_bounds: shadows::Bounds::prepare(&model.skeleton),
                        target_anchor: model.target_anchor,
                        lit: model.lit,
                        texture_channels: model.texture_channels,
                        weapon_style: model.weapon_style,
                        suppressed_nodes: model.suppressed_nodes,
                        instances,
                    },
                );
                Ok(())
            })();
            if let Err(error) = result {
                diagnostics.report(&format!("battle render model {resource}"), error)?;
            }
        }
        Ok((prepared, particles))
    }
}

impl View {
    fn parts(&self) -> impl Iterator<Item = &Part> {
        let models = self
            .models
            .values()
            .flat_map(|m| &m.instances)
            .flat_map(|i| &i.parts);
        self.scenery.iter().map(|(_, part)| part).chain(models)
    }

    fn images_mut(&mut self) -> impl Iterator<Item = &mut Handle<Image>> {
        std::iter::once(&mut self.toon)
            .chain(
                self.scenery
                    .iter_mut()
                    .flat_map(|(_, p)| p.source.files.textures.iter_mut().flatten()),
            )
            .chain(
                self.models
                    .values_mut()
                    .flat_map(|m| &mut m.instances)
                    .flat_map(|i| &mut i.parts)
                    .flat_map(|p| p.source.files.textures.iter_mut().flatten()),
            )
            .chain(self.effects.images_mut())
            .chain(self.trails.images_mut())
    }

    /// Prepare immutable bindings; the initial live frame owns GPU admission.
    pub fn prepare(
        &mut self,
        commands: &mut Commands,
        server: &AssetServer,
        assets: &mut AssetsForView,
        warmup: &Warmup,
        target: &RenderTarget,
    ) -> Result<bool> {
        profile_span!("battle view preparation");
        if self.prepared {
            return Ok(true);
        }
        if self.camera.is_none() {
            *warmup.0.lock().unwrap() = Report {
                diagnostics: Some(self.diagnostics.clone()),
                ..default()
            };
            self.warmup = Some(warmup.clone());
            self.camera = Some(
                commands
                    .spawn((
                        scene_camera(),
                        Msaa::Off,
                        Camera {
                            order: -4,
                            is_active: false,
                            ..default()
                        },
                        target.clone(),
                        RenderLayers::layer(LAYER),
                        battle_projection(),
                        Transform::from_xyz(0., 300., 2000.).looking_at(Vec3::ZERO, Vec3::Y),
                    ))
                    .id(),
            );
        }
        let diagnostics = self.diagnostics.clone();
        let ready = recover_images(
            self.images_mut(),
            server,
            &mut assets.images,
            &diagnostics,
            "battle image",
        )?;
        if !ready {
            return Ok(false);
        }

        profile_span!(model_profile = "battle instance preparation");
        let ready = Preparation {
            commands,
            server,
            assets,
            sampled: &mut self.sampled,
            toon: &self.toon,
            layer: LAYER,
            battle: Some((&self.diagnostics, warmup)),
        }
        .prepare(
            self.scenery
                .iter_mut()
                .map(|(slot, part)| (part, self.scenery_models[slot].skeleton.bones.len())),
            &mut self.models,
        )?;
        let Some(ready) = ready else {
            return Ok(false);
        };
        profile_span!(end model_profile);
        profile_span!("battle effect preparation");
        if !self.effects.prepare(
            server,
            assets,
            &mut self.sampled,
            &self.toon,
            Some(&mut warmup.0.lock().unwrap().draws),
        )? {
            return Ok(false);
        }
        self.trails.prepare(
            assets,
            &mut self.sampled,
            &mut warmup.0.lock().unwrap().draws,
        )?;

        self.prepared = ready;
        Ok(ready)
    }

    /// Retained field camera/roots are hidden by the caller in this same handoff.
    pub fn activate(&mut self, commands: &mut Commands, target: RenderTarget) -> Result<()> {
        requirements!("battle view is not ready to activate" => self.prepared, !self.active);
        self.active = true;
        activate_camera(
            commands,
            self.camera.context("missing prepared battle camera")?,
            target,
            battle_projection(),
            -4,
        );
        // Keep every hidden variant's requests and uploads. The initial live
        // pose supplies expected draws before the single completion fence arms.
        self.report()?.draws.armed = false;
        Ok(())
    }

    fn report(&self) -> Result<std::sync::MutexGuard<'_, Report>> {
        let warmup = self
            .warmup
            .as_ref()
            .context("missing battle preparation report")?;
        let report = warmup.0.lock().unwrap();
        self.diagnostics.attempt("battle GPU", report.check())?;
        Ok(report)
    }

    pub fn submit_frame(&self) {
        if let Some(warmup) = &self.warmup {
            warmup.0.lock().unwrap().frame_ready = true;
        }
    }

    /// Finish the actual target's draws before simulation and audio start.
    pub fn finish_activation(&self) -> Result<bool> {
        Ok(self.active && self.report()?.draws.completed.load(Ordering::Acquire))
    }

    /// Also polled before host writeback, so render failures cannot commit a result.
    pub fn check(&self) -> Result<()> {
        if self.warmup.is_some() {
            drop(self.report()?);
        }
        Ok(())
    }

    /// Advance scene-owned feedback once per published battle update.
    pub fn advance_feedback(&mut self, frame: &BattleFrame, paused: bool) -> Result<()> {
        self.activation_feedback.advance(frame);
        self.scenery_clock.advance(frame);
        self.trails.advance(frame, paused)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "The scene borrows independently owned ECS transforms, projections, and materials."
    )]
    pub fn apply(
        &mut self,
        (frame, particles): (&BattleFrame, &[resonance_battle::ParticleFrame]),
        sampling_input: interpolation::Input<'_>,
        commands: &mut Commands,
        globals: &mut Query<&mut GlobalTransform>,
        camera_transforms: &mut Query<&mut Transform>,
        projections: &mut Query<&mut Projection>,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<()> {
        ensure!(self.active, "battle view is not active");
        self.check()?;
        let camera = frame
            .camera
            .context("battle frame has no prepared camera")?;
        let camera_pose = crate::battle::camera_transform(camera);
        let camera_entity = self.camera.context("missing battle camera")?;
        crate::field_dissolve::battle(
            commands,
            camera_entity,
            frame,
            sampling_input.next,
            sampling_input.alpha,
            &self.activation_feedback,
        );
        *camera_transforms.get_mut(camera_entity)? = camera_pose;
        *globals.get_mut(camera_entity)? = camera_pose.into();
        let lens = frame.vertical_fov_degrees();
        requirements!("invalid battle lens" => lens.is_finite(), lens > 0., lens < 180.);
        let mut projection = projections.get_mut(camera_entity)?;
        let Projection::Custom(custom) = &mut *projection else {
            anyhow::bail!("battle camera projection is not prepared");
        };
        let projection = custom
            .get_mut::<crate::camera::SceneProjection>()
            .filter(|projection| projection.1 == crate::camera::Framing::Battle)
            .context("battle projection type mismatch")?;
        projection.0.fov = lens.to_radians();
        let stage_world = stage_world(&self.stage, frame);
        let fog_distance = Vec2::new(
            camera.eye[0] - camera.focus[0],
            camera.eye[2] - camera.focus[2],
        )
        .length();
        let mut sampling = std::mem::take(&mut self.sampling);
        sampling.sample(self, &sampling_input, frame)?;
        let order = &sampling.order;
        let scenery_material = if frame.hourglass_remaining != 0 {
            ModelMaterial::RedChannel
        } else {
            ModelMaterial::Normal
        };
        self.held_pose.clear();
        self.held_pose.push((camera_entity, camera_pose.into()));
        let mut target = DrawTarget::Scene(&mut self.held_pose);
        for (slot, part) in &self.scenery {
            let result = (|| -> Result<()> {
                let layer = &self.stage.layers[usize::from(*slot)];
                let scenery = &sampling.scenery[slot];
                let world = layer_world(stage_world, layer, |bone| sampling.scenery[&0].pose[bone]);
                let color = scenery.color(sampling_input.alpha);
                let texture = TextureFrame::Scenery {
                    animations: &layer.texture_animations,
                    tick: self.scenery_clock.uv,
                    next: (sampling.next_uv_tick, sampling_input.alpha),
                    fog: self.stage.fog.as_ref(),
                    distance: fog_distance,
                };
                part.draw(
                    world,
                    &scenery.pose,
                    stage_color::scenery_visible(color),
                    Appearance {
                        texture,
                        ..Appearance::new(color, scenery_material)
                    },
                    &[],
                    (scenery.phase, usize::from(*slot)),
                    |_| false,
                    &mut target,
                    commands,
                    globals,
                    surfaces,
                )
            })();
            if let Err(error) = result {
                self.diagnostics.report(
                    &format!("battle scenery draw {}", part.source.spec.scene.mesh),
                    error,
                )?;
                part.visible(commands, false);
            }
        }
        let mut draw = ModelDraw {
            models: &mut self.models,
            diagnostics: &self.diagnostics,
            light: self.stage.light_position,
            order,
            target,
        };
        draw.draw(
            true,
            &frame.models,
            &frame.weapons,
            sampling.accessories(),
            Some(frame),
            sampling_input.next.map(|next| (next, sampling_input.alpha)),
            |actor| actor_visible(frame, actor),
            commands,
            globals,
            surfaces,
        )?;
        self.effects.apply(
            effects::View::Battle(frame, Mat3::from_quat(camera_pose.rotation)),
            &self.models,
            particles,
            sampling.sparkles(),
            self.stage.light_position,
            order,
            commands,
            surfaces,
        )?;
        let result = self.trails.apply(
            frame,
            &sampling_input,
            &mut self.effects.stream,
            commands,
            order,
            &self.models,
        );
        if let Err(error) = result {
            self.diagnostics.report("battle trails", error)?;
        }
        self.sampling = sampling;
        Ok(())
    }

    /// Keep sampled affine poses after ordinary propagation between simulation updates.
    pub fn restore_pose(&self, globals: &mut Query<&mut GlobalTransform>) -> Result<()> {
        restore_pose(self.effects.models.held_pose(), globals)?;
        restore_pose(&self.held_pose, globals)
    }
}

/// Draw only sampled model geometry. A menu viewport supplies its own
/// placement, light and visibility fence without creating a battle stage.
struct ModelDraw<'a> {
    models: &'a mut BTreeMap<ResourceId, Model>,
    diagnostics: &'a Diagnostics,
    light: [f32; 3],
    order: &'a ActorOrder,
    target: DrawTarget<'a>,
}

enum DrawTarget<'a> {
    Scene(&'a mut Vec<(Entity, GlobalTransform)>),
    Portrait(Mat4, &'a mut Vec<Entity>),
}

impl ModelDraw<'_> {
    /// Menu and battle use the same passes in body, equipment, then accessory order.
    /// Idle portraits have no battle clock, while only live battles predict textures.
    #[allow(clippy::too_many_arguments)]
    fn draw<'f>(
        &mut self,
        retire: bool,
        bodies: &[resonance_battle::ModelFrame],
        weapons: &[resonance_battle::WeaponFrame],
        frames: impl Iterator<Item = (ResourceId, Key, &'f accessories::Frame)> + Clone,
        frame: Option<&BattleFrame>,
        prediction: Option<(&BattleFrame, f32)>,
        visible: impl Fn(ActorId) -> bool,
        commands: &mut Commands,
        globals: &mut Query<&mut GlobalTransform>,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<()> {
        let placement = match &self.target {
            DrawTarget::Scene(_) => None,
            DrawTarget::Portrait(root, _) => Some(*root),
        };
        if retire {
            // A temporary weapon may vanish on the next pose. Release missing
            // keys before claiming any slot so replacements can reuse them.
            for (&resource, model) in &mut *self.models {
                for instance in &mut model.instances {
                    let Some(key) = instance.key else { continue };
                    instance.hide(commands);
                    let present = match key {
                        Key::Actor(id) => bodies
                            .iter()
                            .any(|m| m.resource == resource && m.actor == id),
                        Key::Weapon(id, slot) => weapons
                            .iter()
                            .any(|m| m.resource == resource && m.owner == id && m.slot == slot),
                        _ => frames.clone().any(|(r, k, _)| r == resource && k == key),
                    };
                    if !present {
                        instance.key = None;
                    }
                }
            }
        }
        let bodies = bodies.iter().map(|m| {
            let alpha = m.tint[3];
            let outline = if let Some(frame) = frame {
                let active = placement.is_some() || frame.recognized_result.is_none();
                crate::battle::appearance::outline(
                    &frame.actors[m.actor.index()],
                    active && !frame.clock.paused(),
                    frame.update,
                    alpha,
                )
            } else {
                default_outline(alpha)
            };
            let next = prediction.and_then(|(frame, t)| {
                let model = frame
                    .models
                    .iter()
                    .find(|n| n.actor == m.actor && n.resource == m.resource)?;
                Some((model.texture_tick, t))
            });
            let look = Appearance {
                color: m.tint,
                outline: Some(outline),
                light: m.light,
                material: m.material,
                depth_write: m.depth_write,
                texture: TextureFrame::Body {
                    layers: m.texture_layers,
                    tick: m.texture_tick,
                    next,
                },
            };
            (
                m.resource,
                Key::Actor(m.actor),
                m.visible && visible(m.actor),
                &m.world,
                m.bones.as_ref(),
                look,
            )
        });
        let weapons = weapons.iter().map(|m| {
            let look = Appearance {
                outline: Some(default_outline(m.tint[3])),
                texture: TextureFrame::Offset(m.texture.as_ref().map(|t| (t.texture, t.offset))),
                ..Appearance::new(m.tint, m.material)
            };
            let key = Key::Weapon(m.owner, m.slot);
            (
                m.resource,
                key,
                m.draw_visible() && visible(m.owner),
                &m.world,
                m.bones.as_ref(),
                look,
            )
        });
        let wings = frames.map(|(resource, key, m)| {
            let look = Appearance {
                depth_write: m.depth_write,
                texture: TextureFrame::Offset(m.uv),
                ..Appearance::new(m.tint, m.material)
            };
            (resource, key, true, &m.world, &m.bones, look)
        });
        for (resource, key, shown, world, bones, mut appearance) in
            bodies.chain(weapons).chain(wings)
        {
            let diagnostics = self.diagnostics;
            let result = (|| -> Result<()> {
                let model = self
                    .models
                    .get_mut(&resource)
                    .with_context(|| format!("unprepared battle render model {resource}"))?;
                requirements!("battle draw pose differs from prepared skeleton" =>
                    bones.len() == model.bone_count
                );
                let index = model
                    .instances
                    .iter()
                    .position(|i| i.key == Some(key))
                    .or_else(|| model.instances.iter().position(|i| i.key.is_none()))
                    .context("battle model exceeds its prepared instance capacity")?;
                let instance = &mut model.instances[index];
                instance.key = Some(key);
                let order = match key {
                    Key::Actor(actor) => Layer::Actor(self.order.get(actor)?, ActorLayer::Body),
                    Key::Weapon(actor, slot) => {
                        weapon_layer(self.order.get(actor)?, slot, model.weapon_style, false)
                    }
                    Key::Accessory(actor, _, after_body) => {
                        self.order.effect(Some(actor), after_body)?
                    }
                    Key::Independent(index) => {
                        Layer::Actor(self.order.independent(index)?, ActorLayer::Body)
                    }
                };
                let world = Mat4::from_cols_array_2d(world);
                let world = placement.map_or(world, |root| root * world);
                appearance.light = model.lit.then_some(appearance.light.unwrap_or(self.light));
                let pass = match key {
                    Key::Accessory(_, pass, _) => usize::from(pass),
                    _ => 0,
                };
                for part in &instance.parts {
                    let result = part.draw(
                        world,
                        bones,
                        shown,
                        appearance,
                        &model.texture_channels,
                        (order, pass),
                        |bone| bones.is_hidden(bone),
                        &mut self.target,
                        commands,
                        globals,
                        surfaces,
                    );
                    if let Err(error) = result {
                        diagnostics.report(
                            &format!("battle model part draw {}", part.source.spec.scene.mesh),
                            error,
                        )?;
                        part.visible(commands, false);
                    }
                }
                Ok(())
            })();
            if let Err(error) = result {
                diagnostics.report(&format!("battle model draw {resource}"), error)?;
                if let Some(model) = self.models.get(&resource) {
                    for instance in model.instances.iter().filter(|i| i.key == Some(key)) {
                        instance.hide(commands);
                    }
                }
            }
        }
        Ok(())
    }
}

impl View {
    pub fn model_particle_stats(&self) -> ModelParticleStats {
        self.effects.models.stats()
    }

    pub fn reset_model_bindings(&mut self, surfaces: &mut Assets<TitleSurface>) {
        for part in self.parts() {
            for lease in &part.resident_materials {
                lease.reset(surfaces);
            }
        }
    }

    pub fn despawn(self, commands: &mut Commands) {
        // The retained field/title may specialize again as soon as it is restored.
        if let Some(warmup) = &self.warmup {
            warmup.0.lock().unwrap().disarm();
        }
        if let Some(camera) = self.camera {
            commands.entity(camera).despawn();
        }
        for root in self.parts().filter_map(|part| part.root) {
            commands.entity(root).despawn();
        }
        self.effects.despawn(commands);
    }
}

/// A material has the same shader and blend recipe at startup and in the scene.
fn model_surface(
    scene: &resonance_content::ScenePart,
    material: &resonance_content::SceneMaterial,
    base: TitleSurface,
    toon: Option<&Handle<Image>>,
    weapon_style: Option<WeaponStyle>,
    additive: bool,
    uv_offsets: [f32; 4],
) -> TitleSurface {
    let mut surface = TitleSurface {
        uv_offsets: Vec4::from_array(uv_offsets),
        toon_ramp: toon
            .filter(|_| scene.outline_color.is_none() && material.color.is_some())
            .cloned(),
        shade_colors: [49., 66.].map(|v| Vec3::splat(v / 255.).extend(1.)),
        blend: if additive {
            Some(Blend::Additive)
        } else {
            // Lit actors can fade, but ordinary cutouts keep the authored
            // blend state until the faded body pass is selected.
            crate::materials::scene_blend(material, toon.is_some() && material.alpha_cutoff <= 1)
        },
        ..base
    };
    apply_weapon_style(&mut surface, weapon_style);
    surface
}

/// Startup and live models prepare the same optional faded appearance.
fn model_surface_variants(
    normal: TitleSurface,
    body: bool,
) -> (TitleSurface, Option<TitleSurface>) {
    let faded = body.then(|| TitleSurface {
        blend: normal.blend.or(Some(Blend::Alpha)),
        depth_write: false,
        depth_equal: true,
        ..normal.clone()
    });
    (normal, faded)
}

impl PartSource {
    fn validate(part: &PreviewPart, bones: Option<usize>) -> Result<()> {
        requirements! {
            "battle model attachments require a prepared sampled resource" =>
                part.attached_to.is_none();
            "battle model skeleton differs from geometry" =>
                bones.is_none_or(|count| part.scene.bone_names.len() == count);
        }
        part.scene
            .texture_animations
            .iter()
            .try_for_each(|animation| animation.validate())
    }

    fn load(
        spec: PreviewPart,
        server: &AssetServer,
        loads: Option<&crate::loading::LoadTasks>,
    ) -> Self {
        let files = crate::model_asset::Source::load(
            &spec.scene,
            server,
            loads,
            crate::texture::model_path,
            true,
        );
        Self {
            spec: spec.into(),
            files,
        }
    }

    fn loaded(&self, server: &AssetServer) -> Result<bool> {
        check_load(server, self.files.gltf.id().untyped())?;
        Ok(server.is_loaded_with_dependencies(self.files.gltf.id()))
    }

    /// Compile the cooked draw list before binding either fixed or pooled entities.
    /// Fixed parts can wait for asynchronous scene publication. A particle
    /// template compiles only after all its source assets have completed.
    fn resolve(
        &self,
        assets: &mut AssetsForView,
        sampled: &mut crate::scene::SampledImages,
        toon: Option<&Handle<Image>>,
        weapon_style: Option<WeaponStyle>,
        fixed_bones: Option<usize>,
    ) -> Result<Option<(Arc<crate::model_asset::Data>, Vec<TitleSurface>)>> {
        let Some(gltf) = assets.gltfs.get(&self.files.gltf) else {
            ensure!(fixed_bones.is_some(), "missing loaded particle model");
            return Ok(None);
        };
        let spec = &self.spec.scene;
        requirements!("battle material count differs from cooked geometry" =>
            gltf.meshes.len() == spec.materials.len()
        );
        let handle = gltf.scenes.first().context("battle model has no scene")?;
        let Some(scene) = assets.scenes.get(handle) else {
            ensure!(fixed_bones.is_some(), "missing loaded particle scene");
            return Ok(None);
        };
        let plan = self
            .files
            .bind(spec, handle, scene, &mut assets.images, sampled)
            .context("binding battle material textures and layout")?;
        let surfaces: Vec<_> = plan
            .surfaces(spec)
            .map(|(index, material, base)| {
                model_surface(
                    spec,
                    material,
                    base,
                    toon,
                    weapon_style,
                    self.spec.additive,
                    self.spec.uv_offsets.get(index).copied().unwrap_or_default(),
                )
            })
            .collect();
        let layout = plan.layout;
        if let Some(bones) = fixed_bones {
            layout.check_bones(bones)?;
        } else {
            requirements! {
                "particle skeleton differs from declared bones" =>
                    layout.bones.len() == spec.bone_names.len();
                "particle scene has no declared mesh draws" =>
                    !layout.draws.is_empty() || gltf.meshes.is_empty();
            }
        }
        for draw in &layout.draws {
            let index = draw.slot.index(surfaces.len())?;
            let mesh = assets
                .meshes
                .get(&draw.mesh)
                .context("missing battle mesh data")?;
            validate_draw_mesh(mesh, &surfaces[index], draw.skin.is_some())?;
        }
        Ok(Some((layout, surfaces)))
    }

    fn instance(self) -> Part {
        Part {
            source: self,
            root: None,
            nodes: Vec::new(),
            draws: Vec::new(),
            materials: Vec::new(),
            resident_materials: Vec::new(),
            faded: Vec::new(),
            disabled: false,
        }
    }
}

/// Battle and portrait models use one binding pass. Only battle work is
/// budgeted, eligible for recovery, and recorded for the first-frame fence.
struct Preparation<'a, 'w, 's, 'r> {
    commands: &'a mut Commands<'w, 's>,
    server: &'a AssetServer,
    assets: &'a mut AssetsForView<'r>,
    sampled: &'a mut crate::scene::SampledImages,
    toon: &'a Handle<Image>,
    layer: usize,
    battle: Option<(&'a Diagnostics, &'a Warmup)>,
}

impl Preparation<'_, '_, '_, '_> {
    /// None means the per-update spawn budget was used, even if it ended
    /// exactly at the last part. Defer effect work to the following update.
    fn prepare<'a>(
        mut self,
        scenery: impl Iterator<Item = (&'a mut Part, usize)>,
        models: &'a mut BTreeMap<ResourceId, Model>,
    ) -> Result<Option<bool>> {
        let mut queued = 0;
        let mut ready = true;
        let scenery = scenery.map(|(part, bones)| (part, bones, None, true));
        let actors = models.values_mut().flat_map(|m| {
            let style = (&m.suppressed_nodes, m.lit, m.weapon_style);
            let count = m.bone_count;
            m.instances
                .iter_mut()
                .enumerate()
                .flat_map(move |(i, instance)| {
                    instance
                        .parts
                        .iter_mut()
                        .map(move |part| (part, count, Some(style), i == 0))
                })
        });
        for (part, bones, style, warm) in scenery.chain(actors) {
            if part.disabled || part.root.is_some() {
                continue;
            }
            if let Err(error) = self.bind(part, bones, style, warm) {
                let Some((diagnostics, _)) = self.battle else {
                    return Err(error);
                };
                let kind = if style.is_some() {
                    "model part"
                } else {
                    "scenery"
                };
                diagnostics.report(
                    &format!("battle {kind} {}", part.source.spec.scene.mesh),
                    error,
                )?;
                part.disable(self.commands);
            }
            ready &= part.disabled || part.root.is_some();
            if self.battle.is_some() && part.root.is_some() {
                queued += 1;
                if queued >= PREPARATION_ROOTS_PER_UPDATE {
                    return Ok(None);
                }
            }
        }
        Ok(Some(ready))
    }
    fn bind(
        &mut self,
        part: &mut Part,
        bone_count: usize,
        style: Option<(&BTreeSet<usize>, bool, Option<WeaponStyle>)>,
        warm: bool,
    ) -> Result<()> {
        if !part.source.loaded(self.server)? {
            return Ok(());
        }
        let assets = &mut *self.assets;
        let toon = style.filter(|(_, lit, _)| *lit).map(|_| self.toon);
        let weapon = style.and_then(|(_, _, weapon)| weapon);
        let Some((template, recipes)) =
            part.source
                .resolve(assets, self.sampled, toon, weapon, Some(bone_count))?
        else {
            return Ok(());
        };
        part.prepare_materials(
            recipes,
            style.is_some() && weapon.is_none(),
            &mut assets.surfaces,
            assets.model_bindings.as_deref(),
        );
        profile_span!("battle model instantiation");
        let layer = RenderLayers::layer(self.layer);
        let root = self
            .commands
            .spawn((Transform::default(), Visibility::Hidden, layer.clone()))
            .id();
        part.root = Some(root);
        let mut nodes = vec![Entity::PLACEHOLDER; template.nodes.len()];
        for &index in &template.render {
            let node = &template.nodes[index];
            let entity = self
                .commands
                .spawn((
                    Transform::default(),
                    Visibility::Inherited,
                    ChildOf(root),
                    layer.clone(),
                    NoFrustumCulling,
                ))
                .id();
            nodes[index] = entity;
            let joint = if bone_count == 0 {
                Joint {
                    bone: None,
                    suffix: node.global,
                }
            } else {
                Joint::animated(node, 0)
            };
            part.nodes.push((entity, joint));
        }
        let mut warm = self
            .battle
            .filter(|_| warm)
            .map(|(_, warmup)| warmup.0.lock().unwrap());
        for draw in &template.draws {
            let entity = nodes[draw.node];
            let bone = template.nodes[draw.node].bone.filter(|_| bone_count != 0);
            let index = draw.slot.index(part.materials.len())?;
            let material = &part.materials[index];
            let order = part.source.spec.scene.materials[index].draw_order;
            let mut draw_entity = self.commands.entity(entity);
            draw_entity.insert((
                Mesh3d(draw.mesh.clone()),
                draw.slot,
                MeshMaterial3d(material.clone()),
                DrawOrder(Layer::Scene(order), 0, 0),
            ));
            if let Some(skin) = &draw.skin {
                draw_entity.insert(skin.bind(&nodes));
            }
            let suppressed = bone
                .zip(style)
                .is_some_and(|(bone, (mask, _, _))| mask.contains(&bone));
            part.draws.push(MeshDraw::bind(
                draw_entity,
                index,
                bone.map(u16::try_from).transpose()?,
                suppressed,
            ));
            for handle in std::iter::once(material).chain(part.faded.get(index)) {
                let surface = assets
                    .surfaces
                    .get(handle)
                    .context("missing battle material data")?;
                if let Some(report) = &mut warm {
                    report.draws.battle(draw.mesh.id(), surface, false);
                }
            }
        }
        Ok(())
    }
}

impl crate::model_asset::Skin {
    fn bind(&self, nodes: &[Entity]) -> SkinnedMesh {
        SkinnedMesh {
            inverse_bindposes: self.inverse_bindposes.clone(),
            joints: self.joints.iter().map(|&index| nodes[index]).collect(),
        }
    }
}

impl Part {
    fn disable(&mut self, commands: &mut Commands) {
        if let Some(root) = self.root.take() {
            commands.entity(root).despawn();
        }
        self.nodes.clear();
        self.draws.clear();
        self.disabled = true;
    }

    /// All fixed geometry shares the same pose, visibility, material and ordering pass.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        world: Mat4,
        bones: &[Matrix],
        visible: bool,
        appearance: Appearance,
        channels: &[resonance_content::AtlasChannel],
        (layer, pass): (Layer, usize),
        hidden: impl Fn(u16) -> bool,
        target: &mut DrawTarget,
        commands: &mut Commands,
        globals: &mut Query<&mut GlobalTransform>,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<()> {
        if self.disabled {
            return Ok(());
        }
        self.visible(commands, visible);
        apply_nodes(
            self.root.context("unprepared battle root")?,
            &self.nodes,
            world,
            bones,
            target,
            globals,
        )?;
        let materials = self.paint(appearance, channels, surfaces)?;
        for draw in &self.draws {
            let hidden = draw.bone.is_some_and(&hidden);
            if visible
                && !hidden
                && let DrawTarget::Portrait(_, draws) = target
                && !draw.suppressed
            {
                draws.push(draw.entity);
            }
            commands
                .entity(draw.entity)
                .insert_if_neq(if hidden {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                })
                .insert_if_neq(MeshMaterial3d(materials[draw.slot].clone()))
                .insert_if_neq(DrawOrder(
                    layer,
                    pass,
                    self.source.spec.scene.materials[draw.slot].draw_order,
                ));
        }
        Ok(())
    }

    /// Write changed uniforms once, including texture animation and stage fog.
    fn paint(
        &self,
        appearance: Appearance,
        channels: &[resonance_content::AtlasChannel],
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<&[Handle<TitleSurface>]> {
        let materials = if appearance.depth_write {
            &self.materials
        } else {
            &self.faded
        };
        requirements!("battle material variant was not prepared" =>
            materials.len() == self.materials.len()
        );
        let fog = appearance.fog();
        let red = appearance.material == ModelMaterial::RedChannel
            && self.source.spec.scene.outline_color.is_none();
        for (index, handle) in materials.iter().enumerate() {
            let mut surface = surfaces
                .get_mut(handle)
                .context("prepared battle material is missing")?;
            let base = if surface.constant_color {
                outline(&self.source.spec)
            } else {
                Vec4::ONE
            };
            let (ambient, tint, field_light) = if surface.constant_color
                && let Some(outline) = appearance.outline
            {
                // Alternate models use a constant outline color.
                // It is independent of the primary tint/64 and stage lighting.
                (
                    Vec3::ONE,
                    Vec4::from_array(outline.map(|value| f32::from(value) / 255.)),
                    Vec4::ZERO,
                )
            } else {
                model_colors(
                    base,
                    appearance.color,
                    appearance.light.filter(|_| surface.toon_ramp.is_some()),
                )
            };
            let uv =
                appearance
                    .texture
                    .offsets(&self.source.spec, index, channels, surface.uv_offsets);
            let (fog_range, fog_color) = fog.unwrap_or((surface.fog_range, surface.fog_color));
            crate::materials::update_surface!(
                surface,
                red_channel:red, ambient_scale:ambient, tint:tint, field_light:field_light,
                uv_offsets:uv, fog_range:fog_range, fog_color:fog_color,
            );
        }
        Ok(materials)
    }

    fn prepare_materials(
        &mut self,
        recipes: Vec<TitleSurface>,
        body: bool,
        surfaces: &mut Assets<TitleSurface>,
        resident: Option<&ResidentModels>,
    ) {
        let mut add = |surface| {
            if let Some((handle, lease)) =
                resident.and_then(|pool| pool.acquire(&surface, surfaces))
            {
                self.resident_materials.push(lease);
                handle
            } else {
                profile_span!("new battle model material");
                surfaces.add(surface)
            }
        };
        for surface in recipes {
            let (surface, faded) = model_surface_variants(surface, body);
            if let Some(faded) = faded {
                self.faded.push(add(faded));
            }
            self.materials.push(add(surface));
        }
    }

    fn visible(&self, commands: &mut Commands, visible: bool) {
        if let Some(root) = self.root {
            commands.entity(root).insert_if_neq(if visible {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

/// Reject malformed mesh bindings before they reach pipeline creation, where no
/// pipeline ID would exist for the submitted-draw fence.
fn validate_draw_mesh(mesh: &Mesh, surface: &TitleSurface, skinned: bool) -> Result<()> {
    requirements!("battle mesh has no vertex positions" =>
        mesh.contains_attribute(Mesh::ATTRIBUTE_POSITION), mesh.count_vertices() > 0
    );
    if surface.color.is_some() && !surface.constant_color {
        ensure!(
            crate::materials::has_uv(mesh, 0),
            "textured battle mesh has no primary UVs"
        );
    }
    if surface.multiply.is_some() && !surface.constant_color {
        ensure!(
            crate::materials::has_uv(mesh, 1),
            "battle mesh has no secondary UVs"
        );
    }
    if skinned {
        requirements!("battle mesh has no skin binding" =>
            mesh.contains_attribute(Mesh::ATTRIBUTE_JOINT_INDEX),
            mesh.contains_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT)
        );
    }
    Ok(())
}

fn apply_nodes(
    root: Entity,
    nodes: &[(Entity, Joint)],
    world: Mat4,
    bones: &[Matrix],
    target: &mut DrawTarget,
    globals: &mut Query<&mut GlobalTransform>,
) -> Result<()> {
    ensure!(world.is_finite(), "invalid battle draw world matrix");
    let mut place = |entity, pose| -> Result<()> {
        *globals.get_mut(entity)? = pose;
        if let DrawTarget::Scene(poses) = target {
            poses.push((entity, pose));
        }
        Ok(())
    };
    place(
        root,
        GlobalTransform::from(bevy::math::Affine3A::from_mat4(world)),
    )?;
    for &(entity, joint) in nodes {
        place(entity, joint.sample(world, bones)?)?;
    }
    Ok(())
}

fn restore_pose(
    poses: &[(Entity, GlobalTransform)],
    globals: &mut Query<&mut GlobalTransform>,
) -> Result<()> {
    for &(entity, pose) in poses {
        globals.get_mut(entity)?.set_if_neq(pose);
    }
    Ok(())
}

/// Black with full opacity is the default outline sentinel. Resolve it to half the primary
/// alpha for each model.
fn default_outline(primary_alpha: u8) -> [u8; 4] {
    [0, 0, 0, primary_alpha >> 1]
}

/// Lit models take RGB through the toon shader, unlit models through tint.
fn model_colors(base: Vec4, color: [u8; 4], light: Option<[f32; 3]>) -> (Vec3, Vec4, Vec4) {
    let [r, g, b, a] = color.map(f32::from);
    let rgb = Vec3::new(r, g, b) / 64.;
    let alpha = a / 255.;
    match light {
        Some(light) => (
            rgb,
            base * Vec3::ONE.extend(alpha),
            Vec3::from_array(light).extend(192.),
        ),
        None => (Vec3::ONE, base * rgb.extend(alpha), Vec4::ZERO),
    }
}

fn outline(part: &PreviewPart) -> Vec4 {
    part.scene.outline_color.map_or(Vec4::ONE, |c| {
        Vec4::from_array(c.map(|v| f32::from(v) / 255.))
    })
}
/// Rebind only this owner's failed images. Source IDs remain unavailable to
/// other scenes; one conspicuous replacement is shared by this recovery pass.
fn recover_images<'a>(
    handles: impl Iterator<Item = &'a mut Handle<Image>>,
    server: &AssetServer,
    images: &mut Assets<Image>,
    diagnostics: &Diagnostics,
    scope: &str,
) -> Result<bool> {
    let mut failed = std::collections::HashSet::new();
    let mut placeholder = None;
    let mut ready = true;
    for image in handles {
        if images.contains(image.id()) {
            continue;
        }
        if !failed.contains(&image.id()) {
            let Err(error) = check_load(server, image.id().untyped()) else {
                ready = false;
                continue;
            };
            diagnostics.report(scope, error)?;
            failed.insert(image.id());
        }
        *image = placeholder
            .get_or_insert_with(|| images.add(placeholder_image()))
            .clone();
    }
    Ok(ready)
}

fn placeholder_image() -> Image {
    Image::new_fill(
        bevy::render::render_resource::Extent3d {
            width: 2,
            height: 2,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        &[255, 0, 255, 255],
        TextureFormat::Rgba8Unorm,
        bevy::asset::RenderAssetUsages::default(),
    )
}

fn check_load(server: &AssetServer, id: bevy::asset::UntypedAssetId) -> Result<()> {
    if let Some((bevy::asset::LoadState::Failed(error), _, _))
    | Some((_, _, bevy::asset::RecursiveDependencyLoadState::Failed(error))) =
        server.get_load_states(id)
    {
        anyhow::bail!("battle asset failed: {error}");
    }
    Ok(())
}
fn layer_world(
    world: Mat4,
    layer: &resonance_content::battle_stage::document::Layer<u16>,
    bone: impl FnOnce(usize) -> Matrix,
) -> Mat4 {
    let attachment = layer.joint.map_or(Mat4::IDENTITY, |joint| {
        Mat4::from_cols_array_2d(&bone(usize::from(joint)))
    });
    world * attachment * Mat4::from_translation(Vec3::from_array(layer.model.scene.translation))
}

fn stage_world(stage: &Stage, frame: &BattleFrame) -> Mat4 {
    // Scripted shots place their cast in the arena's authored coordinate system.
    // The ordinary combat camera uses the arena's configured rotation.
    let yaw = if frame.event_fade.is_some() {
        Quat::IDENTITY
    } else {
        Quat::from_rotation_y(stage.yaw_degrees.to_radians())
    };
    Mat4::from_rotation_translation(
        yaw * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
        yaw * Vec3::from_array(stage.translation),
    )
}

fn scenery_in_foreground(camera: Vec2, focus: Vec2, scenery: Vec2) -> bool {
    camera.distance_squared(scenery) < camera.distance_squared(focus)
}

fn scene_camera() -> Camera3d {
    // Scene-sampling particles read depth in their fragment shader. This camera
    // is retained when its warmup target is replaced by the live battle target.
    Camera3d {
        depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING)
            .into(),
        ..default()
    }
}

pub(super) const NEAR: f32 = 50.;
pub(super) const FAR: f32 = 21_288.;

pub(super) fn battle_projection() -> Projection {
    crate::camera::perspective(
        resonance_battle::VERTICAL_FOV_DEGREES.to_radians(),
        4. / 3.,
        NEAR,
        FAR,
        crate::camera::Framing::Battle,
    )
}

pub(super) fn activate_camera(
    commands: &mut Commands,
    camera: Entity,
    target: RenderTarget,
    projection: Projection,
    order: isize,
) {
    // Refresh the current display projection when enabling the prepared view.
    commands
        .entity(camera)
        .insert((target, RenderLayers::layer(LAYER), projection))
        .entry::<Camera>()
        .and_modify(move |mut camera| {
            camera.order = order;
            camera.is_active = true;
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{self, TestApp};
    use bevy::ecs::system::RunSystemOnce;
    use resonance_content::CullFace::{Front, None as NoCull};
    use resonance_content::observe;

    #[test]
    fn scenery_fade_preserves_distant_side_pillars() {
        let eye = Vec2::new(0., -2500.);
        let focus = Vec2::ZERO;
        assert!(scenery_in_foreground(eye, focus, Vec2::new(0., -500.)));
        for pillar in [
            Vec2::new(-1600., -200.),
            Vec2::new(1600., -200.),
            Vec2::new(0., 500.),
            focus,
        ] {
            assert!(!scenery_in_foreground(eye, focus, pillar));
        }
    }

    #[test]
    fn failed_image_recovery_keeps_source_ids_unavailable_to_other_owners() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut app = test_support::image_app(root.path());
        let server = app.read_resource::<AssetServer>().clone();
        let source: Handle<Image> = server.load("missing.png");
        test_support::until(10, 1, "missing image did not fail", || {
            app.update();
            Ok(matches!(
                server.get_load_state(source.id()),
                Some(bevy::asset::LoadState::Failed(_))
            )
            .then_some(()))
        })?;
        let mut images = app.edit_resource::<Assets<Image>>();
        for paranoid in [true, false] {
            let diagnostics = Diagnostics::new(paranoid);
            let mut owner = [source.clone(), source.clone()];
            let image_count = images.len();
            let recovered = recover_images(
                owner.iter_mut(),
                &server,
                &mut images,
                &diagnostics,
                "owner image",
            );
            observe!(format_args!("missing image, paranoid={paranoid}");
                recovered.is_err() => paranoid;
                diagnostics.has_errors();
                !images.contains(source.id());
                crate::field_view::image_ready(&server, &images, &source).is_err();
            );
            if paranoid {
                assert_eq!(owner[0], source);
            } else {
                assert_eq!(owner[0], owner[1]);
                assert_ne!(owner[0], source);
                assert!(images.contains(owner[0].id()));
                assert!(recovered?);
                assert_eq!(images.len(), image_count + 1);
            }
        }
        Ok(())
    }

    #[test]
    fn weapon_styles_preserve_mesh_shading_or_enable_additive_rendering() {
        let ramp = Some(Handle::default());
        let luminous = WeaponStyle {
            toon: true,
            additive: true,
            ..default()
        };
        for (style, toon, additive, write, equal, cull) in [
            (Some(WeaponStyle::default()), None, false, true, true, Front),
            (Some(luminous), ramp.clone(), true, false, true, NoCull),
            (None, ramp.clone(), false, true, false, Front),
        ] {
            let mut surface = TitleSurface {
                toon_ramp: ramp.clone(),
                cull: Front,
                ..default()
            };
            apply_weapon_style(&mut surface, style);
            observe!(format_args!("weapon={} additive={additive}",style.is_some());
                surface.toon_ramp => toon;
                surface.blend == Some(Blend::Additive) => additive;
                surface.depth_write => write;
                surface.depth_equal => equal;
                surface.cull => cull;
            );
        }
    }

    pub(super) fn test_part(materials: serde_json::Value) -> Result<Part> {
        let spec = PreviewPart {
            scene: resonance_content::ScenePart {
                mesh: "unused.glb".into(),
                materials: serde_json::from_value(materials)?,
                ..default()
            },
            animation: None,
            attached_to: None,
            additive: false,
            uv_offsets: vec![],
        };
        Ok(PartSource {
            spec: spec.into(),
            files: default(),
        }
        .instance())
    }

    #[test]
    fn attachment_suppression_keeps_skeletal_children_visible() {
        use bevy::camera::{primitives::Frustum, visibility::VisibilityPlugin};
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), VisibilityPlugin))
            .init_asset::<Mesh>()
            .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>();
        let world = app.world_mut();
        world.spawn((
            Camera::default(),
            Frustum::default(),
            RenderLayers::layer(LAYER),
        ));
        let root = world.spawn_node((
            Visibility::Inherited,
            GlobalTransform::default(),
            RenderLayers::layer(LAYER),
        ));
        let mut spawn = |parent| {
            world.spawn_node((
                Mesh3d::default(),
                NoFrustumCulling,
                RenderLayers::layer(LAYER),
                GlobalTransform::default(),
                ChildOf(parent),
            ))
        };
        let object = spawn(root);
        let child = spawn(object);
        let part = Part {
            root: Some(root),
            nodes: vec![(object, Joint::default()), (child, Joint::default())],
            draws: [object, child]
                .into_iter()
                .enumerate()
                .map(|(index, entity)| {
                    MeshDraw::bind(world.commands().entity(entity), index, None, index == 0)
                })
                .collect(),
            ..test_part(serde_json::json!([])).unwrap()
        };
        for visible in [true, false, true] {
            part.visible(&mut app.world_mut().commands(), visible);
            app.world_mut().flush();
            app.update();
            let world = app.world();
            observe!(
                world.component::<RenderLayers>(object) => &RenderLayers::none(),
                world.component::<RenderLayers>(child) => &RenderLayers::layer(LAYER),
                world.component::<InheritedVisibility>(child).get() => visible,
                world.component::<Visibility>(object) => &Visibility::Inherited,
            );
            let draws = part
                .draws
                .iter()
                .map(|draw| (draw.entity, draw.slot, draw.bone));
            assert!(draws.eq([(object, 0, None), (child, 1, None)]));
        }
    }

    #[test]
    fn body_outline_constant_color_is_independent_of_primary_tint_and_weapon_default() -> Result<()>
    {
        let mut surfaces = Assets::<TitleSurface>::default();
        let handle = surfaces.add(TitleSurface {
            constant_color: true,
            ..Default::default()
        });
        let textured = surfaces.add(TitleSurface::default());
        let mut part = test_part(serde_json::json!([]))?;
        Arc::make_mut(&mut part.source.spec).scene.outline_color = Some([0, 0, 0, 127]);
        part.materials = vec![handle.clone(), textured.clone()];
        let body = [192, 64, 64, 173];
        let color = [128, 0, 0, 86];
        let paint = |part: &Part, surfaces: &mut Assets<_>, outline, light| {
            let mut appearance = Appearance::new(body, ModelMaterial::Normal);
            appearance.outline = Some(outline);
            appearance.light = light;
            part.paint(appearance, &[], surfaces).map(|_| ())
        };
        let light = Some([123., 456., 789.]);
        paint(&part, &mut surfaces, color, light)?;
        let surface = surfaces.get(&handle).unwrap();
        observe!(
            surface.tint => Vec4::from_array(color.map(|v| f32::from(v) / 255.)),
            surface.ambient_scale => Vec3::ONE,
            surface.field_light => Vec4::ZERO,
            surface.constant_color,
        );
        // Textured surfaces within the same outline layer retain their colors and opacity.
        let primary = Vec4::new(3., 1., 1., 173. / 255.);
        assert_eq!(surfaces.get(&textured).unwrap().tint, primary);
        // A carried model receives its own initialized black outline, never
        // the body's red. The same generic consumer resolves its alpha255
        // sentinel by an integer shift, not a baked127/255 multiplication.
        let weapon_color = default_outline(body[3]);
        assert_eq!(weapon_color, [0, 0, 0, 86]);
        paint(&part, &mut surfaces, weapon_color, light)?;
        assert_eq!(
            surfaces.get(&handle).unwrap().tint,
            Vec4::new(0., 0., 0., 86. / 255.)
        );
        for (alpha, half) in [
            (0, 0),
            (1, 0),
            (2, 1),
            (172, 86),
            (173, 86),
            (254, 127),
            (255, 127),
        ] {
            assert_eq!(default_outline(alpha), [0, 0, 0, half]);
        }
        // Primary geometry does not become constant red just because the body
        // also supplied a second-pass color.
        Arc::make_mut(&mut part.source.spec).scene.outline_color = None;
        surfaces.get_mut(&handle).unwrap().constant_color = false;
        paint(&part, &mut surfaces, color, None)?;
        assert_eq!(surfaces.get(&handle).unwrap().tint, primary);
        Ok(())
    }

    #[test]
    fn battle_projection_uses_the_full_display_aspect() {
        for resolution in ["640x480", "1920x1080"] {
            let size: crate::Resolution = resolution.parse().unwrap();
            let mut projection = battle_projection();
            projection.update(size.width as f32, size.scene_height() as f32);
            let Projection::Custom(p) = projection else {
                unreachable!()
            };
            let camera = p.get::<crate::camera::SceneProjection>().unwrap();
            assert!((camera.0.aspect_ratio - size.aspect()).abs() < 0.00001);
        }
    }

    #[test]
    fn camera_handoff_refreshes_both_actual_target_sizes() {
        use bevy::{
            render::{camera::camera_system, texture::ManualTextureViews},
            window::{WindowCreated, WindowResized, WindowScaleFactorChanged},
        };

        let mut app = App::new();
        app.add_message::<WindowResized>()
            .add_message::<WindowCreated>()
            .add_message::<WindowScaleFactorChanged>()
            .add_message::<AssetEvent<Image>>()
            .init_resource::<ManualTextureViews>()
            .init_resource::<Assets<Image>>()
            .add_systems(
                PostUpdate,
                camera_system.in_set(bevy::camera::CameraUpdateSystems),
            );
        crate::battle::configure_publication(&mut app);
        let [warm, target] = [[64, 64], [640, 448]].map(|[width, height]| {
            app.add_asset(Image::new_target_texture(
                width,
                height,
                TextureFormat::Bgra8Unorm,
                None,
            ))
        });
        let specifications = [
            (battle_projection as fn() -> Projection, -15, -4),
            (|| crate::Resolution::default().ui_projection(), -14, -3),
        ];
        let cameras = specifications.map(|(projection, warm_order, _)| {
            app.spawn_node((
                Camera {
                    order: warm_order,
                    clear_color: ClearColorConfig::None,
                    ..default()
                },
                RenderTarget::Image(warm.clone().into()),
                RenderLayers::layer(LAYER + 1),
                projection(),
            ))
        });
        app.update();
        let check_warm = |app: &App| {
            for entity in cameras {
                let camera = app.component::<Camera>(entity);
                assert_eq!(
                    camera.physical_target_size(),
                    Some(UVec2::splat(64)),
                    "handoff must preserve computed camera state until Bevy updates it"
                );
            }
        };
        check_warm(&app);
        // Both image assets predate this handoff, so there is no image-change
        // event to accidentally repair a missing projection refresh.
        for (camera, (projection, _, order)) in cameras.into_iter().zip(specifications) {
            activate_camera(
                &mut app.world_mut().commands(),
                camera,
                RenderTarget::Image(target.clone().into()),
                projection(),
                order,
            );
        }
        app.world_mut().flush();
        check_warm(&app);
        app.update();
        for (entity, (projection, _, order)) in cameras.into_iter().zip(specifications) {
            let camera = app.component::<Camera>(entity);
            assert!(camera.is_active);
            assert_eq!(camera.order, order);
            assert!(matches!(camera.clear_color, ClearColorConfig::None));
            assert_eq!(camera.physical_target_size(), Some(UVec2::new(640, 448)));
            assert_eq!(camera.physical_viewport_size(), Some(UVec2::new(640, 448)));
            let mut expected = projection();
            expected.update(640., 448.);
            assert_eq!(camera.clip_from_view(), expected.get_clip_from_view());
            let RenderTarget::Image(actual) = app.component::<RenderTarget>(entity) else {
                panic!("battle camera lost its image target");
            };
            observe!(
                actual.handle.id() => target.id(),
                app.component::<RenderLayers>(entity) => &RenderLayers::layer(LAYER),
            );
        }

        // An attack changes the lens during publication. The rendered matrix
        // must agree with the HUD on this very draw, even with no resize.
        let scene = cameras[0];
        let zoom = move |mut projections: Query<&mut Projection>| {
            let mut projection = projections.get_mut(scene).unwrap();
            let Projection::Custom(custom) = &mut *projection else {
                unreachable!()
            };
            custom
                .get_mut::<crate::camera::SceneProjection>()
                .unwrap()
                .0
                .fov = 90_f32.to_radians();
        };
        app.add_systems(PostUpdate, zoom.in_set(crate::battle::PublishBattle));
        app.update();
        let clip = app.component::<Camera>(scene).clip_from_view();
        assert!((clip.y_axis.y - 1.).abs() < 0.00001);
    }

    #[test]
    fn missing_mesh_bindings_are_reported_before_gpu_warmup() {
        let mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::default(),
        );
        assert!(validate_draw_mesh(&mesh, &TitleSurface::default(), false).is_err());
        let mesh = mesh.with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.; 3]; 3]);
        assert!(validate_draw_mesh(&mesh, &TitleSurface::default(), false).is_ok());
        let textured = TitleSurface::textured(Some(Handle::default()));
        assert!(validate_draw_mesh(&mesh, &textured, false).is_err());
        let mesh = mesh.with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.; 2]; 3]);
        assert!(validate_draw_mesh(&mesh, &textured, false).is_ok());
        assert!(validate_draw_mesh(&mesh, &textured, true).is_err());
    }

    #[test]
    fn tolerant_gpu_failures_are_diagnosed_without_stopping_healthy_draws() {
        let diagnostics = Diagnostics::new(false);
        let mut report = Report {
            diagnostics: Some(diagnostics.clone()),
            ..default()
        };
        report.draws.armed = true;
        for message in ["missing draw pipeline", "undeclared asset read"] {
            report.draws.error = Some(message.into());
            report.recover();
            assert!(report.check().is_ok());
            assert!(report.draws.armed);
        }
        assert_eq!(diagnostics.entries().len(), 2);
    }

    #[test]
    fn paranoid_gpu_guard_does_not_clear_a_failed_draw() {
        let mut report = Report {
            diagnostics: Some(Diagnostics::new(true)),
            ..default()
        };
        report.draws.error = Some("missing draw pipeline".into());
        report.recover();
        assert!(
            report
                .check()
                .unwrap_err()
                .to_string()
                .contains("missing draw pipeline")
        );
    }

    #[test]
    fn sampled_globals_preserve_singular_bones_and_geometry_suffixes() {
        let mut world = World::new();
        let root = world.spawn_node(GlobalTransform::IDENTITY);
        let hidden = world.spawn_node(GlobalTransform::IDENTITY);
        let mesh = world.spawn_node(GlobalTransform::IDENTITY);
        // An authored zero scale cannot be inverted to reconstruct local TRS.
        // The sibling affine pose also contains shear, which must reach skinning.
        let bones = [
            Mat4::from_scale(Vec3::ZERO).to_cols_array_2d(),
            Mat4::from_cols(
                Vec4::new(2., 0., 0., 0.),
                Vec4::new(0.5, 1., 0., 0.),
                Vec4::Z,
                Vec4::new(3., 4., 5., 1.),
            )
            .to_cols_array_2d(),
        ];
        let placement = Mat4::from_translation(Vec3::new(10., 20., 30.));
        let joint = |bone, suffix| Joint {
            bone: Some(bone),
            suffix,
        };
        let nodes = [
            (hidden, joint(0, Mat4::IDENTITY)),
            (mesh, joint(1, Mat4::from_translation(Vec3::Y))),
        ];
        let held = world
            .run_system_once(move |mut globals: Query<&mut GlobalTransform>| {
                let mut held = Vec::new();
                let mut target = DrawTarget::Scene(&mut held);
                apply_nodes(root, &nodes, placement, &bones, &mut target, &mut globals).unwrap();
                held
            })
            .unwrap();
        assert_eq!(
            world.global_pose(hidden).translation(),
            Vec3::new(10., 20., 30.)
        );
        let drawn = world.global_pose(mesh).to_matrix();
        observe!(
            drawn.transform_point3(Vec3::ZERO) => Vec3::new(13.5, 25., 35.),
            drawn.transform_vector3(Vec3::Y) => Vec3::new(0.5, 1., 0.),
        );
        // Ordinary propagation can replace globals even when the battle clock is held.
        for entity in [root, hidden, mesh] {
            *world.edit_component::<GlobalTransform>(entity) = GlobalTransform::IDENTITY;
        }
        world
            .run_system_once(move |mut globals: Query<&mut GlobalTransform>| {
                restore_pose(&held, &mut globals).unwrap();
            })
            .unwrap();
        observe!(
            world.global_pose(mesh).to_matrix() => drawn,
            world.global_pose(hidden).translation() => Vec3::new(10., 20., 30.),
        );
    }
    #[test]
    fn fading_and_petrification_preserve_body_textures_and_weapon_blending() -> Result<()> {
        let mut surfaces = Assets::<TitleSurface>::default();
        let part = |surfaces: &mut Assets<_>, outline: bool, weapon: bool| -> Result<Part> {
            let binding = |texture| serde_json::json!({"texture":texture});
            let mut part = test_part(serde_json::json!([{
                "draw_order":0, "blend":true,"vertex_color":!outline,
                "color": (!outline).then(|| binding(0)),
                "multiply": (!outline).then(|| binding(1)),
                "cull": if outline {"front"}else{"back"}
            }]))?;
            let spec = Arc::make_mut(&mut part.source.spec);
            spec.scene.textures = vec!["color.ktx2".into(), "multiply.ktx2".into()];
            spec.scene.outline_color = outline.then_some([0, 0, 0, 127]);
            spec.uv_offsets = vec![[0.125, 0.25, 0.375, 0.5]];
            let scene = &spec.scene;
            let material = &scene.materials[0];
            let stage = (!outline).then(Handle::default);
            let base = TitleSurface::model(scene, material, [stage.clone(), stage]);
            let weapon_style = weapon.then_some(WeaponStyle {
                additive: true,
                ..default()
            });
            let surface = model_surface(
                scene,
                material,
                base,
                Some(&default()),
                weapon_style,
                false,
                spec.uv_offsets[0],
            );
            part.prepare_materials(vec![surface], !weapon, surfaces, None);
            Ok(part)
        };
        let mut body = part(&mut surfaces, false, false)?;
        let outline = part(&mut surfaces, true, false)?;
        let channels = [(0, 4), (1, 8)]
            .map(|(texture, frames)| resonance_content::AtlasChannel { texture, frames });
        let expression = |tick| TextureFrame::Body {
            layers: [2, 3, 0, 0],
            tick,
            next: None,
        };
        let light = Some([150., 300., 200.]);
        // Petrification, fading, and curing retain expression and lighting updates.
        for (material, depth, alpha) in [
            (ModelMaterial::RedChannel, true, 77),
            (ModelMaterial::RedChannel, false, 64),
            (ModelMaterial::Normal, false, 248),
            (ModelMaterial::Normal, true, 255),
        ] {
            let tint = [192, 128, 128, alpha];
            let appearance = Appearance {
                light,
                depth_write: depth,
                texture: expression(0),
                ..Appearance::new(tint, material)
            };
            let painted = body.paint(appearance, &channels, &mut surfaces)?;
            let surface = surfaces.get(&painted[0]).unwrap();
            let case = format!("material {material:?} alpha={alpha} depth={depth}");
            observe!(case;
                surface.depth_write => depth;
                surface.red_channel => material==ModelMaterial::RedChannel;
                surface.ambient_scale => Vec3::new(3.,2.,2.);
                surface.tint => Vec4::new(1.,1.,1.,f32::from(alpha)/255.);
                surface.field_light => Vec4::new(150.,300.,200.,192.);
                surface.uv_offsets => Vec4::new(0.125,0.75,0.375,0.875);
                surface.blend => Some(Blend::Alpha);
            );
            let painted = outline.paint(
                Appearance {
                    outline: Some([0, 0, 0, 38]),
                    texture: TextureFrame::Offset(None),
                    ..appearance
                },
                &[],
                &mut surfaces,
            )?;
            let surface = surfaces.get(&painted[0]).unwrap();
            observe!(case;
                !surface.red_channel;
                surface.depth_write => depth;
                surface.cull => Front;
                surface.ambient_scale => Vec3::ONE;
                surface.field_light => Vec4::ZERO;
                surface.tint => Vec4::new(0.,0.,0.,38./255.);
            );
        }
        assert_eq!(
            surfaces.len(),
            4,
            "petrification uses a uniform, not another GPU binding"
        );
        // Wing scrolling changes only the selected texture stage.
        let mut offsets = |part: &Part, texture, channels: &[_]| -> Result<Vec4> {
            let appearance = Appearance {
                light,
                depth_write: false,
                texture,
                ..Appearance::new([192, 128, 128, 248], ModelMaterial::Normal)
            };
            part.paint(appearance, channels, &mut surfaces)?;
            Ok(surfaces.get(&part.faded[0]).unwrap().uv_offsets)
        };
        let wing = TextureFrame::Offset(Some((0, [0.5, 0.])));
        assert_eq!(
            offsets(&body, wing, &[])?,
            Vec4::new(0.625, 0.25, 0.375, 0.5)
        );
        // Texture animation composes with expression layers and base offsets.
        Arc::make_mut(&mut body.source.spec)
            .scene
            .texture_animations = [(0, [0.125, 0.25]), (1, [0.25, 0.5])]
            .map(|(texture, offset)| resonance_content::TextureAnimation {
                interpolation: resonance_content::TextureInterpolation::Step,
                texture,
                delay_ticks: 0,
                loop_start: 0,
                sequence: resonance_content::TextureSequence::sampled(vec![[0.; 2], offset])
                    .unwrap(),
            })
            .into();
        assert_eq!(
            offsets(&body, expression(1), &channels)?,
            Vec4::new(0.25, 1., 0.625, 1.375)
        );

        let weapon = part(&mut surfaces, false, true)?;
        let painted = weapon.paint(
            Appearance::new([64, 64, 64, 101], ModelMaterial::RedChannel),
            &[],
            &mut surfaces,
        )?;
        let surface = surfaces.get(&painted[0]).unwrap();
        observe!("additive weapon";
            surface.red_channel && surface.depth_equal;
            !surface.depth_write;
            surface.blend => Some(Blend::Additive);
            surface.cull => NoCull;
            surface.tint => Vec4::new(1.,1.,1.,101./255.);
        );
        Ok(())
    }
}
