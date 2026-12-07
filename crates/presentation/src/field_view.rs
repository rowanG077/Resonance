//! Field scene instances: shared cooked assets, independent actor state.
use crate::{model_asset::asset_ready, native::DistanceFog};
use resonance_content::requirements;
#[path = "field_backdrop.rs"]
mod backdrop;
#[cfg(test)]
mod interpolation_tests;
#[path = "field_lighting.rs"]
mod lighting;
pub(crate) mod observer;
#[path = "field_panorama.rs"]
mod panorama;
pub(crate) mod prediction;
#[path = "field_shadow.rs"]
mod shadows;
pub(crate) use shadows::Shared as SharedShadows;
#[path = "field_water.rs"]
pub(crate) mod water;
use super::{
    draw_order::{ActorPhase, DrawOrder, Layer},
    field_audit::{self as audit, Applied, Request},
    field_effects, field_model_particles, field_ui, field_weapons,
    materials::{TitleOutput, TitleSurface},
    new_game::{FieldPackage, Session},
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::{
    camera::{RenderTarget, visibility::RenderLayers},
    render::{
        render_resource::TextureUsages,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};
use bevy::{
    ecs::system::SystemParam,
    image::{CompressedImageFormatSupport, CompressedImageFormats},
    prelude::*,
};
pub(super) use prediction::Prediction;
use resonance_content::field::{
    DrawStage, FieldAssets, MODEL_DRAW_SPAN, SCENERY_RESOURCE_BASE,
    document::{Model, ModelKey},
};
use resonance_content::library::Library;
use resonance_content::menu_data::CustomizeSettings;
use resonance_events::effect::Blend;
use resonance_events::input::{Button, Buttons};
use resonance_events::{Face, effect::LightPosition};
use resonance_game::field::{FieldEntry, FieldInput, FieldSession};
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
        if let Err(error) = field.recover_menu_render_failure() {
            self.fatal("closing casino", error);
            return false;
        }
        true
    }

    fn require<T>(&mut self, scope: &str, result: Result<T>) -> Option<T> {
        result.map_err(|error| self.fatal(scope, error)).ok()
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

pub(super) type State<'w> = Res<'w, Session>;

fn has_session(state: Option<State>, recovery: Option<Res<RecoverField>>) -> bool {
    recovery.is_none() && state.is_some_and(|s| s.is_field())
}

pub(super) fn visibility(show: bool) -> Visibility {
    if show {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}
pub(super) struct FieldPlugin;
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct FieldPreparation;
impl Plugin for FieldPlugin {
    fn build(&self, app: &mut App) {
        prediction::install(app);
        schedule_controls(app, gather_controls);
        app.add_plugins(FieldRendering)
            .init_resource::<Controls>()
            .add_systems(
                Update,
                field_ui::subtitles
                    .after(super::movie::update)
                    .after(load_scene)
                    .run_if(super::battle::field_presenting),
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
                        load_scene,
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
        use super::{field_animation as animation, field_pose as model, field_weapons as weapons};
        app.init_resource::<weapons::EquipmentCache>();
        field_ui::install(app);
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
                (
                    (
                        sample_poses(),
                        field_model_particles::sync,
                        camera,
                        panorama::render,
                    )
                        .chain()
                        // The loading cover and scene fades scale this brightness.
                        .before(super::loading::black_hold),
                    (
                        super::secondary_motion::apply,
                        animation::prepare_prediction,
                        weapons::render,
                        weapons::physics_endpoints(),
                        animation::present::<false>,
                        model::attachments,
                        weapons::present(),
                        weapons::strings,
                        weapons::publish,
                        model::finish_models,
                        shadows::pose,
                        field_effects::render,
                        fog,
                        water::render,
                        actor_layers,
                        ui,
                    )
                        .chain()
                        // Publish rewritten effect/shadow meshes before render
                        // extraction sees their newly visible entities.
                        .before(bevy::asset::AssetEventSystems)
                        .before(bevy::transform::TransformSystems::Propagate),
                )
                    .chain()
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

// Battle return can remove actors after Update's preparation. Reconcile
// render entities before evaluating the resumed pose.
fn sample_poses() -> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::ScheduleSystem> {
    (retire_instances, shadows::sync, pose)
        .chain()
        .run_if(resource_exists::<Art>)
}
fn scene_systems() -> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::ScheduleSystem> {
    (
        prediction::update,
        field_weapons::prepare,
        prepare,
        audit::begin,
        (
            instances,
            field_weapons::instances,
            field_model_particles::spawn,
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
type Graphics = (Art, field_effects::Artwork);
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
        } else if water.reflects(actor.0, state.events.world.controlled_actor) {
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

/// Static draw metadata is resolved once per bound mesh. Actor bodies and
/// weapon replacements publish the same ordering without revisiting materials.
pub(super) struct ModelDraw {
    pub(super) entity: Entity,
    pub(super) slot: usize,
    node: usize,
    phase: ActorPhase,
    order: u32,
}

impl ModelDraw {
    pub(super) fn bind(
        commands: &mut Commands,
        actor: i32,
        part: &Part,
        model: &crate::model_asset::Instance,
        surfaces: &[Handle<TitleSurface>],
    ) -> Vec<Self> {
        let mut draws = Vec::new();
        model.bind_materials(commands, surfaces, |mut draw, node, slot| {
            draw.insert((ActorGeometry(actor), DrawOrder(Layer::Scene(0), 0, 0)));
            draws.push(Self {
                entity: draw.id(),
                node,
                slot,
                phase: ActorPhase::for_material(&part.spec, slot),
                order: part.spec.materials[slot].draw_order,
            });
        });
        draws
    }

    pub(super) fn order(
        &self,
        orders: &mut Query<&mut DrawOrder>,
        actor: usize,
        layer: i8,
        stage: Option<Layer>,
        pass: u32,
    ) {
        if let Ok(mut order) = orders.get_mut(self.entity) {
            let layer = stage.unwrap_or_else(|| Layer::field_actor(layer, self.phase));
            order.set_if_neq(DrawOrder::field_model(
                layer,
                actor,
                self.order + pass * MODEL_DRAW_SPAN,
            ));
        }
    }

    #[cfg(test)]
    pub(super) fn body(entity: Entity) -> Self {
        Self {
            entity,
            node: 0,
            slot: 0,
            phase: ActorPhase::Body,
            order: 0,
        }
    }
}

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
    pub(super) geometry: Vec<ModelDraw>,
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

    fn binding<'a>(
        &self,
        world: &resonance_events::GameWorld,
        actor: &resonance_events::Actor,
        art: &'a Art,
        surfaces: &Assets<TitleSurface>,
    ) -> Result<(usize, &'a Part)> {
        let order = world
            .actor_order()
            .iter()
            .position(|&id| id == self.actor)
            .with_context(|| format!("actor {} has no submission order", self.actor))?;
        let part = art
            .models
            .get(&self.resource)
            .and_then(|parts| parts.get(self.part))
            .filter(|_| Some(self.resource) == actor.model_resource())
            .with_context(|| format!("actor {} has an unavailable model binding", self.actor))?;
        ensure!(
            self.materials.len() == part.spec.materials.len()
                && self
                    .materials
                    .iter()
                    .all(|material| surfaces.contains(material)),
            "actor {} has an unavailable material",
            self.actor
        );
        Ok((order, part))
    }

    pub(super) fn primary_clip(
        &self,
        actor: &resonance_events::Actor,
        model: &Part,
    ) -> Option<usize> {
        self.clip_index(actor.field_model_animation()?, &model.spec.clips)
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
impl Art {
    /// Re-entering the same map can capture a different script and set of models.
    pub(super) fn belongs_to(&self, session: &Session) -> bool {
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
        (index == 0
            && material.color.is_some()
            && enabled.map_or_else(
                || {
                    self.models[&resource]
                        .iter()
                        .any(|part| part.spec.outline_color.is_some())
                },
                |value| value != 0,
            ))
        .then(|| self.toon_ramp.clone())
    }

    pub(super) fn shadow_binding(&self) -> Option<(Handle<Mesh>, Handle<TitleSurface>)> {
        self.shadows.binding()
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
    let Some(session) = world.get_resource::<Session>() else {
        return serde_json::json!([]);
    };
    let art = world.get_resource::<Art>();
    let surfaces = world.get_resource::<Assets<TitleSurface>>();
    serde_json::json!(session.events.world.save_points.iter().map(|point| {
        let passes: Vec<_> = art.and_then(|art| art.instances.get(&point.actor)).into_iter().flatten().filter_map(|&entity| {
            let part = world.get::<ActorPart>(entity)?;
            Some(serde_json::json!({
                "pass":part.pass, "clip":part.active_clip,
                "meshes":part.geometry.iter().filter_map(|draw| world.get::<GlobalTransform>(draw.entity))
                    .map(|transform| transform.to_matrix().to_cols_array()).collect::<Vec<_>>(),
                "materials":part.materials.iter().filter_map(|handle| surfaces.and_then(|surfaces| surfaces.get(handle)))
                    .map(|material| serde_json::json!({"uv_offsets":material.uv_offsets.to_array(),
                        "uv_scales":material.uv_scales.to_array(),"tint":material.tint.to_array()})).collect::<Vec<_>>()
            }))
        }).collect();
        serde_json::json!({"actor":point.actor,"resource":point.resource,"active":point.active,
            "born":point.born,"age":session.events.tick().saturating_sub(point.born),
            "glow_scale":point.glow_scale,"drawn":save_point_drawn(world, point.actor),"passes":passes})
    }).collect::<Vec<_>>())
}

pub(super) fn retire_models<M: Component>(world: &mut World) {
    let roots: Vec<_> = world
        .query_filtered::<Entity, With<M>>()
        .iter(world)
        .collect();
    for root in roots {
        world.despawn(root);
    }
}

/// A warm restart keeps meshes, clips, textures and compiled materials alive.
pub(super) fn reset_live(world: &mut World) {
    field_weapons::retire(world);
    retire_models::<field_model_particles::Part>(world);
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

/// A predicted field and a live field need the same actor and particle bindings.
#[derive(SystemParam)]
struct Models<'w, 's> {
    art: Option<Res<'w, Art>>,
    parts: Query<'w, 's, &'static ActorPart>,
    particles: Query<'w, 's, &'static crate::field_model_particles::Part>,
}
impl Models<'_, '_> {
    fn ready(&self, session: &Session) -> bool {
        let Some(art) = &self.art else { return false };
        let world = &session.events.world;
        art.ready
            && art.belongs_to(session)
            && art.has_actor_instances(world)
            && self.parts.iter().all(|part| part.prepared)
            && self.particles.iter().count()
                == world
                    .effects
                    .model_particles
                    .values()
                    .map(|p| art.models.get(&p.resource).map_or(1, Vec::len))
                    .sum::<usize>()
    }
}

pub(super) fn ready(world: &mut World) -> bool {
    let mut system =
        bevy::ecs::system::SystemState::<(Option<State>, Models, field_weapons::Readiness)>::new(
            world,
        );
    let (state, models, weapons) = system.get(world).expect("field readiness resources");
    state.as_ref().is_some_and(|session| {
        session.is_field() && weapons.ready(&session.events.world) && models.ready(session)
    })
}

pub(super) fn retire_live(world: &mut World) {
    if let Some(session) = world.get_resource::<Session>()
        && session.is_field()
        && world
            .get_resource::<Art>()
            .is_none_or(|art| art.belongs_to(session))
    {
        return;
    }
    field_weapons::retire(world);
    let art = world.remove_resource::<Art>();
    let ui = world.remove_resource::<field_ui::Artwork>();
    let effects = world.remove_resource::<field_effects::Artwork>();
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
        retire_models::<field_model_particles::Part>(world);
        ui.despawn(world);
        effects.despawn(world);
        art.retaining_output = false;
        if art.cacheable
            && let Some(cache) = art.cache.upgrade()
        {
            *cache.lock().unwrap() = Some((art, effects));
        }
    }
    if !world.contains_resource::<Session>() {
        world.insert_resource(field_weapons::EquipmentCache::default());
    }
}

/// Both restoration and headless capture use the exact same artwork, texture
/// formats and layout preparation. Only live scenes may recover a cached GPU
/// submission or delay unselected costumes.
#[allow(clippy::too_many_arguments)]
fn load_scene(
    mut commands: Commands,
    live: Option<Res<Session>>,
    capture: Option<Res<Checkpoint>>,
    art: Option<Res<Art>>,
    server: Res<AssetServer>,
    formats: Option<Res<CompressedImageFormatSupport>>,
    ui_resident: Res<field_ui::Resident>,
    shared_effects: Option<Res<field_effects::Shared>>,
    shared_shadows: Option<Res<SharedShadows>>,
    mut materials: ResMut<Assets<field_ui::Surface>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut controls: Option<ResMut<Controls>>,
    mut failures: Failures,
) {
    profile_span!("field live load");
    if art.is_some() {
        return;
    }
    let Some(session) = live.filter(|s| s.is_field()) else {
        return;
    };
    let package = session.field_package();
    let assets = &package.assets;
    let files = &package.menu.files;
    let formats = formats.map_or(CompressedImageFormats::NONE, |f| f.0);
    let ui = field_ui::Artwork::load_with(
        assets,
        &server,
        &mut materials,
        &mut images,
        formats,
        files,
        &ui_resident,
    );
    let Some(mut ui) = failures.require("field artwork preparation", ui) else {
        return;
    };
    ui.prepare(&mut commands, &mut materials);
    let cache = &package.graphics;
    if capture.is_none()
        && let Some((art, effects)) = cache.lock().unwrap().take()
    {
        commands.insert_resource(art);
        commands.insert_resource(ui);
        commands.insert_resource(effects);
        commands.remove_resource::<super::loading::FieldPrefetch>();
        controls.as_mut().unwrap().input = default();
        return;
    }
    let effects = field_effects::Artwork::load(
        package,
        &server,
        &mut meshes,
        &mut surfaces,
        shared_effects.as_deref(),
    );
    let Some(effects) = failures.require("field effect preparation", effects) else {
        return;
    };
    commands.insert_resource(effects);
    commands.insert_resource(ui);
    let mut art = if capture.is_none() {
        let selection = Costumes::live(&session.events.world, files);
        let Some(costumes) = failures.require("field costume selection", selection) else {
            return;
        };
        let mut art = load_art(assets, &server, costumes.parts(assets));
        art.cache = Arc::downgrade(cache);
        controls.as_mut().unwrap().clear_actions();
        art
    } else {
        load_art(assets, &server, Costumes::default().parts(assets))
    };
    if let Some(shared) = shared_shadows.as_deref() {
        art.shadows.reuse(shared);
    }
    commands.insert_resource(art);
}

pub(super) fn schedule_controls<M>(
    app: &mut App,
    system: impl IntoScheduleConfigs<bevy::ecs::system::ScheduleSystem, M> + Copy,
) {
    let replay = resource_exists::<super::saves::ScenarioInput>;
    app.add_systems(
        PreUpdate,
        system.after(bevy::input::InputSystems).run_if(not(replay)),
    )
    .add_systems(
        FixedPreUpdate,
        system.after(bevy::input::InputSystems).run_if(replay),
    );
}

#[derive(SystemParam)]
pub(super) struct Devices<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    pub pads: Query<'w, 's, &'static Gamepad>,
    previous: Local<'s, BTreeSet<resonance_content::input::PhysicalInput>>,
}
impl Devices<'_, '_> {
    pub fn read(&mut self) -> crate::input::PhysicalState {
        let mut physical = crate::input::PhysicalState::devices(&self.keys, &self.pads);
        physical.track_edges(&mut self.previous);
        physical
    }
}
impl crate::input::PhysicalState {
    pub(super) fn orders(&self, map: &resonance_content::input::Keymap) -> Vec2 {
        use resonance_content::input::StandardAction::*;
        let down = |action| f32::from(self.down(map, action));
        Vec2::new(
            down(OrderRight) - down(OrderLeft),
            down(OrderUp) - down(OrderCancel),
        )
    }
}
pub(super) fn gather_controls(
    mut devices: Devices,
    mut controls: ResMut<Controls>,
    testing: Option<Res<super::testing::Controls>>,
    mut session: Option<ResMut<Session>>,
    mut title: Option<ResMut<super::saves::title::TitleMenu>>,
    preferences: Option<Res<super::config::Preferences>>,
) {
    use resonance_content::input::StandardAction as A;
    let physical = devices.read();
    if testing.is_some_and(|c| c.paused || c.skipping) {
        *controls = Controls::default();
        return;
    }
    let capture = crate::input::active_menu(
        session.as_ref().and_then(|session| session.menu()),
        title.as_ref().map(|title| &title.0),
    )
    .filter(|(_, menu)| menu.needs_physical_capture())
    .map(|(_, menu)| {
        // The editor navigates on defaults, but records the current mapping.
        let settings = menu
            .preferences()
            .or_else(|| session.as_ref()?.menu()?.preferences());
        let party = session.as_ref().and_then(|s| s.events.world.party.as_ref());
        let map = settings
            .map(|s| &s.keymap)
            .unwrap_or_else(|| crate::input::active_keymap(None, party, preferences.as_deref()));
        physical.capture_inputs(map)
    });
    // Idle menus are reads, not simulation changes. Only a pending capture
    // receives mutable access and invalidates its owner's prediction.
    if let Some(inputs) = capture
        && let Some((_, mut menu)) = crate::input::active_menu(
            session.as_mut().and_then(|session| {
                session
                    .reborrow()
                    .filter_map_unchanged(|session| session.menu_mut())
            }),
            title
                .as_mut()
                .map(|title| title.reborrow().map_unchanged(|title| &mut title.0)),
        )
        && menu.capture_physical(&inputs)
    {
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
        .and_then(|session| session.events.world.party.as_ref());
    let map = crate::input::active_keymap(menu, party, preferences.as_deref());
    let preview = physical.camera(map);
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
    let previous_direction = controls.input.direction;
    controls.input.direction = (physical.movement(map) + physical.orders(map))
        .clamp_length_max(1.)
        .to_array();
    let mut held = Buttons::default();
    let mut tapped = Buttons::default();
    for (button, actions) in Button::ACTIONS {
        held = held.with(button, actions.iter().any(|&a| physical.down(map, a)));
        // A short stick deflection must survive between fixed updates. Digital
        // edges still count independently of the resolved movement vector.
        let direction = match button {
            Button::Left => Some((0, -1.)),
            Button::Right => Some((0, 1.)),
            Button::Up => Some((1, 1.)),
            Button::Down => Some((1, -1.)),
            _ => None,
        };
        let pressed = if let Some((axis, sign)) = direction {
            actions.iter().any(|&a| physical.digital_edge(map, a))
                || controls.input.direction[axis] * sign > 0.5
                    && previous_direction[axis] * sign <= 0.5
        } else {
            actions.iter().any(|&a| physical.edge(map, a))
        };
        tapped = tapped.with(button, pressed);
    }
    // Retain taps until the simulation consumes them, even across a press and release.
    controls.input.pressed_buttons = controls.input.pressed_buttons.union(tapped);
    controls.input.held_buttons = held;
    controls.input.run = !physical.down(map, A::Walk);
}

#[allow(clippy::too_many_arguments)] // The fixed update waits for CPU and GPU preparation.
pub(super) fn advance_live(
    mut session: Option<ResMut<Session>>,
    display: Res<super::display::Display>,
    art: Option<Res<Art>>,
    weapons: field_weapons::Readiness,
    mut ui: Option<ResMut<field_ui::Artwork>>,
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
        || session.events.world.blocked_by_movie()
        || session.events.world.field_transition.is_some()
        || session.events.battle_pending()
        || !session.events.world.resource_requests.is_empty()
    {
        controls.clear_actions();
        return;
    }
    let Some(art) = art.filter(|a| a.ready && a.belongs_to(session)) else {
        return;
    };
    if !weapons.ready(&session.events.world) {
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
    match ui.skit_ready(session.active_skit.as_ref(), &images, &server) {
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
    if parts.iter().any(|part| !part.prepared) || !art.has_actor_instances(&session.events.world) {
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
        && &memory.ui != session.menu_memory()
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
        && &memory.ui != session.menu_memory()
    {
        memory.ui.clone_from(session.menu_memory());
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
        && state.events.world.fog().is_some()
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
    if !state.ready_for_field {
        return;
    }
    clear.0 = Color::BLACK;
    let Some(camera) = &state.events.world.field_camera else {
        return;
    };
    for (mut transform, mut projection) in &mut cameras {
        *transform = prediction.camera_transform(camera);
        *projection = super::camera::field(
            prediction.camera_fov(camera).to_radians(),
            display.as_ref().map_or(4. / 3., |d| d.0.aspect()),
        );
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
    mut session: ResMut<Session>,
    server: Res<AssetServer>,
    mut prediction: Option<ResMut<Prediction>>,
    mut art: ResMut<field_ui::Artwork>,
    (display, mut credits): (
        Option<Res<super::display::Display>>,
        Option<ResMut<super::credits::Playback>>,
    ),
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<field_ui::Surface>>,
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
    if !session.ready_for_field {
        return;
    }
    let field = session.field();
    use Request::*;
    let world = &field.events.world;
    if !art.ready(&images) {
        if world
            .damage_numbers
            .samples(field.events.tick())
            .next()
            .is_some()
        {
            applied.loading(FieldDamage);
        }
        if field.menu_is_open() {
            applied.loading(Menu);
        }
        for &id in world.overlays.keys() {
            applied.record([Overlay(id), Actor(id, 0)], false);
        }
        for &slot in world.dialogue.keys() {
            applied.record([Dialogue(slot), Choice(slot)], false);
        }
        return;
    }
    let position = |entity| {
        transforms
            .compute_global_transform(entity)
            .ok()
            .map(|t| t.translation())
    };
    art.attached_positions.clear();
    let mut heads = BTreeMap::new();
    for (root, part, rig) in &roots {
        if part.part != 0 {
            continue;
        }
        let id = part.actor;
        if world
            .field_model_actor(id)
            .is_some_and(|a| a.attachment.is_some())
            && let Some(at) = position(root)
        {
            art.attached_positions.insert(id, at);
        }
        // A streamed actor's bind pose is not the dialogue attachment pose.
        // Sample this tick's animation before retaining the attachment height.
        let is_head = |&entity: &Entity| {
            names
                .get(entity)
                .is_ok_and(|n| n.as_str().starts_with("head"))
        };
        if rig.sampled
            && let Some(at) = children
                .iter_descendants(root)
                .find(is_head)
                .and_then(position)
        {
            heads.insert(id, at);
        }
    }
    match art.render_overlays(world, prediction.as_deref_mut(), &mut commands) {
        Ok(handled) => {
            for id in handled {
                applied.record([Overlay(id), Actor(id, 0)], true);
            }
        }
        Err(e) => {
            if !failures.skip("field overlay rendering", e) {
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
        Ok(true) if field.menu_is_open() => applied.ack(Menu),
        Ok(true) => {}
        Ok(false) => applied.loading(Menu),
        Err(error) => {
            failures.menu_page(session.field_mut(), error);
            return;
        }
    }
    let skit = art.render_skit(
        crate::field_ui::Source::Field(field),
        prediction.as_deref(),
        &mut commands,
        &mut images,
        &mut materials,
        &server,
    );
    let Some(ready) = failures.require("field skit rendering", skit) else {
        return;
    };
    if !ready {
        return applied.loading(Skit);
    }
    if let Err(error) = art.render(
        field,
        credits.as_deref_mut(),
        prediction.as_deref_mut(),
        &heads,
        &mut commands,
        &mut materials,
    ) {
        failures.skip("field dialogue rendering", error);
        return;
    }
    if art.damage_visible() {
        applied.ack(FieldDamage);
    }
    if field.active_skit.is_some() {
        applied.ack(Skit);
    }
    let (world, dialogue) = field.dialogue_scene();
    for (&slot, request) in &world.dialogue {
        if !request.operation.is_pending() {
            continue;
        }
        if request.opening_actor.is_some() {
            applied.ack(Dialogue(slot));
        } else {
            let ready = dialogue
                .get(&slot)
                .is_some_and(|p| !p.closed && p.operation.id() == request.operation.id());
            applied.record([Dialogue(slot), Choice(slot)], ready);
        }
    }
}

/// Only alternative outfits are deferred. Selected variants load at entry or
/// on demand. Default outfits and non-costume models are always resident.
#[derive(Default)]
pub(super) struct Costumes(BTreeMap<u32, bool>);
impl Costumes {
    pub(super) fn for_party<'a>(
        library: &Library,
        selected: impl IntoIterator<Item = &'a ModelKey>,
    ) -> Result<Self> {
        let costumes = library.catalogue::<resonance_content::costumes::Entry>()?;
        let models = library.catalogue::<Model>()?;
        let mut defaults = BTreeSet::new();
        for initial in library
            .catalogue::<resonance_content::characters::Entry>()?
            .values()
            .filter_map(|c| c.initial.as_ref())
        {
            if let Some(model) = &costumes.get(&initial.costume)?.field {
                defaults.insert(model);
            }
        }
        let mut options = Self(
            costumes
                .values()
                .filter_map(|c| c.field.as_ref())
                .filter(|model| !defaults.contains(model))
                .map(|model| Ok((u32::try_from(models.resolve(model)?)?, false)))
                .collect::<Result<_>>()?,
        );
        for model in selected {
            options.select(u32::try_from(models.resolve(model)?)?);
        }
        Ok(options)
    }

    fn select(&mut self, model: u32) {
        if let Some(selected) = self.0.get_mut(&model) {
            *selected = true;
        }
    }
    fn live(
        world: &resonance_events::GameWorld,
        files: &resonance_content::prepared::Files,
    ) -> Result<Self> {
        let library = files
            .library()
            .context("field metadata namespace is unavailable")?;
        let party = world
            .party
            .as_ref()
            .map(|p| party_costume_keys(p, library))
            .transpose()?
            .unwrap_or_default();
        let mut options = Self::for_party(library, &party)?;
        for model in world
            .actors
            .values()
            .filter_map(|actor| actor.model_resource())
        {
            options.select(model);
        }
        Ok(options)
    }

    pub(super) fn parts<'a>(
        &self,
        field: &'a FieldAssets,
    ) -> impl Iterator<Item = (u32, &'a [resonance_content::ScenePart])> {
        field
            .actors
            .iter()
            .filter(move |actor| self.0.get(&actor.resource) != Some(&false))
            .map(|actor| (actor.resource, actor.parts.as_slice()))
            .chain(field.parts.iter().map(|part| {
                (
                    SCENERY_RESOURCE_BASE + u32::from(part.resource),
                    std::slice::from_ref(part),
                )
            }))
    }
}
pub(super) fn party_costume_keys(
    party: &resonance_events::party::Party,
    namespace: &Library,
) -> Result<BTreeSet<ModelKey>> {
    party
        .members
        .iter()
        .filter_map(|m| m.costume.field_model(namespace).transpose())
        .collect()
}

fn load_costumes(
    session: Option<Res<Session>>,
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
    let Some(costumes) = failures.require(
        "field costume selection",
        Costumes::live(&session.events.world, &files),
    ) else {
        return;
    };
    for actor in &session.field_assets().actors {
        if costumes.0.get(&actor.resource) == Some(&true)
            && !art.models.contains_key(&actor.resource)
            && !art.failed_models.contains(&actor.resource)
        {
            let parts = Part::group(&actor.parts, &server, &art.loads);
            art.models.insert(actor.resource, parts);
            art.begin_model_load(&resident);
        }
    }
}

pub(super) fn load_toon_ramp(
    field: &FieldAssets,
    server: &AssetServer,
    loads: &super::loading::LoadTasks,
) -> Handle<Image> {
    crate::model_asset::linear_image(server, field.toon_ramp.clone(), Some(loads))
}

fn load_art<'a>(
    manifest: &FieldAssets,
    server: &AssetServer,
    parts: impl Iterator<Item = (u32, &'a [resonance_content::ScenePart])>,
) -> Art {
    let loads = super::loading::LoadTasks::default();
    let models = parts
        .map(|(resource, parts)| (resource, Part::group(parts, server, &loads)))
        .collect();
    Art {
        cache: Weak::new(),
        cacheable: true,
        map: manifest.key.clone(),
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
pub(super) fn prepared_live_test_art(session: &Session, server: &AssetServer) -> Art {
    let mut art = prepared_test_art(session.field_assets(), server);
    art.cache = Arc::downgrade(&session.field_package().graphics);
    art
}

#[cfg(test)]
pub(super) fn prepared_test_art(manifest: &FieldAssets, server: &AssetServer) -> Art {
    let mut art = load_art(manifest, server, std::iter::empty());
    art.ready = true;
    art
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
            let resolved = part.plan.is_some();
            let loaded = part
                .resolve(&mut assets)
                .with_context(|| format!("model {resource}, {}", part.spec.mesh))?;
            if !resolved
                && let Some(plan) = &part.plan
                && *resource == SCENERY_RESOURCE_BASE + u32::from(part.spec.resource)
                && DrawStage::scenery(part.spec.resource) == Some(DrawStage::Foreground)
            {
                for (primitives, material) in
                    plan.layout.meshes.iter().zip(&mut part.spec.materials)
                {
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
            requirements!("model {resource} did not load within 30 seconds" =>
                loaded || !timed_out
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
    let Art {
        panorama,
        unlit,
        disabled_shadows,
        toon_ramp,
        shadows,
        ..
    } = &mut *art;
    let mut check = |image: &Handle<Image>, description: &str| -> Result<()> {
        let loaded =
            asset_ready(&assets.server, image.id().untyped())? && assets.images.contains(image);
        requirements!("{description} did not load within 30 seconds" => loaded || !timed_out);
        ready &= loaded;
        Ok(())
    };
    if let Some(artwork) = panorama
        && let Err(error) = check(&artwork.image, "field panorama")
    {
        if !failures.skip("field panorama", error) {
            return;
        }
        *panorama = None;
    }
    for (image, disabled) in [(&*toon_ramp, unlit), (&shadows.texture, disabled_shadows)] {
        if !*disabled && let Err(error) = check(image, "shared field image") {
            if !failures.skip("field shared image", error) {
                return;
            }
            *disabled = true;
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
    let world = &session.events.world;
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
                let materials = part.field_materials(&mut surfaces, |surface, spec| {
                    // Field lighting and tint are applied by the pose system.
                    surface.additive_light = false;
                    surface.tint = Vec4::ONE;
                    if !art.unlit {
                        surface.toon_ramp = art.toon_ramp_for(resource, index, spec, None);
                    }
                    if save_point {
                        surface.blend = Some(Blend::Additive);
                        // The circle's translucent shell is visible from both sides.
                        surface.cull = resonance_content::CullFace::None;
                    }
                });
                let mut actor_part = ActorPart::new(id, actor, index, pass, materials);
                let (root, model) = part.spawn(&mut commands, Transform::default());
                if index == 0 {
                    // Single-node props use their root as the shadow anchor.
                    let names = &part.spec.bone_names;
                    let anchor = names
                        .get(usize::from(art.shadows.spec.anchor_node))
                        .or_else(|| names.first());
                    actor_part.shadow_anchor = anchor.and_then(|name| model.named_entity(name));
                }
                actor_part.geometry =
                    ModelDraw::bind(&mut commands, id, part, &model, &actor_part.materials);
                super::field_animation::bind(&mut commands, world, root, &actor_part, part, &model);
                commands.entity(root).insert(actor_part);
                root
            })
            .collect();
        art.instances.insert(id, entities);
    }
}

fn retire_instances(mut commands: Commands, mut art: ResMut<Art>, session: State) {
    let actors = &session.events.world.actors;
    art.instances.retain(|id, entities| {
        if actors.contains_key(id) {
            return true;
        }
        for &entity in entities.iter() {
            commands.entity(entity).despawn();
        }
        false
    });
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
    prediction: Option<Res<Prediction>>,
    session: State,
    art: Res<Art>,
    mut roots: Query<(Entity, &mut ActorPart, &mut Transform, &mut Visibility)>,
    mut animation: super::field_animation::Sampling,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut node_visibility: Query<&mut Visibility, Without<ActorPart>>,
    mut draw_orders: Query<&mut DrawOrder>,
    effects: Res<field_effects::Artwork>,
    mut failures: Failures,
    mut tracks: Local<crate::scene::TextureTracks>,
) {
    profile_span!("field pose");
    let assets = session.field_assets();
    let session = session.field();
    let world = &session.events.world;
    let tick = session.events.tick();
    let camera = world
        .field_camera
        .as_ref()
        .map(|camera| camera_transform(camera).rotation);
    for (root, mut instance, mut transform, mut visibility) in &mut roots {
        if instance.disabled {
            *visibility = Visibility::Hidden;
            continue;
        }
        let Some(actor) = world.field_model_actor(instance.actor) else {
            continue;
        };
        let (actor_order, part) = match instance.binding(world, actor, &art, &surfaces) {
            Ok(binding) => binding,
            Err(error) => {
                failures.skip("field actor rendering", error);
                instance.disable();
                *visibility = Visibility::Hidden;
                continue;
            }
        };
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
            .or_else(|| Some(actor.enemy.as_ref()?.stun_effect()?.tint(tick)))
            .map_or(Vec3::ONE, |color| {
                Vec3::from_array(color.map(f32::from))
                    / f32::from(resonance_events::effect::NEUTRAL_TINT)
            });
        let opacity = if let Some(layer) = &wing_layer {
            echo_color.map_or(f32::from(layer.alpha), |rgba| rgba[3])
        } else if actor.ring_station {
            64.
        } else {
            f32::from(pose.opacity)
        };
        let mut tint = reaction_tint.extend(opacity / 255.);
        if save_point.is_some() {
            tint *= if sealed {
                Vec4::new(255. / 64., 255. / 64., 255. / 64., 128. / 255.)
            } else if instance.pass == 0 {
                Vec4::new(4. / 64., 4. / 64., 255. / 64., 1.)
            } else {
                Vec4::new(1., 1., 1., 128. / 255.)
            };
        } else if wing_layer.is_none()
            && !actor.ring_station
            && let Some((_, n, a)) = future
        {
            tint.w += (f32::from(n.field_model_pose().opacity) / 255. - tint.w) * a;
        }
        let mut scenery_lighting = lighting::resolve(&assets.environment, world, instance.actor);
        if let Some((session, _, alpha)) = future {
            scenery_lighting = scenery_lighting.lerp(
                lighting::resolve(&assets.environment, &session.events.world, instance.actor),
                alpha,
            );
        }
        let ambient_modulation = echo_color.is_some() || actor.ambient_modulation_enabled();
        let ambient_color = if let Some(rgba) = echo_color {
            Vec4::new(rgba[0], rgba[1], rgba[2], 1.)
        } else if instance.part == 0 && ambient_modulation {
            let from = Vec3::from_array(pose.tint.map(f32::from)).extend(1.);
            future.map_or(from, |(_, next, alpha)| {
                let to = Vec3::from_array(next.field_model_pose().tint.map(f32::from)).extend(1.);
                from.lerp(to, alpha)
            })
        } else {
            Vec4::new(64., 64., 64., 0.)
        };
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
        tracks.sample(
            &assets.texture_animations,
            instance.actor,
            world,
            future.map(|(session, _, alpha)| (&session.events.world, alpha)),
        );
        for (index, material) in part.spec.materials.iter().enumerate() {
            let tint = tint * part.outline_tint(material);
            let mut offsets = Vec4::ZERO;
            let mut uv_scales = Vec4::ONE;
            for (stage, binding) in material.stages() {
                let mut uv = [0.; 2];
                if let Some(layer) = &wing_layer
                    && binding.texture == layer.uv_texture
                {
                    uv[0] += layer.uv_offset;
                }
                if let Some(channels) = &part.spec.appearance {
                    let v = &mut uv[1];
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
                        animation.applied.ack(Request::Eyes(instance.actor));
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
                        animation.applied.ack(Request::Mouth(instance.actor));
                    }
                    if channels.costume == Some(binding.texture) {
                        *v += f32::from(pose.costume_frame) / 4.;
                    }
                }
                let [u, v] = tracks.offset(binding, uv);
                offsets[stage * 2] = u;
                offsets[stage * 2 + 1] = v;
                if binding.texture == 1 {
                    uv_scales[stage * 2 + 1] = glow_scale;
                }
            }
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
            if let Some(mut surface) = surfaces.get_mut(&instance.materials[index]) {
                crate::materials::update_surface!(
                    surface,
                    uv_offsets: offsets,
                    uv_scales: uv_scales,
                    tint: tint,
                    ambient_color: ambient_color,
                    ambient_modulation: ambient_modulation,
                    depth_write: depth_write,
                    blend: blend,
                    field_light: light_position,
                    shade_colors: shades,
                    scenery_lighting: scenery_lighting,
                    toon_ramp: toon_ramp,
                    vertex_alpha: actor.ring_station,
                    clamp_color: actor.ring_station,
                );
            }
        }
        // Fades can stop at one byte of opacity; omit the whole model so it
        // cannot leave invisible depth coverage behind.
        visibility.set_if_neq(self::visibility(
            tint.w > 1. / 255.
                && pose.visible()
                && world.tick >= actor.visible_from
                && !actor.animation_culled
                && wing_layer.as_ref().is_none_or(|layer| layer.visible)
                && !(sealed && instance.pass != 0),
        ));
        let fixed_stage = if save_point.is_some() {
            Some(Layer::FieldOverlay(0))
        } else if (SCENERY_RESOURCE_BASE..=SCENERY_RESOURCE_BASE + u32::from(u16::MAX))
            .contains(&instance.resource)
        {
            Some(Layer::Scene(0))
        } else {
            None
        };
        let model = &part.resolved().layout;
        instance.prepared |= !model.nodes.is_empty();
        let animated_hidden =
            animation.commit((root, &instance), part, actor, world, wing_echo, camera);
        let hidden_nodes = &actor.appearance.hidden_nodes;
        for draw in &instance.geometry {
            draw.order(
                &mut draw_orders,
                actor_order,
                pose.draw_layer,
                fixed_stage,
                u32::from(instance.pass),
            );
            let node = &model.nodes[draw.node];
            // Check every ancestor because a script can hide a group
            // whose meshes all belong to child joints.
            let hidden = (!hidden_nodes.is_empty() || !animated_hidden.is_empty())
                && model.bone_chain(node).any(|joint| {
                    hidden_nodes.contains(&(joint as u16)) || animated_hidden.contains(&joint)
                });
            if let Ok(mut current) = node_visibility.get_mut(draw.entity) {
                current.set_if_neq(self::visibility(!hidden));
            }
        }
        instance.active_clip = instance.primary_clip(actor, part);
        if instance.prepared {
            animation
                .applied
                .ack(Request::Actor(instance.actor, instance.part));
            if let Some((index, _)) = save_point {
                animation
                    .applied
                    .ack(Request::SavePoint(index, instance.pass));
            }
        }
    }
}
#[cfg(test)]
#[path = "field_view/input_tests.rs"]
mod input_tests;

pub fn capture_classroom(root: &Path, output: &Path, tick: Option<u32>) -> Result<()> {
    let at = tick.map_or(CaptureMoment::Control, |update| CaptureMoment::Tick {
        update,
    });
    FieldSequenceRenderer::new(root)?.still(output, at, None, None)
}

pub fn capture_classroom_probe(
    root: &Path,
    output: &Path,
    probe: &super::ClassroomProbe,
) -> Result<()> {
    FieldSequenceRenderer::new(root)?.still(output, CaptureMoment::Control, Some(probe), None)
}

pub fn capture_setup(
    root: &Path,
    output: &Path,
    tick: u32,
    preferences: Option<&CustomizeSettings>,
) -> Result<()> {
    let at = CaptureMoment::Tick { update: tick };
    FieldSequenceRenderer::new(root)?.render(
        output,
        &FieldScene::NewGame,
        &at,
        None,
        preferences,
        None,
    )
}

pub fn capture_dialogue(
    root: &Path,
    output: &Path,
    prefix: &str,
    hold_ticks: u32,
    preferences: Option<&CustomizeSettings>,
) -> Result<()> {
    let at = CaptureMoment::Dialogue {
        prefix: prefix.into(),
        hold_updates: hold_ticks,
    };
    FieldSequenceRenderer::new(root)?.still(output, at, None, preferences)
}

/// Consecutive frames from real scripts; no audio device or movie decoder.
pub fn capture_field_sequence(root: &Path, output: &Path, sequence: &FieldSequence) -> Result<()> {
    FieldSequenceRenderer::new(root)?.capture(output, sequence)
}

/// Reuse prepared field data while giving each comparison a fresh simulation and renderer.
pub struct FieldSequenceRenderer {
    root: PathBuf,
    library: resonance_content::library::Library,
    packages: BTreeMap<resonance_content::field::document::Key, Arc<FieldPackage>>,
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
        self.render(
            output,
            &sequence.scene,
            &sequence.at,
            sequence.probe.as_ref(),
            None,
            Some(sequence),
        )
    }
    fn still(
        &mut self,
        output: &Path,
        at: CaptureMoment,
        probe: Option<&super::ClassroomProbe>,
        preferences: Option<&CustomizeSettings>,
    ) -> Result<()> {
        self.render(
            output,
            &FieldScene::Classroom,
            &at,
            probe,
            preferences,
            None,
        )
    }
    fn render(
        &mut self,
        output: &Path,
        scene: &FieldScene,
        at: &CaptureMoment,
        probe: Option<&super::ClassroomProbe>,
        preferences: Option<&CustomizeSettings>,
        sequence: Option<&FieldSequence>,
    ) -> Result<()> {
        let script = sequence.map(FieldSequence::validate).transpose()?.flatten();
        let resolution = sequence.map_or(Default::default(), |s| s.resolution);
        let setup_prompt = matches!(scene, FieldScene::NewGame);
        let (dialogue_prefix, dialogue_hold_ticks) = match at {
            CaptureMoment::Dialogue {
                prefix,
                hold_updates,
            } => {
                requirements!("invalid dialogue checkpoint" =>
                    !prefix.is_empty(), *hold_updates <= 3600
                );
                (Some(prefix.as_str()), *hold_updates)
            }
            _ => (None, 0),
        };
        let (mut package, mut session) = if setup_prompt {
            let entry = Session::start(&self.library, None)?;
            let super::new_game::Scene::Field(field) = entry.scene else {
                unreachable!()
            };
            (field.package, field.session)
        } else {
            let map = match scene {
                FieldScene::Arrival { checkpoint, .. } | FieldScene::Restore { checkpoint } => {
                    checkpoint.field.clone()
                }
                _ => self
                    .library
                    .native_key(symphonia_constants::FieldId::Iselia0340.into())?,
            };
            use std::collections::btree_map::Entry;
            let stored = match self.packages.entry(map) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let package = FieldPackage::capture(
                        &self.library,
                        entry.key(),
                        &mut default(),
                        || false,
                        resonance_content::diagnostics::Diagnostics::new(true),
                    )?;
                    entry.insert(Arc::new(package))
                }
            };
            // Only scripted arrivals and isolated effects fork a prepared package.
            let mut package = stored.clone();
            if let Some(script) = script {
                Arc::make_mut(&mut package).program = script;
            }
            let available_fields = package.menu.files.catalogue()?.clone();
            let data = &package.menu.session;
            let entry = match scene {
                FieldScene::Arrival { checkpoint, .. } => {
                    checkpoint.clone().arrival(data, available_fields)?
                }
                FieldScene::Restore { checkpoint } => {
                    checkpoint
                        .clone()
                        .entry(&package.assets, data, available_fields)?
                }
                _ => {
                    let mut entry = FieldEntry {
                        available_fields,
                        ..default()
                    };
                    entry.persistent.party =
                        Some(resonance_events::party::Party::new(data, default())?);
                    entry
                }
            };
            let mut session = package.enter(entry)?;
            if let FieldScene::Restore { checkpoint } = scene {
                super::new_game::initialize_checkpoint(
                    &mut session,
                    checkpoint,
                    &package.menu.session,
                )?;
            }
            (package, session)
        };
        let target_dialogue = |player: &resonance_game::dialogue::DialoguePlayer| {
            dialogue_prefix.is_some_and(|prefix| {
                !player.closed
                    && player.operation.is_pending()
                    && player.current().text().starts_with(prefix)
            })
        };
        let reached = |session: &FieldSession| match at {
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
        let preferences = preferences.or_else(|| probe.and_then(|p| p.preferences.as_ref()));
        if let Some(preferences) = preferences {
            preferences.validate()?;
            let data = &package.menu.session;
            let party =
                session
                    .events
                    .world
                    .party
                    .get_or_insert(resonance_events::party::Party::new(
                        data,
                        Default::default(),
                    )?);
            party.settings.preferences = preferences.clone();
        }
        if sequence.is_some_and(|sequence| sequence.isolation.is_some()) {
            let assets = &mut Arc::make_mut(&mut package).assets;
            assets.panorama = None;
            assets.water = None;
        }
        let mut app = App::new();
        super::scene::capture_app(
            &mut app,
            &self.root,
            &package.menu.files,
            resolution,
            // Capture readiness must observe the completed preceding render.
            super::renderer::default_plugins()
                .disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>(),
            std::time::Duration::ZERO,
        );
        app.world()
            .resource::<super::loading::Resident>()
            .active
            .store(true, std::sync::atomic::Ordering::Release);
        app.add_plugins(FieldRendering)
            .insert_resource(Session::from_field(session, package))
            .insert_resource(super::display::OutputStage::Framebuffer)
            .insert_resource(Checkpoint {
                snapshot: observer::Snapshot::new(output),
                probe: probe.cloned(),
                dialogue_hold_ticks,
            })
            .insert_resource(ClearColor(Color::BLACK))
            .add_systems(
                Startup,
                (load_scene, setup, super::display::initialize).chain(),
            )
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
        if let Some(spec) = sequence {
            sequence::install(&mut app, output, spec)?;
        }
        observer::run(&mut app, "field capture failed")
    }
}

fn setup(
    mut target: observer::Target,
    session: Res<Session>,
    device: Res<bevy::render::renderer::RenderDevice>,
    mut exit: crate::diagnostics::Fatal,
) {
    let size = match target
        .display
        .0
        .validate(device.limits().max_texture_dimension_2d)
    {
        Ok(()) => target.display.0,
        Err(error) => {
            exit.fail("field render resolution", error);
            super::Resolution::default()
        }
    };
    let camera = session.events.world.field_camera.as_ref().unwrap();
    let quad = target.camera(
        size,
        (
            Camera3d {
                depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::TEXTURE_BINDING)
                    .into(),
                ..default()
            },
            camera_transform(camera),
            super::camera::field(camera.fov_degrees().to_radians(), size.aspect()),
        ),
    );
    target
        .commands
        .entity(quad)
        .insert(super::display::OutputQuad);
}

fn capture(
    mut commands: Commands,
    mut checkpoint: ResMut<Checkpoint>,
    scene: observer::Frame,
    mut exit: crate::diagnostics::Fatal,
) {
    let snapshot = &mut checkpoint.snapshot;
    if !snapshot.pending(&mut exit, "classroom capture", 120) {
        return;
    }
    if !scene.settled() {
        snapshot.settled = 0;
        return;
    }
    snapshot.settled += 1;
    if snapshot.settled < 20 {
        return;
    }
    let session = scene.field.field();
    let actor_poses: Vec<_> = scene
        .roots
        .iter()
        .filter(|(_, part)| part.part == 0)
        .map(|(root, part)| {
            let nodes: Vec<_> = scene.nodes(root).collect();
            serde_json::json!({"actor":part.actor, "nodes":nodes})
        })
        .collect();
    let state = serde_json::json!({"kind":"classroom-development-checkpoint","audio_device":false,"tick":session.events.tick(),
        "registered_probe":checkpoint.probe,
        "billboards":session.events.world.effects.billboards.iter().map(|(id,p)|serde_json::json!({"id":id,"age":session.events.tick()-p.born,"position":p.position,"size":p.size,"size_delta":p.size_delta,"rotation":p.rotation,"angular_velocity":p.angular_velocity,"alpha":p.alpha(session.events.tick())})).collect::<Vec<_>>(),
        "dialogue_hold_ticks":checkpoint.dialogue_hold_ticks,
        "dialogue_preferences":session.events.world.party.as_ref().map(|p|&p.settings.preferences),
        "dialogue_layouts":scene.ui.diagnostic_layouts(session),
        "actor_poses":actor_poses,
        "controlled_pose":scene.pose(1),
        "dialogue": session.dialogue.iter().filter(|(_,p)| !p.closed).map(|(slot,p)|serde_json::json!({"slot":slot,"visible":p.visible,"text":p.current().glyphs.iter().take(p.visible).map(|g|g.character).collect::<String>()})).collect::<Vec<_>>(),
        "actors":session.events.world.actors.iter().map(|(id,a)|serde_json::json!({"id":id,"position":a.position,"heading":a.heading,"animation":a.animation.as_ref().map(|a|serde_json::json!({"resource":a.resource,"slot":a.slot,"start_tick":a.start_tick,"sample":a.sample(session.events.tick(),0,a.duration_ticks as f32)}))})).collect::<Vec<_>>(),
        "input_enabled":session.events.world.input_enabled,"camera":session.events.world.field_camera.as_ref().map(|c|serde_json::json!({"position":c.position,"target":c.target,"fov_degrees":c.fov_degrees()}))});
    checkpoint.snapshot.save(
        &mut commands,
        &scene.target,
        state,
        "classroom capture failed",
    );
}

#[derive(Resource)]
pub(super) struct Checkpoint {
    snapshot: observer::Snapshot,
    probe: Option<super::ClassroomProbe>,
    dialogue_hold_ticks: u32,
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
