//! Prepared battle geometry drawn from gameplay poses and scene-owned particles.
//! Model matrices already map cooked Z-up bones into battle Y-up coordinates.
use crate::model_asset::{Batch, Data, Slot};
use crate::prelude::*;
use resonance_events::effect::Blend;
use resonance_game::battle::encounter::{RenderInstances, RenderModel, RenderTrail};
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
    materials::{SurfaceKey, TitleSurface},
};
use anyhow::{Context as ContextExt, Result};
use bevy::{
    camera::{
        RenderTarget,
        visibility::{NoFrustumCulling, RenderLayers},
    },
    ecs::system::SystemParam,
    prelude::*,
    render::render_resource::{TextureFormat, TextureUsages},
};
pub(crate) use effects::resident::ResidentBindings;
pub(crate) use resident_models::ResidentModels;

use effects::ModelStyle;
use resonance_battle::{ActorId, BattleFrame, ModelMaterial, ParticleId, ResourceId};
use resonance_content::{
    animation::{Matrix, Skeleton, pose::Palette},
    battle_profile::WeaponStyle,
    battle_stage::{self, Stage},
    model_preview::PreviewPart,
};
use std::{
    collections::VecDeque,
    sync::{Mutex, atomic::Ordering},
};

pub(super) const LAYER: usize = 26;
// Bound the number of deferred batch spawns per update.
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
fn capture_frame(shared: Res<Warmup>, compiled: Res<crate::native::Compiled>) {
    let mut report = shared.0.lock().unwrap();
    if report.frame_ready && !report.draws.submitted {
        report
            .draws
            .capture_scene(&compiled, gpu::Admission::Live(RenderLayers::layer(LAYER)));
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
        .flat_map(|view| &view.scene)
        .filter(|entity| {
            world
                .get::<RenderLayers>(**entity)
                .is_some_and(|layers| layers.intersects(&layer))
        })
        .map(|entity| (*entity).into())
        .collect();
    let report = world.resource::<Warmup>().0.lock().unwrap();
    (report.draws.completed.load(Ordering::Acquire) && report.draws.submitted)
        .require("battle admitted before GPU completion")?;
    (report.draws.requests.is_empty() && report.draws.pending.is_empty())
        .require("battle admitted with unfinished pipelines or draws")?;
    (expected == report.draws.expected).require_with(|| {
        format!(
            "entry fence omitted visible draws: current={}, captured={}",
            expected.len(),
            report.draws.expected.len()
        )
    })?;
    expected
        .iter()
        .any(|e| {
            world
                .get::<Batch>(e.id())
                .is_some_and(|batch| batch.draws().any(|(draw, _)| draw.skin.is_some()))
        })
        .require("entry check missed playable models")?;
    expected
        .iter()
        .any(|e| world.get::<crate::field_ui::UiCanvas>(e.id()).is_some())
        .require("entry check missed the HUD")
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
    pub models: Res<'w, Assets<crate::model_asset::Model>>,
    model_bindings: Option<Res<'w, ResidentModels>>,
    effect_bindings: Option<Res<'w, ResidentBindings>>,
}

impl Batch {
    /// Pose the draw and palette nodes directly, retaining shear and singular bones.
    /// Static scenery uses the glTF bind pose even if the asset declares bones.
    fn sample_battle(
        &mut self,
        world: Mat4,
        bones: &[Matrix],
        offset: Option<usize>,
    ) -> Result<()> {
        world
            .is_finite()
            .require("invalid battle draw world matrix")?;
        let matrices = &mut self.transforms;
        for &index in &self.data.render {
            let node = &self.data.nodes[index];
            let matrix = match (offset, node.bone) {
                (None, _) => world * node.global,
                (Some(_), None) => world * node.suffix,
                (Some(offset), Some(bone)) => {
                    let bone = bones
                        .get(bone + offset)
                        .map(Mat4::from_cols_array_2d)
                        .context("battle draw bone outside sampled pose")?;
                    bone.is_finite()
                        .require("invalid battle draw bone matrix")?;
                    world * bone * node.suffix
                }
            };
            matrix
                .is_finite()
                .require("invalid battle model transform")?;
            matrices[index] = GlobalTransform::from(bevy::math::Affine3A::from_mat4(matrix));
        }
        Ok(())
    }
}

/// Both fixed instances and particle templates load the same source assets.
type PartSource = crate::model_asset::Part<PreviewPart>;

/// A file is resolved once, regardless of how many actors share this model.
/// Only fully bound geometry crosses into the draw list.
#[derive(Default)]
struct Models {
    fixed: BTreeMap<ResourceId, Model>,
    scenery: BTreeMap<u8, Scenery>,
    pending: VecDeque<(Owner, PartSource)>,
}

enum Owner {
    Scenery(u8),
    Model(ResourceId),
}

struct Scenery {
    animation: resonance_game::battle::stage::Model,
    part: Option<Part>,
}

struct Part {
    spec: Arc<PreviewPart>,
    root: Entity,
    resident_materials: Vec<resident_models::Lease>,
    // Fades have their own UV history. Both passes share the same GPU row.
    body: Vec<[(SurfaceKey, Vec4); 2]>,
}
#[derive(Default)]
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
struct LayerPose {
    bones: Arc<Palette>,
    alpha: u8,
}

#[derive(Clone)]
struct SceneryFrame {
    tick: u64,
    uv: u64,
    tint: stage_color::State,
    layers: BTreeMap<u8, LayerPose>,
}

impl SceneryFrame {
    fn opening(stage: &Stage, models: &Models) -> Result<Self> {
        let mut layers = BTreeMap::new();
        for (&slot, row) in &models.scenery {
            layers.insert(
                slot,
                LayerPose {
                    bones: Arc::new(row.animation.pose(0)?),
                    alpha: u8::MAX,
                },
            );
        }
        Ok(Self {
            tick: 0,
            uv: 0,
            tint: stage_color::State::new(stage.color),
            layers,
        })
    }

    /// The camera and attachment come from the same visit as the animated root.
    fn near(&self, stage: &Stage, frame: &BattleFrame, slot: u8) -> Result<bool> {
        let camera = frame.camera.context("battle scenery has no camera")?;
        let layer = &stage.layers[usize::from(slot)];
        let world = layer_world(stage_world(stage, frame), layer, |bone| {
            self.layers[&0].bones[bone]
        });
        let root = self.layers[&slot]
            .bones
            .first()
            .map_or(Vec3::ZERO, |matrix| Vec3::from_slice(&matrix[3]));
        let point = world.transform_point3(root);
        Ok(scenery_in_foreground(
            Vec2::new(camera.eye[0], camera.eye[2]),
            Vec2::new(camera.focus[0], camera.focus[2]),
            Vec2::new(point.x, point.z),
        ))
    }

    /// A committed visit and a forecast evaluate exactly one camera crossing.
    fn next(&self, stage: &Stage, models: &Models, frame: &BattleFrame) -> Result<Self> {
        let mut next = self.clone();
        next.tint.advance(frame.clock, &frame.cues);
        next.tint.advance_unison(frame.clock, frame.unison.as_ref());
        if frame.clock.paused() {
            return Ok(next);
        }
        next.tick += 1;
        // Hourglass stops arena texture motion independently of clips and fades.
        if frame.hourglass_remaining == 0 {
            next.uv += 1;
        }
        // Slot zero supplies attachments and must be sampled first.
        for (&slot, row) in &models.scenery {
            let layer = &stage.layers[usize::from(slot)];
            if layer.model.animation.is_some() {
                next.layers.get_mut(&slot).unwrap().bones =
                    Arc::new(row.animation.pose(next.tick)?);
            }
            if let Some(minimum) = layer.minimum_alpha {
                let near = next.near(stage, frame, slot)?;
                let alpha = &mut next.layers.get_mut(&slot).unwrap().alpha;
                *alpha = if near {
                    alpha.saturating_sub(stage.fade_step).max(minimum)
                } else {
                    alpha.saturating_add(stage.fade_step)
                };
            }
        }
        Ok(next)
    }
}

pub(super) struct View {
    diagnostics: Diagnostics,
    stage: Stage,
    activation_feedback: crate::field_dissolve::ActivationFeedback,
    scenery: SceneryFrame,
    models: Models,
    accessories: Vec<accessories::State>,
    effects: effects::Effects,
    trails: trails::Trails,
    toon: Handle<Image>,
    sampled: crate::scene::SampledImages,
    warmup: Option<Warmup>,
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
        .any(|part| part.spec.scene.outline_color.is_none())
        .then_some(&body.shadow_bounds))
}

/// Every asynchronous request keeps this admission's files alive, including
/// when defeat, cancellation or a menu change retires the view before decoding.
struct Loader<'a> {
    models: crate::model_asset::Loader<'a>,
    common: Option<Arc<resonance_game::battle::encounter::Common>>,
}

impl<'a> Loader<'a> {
    fn new(
        resident: &crate::loading::Resident,
        server: &'a AssetServer,
        files: Arc<resonance_content::prepared::Files>,
    ) -> Self {
        Self {
            models: crate::model_asset::Loader::new(server, resident.scope(files)),
            common: resident
                .common
                .get()
                .and_then(|assets| assets.battle.clone()),
        }
    }

    fn toon(&self) -> Handle<Image> {
        self.models
            .linear(resonance_content::model_preview::document::TOON_RAMP)
    }

    fn part(&self, part: PreviewPart) -> PartSource {
        self.models.read(part, true)
    }

    fn sprite(&self, page: &resonance_content::battle_effect::EffectImage) -> Handle<Image> {
        let path = self
            .common
            .as_ref()
            .map_or(page.path.as_str(), |battle| battle.sprite_path(page));
        self.models.linear(path)
    }
}

impl View {
    pub(crate) fn stage_color(&self) -> [u8; 4] {
        self.scenery.tint.color()
    }

    pub fn target_anchor(&self, frame: &BattleFrame, actor: ActorId) -> Option<[f32; 3]> {
        let model = frame
            .models
            .iter()
            .find(|model| model.actor == actor && model.visible && actor_visible(frame, actor))?;
        let anchor = self.models.fixed.get(&model.resource)?.target_anchor?;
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
        shadow_bounds(&self.models.fixed, model)
            .ok()??
            .center(Mat4::from_cols_array_2d(&model.world), &model.bones)
    }

    pub fn load(
        graphics: resonance_game::battle::Graphics,
        server: &AssetServer,
        resident: &crate::loading::Resident,
        diagnostics: Diagnostics,
        sampled: crate::scene::SampledImages,
    ) -> Result<Self> {
        let resonance_game::battle::Graphics {
            files,
            stage,
            scenery_models,
            models,
            accessories,
            effects,
            trails,
        } = graphics;
        let loader = Loader::new(resident, server, files.clone());
        let toon = loader.toon();
        let stage_valid = diagnostics
            .attempt("battle stage", stage.validate())?
            .is_some();
        let (mut prepared, particles) = Models::load(models, &loader, &diagnostics)?;
        if stage_valid {
            for (slot, animation) in scenery_models.into_iter().rev() {
                let spec = &stage.layers[usize::from(slot)].model;
                prepared
                    .pending
                    .push_front((Owner::Scenery(slot), loader.part(spec.clone())));
                prepared.scenery.insert(
                    slot,
                    Scenery {
                        animation,
                        part: None,
                    },
                );
            }
        }
        let mut effects = effects::Effects::load(
            effects,
            accessories
                .iter()
                .find(|wing| wing.sparkle_texture().is_some()),
            &loader,
            diagnostics.clone(),
        )?;
        effects.models = particles;
        Ok(Self {
            scenery: SceneryFrame::opening(&stage, &prepared)?,
            activation_feedback: Default::default(),
            stage,
            models: prepared,
            accessories: accessories
                .into_iter()
                .map(accessories::State::new)
                .collect(),
            effects,
            trails: trails::Trails::load(trails, &files, &loader, diagnostics.clone())?,
            diagnostics,
            toon,
            sampled,
            warmup: None,
            sampling: Default::default(),
        })
    }
}

impl Models {
    /// Playable actors use the same material, skeleton and instance checks in
    /// menu portraits as they do in a live encounter.
    fn load(
        models: Vec<RenderModel>,
        loader: &Loader,
        diagnostics: &Diagnostics,
    ) -> Result<(Self, model_particles::Pool)> {
        let mut prepared = Self::default();
        let mut particles = model_particles::Pool::default();
        for model in models {
            let resource = model.resource;
            let result = (|| -> Result<()> {
                model.skeleton.validate()?;
                (model.texture_channels.len() <= 4
                    && model.texture_channels.iter().all(|c| c.frames > 0))
                .require("invalid battle texture channels")?;
                (!matches!(model.instances, RenderInstances::Fixed(0)) && !model.parts.is_empty())
                    .require_with(|| format!("empty battle model {}", model.resource))?;
                let bones = model.skeleton.bones.len();
                (!prepared.fixed.contains_key(&resource) && !particles.contains(resource))
                    .require_with(|| format!("duplicate battle render resource {resource}"))?;
                let fixed = matches!(model.instances, RenderInstances::Fixed(_));
                let load = |part: PreviewPart| -> Result<Option<PartSource>> {
                    let valid = PartSource::validate(&part, fixed.then_some(bones));
                    let name = format!("battle model part {}", part.scene.mesh);
                    Ok(diagnostics
                        .attempt(&name, valid)?
                        .map(|_| loader.part(part)))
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
                prepared
                    .pending
                    .extend(parts.into_iter().map(|p| (Owner::Model(resource), p)));
                let instances = (0..count).map(|_| Instance::default()).collect();
                prepared.fixed.insert(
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

impl Models {
    fn parts(&self) -> impl Iterator<Item = &Part> {
        let actors = self
            .fixed
            .values()
            .flat_map(|m| &m.instances)
            .flat_map(|i| &i.parts);
        self.scenery
            .values()
            .filter_map(|s| s.part.as_ref())
            .chain(actors)
    }
    fn release(&self, commands: &mut Commands, surfaces: &mut Assets<TitleSurface>) {
        for part in self.parts() {
            for lease in &part.resident_materials {
                lease.reset(surfaces);
            }
            commands.entity(part.root).try_despawn();
        }
    }
}

impl View {
    fn images_mut(&mut self) -> impl Iterator<Item = &mut Handle<Image>> {
        std::iter::once(&mut self.toon)
            .chain(
                self.models
                    .pending
                    .iter_mut()
                    .flat_map(|(_, source)| source.textures.iter_mut().flatten()),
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
    ) -> Result<bool> {
        profile_span!("battle view preparation");
        if self.warmup.is_none() {
            *warmup.0.lock().unwrap() = Report {
                diagnostics: Some(self.diagnostics.clone()),
                ..default()
            };
            self.warmup = Some(warmup.clone());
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
        .prepare(&mut self.models)?;
        if !ready {
            return Ok(false);
        }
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

        // Only arm once the first live frame supplies the visible batches.
        warmup.0.lock().unwrap().draws.armed = false;
        Ok(true)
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
        Ok(self.report()?.draws.completed.load(Ordering::Acquire))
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
        if let Some(next) = self.diagnostics.attempt(
            "battle rendering",
            self.scenery.next(&self.stage, &self.models, frame),
        )? {
            self.scenery = next;
        }
        for state in &mut self.accessories {
            self.diagnostics
                .attempt("battle rendering", state.advance(frame))?;
        }
        self.trails.advance(frame, paused)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply(
        &mut self,
        camera_entity: Entity,
        enhanced: bool,
        frame: &BattleFrame,
        sampling_input: interpolation::Input<'_>,
        commands: &mut Commands,
        batches: &mut Query<&mut Batch>,
        camera_poses: &mut Query<(&mut Transform, &mut GlobalTransform, &mut Projection)>,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<()> {
        self.check()?;
        let camera = frame
            .camera
            .context("battle frame has no prepared camera")?;
        let camera_pose = crate::battle::camera_transform(camera);
        crate::field_dissolve::battle(
            commands,
            camera_entity,
            frame,
            sampling_input.next,
            sampling_input.alpha,
            &self.activation_feedback,
        );
        let (mut local, mut global, mut projection) = camera_poses.get_mut(camera_entity)?;
        *local = camera_pose;
        *global = camera_pose.into();
        let lens = frame.vertical_fov_degrees();
        (lens.is_finite() && lens > 0. && lens < 180.).require("invalid battle lens")?;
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
        let mut target = DrawTarget::Scene;
        for (slot, row) in &mut self.models.scenery {
            let Some(part) = &mut row.part else { continue };
            let result = (|| -> Result<()> {
                let layer = &self.stage.layers[usize::from(*slot)];
                let scenery = &sampling.scenery[slot];
                let world = layer_world(stage_world, layer, |bone| sampling.scenery[&0].pose[bone]);
                let color = scenery.color(sampling_input.alpha);
                let texture = TextureFrame::Scenery {
                    animations: &layer.texture_animations,
                    tick: self.scenery.uv,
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
                    batches,
                    surfaces,
                )
            })();
            if let Err(error) = result {
                self.diagnostics.report(
                    &format!("battle scenery draw {}", part.spec.scene.mesh),
                    error,
                )?;
                part.visible(commands, false);
            }
        }
        let mut draw = ModelDraw {
            models: &mut self.models.fixed,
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
            batches,
            surfaces,
        )?;
        let lights = self.effects.apply(
            effects::View::Battle {
                frame,
                camera: Mat3::from_quat(camera_pose.rotation),
                trails: Some((&self.trails, &sampling_input)),
                enhanced,
            },
            &self.models.fixed,
            &frame.particles,
            sampling.sparkles(),
            self.stage.light_position,
            order,
            commands,
            batches,
            surfaces,
        )?;
        if enhanced {
            commands.entity(camera_entity).insert(lights);
        }
        self.sampling = sampling;
        Ok(())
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
    Scene,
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
        batches: &mut Query<&mut Batch>,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<()> {
        let placement = match &self.target {
            DrawTarget::Scene => None,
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
                resonance_game::battle::appearance::outline(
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
                (bones.len() == model.bone_count)
                    .require("battle draw pose differs from prepared skeleton")?;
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
                for part in &mut instance.parts {
                    let result = part.draw(
                        world,
                        bones,
                        shown,
                        appearance,
                        &model.texture_channels,
                        (order, pass),
                        |bone| {
                            model.suppressed_nodes.contains(&usize::from(bone))
                                || bones.is_hidden(bone)
                        },
                        &mut self.target,
                        commands,
                        batches,
                        surfaces,
                    );
                    if let Err(error) = result {
                        diagnostics.report(
                            &format!("battle model part draw {}", part.spec.scene.mesh),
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

    pub fn despawn(self, commands: &mut Commands, surfaces: &mut Assets<TitleSurface>) {
        // The retained field/title may specialize again as soon as it is restored.
        if let Some(warmup) = &self.warmup {
            warmup.0.lock().unwrap().disarm();
        }
        self.models.release(commands, surfaces);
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

impl PartSource {
    fn validate(part: &PreviewPart, bones: Option<usize>) -> Result<()> {
        part.attached_to
            .is_none()
            .require("battle model attachments require a prepared sampled resource")?;
        bones
            .is_none_or(|count| part.scene.bone_names.len() == count)
            .require("battle model skeleton differs from geometry")?;
        part.scene
            .texture_animations
            .iter()
            .try_for_each(|animation| animation.validate())
    }

    /// Compile the cooked draw list before binding either fixed or pooled entities.
    /// Fixed parts can wait for asynchronous scene publication. A particle
    /// template compiles only after all its source assets have completed.
    fn compile(
        &self,
        assets: &mut AssetsForView,
        sampled: &mut crate::scene::SampledImages,
        toon: Option<&Handle<Image>>,
        weapon_style: Option<WeaponStyle>,
        fixed_bones: Option<usize>,
    ) -> Result<Option<(Arc<Data>, Vec<TitleSurface>)>> {
        let spec = &self.spec.scene;
        let Some(plan) = self.bind(&assets.models, &mut assets.images, sampled)? else {
            fixed_bones
                .is_some()
                .require("missing loaded particle model or scene")?;
            return Ok(None);
        };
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
            (layout.bones.len() == spec.bone_names.len())
                .require("particle skeleton differs from declared bones")?;
            (!layout.draws.is_empty() || spec.materials.is_empty())
                .require("particle scene has no declared mesh draws")?;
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
}

impl Part {
    fn new(spec: Arc<PreviewPart>, root: Entity) -> Self {
        Self {
            spec,
            root,
            resident_materials: Vec::new(),
            body: Vec::new(),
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
    fn prepare(mut self, models: &mut Models) -> Result<bool> {
        let mut queued = 0;
        while let Some((owner, source)) = models.pending.front() {
            let (bones, style) = match *owner {
                Owner::Scenery(slot) => {
                    (models.scenery[&slot].animation.skeleton.bones.len(), None)
                }
                Owner::Model(id) => {
                    let model = &models.fixed[&id];
                    (model.bone_count, Some((model.lit, model.weapon_style)))
                }
            };
            let toon = style.filter(|(lit, _)| *lit).map(|_| self.toon);
            let weapon = style.and_then(|(_, weapon)| weapon);
            let result = source.loaded(self.server).and_then(|loaded| {
                if !loaded {
                    return Ok(None);
                }
                source.compile(self.assets, self.sampled, toon, weapon, Some(bones))
            });
            match result {
                Ok(None) => return Ok(false),
                Err(error) => {
                    let Some((diagnostics, _)) = self.battle else {
                        return Err(error);
                    };
                    let kind = if style.is_some() {
                        "model part"
                    } else {
                        "scenery"
                    };
                    diagnostics
                        .report(&format!("battle {kind} {}", source.spec.scene.mesh), error)?;
                }
                Ok(Some((template, recipes))) => {
                    let body = style.is_some() && weapon.is_none();
                    if let Some((_, warmup)) = self.battle {
                        let mut report = warmup.0.lock().unwrap();
                        for draw in &template.draws {
                            let slot = draw.slot.index(recipes.len())?;
                            let base = &recipes[slot];
                            report.draws.battle_model(draw, base);
                            if body {
                                report
                                    .draws
                                    .battle_model(draw, SurfaceKey::from(base).faded());
                            }
                        }
                    }
                    let mut spawn = || {
                        queued += 1;
                        self.bind(&source.spec, &template, &recipes, body)
                    };
                    match *owner {
                        Owner::Scenery(slot) => {
                            models.scenery.get_mut(&slot).unwrap().part = Some(spawn())
                        }
                        Owner::Model(id) => {
                            let model = models.fixed.get_mut(&id).unwrap();
                            for instance in &mut model.instances {
                                instance.parts.push(spawn());
                            }
                        }
                    }
                }
            }
            models.pending.pop_front();
            if self.battle.is_some() && queued >= PREPARATION_ROOTS_PER_UPDATE {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn bind(
        &mut self,
        spec: &Arc<PreviewPart>,
        template: &Arc<Data>,
        recipes: &[TitleSurface],
        body: bool,
    ) -> Part {
        profile_span!("battle model instantiation");
        let root = self
            .commands
            .spawn((
                Transform::default(),
                Visibility::Hidden,
                RenderLayers::layer(self.layer),
                NoFrustumCulling,
            ))
            .id();
        let mut part = Part::new(spec.clone(), root);
        let slots = part.prepare_materials(
            recipes,
            body,
            &mut self.assets.surfaces,
            self.assets.model_bindings.as_deref(),
        );
        self.commands
            .entity(root)
            .insert(Batch::sampled(template.clone(), slots));
        part
    }
}

impl Part {
    /// All fixed geometry shares the same pose, visibility, material and ordering pass.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        world: Mat4,
        bones: &[Matrix],
        visible: bool,
        appearance: Appearance,
        channels: &[resonance_content::AtlasChannel],
        (layer, pass): (Layer, usize),
        hidden: impl Fn(u16) -> bool,
        target: &mut DrawTarget,
        commands: &mut Commands,
        batches: &mut Query<&mut Batch>,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<()> {
        self.visible(commands, visible);
        let mut batch = batches.get_mut(self.root)?;
        let animated = !bones.is_empty();
        batch.sample_battle(world, bones, animated.then_some(0))?;
        self.paint(&batch.slots, appearance, channels, surfaces)?;
        for (slot, material) in batch.slots.iter_mut().zip(&self.spec.scene.materials) {
            slot.order = DrawOrder(layer, pass, material.draw_order);
        }
        batch.set_visibility(|data, draw| {
            !animated
                || !data.nodes[draw.node]
                    .bone
                    .is_some_and(|bone| hidden(bone as u16))
        });
        if visible
            && let DrawTarget::Portrait(_, roots) = target
            && batch.visible.contains(&true)
        {
            roots.push(self.root);
        }
        Ok(())
    }

    /// Write changed uniforms once, including texture animation and stage fog.
    fn paint(
        &mut self,
        slots: &[Slot],
        appearance: Appearance,
        channels: &[resonance_content::AtlasChannel],
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<()> {
        (appearance.depth_write || self.body.len() == slots.len())
            .require("battle material variant was not prepared")?;
        let fog = appearance.fog();
        let red = appearance.material == ModelMaterial::RedChannel
            && self.spec.scene.outline_color.is_none();
        for (index, slot) in slots.iter().enumerate() {
            let mut surface = surfaces
                .get_mut(&slot.material)
                .context("prepared battle material is missing")?;
            let base = if surface.constant_color {
                outline(&self.spec)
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
            let pass = self
                .body
                .get_mut(index)
                .map(|p| &mut p[usize::from(appearance.depth_write)]);
            let previous = pass.as_deref().map_or(surface.uv_offsets, |(_, uv)| *uv);
            let uv = appearance
                .texture
                .offsets(&self.spec, index, channels, previous);
            let (fog_range, fog_color) = fog.unwrap_or((surface.fog_range, surface.fog_color));
            crate::materials::update_surface!(
                surface,
                red_channel:red, ambient_scale:ambient, tint:tint, field_light:field_light,
                local_receiver: matches!(appearance.texture, TextureFrame::Scenery { .. }),
                uv_offsets:uv, fog_range:fog_range, fog_color:fog_color,
            );
            if let Some((key, previous)) = pass {
                *previous = uv;
                key.apply(surface);
            }
        }
        Ok(())
    }

    fn prepare_materials(
        &mut self,
        recipes: &[TitleSurface],
        body: bool,
        surfaces: &mut Assets<TitleSurface>,
        resident: Option<&ResidentModels>,
    ) -> Vec<Slot> {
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
        recipes
            .iter()
            .map(|surface| {
                if body {
                    let key = SurfaceKey::from(surface);
                    self.body
                        .push([key.faded(), key].map(|key| (key, surface.uv_offsets)));
                }
                Slot::new(add(surface.clone()))
            })
            .collect()
    }

    fn visible(&self, commands: &mut Commands, visible: bool) {
        commands.entity(self.root).insert_if_neq(if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Reject malformed mesh bindings before they reach pipeline creation, where no
/// pipeline ID would exist for the submitted-draw fence.
fn validate_draw_mesh(mesh: &Mesh, surface: &TitleSurface, skinned: bool) -> Result<()> {
    (mesh.contains_attribute(Mesh::ATTRIBUTE_POSITION) && mesh.count_vertices() > 0)
        .require("battle mesh has no vertex positions")?;
    if surface.color.is_some() && !surface.constant_color {
        crate::materials::has_uv(mesh, 0).require("textured battle mesh has no primary UVs")?;
    }
    if surface.multiply.is_some() && !surface.constant_color {
        crate::materials::has_uv(mesh, 1).require("battle mesh has no secondary UVs")?;
    }
    if skinned {
        (mesh.contains_attribute(Mesh::ATTRIBUTE_JOINT_INDEX)
            && mesh.contains_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT))
        .require("battle mesh has no skin binding")?;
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
    // Scene-sampling particles read depth in their fragment shader.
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

pub(super) fn spawn_camera(commands: &mut Commands, target: RenderTarget) -> Entity {
    commands
        .spawn((
            scene_camera(),
            Msaa::Off,
            Camera {
                order: -4,
                ..default()
            },
            target,
            RenderLayers::layer(LAYER),
            battle_projection(),
            Transform::from_xyz(0., 300., 2000.).looking_at(Vec3::ZERO, Vec3::Y),
        ))
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{self, TestApp};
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
        Ok(Part::new(spec.into(), Entity::PLACEHOLDER))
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
        Arc::make_mut(&mut part.spec).scene.outline_color = Some([0, 0, 0, 127]);
        let slots = [Slot::new(handle.clone()), Slot::new(textured.clone())];
        let body = [192, 64, 64, 173];
        let color = [128, 0, 0, 86];
        let paint = |part: &mut Part, surfaces: &mut Assets<_>, outline, light| {
            let mut appearance = Appearance::new(body, ModelMaterial::Normal);
            appearance.outline = Some(outline);
            appearance.light = light;
            part.paint(&slots, appearance, &[], surfaces)
        };
        let light = Some([123., 456., 789.]);
        paint(&mut part, &mut surfaces, color, light)?;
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
        paint(&mut part, &mut surfaces, weapon_color, light)?;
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
        Arc::make_mut(&mut part.spec).scene.outline_color = None;
        surfaces.get_mut(&handle).unwrap().constant_color = false;
        paint(&mut part, &mut surfaces, color, None)?;
        assert_eq!(surfaces.get(&handle).unwrap().tint, primary);
        Ok(())
    }

    #[test]
    fn battle_and_hud_project_the_recorded_actor_centers() {
        // Raw GameCube camera rows and centers from the pinned duration traces.
        // The reference never reconstructs a lens or orientation from the pose.
        #[derive(serde::Deserialize)]
        struct Shot {
            trace: String,
            eye: [f32; 3],
            target: [f32; 3],
            view: [[f32; 4]; 3],
            centers: Vec<[f32; 3]>,
        }
        let (projection, shots): ([f32; 16], Vec<Shot>) =
            serde_json::from_str(include_str!("battle_view/fixtures/recorded-views.json")).unwrap();
        let reference = Mat4::from_cols_array(&projection).transpose();
        let mut lens = battle_projection();
        lens.update(640., 448.);
        let mut counts = [0; 2];
        for shot in shots {
            let pose = resonance_battle::CameraPose {
                eye: shot.eye,
                focus: shot.target,
                pitch: 0.,
                yaw: 0.,
                radius: 0.,
            };
            let frame = BattleFrame {
                camera: Some(pose),
                ..default()
            };
            let hud = crate::battle::ScreenProjection::new(&frame).unwrap();
            let view = crate::battle::camera_transform(pose).to_matrix().inverse();
            for center in shot.centers {
                let world = Vec3::from_array(center).extend(1.);
                let eye = shot.view.map(|row| Vec4::from_array(row).dot(world));
                let recorded = reference * Vec3::from_array(eye).extend(1.);
                let actual = lens.get_clip_from_view() * (view * world);
                let point = hud.point(center);
                // GX has negative depth. Keep off-screen anchors for positional audio.
                let visible = (0. ..=recorded.w).contains(&-recorded.z);
                counts[visible as usize] += 1;
                let trace = &shot.trace;
                assert_eq!(
                    (0. ..=actual.w).contains(&actual.z),
                    visible,
                    "{trace} {center:?}"
                );
                assert_eq!(point.is_some(), visible, "{trace} {center:?}");
                if let Some([x, y]) = point {
                    let pixels =
                        |p: Vec4| Vec2::new(320. * (1. + p.x / p.w), 224. * (1. - p.y / p.w));
                    let expected = pixels(recorded);
                    // The renderer aligns to the GX sample point. The HUD uses 480 display rows.
                    let raster = pixels(actual) + Vec2::splat(1. / 12.);
                    let overlay = Vec2::new(x, y * 448. / 480.);
                    assert!(
                        (actual.z / actual.w + recorded.z / recorded.w).abs() < 1e-6,
                        "{trace} depth"
                    );
                    for got in [raster, overlay] {
                        assert!(
                            got.abs_diff_eq(expected, 0.003),
                            "{trace} {center:?} {got} vs {expected}"
                        );
                    }
                }
            }
        }
        assert_eq!(counts, [11, 131]);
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
        let target = app.add_asset(Image::new_target_texture(
            640,
            448,
            TextureFormat::Bgra8Unorm,
            None,
        ));
        // The display texture predates both battle cameras.
        app.update();
        let image = RenderTarget::Image(target.clone().into());
        let scene = spawn_camera(&mut app.world_mut().commands(), image.clone());
        let hud = app.spawn_node((
            crate::display::layer_camera(image, LAYER, -3, true, ClearColorConfig::None),
            crate::Resolution::default().ui_projection(),
            crate::camera::overlay_alignment(),
        ));
        app.update();
        for (entity, mut expected, order) in [
            (scene, battle_projection(), -4),
            (hud, crate::Resolution::default().ui_projection(), -3),
        ] {
            let camera = app.component::<Camera>(entity);
            assert!(camera.is_active);
            assert_eq!(camera.order, order);
            assert_eq!(
                matches!(camera.clear_color, ClearColorConfig::None),
                entity == hud
            );
            assert_eq!(camera.physical_target_size(), Some(UVec2::new(640, 448)));
            assert_eq!(camera.physical_viewport_size(), Some(UVec2::new(640, 448)));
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
        let mut data = Data::fixture([0, 0]);
        data.nodes[0].bone = Some(0);
        data.nodes[1].bone = Some(1);
        data.nodes[1].suffix = Mat4::from_translation(Vec3::Y);
        let mut batch = Batch::fixture(Arc::new(data), &[Handle::<TitleSurface>::default()]);
        batch.sample_battle(placement, &bones, Some(0)).unwrap();
        let drawn = batch.transforms[1].to_matrix();
        observe!(
            batch.transforms[0].translation() => Vec3::new(10.,20.,30.),
            drawn.transform_point3(Vec3::ZERO) => Vec3::new(13.5, 25., 35.),
            drawn.transform_vector3(Vec3::Y) => Vec3::new(0.5, 1., 0.),
        );
        // Ordinary propagation cannot overwrite the sampled skin matrices.
        let mut app = App::new();
        app.add_plugins(TransformPlugin);
        let root = app.spawn_node((Transform::default(), batch));
        app.update();
        let pose = &app.component::<Batch>(root).transforms;
        observe!(
            pose[1].to_matrix() => drawn,
            pose[0].translation() => Vec3::new(10.,20.,30.),
        );
    }

    #[test]
    fn fading_and_petrification_preserve_body_textures_and_weapon_blending() -> Result<()> {
        let mut surfaces = Assets::<TitleSurface>::default();
        let part =
            |surfaces: &mut Assets<_>, outline: bool, weapon: bool| -> Result<(Part, Vec<Slot>)> {
                let binding = |texture| serde_json::json!({"texture":texture});
                let mut part = test_part(serde_json::json!([{
                    "draw_order":0, "blend":true,"vertex_color":!outline,
                    "color": (!outline).then(|| binding(0)),
                    "multiply": (!outline).then(|| binding(1)),
                    "cull": if outline {"front"}else{"back"}
                }]))?;
                let spec = Arc::make_mut(&mut part.spec);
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
                let slots = part.prepare_materials(&[surface], !weapon, surfaces, None);
                Ok((part, slots))
            };
        let (mut body, body_slots) = part(&mut surfaces, false, false)?;
        let (mut outline, outline_slots) = part(&mut surfaces, true, false)?;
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
            body.paint(&body_slots, appearance, &channels, &mut surfaces)?;
            let surface = surfaces.get(&body_slots[0].material).unwrap();
            let case = format!("material {material:?} alpha={alpha} depth={depth}");
            observe!(case;
                surface.depth_write => depth;
                surface.depth_equal => !depth;
                surface.red_channel => material==ModelMaterial::RedChannel;
                surface.ambient_scale => Vec3::new(3.,2.,2.);
                surface.tint => Vec4::new(1.,1.,1.,f32::from(alpha)/255.);
                surface.field_light => Vec4::new(150.,300.,200.,192.);
                surface.uv_offsets => Vec4::new(0.125,0.75,0.375,0.875);
                surface.blend => Some(Blend::Alpha);
            );
            outline.paint(
                &outline_slots,
                Appearance {
                    outline: Some([0, 0, 0, 38]),
                    texture: TextureFrame::Offset(None),
                    ..appearance
                },
                &[],
                &mut surfaces,
            )?;
            let surface = surfaces.get(&outline_slots[0].material).unwrap();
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
            2,
            "fading and petrification retain one material per part"
        );
        // Wing scrolling changes only the selected texture stage.
        let mut offsets = |part: &mut Part, depth_write, texture, channels: &[_]| -> Result<Vec4> {
            let appearance = Appearance {
                light,
                depth_write,
                texture,
                ..Appearance::new([192, 128, 128, 248], ModelMaterial::Normal)
            };
            part.paint(&body_slots, appearance, channels, &mut surfaces)?;
            Ok(surfaces.get(&body_slots[0].material).unwrap().uv_offsets)
        };
        let wing = TextureFrame::Offset(Some((0, [0.5, 0.])));
        assert_eq!(
            offsets(&mut body, false, wing, &[])?,
            Vec4::new(0.625, 0.25, 0.375, 0.5)
        );
        // A missing wing update retains the offsets of the selected pass.
        assert_eq!(
            offsets(&mut body, true, TextureFrame::Offset(None), &[])?,
            Vec4::new(0.125, 0.75, 0.375, 0.875)
        );
        // Texture animation composes with expression layers and base offsets.
        Arc::make_mut(&mut body.spec).scene.texture_animations =
            [(0, [0.125, 0.25]), (1, [0.25, 0.5])]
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
            offsets(&mut body, false, expression(1), &channels)?,
            Vec4::new(0.25, 1., 0.625, 1.375)
        );

        let (mut weapon, weapon_slots) = part(&mut surfaces, false, true)?;
        weapon.paint(
            &weapon_slots,
            Appearance::new([64, 64, 64, 101], ModelMaterial::RedChannel),
            &[],
            &mut surfaces,
        )?;
        let surface = surfaces.get(&weapon_slots[0].material).unwrap();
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
