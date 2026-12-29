//! Field scene instances: shared cooked assets, independent actor state.
use crate::native::{DistanceFog, MeshMaterial3d};
#[path = "field_backdrop.rs"]
mod backdrop;
#[cfg(test)]
mod interpolation_tests;
#[path = "field_lighting.rs"]
mod lighting;
#[path = "field_panorama.rs"]
mod panorama;
pub(crate) mod prediction;
#[path = "field_shadow.rs"]
mod shadows;
pub(crate) use shadows::Shared as SharedShadows;
#[path = "field_water.rs"]
pub(crate) mod water;
use super::{
    camera::TitleProjection,
    draw_order::{ActorPhase, DrawOrder, Layer},
    field_audit::{self as audit, Applied, Request},
    materials::{TitleOutput, TitleSurface},
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::{
    camera::{RenderTarget, visibility::RenderLayers},
    render::{
        render_resource::TextureUsages,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    window::ExitCondition,
};
use bevy::{
    ecs::system::SystemParam,
    image::{
        CompressedImageFormatSupport, CompressedImageFormats, ImageLoaderSettings, ImageSampler,
    },
    prelude::*,
};
pub(super) use prediction::Prediction;
use resonance_content::field::{DrawStage, FieldAssets, MODEL_DRAW_SPAN, SCENERY_RESOURCE_BASE};
use resonance_events::effect::Blend;
use resonance_events::input::{Button, Buttons};
use resonance_events::{Face, effect::LightPosition};
use resonance_game::field::{FieldInput, FieldSession};
pub use sequence::{CaptureMoment, FieldControls, FieldScene, FieldSequence};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::Instant,
};
#[cfg(test)]
mod retirement_tests;
#[path = "field_sequence.rs"]
mod sequence;
#[derive(Resource)]
pub(super) struct Session(pub FieldSession);

#[derive(Resource)]
pub(super) struct RecoverField;

#[derive(SystemParam)]
pub(super) struct Failures<'w, 's> {
    diagnostics: Option<Res<'w, super::diagnostics::Diagnostics>>,
    exit: crate::diagnostics::Fatal<'w>,
    commands: Commands<'w, 's>,
}
impl Failures<'_, '_> {
    pub(super) fn skip(&mut self, scope: &str, error: anyhow::Error) -> bool {
        super::diagnostics::remember_failure(scope, &format_args!("{error:#}"));
        let error = if let Some(diagnostics) = &self.diagnostics {
            match diagnostics.0.report(scope, error) {
                Ok(()) => return true,
                Err(error) => error,
            }
        } else {
            error
        };
        self.exit.fail(scope, error);
        false
    }

    pub(super) fn menu_page(&mut self, field: &mut FieldSession, error: anyhow::Error) -> bool {
        if !self.skip("field menu rendering", error) {
            return false;
        }
        if let Some(menu) = &mut field.menu {
            menu.recover_render_failure();
        } else if let Some(shop) = &mut field.shop {
            shop.closed = true;
        } else if let Some(crafting) = &mut field.crafting {
            crafting.closed = true;
        } else if field.casino.is_some()
            && let Err(error) = field.close_casino()
        {
            self.fatal("closing casino", error);
            return false;
        }
        true
    }

    pub(super) fn fatal(&mut self, scope: &str, error: anyhow::Error) {
        if self.skip(scope, error) {
            self.commands.insert_resource(RecoverField);
        }
    }
}

fn recover(world: &mut World) {
    if world.remove_resource::<RecoverField>().is_none() {
        return;
    }
    if let Err(error) = super::game_over::return_to_title(world) {
        let diagnostics = world.resource::<super::diagnostics::Diagnostics>();
        if let Err(error) = diagnostics.0.report("field recovery", error) {
            crate::diagnostics::fatal(world, "field recovery", error);
        }
    }
}

fn has_session(state: State, recovery: Option<Res<RecoverField>>) -> bool {
    recovery.is_none()
        && (state.live.as_ref().is_some_and(|s| s.is_field()) || state.checkpoint.is_some())
}
#[derive(SystemParam)]
pub(super) struct State<'w> {
    pub(super) checkpoint: Option<Res<'w, Session>>,
    pub(super) live: Option<Res<'w, super::new_game::Session>>,
}
impl State<'_> {
    pub(super) fn get(&self) -> &FieldSession {
        if let Some(session) = &self.checkpoint {
            return &session.0;
        }
        self.live
            .as_ref()
            .expect("field renderer needs a session")
            .field()
    }
}

pub(super) struct FieldPlugin;
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct FieldPreparation;
impl Plugin for FieldPlugin {
    fn build(&self, app: &mut App) {
        prediction::install(app);
        app.add_plugins(FieldRendering)
            .init_resource::<Controls>()
            .add_systems(
                Update,
                super::field_ui::subtitles
                    .after(super::movie::update)
                    .after(load_live)
                    .run_if(super::battle::field_presenting),
            )
            .add_systems(
                PreUpdate,
                gather_controls
                    .after(bevy::input::InputSystems)
                    .run_if(not(resource_exists::<super::saves::ScenarioInput>)),
            )
            .add_systems(
                FixedPreUpdate,
                gather_controls
                    .after(bevy::input::InputSystems)
                    .run_if(resource_exists::<super::saves::ScenarioInput>),
            )
            .add_systems(
                FixedUpdate,
                (advance_live, recover)
                    .chain()
                    .before(super::new_game::advance)
                    .run_if(not(resource_exists::<super::language::Pending>))
                    .run_if(super::battle::field_running),
            )
            .add_systems(
                Update,
                super::field_rumble::update.after(super::new_game::transition),
            )
            .add_systems(
                Update,
                (
                    (
                        retire_live,
                        load_live,
                        load_costumes,
                        super::field_resources::update,
                        recover,
                    )
                        .chain()
                        .run_if(super::battle::field_running),
                    scene_systems()
                        .run_if(resource_exists::<Art>)
                        .run_if(has_session)
                        .run_if(super::battle::field_presenting),
                )
                    .chain()
                    .after(super::new_game::movie_handoff)
                    .after(super::new_game::transition)
                    .in_set(FieldPreparation)
                    .after(super::layout),
            )
            .add_systems(Last, recover);
    }
}

/// Shared by live fields and oracle captures; mesh publication must follow pose updates.
struct FieldRendering;
impl Plugin for FieldRendering {
    fn build(&self, app: &mut App) {
        app.init_resource::<super::field_weapons::EquipmentCache>();
        super::field_ui::install(app);
        super::materials::install(app);
        super::sparse_animation::affine::install(app);
        super::field_refraction::install(app);
        super::menu_backdrop::install(app);
        super::model_preview::install(app);
        super::menu_scene::install(app);
        water::install(app);
        app.init_resource::<super::display::Display>()
            .init_resource::<Prediction>()
            .init_resource::<Applied>()
            .add_systems(
                PostUpdate,
                (super::field_model_particles::sync, camera, panorama::render)
                    .chain()
                    .after(super::field_animation::sample)
                    .before(super::field_animation::face_camera)
                    // The loading cover and scene fades scale the brightness
                    // this publishes.
                    .before(super::loading::black_hold)
                    .run_if(field_art_ready)
                    .run_if(has_session)
                    .run_if(super::battle::field_presenting),
            )
            .add_systems(
                PostUpdate,
                // Scene children arrive after Update. Bind their materials and
                // skeletons before the first rendered pose, including actors
                // replaced by a script in the same simulation tick.
                (
                    pose,
                    super::field_animation::bind,
                    super::secondary_motion::bind,
                )
                    .chain()
                    .before(super::field_animation::sample)
                    .run_if(field_art_ready)
                    .run_if(has_session)
                    .run_if(super::battle::field_presenting),
            )
            .add_systems(
                PostUpdate,
                sample_poses()
                    .before(super::field_animation::face_camera)
                    .run_if(field_art_ready)
                    .run_if(has_session)
                    .run_if(super::battle::field_presenting),
            )
            .add_systems(
                PostUpdate,
                (
                    super::field_animation::face_camera,
                    super::field_pose::bones,
                    super::secondary_motion::apply,
                    (
                        super::field_animation::prepare_prediction,
                        super::field_weapons::render,
                        super::field_weapons::physics_endpoints(),
                        super::field_animation::present::<false>,
                        super::field_pose::attachments,
                        super::field_weapons::present(),
                    )
                        .chain(),
                    super::field_weapons::strings,
                    super::field_weapons::publish,
                    super::field_pose::finish_models,
                    shadows::pose,
                    super::field_effects::render,
                    fog,
                    water::render,
                    actor_layers,
                    ui,
                )
                    .chain()
                    .after(super::field_animation::sample)
                    // Publish rewritten effect/shadow meshes before render
                    // extraction sees their newly visible entities.
                    .before(bevy::asset::AssetEventSystems)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .run_if(field_art_ready)
                    .run_if(has_session)
                    .run_if(super::battle::field_presenting),
            )
            .add_systems(
                PostUpdate,
                audit::check
                    .after(bevy::transform::TransformSystems::Propagate)
                    .run_if(resource_exists::<Art>)
                    .run_if(has_session)
                    .run_if(super::battle::field_presenting),
            );
    }
}

// Keep the previous pose while the replacement loads. Once CPU artwork is
// ready, pose the new instances behind the retained output for GPU admission.
fn field_art_ready(art: Option<Res<Art>>) -> bool {
    art.is_some_and(|art| art.ready)
}

fn sample_poses() -> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::ScheduleSystem> {
    (
        // Battle return can remove actors after Update's scene preparation.
        // Reconcile render entities before any resumed pose evaluation.
        retire_instances.run_if(resource_exists::<Art>),
        shadows::sync.run_if(resource_exists::<Art>),
        super::field_animation::sample.run_if(resource_exists::<Art>),
    )
        .chain()
}

fn scene_systems() -> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::ScheduleSystem> {
    (
        prediction::update,
        super::field_weapons::prepare,
        prepare,
        audit::begin,
        (
            instances,
            super::field_weapons::instances,
            super::field_model_particles::spawn,
        )
            .chain()
            .run_if(field_art_ready),
    )
        .chain()
}

#[derive(Resource, Default)]
pub(super) struct Controls {
    input: FieldInput,
}
impl Controls {
    pub(super) fn current(&self) -> FieldInput {
        self.input
    }

    pub(super) fn clear_actions(&mut self) {
        self.input.pressed_buttons = Buttons::default();
        self.input.scroll_pressed = [false; 2];
        self.input.position_pressed = [false; 2];
    }

    /// Keep a tap while the renderer catches up with a selection change
    /// (e.g. loading a preview), but never queue it through a busy operation.
    pub(super) fn wait_for_menu(&mut self, menu: Option<&resonance_game::menu::Menu>) {
        if menu.is_none_or(|menu| !menu.settled()) {
            self.clear_actions();
        }
    }

    pub(super) fn consume(&mut self) -> FieldInput {
        let input = self.input;
        self.clear_actions();
        input
    }
}
type Graphics = (Art, super::field_effects::Artwork);
/// A live field package keeps its GPU resources while another scene is shown.
/// Art points back weakly; retiring either side cannot form an ownership cycle.
pub(super) type CachedGraphics = Arc<Mutex<Option<Graphics>>>;
#[derive(Resource)]
pub(super) struct Art {
    cache: Weak<Mutex<Option<Graphics>>>,
    cacheable: bool,
    pub(super) map: resonance_content::field::document::Key,
    pub(super) models: BTreeMap<u32, Vec<Part>>,
    pub(super) failed_models: BTreeSet<u32>,
    pub(super) environment: resonance_content::field::FieldEnvironment,
    texture_animations: Vec<resonance_content::field::FieldTextureAnimation>,
    instances: BTreeMap<i32, Vec<Entity>>,
    pub(super) ready: bool,
    pub(super) gpu: Option<u32>,
    pub(super) model_revision: Arc<()>,
    pub(super) retaining_output: bool,
    pub(super) loads: super::loading::LoadTasks,
    pub(super) loading_since: Instant,
    shadows: shadows::Artwork,
    pub(super) toon_ramp: Handle<Image>,
    pub(super) unlit: bool,
    disabled_shadows: bool,
    pub(super) panorama: Option<panorama::Artwork>,
    water: Option<water::Artwork>,
}
/// Render policy applies to all geometry owned by an actor, regardless of its source.
pub(super) fn actor_layers(
    mut commands: Commands,
    art: Res<Art>,
    state: State,
    geometry: Query<(Entity, &ActorGeometry, Option<&RenderLayers>)>,
) {
    let Some(water) = &art.water else { return };
    for (entity, actor, current) in &geometry {
        let desired = if water.spec.reflection_only_actors.contains(&actor.0) {
            RenderLayers::layer(water::REFLECTION_LAYER)
        } else if water.reflects(actor.0, state.get().events.world.controlled_actor) {
            RenderLayers::from_layers(&[0, water::REFLECTION_LAYER])
        } else {
            RenderLayers::layer(0)
        };
        if current != Some(&desired) {
            commands.entity(entity).insert(desired);
        }
    }
}

pub(super) use super::model_asset::Part;

/// Ownership shared by original meshes, replacements and procedural geometry.
#[derive(Component, Clone, Copy)]
pub(super) struct ActorGeometry(pub i32);

#[derive(Component)]
pub(super) struct ActorPart {
    pub(super) actor: i32,
    instance: u64,
    pub(super) resource: u32,
    pub(super) part: usize,
    pub(super) pass: u8,
    pub(super) materials: Vec<Handle<TitleSurface>>,
    pub(super) winding: super::field_pose::Winding,
    pub(super) prepared: bool,
    pub(super) disabled: bool,
    /// Model node index and live entity for each successfully bound draw.
    pub(super) geometry: Vec<(usize, Entity)>,
    pub(super) active_clip: Option<usize>,
    shadow_anchor: Option<Entity>,
}
impl ActorPart {
    pub(super) fn new(
        actor: i32,
        source: &resonance_events::Actor,
        part: usize,
        pass: u8,
        materials: Vec<Handle<TitleSurface>>,
    ) -> Self {
        Self {
            actor,
            instance: source.instance,
            resource: source
                .model_resource()
                .expect("actor part has a selected model"),
            part,
            pass,
            materials,
            winding: Default::default(),
            prepared: false,
            disabled: false,
            geometry: Vec::new(),
            active_clip: None,
            shadow_anchor: None,
        }
    }

    pub(super) fn current(&self, actor: &resonance_events::Actor) -> bool {
        self.instance == actor.instance && Some(self.resource) == actor.model_resource()
    }

    /// Local clips belong to the bound model, which a costume can replace.
    pub(super) fn clip_index(
        &self,
        animation: &resonance_events::Animation,
        clips: &[resonance_content::SceneClip],
    ) -> Option<usize> {
        clips
            .iter()
            .position(|clip| animation.matches(clip, self.resource))
    }

    pub(super) fn disable(&mut self) {
        self.disabled = true;
        self.prepared = true;
        self.active_clip = None;
    }
}
/// Warmup and live actors must use the same textures and shader features.
pub(super) fn model_surfaces<'a>(
    models: &'a BTreeMap<u32, Vec<Part>>,
    toon_ramp: &'a Handle<Image>,
    unlit: bool,
    resource: u32,
    index: usize,
    save_point: bool,
) -> impl Iterator<Item = TitleSurface> + 'a {
    let part = &models[&resource][index];
    part.materials
        .iter()
        .zip(&part.spec.materials)
        .map(move |(material, spec)| {
            TitleSurface {
                field_fog: true,
                vertex_color: spec.vertex_color,
                alpha_cutoff: spec.alpha_cutoff,
                multiply: material.sampled[1].clone(),
                toon_ramp: (!unlit)
                    .then(|| model_toon_ramp(models, toon_ramp, resource, index, spec, None))
                    .flatten(),
                constant_color: part.spec.outline_color_for(spec).is_some(),
                blend: if save_point {
                    Some(Blend::Additive)
                } else {
                    crate::materials::scene_blend(spec, false)
                },
                depth_write: spec.depth_write,
                // The circle's translucent shell is visible from both sides.
                cull: if save_point {
                    resonance_content::CullFace::None
                } else {
                    spec.cull
                },
                ..TitleSurface::textured(material.sampled[0].clone())
            }
        })
}

pub(super) fn model_toon_ramp(
    models: &BTreeMap<u32, Vec<Part>>,
    toon_ramp: &Handle<Image>,
    resource: u32,
    index: usize,
    material: &resonance_content::SceneMaterial,
    enabled: Option<i32>,
) -> Option<Handle<Image>> {
    (index == 0
        && material.color.is_some()
        && enabled.map_or_else(
            || {
                models[&resource]
                    .iter()
                    .any(|part| part.spec.outline_color.is_some())
            },
            |value| value != 0,
        ))
    .then(|| toon_ramp.clone())
}

impl Art {
    /// Re-entering the same map can capture a different script and set of models.
    pub(super) fn belongs_to(&self, session: &super::new_game::Session) -> bool {
        session.field_key() == Some(&self.map)
            && std::ptr::eq(
                self.cache.as_ptr(),
                Arc::as_ptr(&session.field_package().graphics),
            )
    }

    fn has_actor_instances(&self, world: &resonance_events::GameWorld) -> bool {
        world.field_model_actors().all(|(id, actor)| {
            actor
                .model_resource()
                .is_none_or(|resource| !self.models.contains_key(&resource))
                || self.instances.contains_key(id)
        })
    }

    /// Script replacements belong to this live entry, not the captured package.
    pub(super) fn invalidate(&mut self) {
        self.cacheable = false;
    }
    pub(super) fn begin_model_load(&mut self, resident: &super::loading::Resident) {
        // Only a running field has already published a frame for this scene.
        self.retaining_output |= self.ready
            && self.gpu.is_some()
            && resident.active.load(std::sync::atomic::Ordering::Acquire);
        self.ready = false;
        self.gpu = None;
        self.model_revision = Arc::new(());
        self.loading_since = Instant::now();
        resident
            .active
            .store(false, std::sync::atomic::Ordering::Release);
    }

    pub(super) fn toon_ramp_for(
        &self,
        resource: u32,
        index: usize,
        material: &resonance_content::SceneMaterial,
        enabled: Option<i32>,
    ) -> Option<Handle<Image>> {
        model_toon_ramp(
            &self.models,
            &self.toon_ramp,
            resource,
            index,
            material,
            enabled,
        )
    }

    pub(super) fn shadow_binding(&self) -> Option<(Handle<Mesh>, Handle<TitleSurface>)> {
        self.shadows.binding()
    }
    pub(super) fn secondary_parts(&self, resource: u32) -> impl Iterator<Item = usize> + '_ {
        self.models
            .get(&resource)
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, part)| part.spec.secondary_motion.has_active_chains())
            .map(|(index, _)| index)
    }
    pub(super) fn has_mouth(&self, resource: u32) -> bool {
        self.models
            .get(&resource)
            .and_then(|parts| parts.first())
            .and_then(|part| part.spec.appearance.as_ref())
            .is_some_and(|a| a.mouth.is_some())
    }
    pub(super) fn has_eyes(&self, resource: u32) -> bool {
        self.models
            .get(&resource)
            .is_some_and(|parts| parts.iter().any(|part| part.has_eye_material))
    }
}

pub(super) fn shadow_diagnostic(world: &mut World) -> serde_json::Value {
    shadows::diagnostic(world)
}

// Ordinary actors can share a model with a memory circle.
pub(super) fn save_point_for_actor(
    world: &resonance_events::GameWorld,
    actor: i32,
) -> Option<(usize, &resonance_events::SavePoint)> {
    world
        .save_points
        .iter()
        .enumerate()
        .find(|(_, point)| point.actor == actor)
}

pub(super) fn save_point_drawn(world: &World, actor: i32) -> bool {
    world
        .get_resource::<Art>()
        .and_then(|art| art.instances.get(&actor))
        .is_some_and(|parts| {
            !parts.is_empty()
                && parts.iter().all(|&entity| {
                    world.get::<ActorPart>(entity).is_some_and(|part| {
                        part.prepared && !part.disabled && !part.geometry.is_empty()
                    }) && world
                        .get::<Visibility>(entity)
                        .is_some_and(|visibility| *visibility != Visibility::Hidden)
                })
        })
}

pub(super) fn save_point_diagnostic(world: &World) -> serde_json::Value {
    let Some(session) = world.get_resource::<super::new_game::Session>() else {
        return serde_json::json!([]);
    };
    let art = world.get_resource::<Art>();
    let surfaces = world.get_resource::<Assets<TitleSurface>>();
    serde_json::json!(session.events().world.save_points.iter().map(|point| {
        let passes: Vec<_> = art.and_then(|art| art.instances.get(&point.actor)).into_iter().flatten().filter_map(|&entity| {
            let part = world.get::<ActorPart>(entity)?;
            Some(serde_json::json!({
                "pass":part.pass, "clip":part.active_clip,
                "meshes":part.geometry.iter().filter_map(|(_, entity)| world.get::<GlobalTransform>(*entity))
                    .map(|transform| transform.to_matrix().to_cols_array()).collect::<Vec<_>>(),
                "materials":part.materials.iter().filter_map(|handle| surfaces.and_then(|surfaces| surfaces.get(handle)))
                    .map(|material| serde_json::json!({"uv_offsets":material.uv_offsets.to_array(),
                        "uv_scales":material.uv_scales.to_array(),"tint":material.tint.to_array()})).collect::<Vec<_>>()
            }))
        }).collect();
        serde_json::json!({"actor":point.actor,"resource":point.resource,"active":point.active,
            "born":point.born,"age":session.events().tick().saturating_sub(point.born),
            "glow_scale":point.glow_scale,"drawn":save_point_drawn(world, point.actor),"passes":passes})
    }).collect::<Vec<_>>())
}

/// A warm restart keeps meshes, clips, textures and compiled materials alive.
pub(super) fn reset_live(world: &mut World) {
    super::field_weapons::retire(world);
    super::field_model_particles::retire(world);
    if let Some(mut art) = world.get_resource_mut::<Art>() {
        art.retaining_output = false;
        art.model_revision = Arc::new(());
        let instances = std::mem::take(&mut art.instances);
        for entity in instances.into_values().flatten() {
            world.despawn(entity);
        }
    }
    if let Some(mut controls) = world.get_resource_mut::<Controls>() {
        controls.input = Default::default();
    }
}

pub(super) fn camera_transform(camera: &resonance_events::camera::CameraRig) -> Transform {
    let mut transform = Transform::from_translation(Vec3::from_array(camera.position));
    transform.rotation = camera.orientation.map(Quat::from_array).unwrap_or_else(|| {
        transform
            .looking_at(Vec3::from_array(camera.target), Vec3::from_array(camera.up))
            .rotation
    });
    let [right, up] = camera.shake.offset;
    transform.translation -= transform.rotation * Vec3::new(right, up, 0.);
    transform
}

pub(super) fn ready(world: &mut World) -> bool {
    let Some(session) = world.get_resource::<super::new_game::Session>() else {
        return false;
    };
    if !session.is_field() {
        return false;
    }
    if !super::field_weapons::ready(world) {
        return false;
    }
    let session = world.resource::<super::new_game::Session>();
    let Some(art) = world.get_resource::<Art>() else {
        return false;
    };
    let particle_parts = session
        .field()
        .events
        .world
        .model_particles
        .values()
        .map(|p| art.models.get(&p.resource).map_or(1, Vec::len))
        .sum::<usize>();
    art.ready
        && art.belongs_to(session)
        && art.has_actor_instances(&session.field().events.world)
        && world
            .query::<&ActorPart>()
            .iter(world)
            .all(|part| part.prepared)
        && world
            .query::<&super::field_model_particles::Part>()
            .iter(world)
            .filter(|part| part.prepared())
            .count()
            == particle_parts
}

pub(super) fn retire_live(world: &mut World) {
    if let Some(session) = world.get_resource::<super::new_game::Session>()
        && session.is_field()
        && world
            .get_resource::<Art>()
            .is_none_or(|art| art.belongs_to(session))
    {
        return;
    }
    super::field_weapons::retire(world);
    let art = world.remove_resource::<Art>();
    let ui = world.remove_resource::<super::field_ui::Artwork>();
    let effects = world.remove_resource::<super::field_effects::Artwork>();
    if let (Some(mut art), Some(mut ui), Some(mut effects)) = (art, ui, effects) {
        if let Some(panorama) = &mut art.panorama {
            panorama.despawn(world);
        }
        if let Some(water) = &mut art.water {
            water.despawn(world);
        }
        art.shadows.despawn(world);
        for entity in std::mem::take(&mut art.instances).into_values().flatten() {
            world.despawn(entity);
        }
        super::field_model_particles::retire(world);
        ui.despawn(world);
        effects.despawn(world);
        art.retaining_output = false;
        if art.cacheable
            && let Some(cache) = art.cache.upgrade()
        {
            *cache.lock().unwrap() = Some((art, effects));
        }
    }
    if !world.contains_resource::<super::new_game::Session>() {
        world.insert_resource(super::field_weapons::EquipmentCache::default());
    }
}

#[allow(clippy::too_many_arguments)] // Bevy resources for atomic scene artwork preparation.
fn load_live(
    mut commands: Commands,
    session: Option<Res<super::new_game::Session>>,
    art: Option<Res<Art>>,
    prefetch: Option<Res<super::loading::FieldPrefetch>>,
    server: Res<AssetServer>,
    formats: Option<Res<CompressedImageFormatSupport>>,
    ui_resident: Res<super::field_ui::Resident>,
    shared_effects: Option<Res<super::field_effects::Shared>>,
    shared_shadows: Option<Res<SharedShadows>>,
    mut materials: ResMut<Assets<super::field_ui::Surface>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut controls: ResMut<Controls>,
    mut failures: Failures,
) {
    profile_span!("field live load");
    let Some(session) = session else {
        return;
    };
    if art.is_some() || session.overworld().is_some() {
        return;
    }
    let files = session.files();
    let mut ui = match super::field_ui::Artwork::load_with(
        session.field_assets(),
        &server,
        &mut materials,
        &mut images,
        formats.map_or(CompressedImageFormats::NONE, |formats| formats.0),
        &files,
        &ui_resident,
    ) {
        Ok(ui) => ui,
        Err(error) => {
            failures.fatal("field artwork preparation", error);
            return;
        }
    };
    ui.prepare(&mut commands, &mut materials);
    let cached = session.field_package().graphics.clone();
    if let Some((art, effects)) = cached.lock().unwrap().take() {
        commands.insert_resource(art);
        commands.insert_resource(ui);
        commands.insert_resource(effects);
        commands.remove_resource::<super::loading::FieldPrefetch>();
        controls.input = Default::default();
        return;
    }
    let effects = match super::field_effects::Artwork::load(
        session.field_assets(),
        &server,
        &mut meshes,
        &mut surfaces,
        &files,
        shared_effects.as_deref(),
    ) {
        Ok(effects) => effects,
        Err(error) => {
            failures.fatal("field effect preparation", error);
            return;
        }
    };
    commands.insert_resource(effects);
    commands.insert_resource(ui);
    let (selected, deferred) = match costume_selection(&session.events().world, &files) {
        Ok(selection) => selection,
        Err(error) => {
            failures.fatal("field costume selection", error);
            return;
        }
    };
    let mut art = load_art_selected(session.field_assets(), &server, |resource| {
        !deferred.contains(&resource) || selected.contains(&resource)
    });
    if let Some(shared) = shared_shadows.as_deref() {
        art.shadows.reuse(shared);
    }
    // Transfer any sampler views already resolved by the early upload.
    if let Some(prefetch) = prefetch.filter(|prefetch| prefetch.map == art.map) {
        for (resource, parts) in &mut art.models {
            if let Some(early) = prefetch.models.get(resource) {
                for (part, early) in parts.iter_mut().zip(early) {
                    if part.spec.mesh == early.spec.mesh {
                        for (material, early) in part.materials.iter_mut().zip(&early.materials) {
                            if material.color == early.color && material.multiply == early.multiply
                            {
                                material.sampled.clone_from(&early.sampled);
                            }
                        }
                    }
                }
            }
        }
    }
    art.cache = Arc::downgrade(&cached);
    commands.insert_resource(art);
    controls.clear_actions();
}

pub(super) fn gather_controls(
    (input, pads): (Res<ButtonInput<KeyCode>>, Query<&Gamepad>),
    mut controls: ResMut<Controls>,
    testing: Option<Res<super::testing::Controls>>,
    mut session: Option<ResMut<super::new_game::Session>>,
    mut title: Option<ResMut<super::saves::title::TitleMenu>>,
    preferences: Option<Res<super::config::Preferences>>,
    mut previous_inputs: Local<std::collections::BTreeSet<resonance_content::input::PhysicalInput>>,
) {
    use resonance_content::input::StandardAction as A;
    let mut physical = crate::input::PhysicalState::keyboard(&input);
    for pad in &pads {
        physical.merge(&crate::input::PhysicalState::gamepad(pad));
    }
    physical.track_edges(&mut previous_inputs);
    if testing.is_some_and(|c| c.paused || c.skipping) {
        *controls = Controls::default();
        return;
    }
    let capture_map = crate::input::active_menu(
        session.as_ref().and_then(|session| session.menu()),
        title.as_ref().map(|title| &title.0),
    )
    .and_then(|(_, menu)| menu.preferences())
    .map(|settings| settings.keymap.clone())
    .unwrap_or_else(|| crate::input::settings(session.as_deref(), preferences.as_deref()).keymap);
    // Idle menus are reads, not simulation changes. Only a pending capture
    // receives mutable access and invalidates its owner's prediction.
    let captured = crate::input::active_menu(
        session.as_mut().and_then(|session| {
            session
                .reborrow()
                .filter_map_unchanged(|session| session.menu_mut())
        }),
        title
            .as_mut()
            .map(|title| title.reborrow().map_unchanged(|title| &mut title.0)),
    )
    .is_some_and(|(_, mut menu)| {
        menu.needs_physical_capture()
            && menu.capture_physical(&physical.capture_inputs(&capture_map))
    });
    if captured {
        *controls = Controls::default();
        return;
    }
    let menu = crate::input::active_menu(
        session.as_ref().and_then(|session| session.menu()),
        title.as_ref().map(|title| &title.0),
    )
    .map(|(_, menu)| menu);
    let party = session
        .as_ref()
        .and_then(|session| session.events().world.party.as_ref());
    let map = crate::input::active_keymap(menu, party, preferences.as_deref());
    let preview = physical.camera(&map);
    let previous_scroll = controls.input.scroll_direction;
    controls.input.scroll_direction = i8::from(preview.y > 0.5) - i8::from(preview.y < -0.5);
    for (index, sign) in [1, -1].into_iter().enumerate() {
        controls.input.scroll_pressed[index] |=
            controls.input.scroll_direction == sign && previous_scroll != sign;
    }
    let previous_x = controls.input.preview_direction[0];
    controls.input.position_pressed[0] |= preview.x < -0.5 && previous_x >= -0.5;
    controls.input.position_pressed[1] |= preview.x > 0.5 && previous_x <= 0.5;
    controls.input.preview_direction = preview.to_array();
    let digital = Vec2::new(
        f32::from(physical.down(&map, A::OrderRight))
            - f32::from(physical.down(&map, A::OrderLeft)),
        f32::from(physical.down(&map, A::OrderUp)) - f32::from(physical.down(&map, A::OrderCancel)),
    );
    let previous_direction = controls.input.direction;
    controls.input.direction = (physical.movement(&map) + digital)
        .clamp_length_max(1.)
        .to_array();
    let mut held = Buttons::default();
    let mut tapped = Buttons::default();
    for (button, actions) in Button::ACTIONS {
        let down = actions.iter().any(|&a| physical.down(&map, a));
        held = held.with(button, down);
        let pressed = actions.iter().any(|&a| match button {
            Button::Left | Button::Right | Button::Down | Button::Up => {
                physical.digital_edge(&map, a)
            }
            _ => physical.edge(&map, a),
        });
        tapped = tapped.with(button, pressed);
    }
    // Analog navigation must retain a short deflection just like a D-pad tap.
    for (axis, sign, button) in [
        (0, -1., Button::Left),
        (0, 1., Button::Right),
        (1, 1., Button::Up),
        (1, -1., Button::Down),
    ] {
        tapped = tapped.with(
            button,
            tapped.contains(button)
                || (controls.input.direction[axis] * sign > 0.5
                    && previous_direction[axis] * sign <= 0.5),
        );
    }
    // Retain taps until the simulation consumes them, even across a press and release.
    controls.input.pressed_buttons = controls.input.pressed_buttons.union(tapped);
    controls.input.held_buttons = held;
    controls.input.run = !physical.down(&map, A::Walk);
}

#[cfg(test)]
mod control_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn movement_follows_the_stick_and_walks_only_with_the_modifier() {
        let mut world = World::new();
        world.init_resource::<Controls>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        world.run_system_once(gather_controls).unwrap();
        assert!(world.resource::<Controls>().input.run);
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        world.run_system_once(gather_controls).unwrap();
        assert!(!world.resource::<Controls>().input.run);
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        let pad = world.spawn(Gamepad::default()).id();
        for (x, y, length) in [
            (0.2, 0., 0.),
            (0.4, 0., 0.25),
            (0.36, 0.48, 0.5),
            (1., 0., 1.),
            (-0.8, 0., 0.75),
        ] {
            let mut gamepad = world.get_mut::<Gamepad>(pad).unwrap();
            gamepad.analog_mut().set(GamepadAxis::LeftStickX, x);
            gamepad.analog_mut().set(GamepadAxis::LeftStickY, y);
            world.run_system_once(gather_controls).unwrap();
            let input = &world.resource::<Controls>().input;
            assert!(input.run, "stick {x}, {y}");
            let direction = Vec2::from_array(input.direction);
            assert!((direction.length() - length).abs() < 1e-5, "stick {x}, {y}");
            assert!(
                length == 0. || direction.angle_to(Vec2::new(x, y)).abs() < 1e-5,
                "stick {x}, {y}"
            );
        }
        world
            .get_mut::<Gamepad>(pad)
            .unwrap()
            .analog_mut()
            .set(GamepadAxis::LeftStickX, 1.);
        world
            .get_mut::<Gamepad>(pad)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::LeftTrigger2);
        world.run_system_once(gather_controls).unwrap();
        assert!(!world.resource::<Controls>().input.run);
        world
            .get_mut::<Gamepad>(pad)
            .unwrap()
            .digital_mut()
            .reset_all();
        world.init_resource::<crate::config::Preferences>();
        world
            .resource_mut::<crate::config::Preferences>()
            .settings
            .keymap
            .assign(
                resonance_content::input::StandardAction::Walk,
                resonance_content::input::PhysicalInput::Key("KeyM".into()),
            );
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyM);
        world.run_system_once(gather_controls).unwrap();
        assert!(!world.resource::<Controls>().input.run);
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        world.run_system_once(gather_controls).unwrap();
        assert!(world.resource::<Controls>().input.run);
    }

    #[test]
    fn pause_menu_consumes_a_tap_after_many_render_frames_without_a_tick() {
        let mut world = World::new();
        world.init_resource::<Controls>();
        world.init_resource::<ButtonInput<KeyCode>>();
        let mut menu =
            resonance_game::menu::Menu::new(resonance_game::menu::Page::Main, None, false);
        menu.ui.set("menu::main_state::selected", 2);
        for _ in 0..2 {
            world
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::ArrowLeft);
            world.run_system_once(gather_controls).unwrap();
            let mut predicted = menu.clone();
            predicted.step(world.resource::<Controls>().current());
            world
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(KeyCode::ArrowLeft);
            for _ in 0..60 {
                world.resource_mut::<ButtonInput<KeyCode>>().clear();
                world.run_system_once(gather_controls).unwrap();
            }
            let input = world.resource_mut::<Controls>().consume();
            assert_eq!(input.direction, [0.; 2]);
            menu.step(input);
            assert_eq!(
                menu.ui.get("menu::main_state::selected", -1),
                predicted.ui.get("menu::main_state::selected", -1)
            );
            menu.step(world.resource_mut::<Controls>().consume());
            assert_eq!(
                menu.ui.get("menu::main_state::selected", -1),
                predicted.ui.get("menu::main_state::selected", -1)
            );
        }
        assert_eq!(menu.ui.get("menu::main_state::selected", -1), 0);
    }

    #[test]
    fn pause_menu_retains_short_tilts_without_retriggering_at_full_tilt() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Controls>()
            .add_systems(Update, gather_controls);
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        let mut menu =
            resonance_game::menu::Menu::new(resonance_game::menu::Page::Main, None, false);
        menu.ui.set("menu::main_state::selected", 2);
        let mut step = |tilts: &[f32]| {
            for &tilt in tilts {
                app.world_mut()
                    .get_mut::<Gamepad>(pad)
                    .unwrap()
                    .analog_mut()
                    .set(GamepadAxis::LeftStickX, tilt);
                app.update();
            }
            menu.step(app.world_mut().resource_mut::<Controls>().consume());
            menu.ui.get("menu::main_state::selected", -1)
        };
        // A short deflection can end before the next menu tick.
        assert_eq!(step(&[-1., 0., 0., 0.]), 1);
        assert_eq!(step(&[0.]), 1);
        for (tilt, selected) in [(0.65, 2), (1., 2), (0.65, 2), (1., 2), (0., 2), (1., 3)] {
            assert_eq!(step(&[tilt]), selected, "stick at {tilt}");
        }
    }

    #[test]
    fn field_buttons_survive_short_taps_without_repeating_after_pause() {
        let mut world = World::new();
        world.init_resource::<Controls>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<crate::testing::Controls>();
        let mut input = resonance_events::input::Input::default();
        let sample = |world: &mut World, input: &mut resonance_events::input::Input| {
            let next = world.resource_mut::<Controls>().consume();
            input.sample(next.held_buttons, next.pressed_buttons);
            input.pressed
        };
        let buttons = [Button::Accept, Button::Ring].into();
        for key in [KeyCode::Space, KeyCode::KeyX] {
            world.resource_mut::<ButtonInput<KeyCode>>().press(key);
        }
        world.run_system_once(gather_controls).unwrap();
        assert_eq!(sample(&mut world, &mut input), buttons);
        world.resource_mut::<ButtonInput<KeyCode>>().clear();

        world.resource_mut::<crate::testing::Controls>().paused = true;
        world.run_system_once(gather_controls).unwrap();
        world.resource_mut::<crate::testing::Controls>().paused = false;
        world.run_system_once(gather_controls).unwrap();
        assert_eq!(sample(&mut world, &mut input), Buttons::default());

        // Release, press and release again before the next simulation update.
        for down in [false, true, false] {
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.clear();
            for key in [KeyCode::Space, KeyCode::KeyX] {
                if down {
                    keys.press(key);
                } else {
                    keys.release(key);
                }
            }
            world.run_system_once(gather_controls).unwrap();
        }
        assert_eq!(sample(&mut world, &mut input), buttons);
        assert_eq!(sample(&mut world, &mut input), Buttons::default());
    }
}

#[allow(clippy::too_many_arguments)] // The fixed update waits for CPU and GPU preparation.
pub(super) fn advance_live(
    mut session: Option<ResMut<super::new_game::Session>>,
    display: Res<super::display::Display>,
    art: Option<Res<Art>>,
    weapons: super::field_weapons::Readiness,
    mut ui: Option<ResMut<super::field_ui::Artwork>>,
    images: Res<Assets<Image>>,
    server: Res<AssetServer>,
    parts: Query<&ActorPart>,
    mut controls: ResMut<Controls>,
    mut menu_memory: Option<ResMut<super::battle::MenuMemory>>,
    mut failures: Failures,
    resident: Res<super::loading::Resident>,
    scenario: Option<ResMut<super::saves::ScenarioInput>>,
    audio: Option<Res<super::field_audio::Control>>,
    testing: Option<Res<super::testing::Controls>>,
    title: Option<Res<super::saves::title::TitleMenu>>,
) {
    // Title Load and Customize own the same input buffer until they close.
    if title.is_some() || testing.is_some_and(|c| c.skipping) {
        return;
    }
    let Some(session) = session.as_mut().filter(|session| session.is_field()) else {
        controls.clear_actions();
        return;
    };
    if !session.media_ready_for_update(&resident, audio.as_deref(), |scope, error| {
        failures.fatal(scope, error)
    }) {
        controls.clear_actions();
        return;
    }
    if !resident.active.load(std::sync::atomic::Ordering::Acquire)
        || !session.ready_for_field
        || session.events().world.blocked_by_movie()
        || session.field().events.world.field_transition.is_some()
        || session.field().events.battle_pending()
        || !session.field().events.world.resource_requests.is_empty()
    {
        controls.clear_actions();
        return;
    }
    let Some(art) = art.filter(|a| a.ready && a.belongs_to(session)) else {
        return;
    };
    if !weapons.ready(&session.field().events.world) {
        return;
    }
    let Some(ui) = &mut ui else {
        return;
    };
    match ui.essential_ready(&images, &server) {
        Ok(true) => {}
        Ok(false) => return,
        Err(error) => {
            session.ready_for_field = false;
            controls.clear_actions();
            failures.fatal("field essential artwork", error);
            return;
        }
    }
    match ui.skit_ready(session.field().active_skit.as_ref(), &images, &server) {
        Ok(true) => {}
        Ok(false) => {
            controls.clear_actions();
            return;
        }
        Err(error) => {
            controls.clear_actions();
            failures.fatal("field skit artwork", error);
            return;
        }
    }
    if !ui.menu_published(session.field()) {
        controls.wait_for_menu(session.menu());
        return;
    }
    if parts.iter().any(|part| !part.prepared)
        || !art.has_actor_instances(&session.field().events.world)
    {
        controls.clear_actions();
        return;
    }
    let input = controls.consume();
    if let Some(camera) = &mut session.field_mut().events.world.field_camera {
        camera.view_aspect_ratio = display.0.aspect();
    }
    if let Some(mut scenario) = scenario {
        scenario.acknowledge_input();
    }
    if let Some(memory) = &menu_memory
        && &memory.ui != session.field().menu_memory()
    {
        session.field_mut().set_menu_memory(memory.ui.clone());
    }
    if let Err(error) = session.field_mut().step(input) {
        // The VM may already have changed state. Cancel this lifetime and
        // return to title; never retry a partially applied field update.
        session.field_mut().events.cancel();
        session.ready_for_field = false;
        failures.fatal("field update", error);
    } else if let Some(memory) = &mut menu_memory
        && &memory.ui != session.field().menu_memory()
    {
        memory.ui.clone_from(session.field().menu_memory());
    }
}

pub(super) fn fog(
    state: State,
    prediction: Option<Res<Prediction>>,
    mut views: Query<&mut DistanceFog, With<super::FieldCamera>>,
) {
    // Transport the native range through the view's fog. The surface shader
    // applies GX's curve.
    let (mut color, mut start, mut end) =
        state
            .get()
            .events
            .world
            .fog()
            .map_or((Color::NONE, 0., 0.), |fog| {
                let [r, g, b] = fog.color.map(|c| f32::from(c) / 255.);
                (Color::linear_rgb(r, g, b), fog.start, fog.end)
            });
    if let Some((next, a)) = prediction
        .as_ref()
        .and_then(|p| p.field()?.events.world.fog().map(|f| (f, p.alpha)))
        && state.get().events.world.fog().is_some()
    {
        let current = color.to_linear();
        let target = next.color.map(|v| f32::from(v) / 255.);
        color = Color::linear_rgb(
            current.red + (target[0] - current.red) * a,
            current.green + (target[1] - current.green) * a,
            current.blue + (target[2] - current.blue) * a,
        );
        start += (next.start - start) * a;
        end += (next.end - end) * a;
    }
    for mut view in &mut views {
        *view = DistanceFog { color, start, end };
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Camera publication joins the active scene, output and render acknowledgement."
)]
fn camera(
    state: State,
    mut outputs: ResMut<Assets<TitleOutput>>,
    display: Option<Res<super::display::Display>>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<super::FieldCamera>>,
    mut clear: ResMut<ClearColor>,
    mut applied: ResMut<Applied>,
    credits: Option<Res<super::credits::Playback>>,
    prediction: Res<Prediction>,
) {
    if state.live.as_ref().is_some_and(|s| !s.ready_for_field) {
        return;
    }
    clear.0 = Color::BLACK;
    let Some(camera) = &state.get().events.world.field_camera else {
        return;
    };
    for (mut transform, mut projection) in &mut cameras {
        *transform = prediction.camera_transform(camera);
        *projection = Projection::custom(TitleProjection(PerspectiveProjection {
            fov: prediction.camera_fov(camera).to_radians(),
            aspect_ratio: display.as_ref().map_or(4. / 3., |d| d.0.aspect()),
            near: super::camera::FIELD_NEAR,
            far: super::camera::FIELD_FAR,
            ..default()
        }));
        applied.ack(Request::Camera);
    }
    // Field UI composites the fade after scene saturation and before dialogue.
    TitleOutput::update(&mut outputs, |b| {
        if let Some(credits) = &credits {
            b.x = credits.brightness(prediction.alpha);
            b.y = 0.;
            return;
        }
        b.x = 1.;
        b.y = 0.;
    });
    applied.ack(Request::Fade);
}

#[allow(clippy::too_many_arguments)] // Dialogue state, glyph meshes, and projected actor attachments.
fn ui(
    mut commands: Commands,
    (mut live, mut checkpoint): (
        Option<ResMut<super::new_game::Session>>,
        Option<ResMut<Session>>,
    ),
    server: Res<AssetServer>,
    mut prediction: Option<ResMut<Prediction>>,
    mut art: ResMut<super::field_ui::Artwork>,
    (display, mut credits): (
        Option<Res<super::display::Display>>,
        Option<ResMut<super::credits::Playback>>,
    ),
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<super::field_ui::Surface>>,
    roots: Query<(Entity, &ActorPart, &super::field_animation::Rig)>,
    children: Query<&Children>,
    names: Query<&Name>,
    transforms: super::sparse_animation::affine::Helper,
    mut failures: Failures,
    mut applied: ResMut<Applied>,
    (clock, prompt_device, viewer): (
        Option<Res<super::Clock>>,
        Res<crate::input_icons::DeviceTracker>,
        Option<Res<crate::menu_scene::Viewer>>,
    ),
) {
    art.set_prompt_device(prompt_device.device());
    art.resolution = display.map_or(super::Resolution::default(), |d| d.0);
    if live
        .as_ref()
        .is_some_and(|session| !session.ready_for_field)
    {
        return;
    }
    let field = checkpoint
        .as_ref()
        .map(|session| &session.0)
        .or_else(|| live.as_ref().map(|session| session.field()))
        .expect("field UI session");
    if !art.ready(&images) {
        if field
            .events
            .world
            .damage_numbers
            .samples(field.events.tick())
            .next()
            .is_some()
        {
            applied.loading(Request::FieldDamage);
        }
        if field.menu_is_open() {
            applied.loading(Request::Menu);
        }
        for &id in field.events.world.overlays.keys() {
            applied.loading(Request::Overlay(id));
            applied.loading(Request::Actor(id, 0));
        }
        for &slot in field.events.world.dialogue.keys() {
            applied.loading(Request::Dialogue(slot));
            applied.loading(Request::Choice(slot));
        }
        return;
    }
    art.attached_positions = roots
        .iter()
        .filter(|(_, part, _)| {
            part.part == 0
                && field
                    .events
                    .world
                    .field_model_actor(part.actor)
                    .is_some_and(|actor| actor.attachment.is_some())
        })
        .filter_map(|(root, part, _)| {
            transforms
                .compute_global_transform(root)
                .ok()
                .map(|transform| (part.actor, transform.translation()))
        })
        .collect();
    let heads = roots
        .iter()
        // A streamed actor's bind pose is not the dialogue attachment pose.
        // Sample this tick's animation before retaining the attachment height.
        .filter(|(_, part, rig)| part.part == 0 && rig.sampled)
        .filter_map(|(root, part, _)| {
            children
                .iter_descendants(root)
                .find(|&entity| {
                    names
                        .get(entity)
                        .is_ok_and(|name| name.as_str().starts_with("head"))
                })
                .and_then(|entity| {
                    transforms
                        .compute_global_transform(entity)
                        .ok()
                        .map(|pose| pose.translation())
                })
                .map(|position| (part.actor, position))
        })
        .collect();
    match art.render_overlays(
        &field.events.world,
        prediction.as_deref_mut(),
        &mut commands,
    ) {
        Ok(handled) => {
            for id in handled {
                applied.ack(Request::Overlay(id));
                applied.ack(Request::Actor(id, 0));
            }
        }
        Err(error) => {
            if !failures.skip("field overlay rendering", error) {
                return;
            }
        }
    }
    match art.render_menu(
        field,
        clock
            .as_ref()
            .map_or(field.events.tick(), |clock| clock.0.tick()),
        viewer.as_deref(),
        prediction.as_deref_mut(),
        &mut commands,
        &images,
        &server,
    ) {
        Ok(true) => {
            if field.menu_is_open() {
                applied.ack(Request::Menu);
            }
        }
        Ok(false) => applied.loading(Request::Menu),
        Err(error) => {
            let field = checkpoint
                .as_mut()
                .map(|s| &mut s.0)
                .or_else(|| live.as_mut().map(|s| s.field_mut()))
                .unwrap();
            failures.menu_page(field, error);
            return;
        }
    }
    match art.render_skit(
        field,
        prediction.as_deref(),
        &mut commands,
        &mut images,
        &mut materials,
        &server,
    ) {
        Ok(true) => {}
        Ok(false) => {
            applied.loading(Request::Skit);
            return;
        }
        Err(error) => {
            failures.fatal("field skit rendering", error);
            return;
        }
    }
    match art.render(
        field,
        credits.as_deref_mut(),
        prediction.as_deref_mut(),
        &heads,
        &mut commands,
        &mut materials,
    ) {
        Err(error) => {
            failures.skip("field dialogue rendering", error);
        }
        Ok(()) => {
            if art.damage_visible() {
                applied.ack(Request::FieldDamage);
            }
            if field.active_skit.is_some() {
                applied.ack(Request::Skit);
            }
            let (world, dialogue) = field.dialogue_scene();
            for (&slot, request) in &world.dialogue {
                if !request.operation.is_pending() {
                    continue;
                }
                if request.opening_actor.is_some() {
                    applied.ack(Request::Dialogue(slot));
                } else if dialogue
                    .get(&slot)
                    .is_some_and(|p| !p.closed && p.operation.id() == request.operation.id())
                {
                    applied.ack(Request::Dialogue(slot));
                    applied.ack(Request::Choice(slot));
                } else {
                    applied.loading(Request::Dialogue(slot));
                    applied.loading(Request::Choice(slot));
                }
            }
        }
    }
}

/// Defer alternative costume artwork while retaining each character's declared default.
pub(super) fn deferred_costumes(
    namespace: &resonance_content::library::Library,
) -> Result<BTreeSet<u32>> {
    let costumes = namespace.catalogue::<resonance_content::costumes::Entry>()?;
    let models = namespace.catalogue::<resonance_content::field::document::Model>()?;
    let mut defaults = BTreeSet::new();
    for initial in namespace
        .catalogue::<resonance_content::characters::Entry>()?
        .values()
        .filter_map(|character| character.initial.as_ref())
    {
        if let Some(model) = &costumes.get(&initial.costume)?.field {
            defaults.insert(model);
        }
    }
    costumes
        .values()
        .filter_map(|costume| costume.field.as_ref())
        .filter(|model| !defaults.contains(model))
        .map(|model| Ok(u32::try_from(models.resolve(model)?)?))
        .collect()
}

pub(super) fn party_costume_keys(
    party: &resonance_events::party::Party,
    namespace: &resonance_content::library::Library,
) -> Result<BTreeSet<resonance_content::field::document::ModelKey>> {
    let mut selected = BTreeSet::new();
    for member in &party.members {
        if let Some(model) = member.costume.field_model(namespace)? {
            selected.insert(model);
        }
    }
    Ok(selected)
}
pub(super) fn selected_costume_keys(
    world: &resonance_events::GameWorld,
    namespace: &resonance_content::library::Library,
) -> Result<BTreeSet<resonance_content::field::document::ModelKey>> {
    world
        .party
        .as_ref()
        .map(|party| party_costume_keys(party, namespace))
        .transpose()
        .map(Option::unwrap_or_default)
}

pub(super) fn selected_costumes(
    world: &resonance_events::GameWorld,
    namespace: &resonance_content::library::Library,
) -> Result<BTreeSet<u32>> {
    let models = namespace.catalogue::<resonance_content::field::document::Model>()?;
    let mut selected = selected_costume_keys(world, namespace)?
        .iter()
        .map(|key| Ok(u32::try_from(models.resolve(key)?)?))
        .collect::<Result<BTreeSet<_>>>()?;
    selected.extend(
        world
            .actors
            .values()
            .filter_map(|actor| actor.model_resource()),
    );
    Ok(selected)
}

fn costume_selection(
    world: &resonance_events::GameWorld,
    files: &resonance_content::prepared::Files,
) -> Result<(BTreeSet<u32>, BTreeSet<u32>)> {
    let namespace = files
        .library()
        .context("field metadata namespace is unavailable")?;
    Ok((
        selected_costumes(world, namespace)?,
        deferred_costumes(namespace)?,
    ))
}

fn load_costumes(
    session: Option<Res<super::new_game::Session>>,
    art: Option<ResMut<Art>>,
    server: Res<AssetServer>,
    resident: Res<super::loading::Resident>,
    mut failures: Failures,
) {
    let Some(session) = session.filter(|s| s.is_field()) else {
        return;
    };
    let Some(mut art) = art.filter(|a| a.belongs_to(&session)) else {
        return;
    };
    let files = session.files();
    let (selected, deferred) = match costume_selection(&session.events().world, &files) {
        Ok(selection) => selection,
        Err(error) => {
            failures.fatal("field costume selection", error);
            return;
        }
    };
    for actor in &session.field_assets().actors {
        if deferred.contains(&actor.resource)
            && selected.contains(&actor.resource)
            && !art.models.contains_key(&actor.resource)
            && !art.failed_models.contains(&actor.resource)
        {
            let parts = actor
                .parts
                .iter()
                .cloned()
                .map(|part| Part::load(part, &server, &art.loads))
                .collect();
            art.models.insert(actor.resource, parts);
            art.begin_model_load(&resident);
        }
    }
}

pub(super) fn model_parts(
    field: &FieldAssets,
    include_actor: impl Fn(u32) -> bool,
) -> impl Iterator<Item = (u32, &[resonance_content::ScenePart])> {
    field
        .actors
        .iter()
        .filter(move |actor| include_actor(actor.resource))
        .map(|actor| (actor.resource, actor.parts.as_slice()))
        .chain(field.parts.iter().map(|part| {
            (
                SCENERY_RESOURCE_BASE + u32::from(part.resource),
                std::slice::from_ref(part),
            )
        }))
}

pub(super) fn load_toon_ramp(
    field: &FieldAssets,
    server: &AssetServer,
    loads: &super::loading::LoadTasks,
) -> Handle<Image> {
    server
        .load_builder()
        .with_guard(loads.ticket())
        .with_settings(|s: &mut ImageLoaderSettings| {
            s.sampler = ImageSampler::linear();
        })
        .load(field.toon_ramp.clone())
}

fn load_art(manifest: &FieldAssets, server: &AssetServer) -> Art {
    load_art_selected(manifest, server, |_| true)
}

fn load_art_selected(
    manifest: &FieldAssets,
    server: &AssetServer,
    include: impl Fn(u32) -> bool,
) -> Art {
    let loads = super::loading::LoadTasks::default();
    let models = model_parts(manifest, include)
        .map(|(resource, parts)| {
            let parts = parts
                .iter()
                .cloned()
                .map(|part| Part::load(part, server, &loads))
                .collect();
            (resource, parts)
        })
        .collect();
    Art {
        cache: Weak::new(),
        cacheable: true,
        map: manifest.key.clone(),
        texture_animations: manifest.texture_animations.clone(),
        environment: manifest.environment.clone(),
        models,
        failed_models: BTreeSet::new(),
        instances: BTreeMap::new(),
        ready: false,
        gpu: None,
        model_revision: Arc::new(()),
        retaining_output: false,
        loading_since: Instant::now(),
        unlit: false,
        disabled_shadows: false,
        panorama: manifest
            .panorama
            .as_ref()
            .map(|path| panorama::Artwork::load(path, server, &loads)),
        water: manifest.water.clone().map(water::Artwork::new),
        shadows: shadows::Artwork::load(&manifest.contact_shadow, server),
        toon_ramp: load_toon_ramp(manifest, server, &loads),
        loads,
    }
}

#[cfg(test)]
pub(super) fn prepared_live_test_art(
    session: &super::new_game::Session,
    server: &AssetServer,
) -> Art {
    let mut art = prepared_test_art(session.field_assets(), server);
    art.cache = Arc::downgrade(&session.field_package().graphics);
    art
}

#[cfg(test)]
pub(super) fn prepared_test_art(manifest: &FieldAssets, server: &AssetServer) -> Art {
    let mut manifest = manifest.clone();
    manifest.actors.clear();
    manifest.parts.clear();
    let mut art = load_art(&manifest, server);
    art.ready = true;
    art
}

fn asset_ready(server: &AssetServer, id: bevy::asset::UntypedAssetId) -> Result<bool> {
    if let Some((bevy::asset::LoadState::Failed(error), _, _)) = server.get_load_states(id) {
        anyhow::bail!("asset {:?} failed to load: {error}", server.get_path(id));
    }
    if let Some(bevy::asset::RecursiveDependencyLoadState::Failed(error)) =
        server.get_recursive_dependency_load_state(id)
    {
        anyhow::bail!("asset {:?} dependency failed: {error}", server.get_path(id));
    }
    Ok(server.is_loaded_with_dependencies(id))
}

pub(super) fn image_ready(
    server: &AssetServer,
    images: &Assets<Image>,
    image: &Handle<Image>,
) -> Result<bool> {
    if images.contains(image.id()) {
        return Ok(true);
    }
    asset_ready(server, image.id().untyped())?;
    match server.get_load_state(image.id()) {
        Some(bevy::asset::LoadState::Loading | bevy::asset::LoadState::NotLoaded) => Ok(false),
        _ => anyhow::bail!("image {:?} is unavailable", server.get_path(image.id())),
    }
}

fn prepare(
    mut art: ResMut<Art>,
    mut assets: super::model_asset::ModelAssets,
    meshes: Res<Assets<Mesh>>,
    mut failures: Failures,
) {
    profile_span!("field assets");
    if art.ready {
        return;
    }
    let timed_out = art.loading_since.elapsed().as_secs() >= 30;
    let mut ready = true;
    let mut stopped = false;
    // A model's parts share a skeleton. Omit that model together, keeping all
    // other model resources available and preventing an impossible ready gate.
    let Art {
        models,
        failed_models,
        ..
    } = &mut *art;
    models.retain(|resource, parts| {
        let result = parts.iter_mut().try_fold(true, |ready, part| {
            let resolved = part.layout.is_some();
            let loaded = part
                .resolve(&mut assets)
                .with_context(|| format!("model {resource}, {}", part.spec.mesh))?;
            if !resolved
                && let Some(layout) = &part.layout
                && *resource == SCENERY_RESOURCE_BASE + u32::from(part.spec.resource)
                && DrawStage::scenery(part.spec.resource) == Some(DrawStage::Foreground)
            {
                for (primitives, material) in layout.meshes.iter().zip(&mut part.spec.materials) {
                    // Translucent light panels must not occlude later scenery.
                    // Solid meshes keep depth between faces even if vertex opacity
                    // varies by one 4-bit alpha step, as on Flanoir’s statues.
                    if material.vertex_color
                        && crate::materials::scene_blend(material, false).is_some()
                    {
                        material.depth_write &= !primitives.iter().any(|primitive| {
                            let mesh = meshes.get(primitive).expect("resolved field primitive");
                            matches!(
                                mesh.attribute(Mesh::ATTRIBUTE_COLOR),
                                Some(bevy::mesh::VertexAttributeValues::Float32x4(colors))
                                    if colors.iter().any(|color| color[3] < 14. / 15.)
                                        || colors.iter().all(|color| color[3] < 1.)
                            )
                        });
                    }
                }
            }
            ensure!(
                loaded || !timed_out,
                "model {resource} did not load within 30 seconds"
            );
            Ok::<_, anyhow::Error>(ready && loaded)
        });
        match result {
            Ok(loaded) => {
                ready &= loaded;
                true
            }
            Err(error) => {
                if failures.skip("field model preparation", error) {
                    failed_models.insert(*resource);
                    false
                } else {
                    stopped = true;
                    true
                }
            }
        }
    });
    if stopped {
        return;
    }
    if let Some(panorama) = &art.panorama {
        let result =
            asset_ready(&assets.server, panorama.image.id().untyped()).and_then(|loaded| {
                let loaded = loaded && assets.images.contains(&panorama.image);
                ensure!(
                    loaded || !timed_out,
                    "field panorama did not load within 30 seconds"
                );
                Ok(loaded)
            });
        match result {
            Ok(loaded) => ready &= loaded,
            Err(error) => {
                if !failures.skip("field panorama", error) {
                    return;
                }
                art.panorama = None;
            }
        }
    }
    for (index, (handle, disabled)) in [
        (art.toon_ramp.clone(), art.unlit),
        (art.shadows.texture.clone(), art.disabled_shadows),
    ]
    .into_iter()
    .enumerate()
    {
        if disabled {
            continue;
        }
        let result = asset_ready(&assets.server, handle.id().untyped()).and_then(|loaded| {
            let loaded = loaded && assets.images.contains(&handle);
            ensure!(
                loaded || !timed_out,
                "shared field image did not load within 30 seconds"
            );
            Ok(loaded)
        });
        match result {
            Ok(loaded) => ready &= loaded,
            Err(error) => {
                if !failures.skip("field shared image", error) {
                    return;
                }
                if index == 0 {
                    art.unlit = true;
                } else {
                    art.disabled_shadows = true;
                }
            }
        }
    }
    art.ready = ready && (art.loads.complete() || timed_out);
}

fn instances(
    mut commands: Commands,
    mut art: ResMut<Art>,
    session: State,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    instances: Query<&ActorPart>,
    mut missing_models: Local<BTreeSet<(resonance_content::field::document::Key, u32)>>,
) {
    profile_span!("field instances");
    let world = &session.get().events.world;
    for (&id, actor) in world.field_model_actors() {
        if let Some(entities) = art.instances.get(&id) {
            if !entities.is_empty()
                && entities
                    .iter()
                    .all(|entity| instances.get(*entity).is_ok_and(|part| part.current(actor)))
            {
                continue;
            }
            for entity in art.instances.remove(&id).unwrap() {
                commands.entity(entity).despawn();
            }
        }
        let Some(resource) = actor.model_resource() else {
            continue;
        };
        let Some(parts) = art.models.get(&resource) else {
            // Hidden service actors, including the ring controller, have no model.
            if !actor.interaction_anchor
                && actor.visible
                && missing_models.insert((art.map.clone(), resource))
            {
                warn!(
                    "Field {} actor {} requested unavailable model resource {}",
                    art.map, id, resource
                );
            }
            continue;
        };
        let save_point = save_point_for_actor(world, id).is_some();
        let passes = if save_point {
            2
        } else if actor.wings.is_some() {
            resonance_events::Wings::LAYERS
        } else {
            1
        };
        let entities = parts
            .iter()
            .enumerate()
            .flat_map(|(index, part)| (0..passes).map(move |pass| (index, part, pass)))
            .map(|(index, part, pass)| {
                let materials = model_surfaces(
                    &art.models,
                    &art.toon_ramp,
                    art.unlit,
                    resource,
                    index,
                    save_point,
                )
                .map(|surface| surfaces.add(surface))
                .collect();
                let root = commands
                    .spawn((
                        Transform::default(),
                        ActorPart::new(id, actor, index, pass, materials),
                    ))
                    .id();
                crate::model_asset::instantiate(&mut commands, root, part.scene.clone());
                root
            })
            .collect();
        art.instances.insert(id, entities);
    }
}

fn retire_instances(mut commands: Commands, mut art: ResMut<Art>, session: State) {
    let removed: Vec<_> = art
        .instances
        .keys()
        .filter(|id| !session.get().events.world.actors.contains_key(id))
        .copied()
        .collect();
    for id in removed {
        for entity in art.instances.remove(&id).unwrap() {
            commands.entity(entity).despawn();
        }
    }
}
/// Authored root placement shared by committed and speculative presentation.
/// An echo retains its own snapshot even when its old slot expires.
pub(super) fn actor_transform(
    actor: &resonance_events::Actor,
    id: i32,
    pass: u8,
    world: &resonance_events::GameWorld,
    echo: Option<&resonance_events::WingEcho>,
) -> Transform {
    let [x, y, z] = echo.map_or_else(
        || {
            [
                actor.tilt_degrees()[0],
                actor.tilt_degrees()[1],
                actor.model_heading(),
            ]
        },
        |echo| echo.angles,
    );
    let mut scale =
        Vec3::from_array(echo.map_or_else(|| actor.model_scale(), |echo| echo.scale(world.tick)))
            * actor
                .wings
                .as_ref()
                .map_or(1., |w| w.layer(pass, world.effect_tick).scale);
    scale *= actor.field_model_player_scale(world, id);
    Transform {
        translation: Vec3::from_array(
            echo.map_or_else(|| actor.visual_position(), |echo| echo.position),
        ),
        rotation: Quat::from_rotation_z(z.to_radians())
            * Quat::from_rotation_y(y.to_radians())
            * Quat::from_rotation_x(x.to_radians()),
        scale,
    }
}

#[allow(clippy::too_many_arguments)] // Independent scene instances, materials, and animation players.
fn pose(
    mut commands: Commands,
    prediction: Option<Res<Prediction>>,
    session: State,
    art: Res<Art>,
    mut roots: Query<(
        &mut ActorPart,
        &mut Transform,
        &mut Visibility,
        &crate::model_asset::Instance,
    )>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut node_visibility: Query<&mut Visibility, Without<ActorPart>>,
    mut draw_orders: Query<&mut DrawOrder>,
    mut applied: ResMut<Applied>,
    effects: Res<super::field_effects::Artwork>,
    mut failures: Failures,
) {
    profile_span!("field pose");
    let session = session.get();
    let world = &session.events.world;
    let tick = session.events.tick();
    for (mut instance, mut transform, mut visibility, model) in &mut roots {
        if instance.disabled {
            *visibility = Visibility::Hidden;
            continue;
        }
        let Some(actor) = world.field_model_actor(instance.actor) else {
            continue;
        };
        let Some(actor_order) = world
            .actor_order()
            .iter()
            .position(|id| *id == instance.actor)
        else {
            failures.skip(
                "field actor rendering",
                anyhow::anyhow!("actor {} has no submission order", instance.actor),
            );
            instance.disable();
            *visibility = Visibility::Hidden;
            continue;
        };
        let part = art
            .models
            .get(&instance.resource)
            .and_then(|parts| parts.get(instance.part));
        let Some(part) = part.filter(|_| Some(instance.resource) == actor.model_resource()) else {
            failures.skip(
                "field actor rendering",
                anyhow::anyhow!("actor {} has an unavailable model binding", instance.actor),
            );
            instance.disable();
            *visibility = Visibility::Hidden;
            continue;
        };
        if instance.materials.len() != part.spec.materials.len()
            || instance
                .materials
                .iter()
                .any(|material| !surfaces.contains(material))
        {
            failures.skip(
                "field actor rendering",
                anyhow::anyhow!("actor {} has an unavailable material", instance.actor),
            );
            instance.disable();
            *visibility = Visibility::Hidden;
            continue;
        }
        let pose = actor.field_model_pose();
        let save_point = save_point_for_actor(world, instance.actor);
        let sealed = save_point.is_some_and(|(_, p)| !p.is_open(&world.event_flags));
        let future = prediction.as_ref().and_then(|p| {
            let s = p.field()?;
            let a = s.events.world.field_model_actor(instance.actor)?;
            prediction::continuous_actor(actor, a).then_some((s, a, p.alpha))
        });
        let wing_layer = actor.wings.as_ref().map(|w| {
            let mut layer = w.layer(instance.pass, world.effect_tick);
            if let Some((s, _, alpha)) = future {
                // Keep the committed wing style, but follow the predicted effect
                // clock so scrolling stays smooth through its 128-tick wrap.
                let next = w.layer(instance.pass, s.events.world.effect_tick);
                layer.uv_offset = prediction::uv_offsets(
                    Vec4::splat(layer.uv_offset),
                    Vec4::splat(next.uv_offset),
                    alpha,
                )
                .x;
            }
            layer
        });
        let wing_echo = wing_layer.as_ref().and_then(|layer| layer.echo);
        let echo_color = wing_echo.map(|echo| {
            let from = echo.rgba(tick).map(f32::from);
            future.map_or(from, |(s, _, alpha)| {
                let to = echo.rgba(s.events.tick()).map(f32::from);
                std::array::from_fn(|i| from[i] + (to[i] - from[i]) * alpha)
            })
        });
        let reaction_tint = world
            .pose_tint(instance.actor)
            .or_else(|| actor.enemy.as_ref()?.stun_effect()?.tint(tick))
            .map_or(Vec4::ONE, |color| {
                Vec4::new(
                    color[0] as f32 / f32::from(resonance_events::effect::NEUTRAL_TINT),
                    color[1] as f32 / f32::from(resonance_events::effect::NEUTRAL_TINT),
                    color[2] as f32 / f32::from(resonance_events::effect::NEUTRAL_TINT),
                    1.,
                )
            });
        let mut tint = reaction_tint
            * Vec4::new(
                1.,
                1.,
                1.,
                wing_layer.as_ref().map_or(
                    if actor.ring_station {
                        64.
                    } else {
                        f32::from(pose.opacity)
                    },
                    |layer| echo_color.map_or(f32::from(layer.alpha), |rgba| rgba[3]),
                ) / 255.,
            )
            * if save_point.is_some() {
                if sealed {
                    Vec4::new(255. / 64., 255. / 64., 255. / 64., 128. / 255.)
                } else if instance.pass == 0 {
                    Vec4::new(4. / 64., 4. / 64., 255. / 64., 1.)
                } else {
                    Vec4::new(1., 1., 1., 128. / 255.)
                }
            } else {
                Vec4::ONE
            };
        if actor.wings.is_none()
            && !actor.ring_station
            && save_point.is_none()
            && let Some((_, n, a)) = future
        {
            tint.w += (f32::from(n.field_model_pose().opacity) / 255. - tint.w) * a;
        }
        let mut scenery_lighting = lighting::resolve(&art.environment, world, instance.actor);
        if let Some((session, _, alpha)) = future {
            scenery_lighting = scenery_lighting.lerp(
                lighting::resolve(&art.environment, &session.events.world, instance.actor),
                alpha,
            );
        }
        let ambient_modulation = echo_color.is_some() || actor.ambient_modulation_enabled();
        let mut ambient_color = if let Some(rgba) = echo_color {
            Vec4::new(rgba[0], rgba[1], rgba[2], 1.)
        } else if instance.part == 0 && ambient_modulation {
            Vec3::from_array(pose.tint.map(f32::from)).extend(1.)
        } else {
            Vec4::new(64., 64., 64., 0.)
        };
        if ambient_modulation
            && echo_color.is_none()
            && instance.part == 0
            && let Some((_, n, a)) = future
        {
            ambient_color = ambient_color.lerp(
                Vec3::from_array(n.field_model_pose().tint.map(f32::from)).extend(1.),
                a,
            );
        }
        let light = session.character_light(instance.actor);
        let (mut light_position, mut shades) = light_uniforms(&light, actor, world);
        if let Some((s, actor, alpha)) = future {
            let next_light = s.character_light(instance.actor);
            let next_world = &s.events.world;
            let (position, colors) = light_uniforms(&next_light, actor, next_world);
            let same_anchor = match (&light.position, &next_light.position) {
                (LightPosition::Relative(_), LightPosition::Relative(_))
                | (LightPosition::World(_), LightPosition::World(_)) => true,
                (LightPosition::Actor { id, .. }, LightPosition::Actor { id: next_id, .. }) => {
                    id == next_id
                        && world
                            .field_model_actor(*id)
                            .zip(next_world.field_model_actor(*id))
                            .is_some_and(|(a, b)| prediction::continuous_actor(a, b))
                }
                _ => false,
            };
            if same_anchor {
                light_position = light_position.lerp(position, alpha);
            }
            for (shade, color) in shades.iter_mut().zip(colors) {
                *shade = shade.lerp(color, alpha);
            }
        }
        let mut glow_scale = save_point
            .filter(|_| !sealed)
            .map_or(1., |(_, p)| p.glow_scale);
        if !sealed
            && save_point.is_some()
            && let Some((s, _, alpha)) = future
            && let Some((_, next)) = save_point_for_actor(&s.events.world, instance.actor)
            && next.is_open(&s.events.world.event_flags)
        {
            glow_scale += (next.glow_scale - glow_scale) * alpha;
        }
        *transform = actor_transform(actor, instance.actor, instance.pass, world, wing_echo);
        for (index, material) in part.spec.materials.iter().enumerate() {
            let tint = tint
                * part
                    .spec
                    .outline_color_for(material)
                    .map_or(Vec4::ONE, |color| {
                        Vec4::from_array(color.map(|c| f32::from(c) / 255.))
                    });
            let mut offsets = Vec4::ZERO;
            for (stage, binding) in [&material.color, &material.multiply]
                .into_iter()
                .enumerate()
            {
                let Some(binding) = binding else { continue };
                if let Some(layer) = &wing_layer
                    && binding.texture == layer.uv_texture
                {
                    offsets[stage * 2] += layer.uv_offset;
                }
                let Some(channels) = &part.spec.appearance else {
                    continue;
                };
                let v = &mut offsets[stage * 2 + 1];
                if let Some(variant) = &channels.variant
                    && variant.texture == binding.texture
                {
                    *v += pose.texture_variant_offset(variant.frames);
                }
                if channels.eyes == Some(binding.texture) {
                    let frame = match session.events.eye_frame(actor) {
                        Ok(frame) => frame,
                        Err(error) => {
                            failures.fatal("field eye animation", anyhow::Error::msg(error));
                            return;
                        }
                    };
                    *v += f32::from(frame) / 16.;
                    applied.ack(Request::Eyes(instance.actor));
                }
                if channels.mouth == Some(binding.texture) {
                    let frame = match pose.mouth {
                        Some(Face::Frame(frame)) => frame,
                        _ if session.talking.contains_key(&instance.actor) => effects
                            .mouth_frame(tick.saturating_sub(session.talking[&instance.actor])),
                        Some(Face::Blink) => effects.mouth_frame(tick),
                        _ => 0,
                    };
                    *v += f32::from(frame) / 8.;
                    applied.ack(Request::Mouth(instance.actor));
                }
                if channels.costume == Some(binding.texture) {
                    *v += f32::from(pose.costume_frame) / 4.;
                }
            }
            for (index, animation) in art.texture_animations.iter().enumerate() {
                if animation.actor.resolve(&world.texture_bindings) != instance.actor {
                    continue;
                }
                let texture = animation.texture.resolve(&world.texture_bindings);
                let Some(current) = world.texture_animation_states.get(index) else {
                    continue;
                };
                let next = future.and_then(|(session, _, alpha)| {
                    Some((
                        session.events.world.texture_animation_states.get(index)?,
                        alpha,
                    ))
                });
                let uv = current.render_offset(&animation.motion, next);
                for (stage, binding) in [&material.color, &material.multiply]
                    .into_iter()
                    .enumerate()
                {
                    if binding
                        .as_ref()
                        .is_some_and(|b| b.texture as i32 == texture)
                    {
                        offsets[stage * 2] += uv[0];
                        offsets[stage * 2 + 1] += uv[1];
                    }
                }
            }
            // Offsets follow the coordinates of a texture stored at another size.
            for (stage, binding) in [&material.color, &material.multiply]
                .into_iter()
                .enumerate()
            {
                if let Some(binding) = binding {
                    let scaled = binding.scaled([offsets[stage * 2], offsets[stage * 2 + 1]]);
                    (offsets[stage * 2], offsets[stage * 2 + 1]) = (scaled[0], scaled[1]);
                }
            }
            let scales = [&material.color, &material.multiply].map(|binding| {
                if binding.as_ref().is_some_and(|b| b.texture == 1) {
                    glow_scale
                } else {
                    1.
                }
            });
            let uv_scales = Vec4::new(1., scales[0], 1., scales[1]);
            let toon_ramp = art.toon_ramp_for(
                instance.resource,
                instance.part,
                material,
                pose.toon_lighting.map(i32::from),
            );
            let depth_write = material.depth_write && pose.depth_write;
            let blend = pose.blend.or_else(|| {
                if save_point.is_some() && !sealed {
                    Some(Blend::Additive)
                } else {
                    crate::materials::scene_blend(material, tint.w < 1.)
                }
            });
            if surfaces.get(&instance.materials[index]).is_some_and(|s| {
                s.uv_offsets != offsets
                    || s.uv_scales != uv_scales
                    || s.tint != tint
                    || s.ambient_color != ambient_color
                    || s.ambient_modulation != ambient_modulation
                    || s.depth_write != depth_write
                    || s.blend != blend
                    || s.field_light != light_position
                    || s.shade_colors != shades
                    || s.scenery_lighting != scenery_lighting
                    || s.toon_ramp != toon_ramp
                    || s.vertex_alpha != actor.ring_station
                    || s.clamp_color != actor.ring_station
            }) {
                let mut surface = surfaces.get_mut(&instance.materials[index]).unwrap();
                surface.uv_offsets = offsets;
                surface.uv_scales = uv_scales;
                surface.tint = tint;
                surface.ambient_color = ambient_color;
                surface.ambient_modulation = ambient_modulation;
                surface.depth_write = depth_write;
                surface.blend = blend;
                surface.field_light = light_position;
                surface.shade_colors = shades;
                surface.scenery_lighting = scenery_lighting;
                surface.toon_ramp = toon_ramp;
                surface.vertex_alpha = actor.ring_station;
                surface.clamp_color = actor.ring_station;
            }
        }
        // Fades can stop at one byte of opacity; omit the whole model so it
        // cannot leave invisible depth coverage behind.
        *visibility = if tint.w > 1. / 255.
            && pose.visible()
            && world.tick >= actor.visible_from
            && !actor.animation_culled
            && wing_layer.as_ref().is_none_or(|layer| layer.visible)
            && !(sealed && instance.pass != 0)
        {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        let animation = actor.field_model_animation().and_then(|a| {
            instance
                .clip_index(a, &part.spec.clips)
                .map(|index| (a, index))
        });
        let fixed_stage = if save_point.is_some() {
            Some(Layer::FieldOverlay(0))
        } else if (SCENERY_RESOURCE_BASE..=SCENERY_RESOURCE_BASE + u32::from(u16::MAX))
            .contains(&instance.resource)
        {
            Some(Layer::Scene(0))
        } else {
            None
        };
        let pass_order = u32::from(instance.pass) * MODEL_DRAW_SPAN;
        let draw_order = |index: usize| {
            let layer = fixed_stage.unwrap_or_else(|| {
                Layer::field_actor(pose.draw_layer, ActorPhase::for_material(&part.spec, index))
            });
            DrawOrder::field_model(
                layer,
                actor_order,
                part.spec.materials[index].draw_order + pass_order,
            )
        };
        if !instance.prepared {
            for (node_index, (node, &entity)) in
                model.data.nodes.iter().zip(&model.nodes).enumerate()
            {
                if instance.part == 0
                    && node.name.as_ref().is_some_and(|name| {
                        part.spec
                            .bone_names
                            .get(usize::from(art.shadows.spec.anchor_node))
                            // Single-node props use their root as the shadow anchor.
                            .or_else(|| part.spec.bone_names.first())
                            .is_some_and(|bone| name.as_str() == bone)
                    })
                {
                    instance.shadow_anchor = Some(entity);
                }
                if let Some(draw) = &node.draw {
                    let index = match draw.slot.index(instance.materials.len()) {
                        Ok(index) => index,
                        Err(error) => {
                            commands.entity(entity).insert(Visibility::Hidden);
                            if !failures.skip(
                                "field mesh rendering",
                                error.context(format!("actor {}", instance.actor)),
                            ) {
                                return;
                            }
                            continue;
                        }
                    };
                    instance.geometry.push((node_index, entity));
                    commands.entity(entity).insert((
                        MeshMaterial3d(instance.materials[index].clone()),
                        ActorGeometry(instance.actor),
                        draw_order(index),
                    ));
                }
            }
            instance.prepared = !model.nodes.is_empty();
        }
        let animated_hidden = super::field_animation::hidden_joints(part, actor, &instance, world);
        let hidden_nodes = &actor.appearance.hidden_nodes;
        for &(node_index, entity) in &instance.geometry {
            let node = &model.data.nodes[node_index];
            let material = node.draw.as_ref().expect("bound model draw").slot.0;
            if let Ok(mut order) = draw_orders.get_mut(entity) {
                let next = draw_order(material);
                if *order != next {
                    *order = next;
                }
            }
            // Check every ancestor because a script can hide a group
            // whose meshes all belong to child joints.
            let hidden = (!hidden_nodes.is_empty() || !animated_hidden.is_empty())
                && model.data.bone_chain(node).any(|joint| {
                    hidden_nodes.contains(&(joint as u16)) || animated_hidden.contains(&joint)
                });
            let visibility = if hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            if let Ok(mut current) = node_visibility.get_mut(entity)
                && *current != visibility
            {
                *current = visibility;
            }
        }
        instance.active_clip = animation.map(|(_, index)| index);
        if instance.prepared && instance.geometry.len() == model.draws().count() {
            applied.ack(Request::Actor(instance.actor, instance.part));
            if let Some((index, _)) = save_point {
                applied.ack(Request::SavePoint(index, instance.pass));
            }
        }
    }
}
#[cfg(test)]
#[path = "field_view/input_tests.rs"]
mod input_tests;

pub fn capture_classroom(root: &Path, output: &Path, tick: Option<u32>) -> Result<()> {
    capture_field(
        root,
        output,
        CaptureTarget {
            at: tick.map_or(CaptureMoment::Control, |update| CaptureMoment::Tick {
                update,
            }),
            ..Default::default()
        },
    )
}

pub fn capture_classroom_probe(
    root: &Path,
    output: &Path,
    probe: &super::ClassroomProbe,
) -> Result<()> {
    capture_field(
        root,
        output,
        CaptureTarget {
            probe: Some(probe),
            ..Default::default()
        },
    )
}

pub fn capture_setup(
    root: &Path,
    output: &Path,
    tick: u32,
    preferences: Option<&resonance_content::menu_data::CustomizeSettings>,
) -> Result<()> {
    capture_field(
        root,
        output,
        CaptureTarget {
            scene: FieldScene::NewGame,
            at: CaptureMoment::Tick { update: tick },
            preferences,
            ..Default::default()
        },
    )
}

pub fn capture_dialogue(
    root: &Path,
    output: &Path,
    prefix: &str,
    hold_ticks: u32,
    preferences: Option<&resonance_content::menu_data::CustomizeSettings>,
) -> Result<()> {
    capture_field(
        root,
        output,
        CaptureTarget {
            at: CaptureMoment::Dialogue {
                prefix: prefix.into(),
                hold_updates: hold_ticks,
            },
            preferences,
            ..Default::default()
        },
    )
}

fn capture_field(root: &Path, output: &Path, target: CaptureTarget<'_>) -> Result<()> {
    capture_field_cached(&mut FieldSequenceRenderer::new(root)?, output, target)
}

/// Consecutive frames from real scripts; no audio device or movie decoder.
pub fn capture_field_sequence(root: &Path, output: &Path, sequence: &FieldSequence) -> Result<()> {
    FieldSequenceRenderer::new(root)?.capture(output, sequence)
}

#[derive(Default)]
struct CaptureTarget<'a> {
    scene: FieldScene,
    at: CaptureMoment,
    probe: Option<&'a super::ClassroomProbe>,
    preferences: Option<&'a resonance_content::menu_data::CustomizeSettings>,
    sequence: Option<&'a FieldSequence>,
}

/// Reuse prepared field data while giving each comparison a fresh simulation and renderer.
pub struct FieldSequenceRenderer {
    root: PathBuf,
    library: resonance_content::library::Library,
    packages: BTreeMap<resonance_content::field::document::Key, super::new_game::FieldPackage>,
}
impl FieldSequenceRenderer {
    pub fn new(root: &Path) -> Result<Self> {
        let root = fs::canonicalize(root)?;
        Ok(Self {
            library: resonance_content::library::Library::open(&root, &[])?,
            root,
            packages: BTreeMap::new(),
        })
    }
    pub fn capture(&mut self, output: &Path, sequence: &FieldSequence) -> Result<()> {
        sequence.validate()?;
        capture_field_cached(
            self,
            output,
            CaptureTarget {
                scene: sequence.scene.clone(),
                at: sequence.at.clone(),
                probe: sequence.probe.as_ref(),
                sequence: Some(sequence),
                ..Default::default()
            },
        )
    }
}
fn capture_field_cached(
    renderer: &mut FieldSequenceRenderer,
    output: &Path,
    target: CaptureTarget<'_>,
) -> Result<()> {
    let resolution = target.sequence.map_or(Default::default(), |s| s.resolution);
    let setup_prompt = matches!(target.scene, FieldScene::NewGame);
    let (dialogue_prefix, dialogue_hold_ticks) = match &target.at {
        CaptureMoment::Dialogue {
            prefix,
            hold_updates,
        } => {
            ensure!(
                !prefix.is_empty() && *hold_updates <= 3600,
                "invalid dialogue checkpoint"
            );
            (Some(prefix.as_str()), *hold_updates)
        }
        _ => (None, 0),
    };
    let probe = target.probe;
    let checkpoint = target.scene.checkpoint();
    let scene_entry = matches!(target.scene, FieldScene::Arrival { .. });
    let (mut assets, mut session, files) = if setup_prompt {
        let entry = super::new_game::Session::capture_start(
            &renderer.library,
            None,
            None,
            &mut Default::default(),
            Default::default(),
            || false,
        )?;
        {
            let super::new_game::Scene::Field(field) = entry.scene else {
                unreachable!()
            };
            (
                field.package.assets.clone(),
                field.session,
                field.package.files.clone(),
            )
        }
    } else {
        let map = match checkpoint {
            Some(checkpoint) => checkpoint.field.clone(),
            None => renderer
                .library
                .native_key::<resonance_content::field::document::Definition>(
                    symphonia_constants::FieldId::Iselia0340.into(),
                )?,
        };
        if let std::collections::btree_map::Entry::Vacant(entry) =
            renderer.packages.entry(map.clone())
        {
            entry.insert(super::new_game::FieldPackage::capture(
                &renderer.library,
                &map,
                &mut Default::default(),
                || false,
                resonance_content::diagnostics::Diagnostics::new(true),
            )?);
        }
        let mut package = renderer.packages[&map].clone();
        if let Some(script) = target.scene.script() {
            package.program = resonance_game::field::PreparedProgram::decode(
                &script
                    .iter()
                    .flat_map(|v| v.to_be_bytes())
                    .collect::<Vec<_>>(),
            )?;
        }
        let assets = package.assets.clone();
        let entry = if let Some(checkpoint) = checkpoint {
            let data = package.data.clone();
            let available_fields = package.files.catalogue()?.clone();
            if scene_entry {
                ensure!(
                    checkpoint.position.iter().all(|v| v.is_finite())
                        && checkpoint.heading.is_finite()
                        && (0.0..360.0).contains(&checkpoint.heading),
                    "invalid scene entry location"
                );
                // Scripted arrivals can start above the floor; they are not saves.
                resonance_game::field::FieldEntry {
                    allow_incomplete_scripts: checkpoint.allow_incomplete_scripts,
                    play_time: resonance_game::clock::PlayTime::resume(checkpoint.played_ticks),
                    persistent: checkpoint.progress.clone().into_state(&data)?,
                    data: Some(data),
                    available_fields,
                    position: checkpoint.position,
                    heading: checkpoint.heading,
                    camera: checkpoint
                        .camera
                        .clone()
                        .map(resonance_game::field::CameraEntry::Restore),
                    ..Default::default()
                }
            } else {
                checkpoint.clone().entry(&assets, data, available_fields)?
            }
        } else {
            resonance_game::field::FieldEntry {
                persistent: resonance_events::PersistentState {
                    party: Some(resonance_events::party::Party::new(
                        &package.data,
                        Default::default(),
                    )?),
                    ..Default::default()
                },
                available_fields: package.files.catalogue()?.clone(),
                ..Default::default()
            }
        };
        let mut session = package.enter(entry)?;
        if let Some(checkpoint) = checkpoint.filter(|_| !scene_entry) {
            let data = session
                .events
                .resources()
                .session_data
                .clone()
                .context("capture session data missing")?;
            super::new_game::initialize_checkpoint(&mut session, checkpoint, &data)?;
        }
        (assets, session, package.files.clone())
    };
    let target_dialogue = |player: &resonance_game::dialogue::DialoguePlayer| {
        dialogue_prefix.is_some_and(|prefix| {
            !player.closed
                && player.operation.is_pending()
                && player.current().text().starts_with(prefix)
        })
    };
    let reached = |session: &FieldSession| match &target.at {
        CaptureMoment::Control => session.events.world.input_enabled,
        CaptureMoment::Tick { update } => session.events.tick() >= *update,
        CaptureMoment::Dialogue { .. } => session
            .dialogue
            .values()
            .any(|p| target_dialogue(p) && p.fully_revealed() && p.accepts_input()),
    };
    let mut ready_since = BTreeMap::new();
    for update in 0..20000 {
        if reached(&session) {
            break;
        }
        if let Some(movie) = &session.events.world.movie
            && movie.operation.is_pending()
        {
            movie.operation.complete(None).map_err(anyhow::Error::msg)?;
        }
        let interact = !setup_prompt
            && session.dialogue.values().any(|player| {
                if player.closed
                    || player.persistent
                    || target_dialogue(player)
                    || !player.voice_finished()
                    || !player.fully_revealed()
                {
                    return false;
                }
                let since = ready_since
                    .entry((player.operation.id(), player.page))
                    .or_insert(update);
                update - *since >= 120
            });
        if let Some(camera) = &mut session.events.world.field_camera {
            camera.view_aspect_ratio = resolution.aspect();
        }
        session.events.world.audio_commands.clear();
        session.step(FieldInput {
            pressed_buttons: Buttons::default().with(Button::Accept, interact),
            ..Default::default()
        })?;
    }
    ensure!(reached(&session), "classroom checkpoint was not reached");
    for _ in 0..dialogue_hold_ticks {
        session.step(FieldInput::default())?;
        session.events.world.audio_commands.clear();
    }
    if let Some(probe) = probe {
        probe.apply(&mut session)?;
    }
    let preferences = target
        .preferences
        .or_else(|| probe.and_then(|p| p.preferences.as_ref()));
    if let Some(preferences) = preferences {
        preferences.validate()?;
        let data = session
            .events
            .resources()
            .session_data
            .clone()
            .context("capture session data missing")?;
        let party = session
            .events
            .world
            .party
            .get_or_insert(resonance_events::party::Party::new(
                &data,
                Default::default(),
            )?);
        party.settings.preferences = preferences.clone();
    }
    if target
        .sequence
        .is_some_and(|sequence| sequence.isolation.is_some())
    {
        assets.panorama = None;
        assets.water = None;
    }
    let mut app = App::new();
    super::loading::install(&mut app, files.library());
    *app.world()
        .resource::<super::loading::Resident>()
        .files
        .write()
        .unwrap() = Some(files.clone());
    app.world()
        .resource::<super::loading::Resident>()
        .active
        .store(true, std::sync::atomic::Ordering::Release);
    app.add_plugins(
        super::renderer::default_plugins()
            .set(AssetPlugin {
                file_path: renderer.root.to_string_lossy().into_owned(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            // Capture readiness must observe the completed preceding render.
            .disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>()
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>(),
    )
    .add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(
        std::time::Duration::ZERO,
    ))
    .add_plugins((
        super::materials::install_surface_material,
        super::materials::install_output_materials,
    ))
    .add_plugins(FieldRendering)
    .init_resource::<super::scene::SampledImages>()
    .insert_resource(Session(session))
    .insert_resource(Manifest(assets))
    .insert_resource(Root { files })
    .insert_resource(super::display::OutputStage::Framebuffer)
    .insert_resource(super::display::Display(resolution))
    .insert_resource(Checkpoint {
        output: output.into(),
        since: Instant::now(),
        settled: 0,
        requested: false,
        probe: probe.cloned(),
        dialogue_hold_ticks,
    })
    .insert_resource(ClearColor(Color::BLACK))
    .add_systems(Startup, (setup, super::display::initialize).chain())
    .add_systems(
        Update,
        (
            scene_systems().in_set(FieldPreparation),
            super::skin_bounds,
            capture.run_if(not(resource_exists::<sequence::Recording>)),
        )
            .chain(),
    );
    super::renderer::configure(&mut app);
    super::field_warm::install_capture(&mut app);
    let failure = target
        .sequence
        .map(|s| sequence::install(&mut app, output, s))
        .transpose()?;
    let exit = app.run();
    if let Some(failure) = failure {
        failure.result()?;
    }
    ensure!(exit == AppExit::Success, "field capture failed");
    Ok(())
}

#[allow(clippy::too_many_arguments)] // Device-free capture's asset and render-target setup.
fn setup(
    mut commands: Commands,
    server: Res<AssetServer>,
    formats: Option<Res<CompressedImageFormatSupport>>,
    manifest: Res<Manifest>,
    session: Res<Session>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut outputs: ResMut<Assets<TitleOutput>>,
    root: Res<Root>,
    mut ui_materials: ResMut<Assets<super::field_ui::Surface>>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    display: Res<super::display::Display>,
    device: Res<bevy::render::renderer::RenderDevice>,
    mut exit: crate::diagnostics::Fatal,
) {
    let size = match display.0.validate(device.limits().max_texture_dimension_2d) {
        Ok(()) => display.0,
        Err(error) => {
            exit.fail("field render resolution", error);
            super::Resolution::default()
        }
    };
    let effects = super::field_effects::Artwork::load(
        &manifest.0,
        &server,
        &mut meshes,
        &mut surfaces,
        &root.files,
        None,
    )
    .expect("validated cooked field effects");
    commands.insert_resource(effects);
    let mut ui = super::field_ui::Artwork::load_with(
        &manifest.0,
        &server,
        &mut ui_materials,
        &mut images,
        formats.map_or(CompressedImageFormats::NONE, |formats| formats.0),
        &root.files,
        &crate::field_ui::Resident::default(),
    )
    .expect("validated cooked dialogue artwork");
    ui.prepare(&mut commands, &mut ui_materials);
    commands.insert_resource(ui);
    let (source, quad) = crate::display::Targets::capture(
        &mut commands,
        &mut images,
        &mut meshes,
        &mut outputs,
        size,
    );
    commands.entity(quad).insert(super::display::OutputQuad);
    let camera = session.0.events.world.field_camera.as_ref().unwrap();
    commands.spawn((
        Camera3d {
            depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::TEXTURE_BINDING)
                .into(),
            ..default()
        },
        Msaa::Off,
        RenderTarget::Image(source.into()),
        super::FieldCamera,
        Camera {
            order: -1,
            ..default()
        },
        camera_transform(camera),
        Projection::custom(TitleProjection(PerspectiveProjection {
            fov: camera.fov_degrees().to_radians(),
            aspect_ratio: size.aspect(),
            near: super::camera::FIELD_NEAR,
            far: super::camera::FIELD_FAR,
            ..default()
        })),
    ));
    commands.insert_resource(load_art(&manifest.0, &server));
}

#[allow(clippy::too_many_arguments)] // Snapshot readiness, actor evidence, and GPU readback.
fn capture(
    mut commands: Commands,
    mut checkpoint: ResMut<Checkpoint>,
    art: Res<Art>,
    parts: Query<&ActorPart>,
    framebuffer: Res<super::Framebuffer>,
    ready: Res<super::RenderReady>,
    refraction: Res<super::field_refraction::Ready>,
    session: Res<Session>,
    dialogue_art: Res<super::field_ui::Artwork>,
    mut exit: crate::diagnostics::Fatal,
    roots: Query<(Entity, &ActorPart)>,
    children: Query<&Children>,
    bones: Query<(&Name, &Transform, &GlobalTransform)>,
) {
    if checkpoint.requested {
        return;
    }
    if checkpoint.since.elapsed().as_secs() > 120 {
        exit.fail("classroom capture", anyhow::anyhow!("timed out"));
        return;
    }
    if !art.ready
        || art.gpu.is_none()
        || parts.is_empty()
        || parts.iter().any(|p| !p.prepared)
        || !ready.0.load(std::sync::atomic::Ordering::Acquire)
        || !refraction.get()
    {
        checkpoint.settled = 0;
        return;
    }
    checkpoint.settled += 1;
    if checkpoint.settled < 20 {
        return;
    }
    checkpoint.requested = true;
    let path = checkpoint.output.clone();
    let nodes = |root| {
        children
            .iter_descendants(root)
            .filter_map(|entity| bones.get(entity).ok())
            .map(|(name, local, global)| {
                serde_json::json!({"name":name.as_str(),
            "translation":local.translation.to_array(),"rotation":local.rotation.to_array(),
            "world":global.to_matrix().to_cols_array()})
            })
    };
    let pose_nodes: Vec<_> = roots
        .iter()
        .filter(|(_, p)| p.actor == 1 && p.part == 0)
        .flat_map(|(root, _)| nodes(root))
        .collect();
    let actor_poses: Vec<_> = roots.iter().filter(|(_,p)|p.part==0)
        .map(|(root,p)| serde_json::json!({"actor":p.actor,"nodes":nodes(root).collect::<Vec<_>>()})).collect();
    let state = serde_json::json!({"kind":"classroom-development-checkpoint","audio_device":false,"tick":session.0.events.tick(),
        "registered_probe":checkpoint.probe,
        "billboards":session.0.events.world.billboards.iter().map(|(id,p)|serde_json::json!({"id":id,"age":session.0.events.tick()-p.born,"position":p.position,"size":p.size,"size_delta":p.size_delta,"rotation":p.rotation,"angular_velocity":p.angular_velocity,"alpha":p.alpha(session.0.events.tick())})).collect::<Vec<_>>(),
        "dialogue_hold_ticks":checkpoint.dialogue_hold_ticks,
        "dialogue_preferences":session.0.events.world.party.as_ref().map(|p|&p.settings.preferences),
        "dialogue_layouts":dialogue_art.diagnostic_layouts(&session.0),
        "actor_poses":actor_poses,
        "controlled_pose":pose_nodes,
        "dialogue": session.0.dialogue.iter().filter(|(_,p)| !p.closed).map(|(slot,p)|serde_json::json!({"slot":slot,"visible":p.visible,"text":p.current().glyphs.iter().take(p.visible).map(|g|g.character).collect::<String>()})).collect::<Vec<_>>(),
        "actors":session.0.events.world.actors.iter().map(|(id,a)|serde_json::json!({"id":id,"position":a.position,"heading":a.heading,"animation":a.animation.as_ref().map(|a|serde_json::json!({"resource":a.resource,"slot":a.slot,"start_tick":a.start_tick,"sample":a.sample(session.0.events.tick(),0,a.duration_ticks as f32)}))})).collect::<Vec<_>>(),
        "input_enabled":session.0.events.world.input_enabled,"camera":session.0.events.world.field_camera.as_ref().map(|c|serde_json::json!({"position":c.position,"target":c.target,"fov_degrees":c.fov_degrees()}))});
    commands.spawn(Screenshot(framebuffer.0.clone())).observe(
        move |event: On<ScreenshotCaptured>, mut exit: crate::diagnostics::Fatal| {
            match crate::screenshot::write(&event.image, &path, Some(&state)) {
                Ok(()) => {
                    exit.success();
                }
                Err(error) => {
                    exit.fail("classroom capture failed", error);
                }
            }
        },
    );
}

#[derive(Resource)]
struct Checkpoint {
    output: PathBuf,
    since: Instant,
    settled: u32,
    requested: bool,
    probe: Option<super::ClassroomProbe>,
    dialogue_hold_ticks: u32,
}
#[derive(Resource)]
struct Manifest(FieldAssets);
#[derive(Resource)]
struct Root {
    files: std::sync::Arc<resonance_content::prepared::Files>,
}

fn light_uniforms(
    light: &resonance_events::effect::CharacterLight,
    actor: &resonance_events::Actor,
    world: &resonance_events::GameWorld,
) -> (Vec4, [Vec4; 2]) {
    let position = match light.position {
        LightPosition::Relative(p) => {
            Vec3::from_array(p) + Vec3::from_array(actor.field_model_pose().position)
        }
        LightPosition::World(p) => Vec3::from_array(p),
        LightPosition::Actor { id, height } => {
            world.field_model_actor(id).map_or(Vec3::ZERO, |a| {
                Vec3::from_array(a.field_model_pose().position) + Vec3::Z * height
            })
        }
    }
    .extend(f32::from(light.strength));
    // Quantize each endpoint to native five-bit colors before interpolating.
    let shades = [light.shade, light.bright].map(|c| {
        Vec3::from_array(c.map(|v| {
            let v = v >> 3;
            f32::from((v << 3) | (v >> 2)) / 255.
        }))
        .extend(1.)
    });
    (position, shades)
}
