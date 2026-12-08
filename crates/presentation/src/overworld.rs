//! Desktop ownership of the world scene. Travel remains in resonance-game.
use super::{
    field_view::Part,
    materials::{TitleOutput, TitleSurface, WorldRecords, WorldSurface},
    sparse_animation,
};
use crate::native::{DistanceFog, MeshMaterial3d};
use resonance_events::effect::Blend;
use resonance_events::stride::Gait;
mod capture;
mod cinematic;
mod effects;
mod interpolation;
mod particles;
mod preparation;
mod residency;
mod shadows;
pub(crate) use preparation::Inputs;
pub(crate) use residency::Stats as ResidencyStats;
pub(crate) mod warm;
use anyhow::{Context as ContextExt, Result};
use bevy::prelude::*;
mod prediction;
pub use capture::{Probe, capture_overworld};
use resonance_content::{
    ScenePart,
    overworld::{Marker, Mount, TILE_SIZE},
};
use resonance_game::overworld::{self as game, Position};
use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::Ordering},
};

const FOG_COLOR: Vec4 = Vec4::new(208. / 255., 208. / 255., 224. / 255., 1.);

#[derive(bevy::ecs::system::SystemParam)]
struct State<'w> {
    live: Option<Res<'w, super::new_game::Session>>,
    capture: Option<Res<'w, capture::Scene>>,
}
impl State<'_> {
    fn get(&self) -> Option<&Scene> {
        self.live
            .as_ref()
            .and_then(|s| s.overworld())
            .or_else(|| self.capture.as_ref().map(|s| &s.0))
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Failures<'w> {
    warming: Option<Res<'w, warm::Draws>>,
    fatal: crate::diagnostics::Fatal<'w>,
}
impl Failures<'_> {
    fn fail(&mut self, scope: &str, error: anyhow::Error) {
        if let Some(warm) = &self.warming {
            warm.fail(scope, error);
        } else {
            self.fatal.fail(scope, error);
        }
    }
}

#[derive(Clone)]
pub(super) struct Package {
    pub world: Arc<game::Prepared>,
    pub audio: Arc<super::field_audio::Assets>,
}

pub(super) struct Scene {
    pub session: game::Session,
    pub package: Arc<game::Prepared>,
    models: Arc<BTreeMap<Model, Vec<ScenePart>>>,
    alternates: std::collections::BTreeSet<usize>,
    sky: usize,
    generation: Arc<()>,
    landmarks: Arc<BTreeMap<u16, Position>>,
    animation: Option<MountAnimation>,
    effects: effects::Effects,
}
#[derive(Clone)]
struct MountAnimation {
    token: u64,
    slot: u16,
    start: u32,
    duration: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Model {
    Sky(usize),
    Tile(usize, bool),
    Actor(u16),
    Marker(u8),
    Cinematic(u8),
}
impl Scene {
    pub fn new(session: game::Session, package: Arc<game::Prepared>) -> Result<Self> {
        let persistent = session.events.persistent_state()?;
        let world = session.travel.state().world;
        let selected: BTreeMap<_, _> = package
            .terrain(world, &persistent)?
            .into_iter()
            .map(|(tile, resources)| (tile.index(), resources))
            .collect();
        let mut alternates = std::collections::BTreeSet::new();
        let mut models = BTreeMap::new();
        for tile in &package.definition.worlds[world.index()] {
            let index =
                resonance_content::overworld::TileCoordinate::new(tile.column, tile.row)?.index();
            models.insert(Model::Tile(index, false), tile.base.parts.clone());
            if let Some(alternate) = &tile.alternate {
                if std::ptr::eq(selected[&index], alternate) {
                    alternates.insert(index);
                }
                models.insert(Model::Tile(index, true), alternate.parts.clone());
            }
        }
        models.extend(
            package
                .definition
                .visuals
                .actors
                .iter()
                .map(|(&id, parts)| (Model::Actor(id), parts.clone())),
        );
        models.extend(
            package.definition.visuals.markers[world.index()]
                .iter()
                .map(|(&id, parts)| (Model::Marker(id), parts.clone())),
        );
        if let Some(playback) = &session.cinematic {
            models.extend(
                playback
                    .definition
                    .actors
                    .iter()
                    .map(|(&id, parts)| (Model::Cinematic(id), parts.clone())),
            );
        }
        let story = persistent.memory.read(0x40, symphonia_script::Width::S32)?;
        let sky = usize::from(story >= 22_605_000);
        for (variant, parts) in package.definition.visuals.skies.iter().enumerate() {
            models.insert(Model::Sky(variant), parts.clone());
        }
        let terrain = package.assets(world, &persistent)?.terrain.clone();
        let mut landmarks = BTreeMap::new();
        for landmark in &package.definition.landmarks.worlds[world.index()] {
            let mut position =
                Position::from_map([landmark.position[0], landmark.position[1], 0.])?;
            let height = match landmark.height {
                Some(height) => height,
                None => terrain
                    .query(position, package.definition.movement.collision.radius)?
                    .surface(game::collision::Mode::Ground)
                    .map_or(0., |surface| surface.height),
            };
            position = Position::from_map([landmark.position[0], landmark.position[1], height])?;
            landmarks.insert(landmark.id, position);
        }
        Ok(Self {
            session,
            package,
            models: Arc::new(models),
            alternates,
            sky,
            generation: Arc::new(()),
            landmarks: Arc::new(landmarks),
            animation: None,
            effects: Default::default(),
        })
    }
    fn leader(&self) -> u16 {
        u16::from(
            self.session
                .events
                .world
                .party
                .as_ref()
                .unwrap()
                .field_leader,
        )
    }
    fn player_input(
        &self,
        mut input: game::Input,
        menu: resonance_game::field::FieldInput,
    ) -> game::Input {
        input.menu = menu;
        // A skit may start or end between two ticks that share one input sample.
        if self.session.active_skit.is_some() && self.session.travel.state().mount.airborne() {
            input.travel.stick = menu.direction;
        }
        input
    }
    fn step(&mut self, input: game::Input) -> Result<()> {
        let previous_tick = self.session.events.tick();
        if let Some(animation) = &self.animation
            && self.session.events.tick().saturating_sub(animation.start) >= animation.duration
        {
            self.session.travel.finish_animation(animation.token);
            self.animation = None;
        }
        let cues = self.session.step(input)?;
        if previous_tick != self.session.events.tick() {
            self.effects.step(&mut self.session, &self.models)?;
        }
        for cue in cues {
            if let game::travel::Cue::Barrier { position, heading } = cue {
                self.effects.hit_barrier(position, heading);
            }
            if let game::travel::Cue::Animation { token, mounting } = cue {
                let slot = if mounting { 4 } else { 5 };
                let clip = self.models[&Model::Actor(self.leader())]
                    .iter()
                    .flat_map(|p| &p.clips)
                    .find(|c| c.resource_slot == slot)
                    .context("party mount animation missing")?;
                self.animation = Some(MountAnimation {
                    token,
                    slot,
                    start: self.session.events.tick(),
                    duration: clip.duration_ticks(),
                });
            }
        }
        Ok(())
    }
}
pub(super) fn destination(
    location: u16,
    progress: &resonance_events::PersistentState,
) -> Result<game::World> {
    match location {
        0 => progress
            .party
            .as_ref()
            .and_then(|p| p.travel.overworld.as_ref())
            .map(|s| s.world)
            .context("world resume has no return position"),
        1..=98 | 513..=516 | 522..=525 => Ok(game::World::Sylvarant),
        257..=337 | 517..=521 | 526 => Ok(game::World::TetheAlla),
        _ => anyhow::bail!("world cinematic {location} requires its scripted scene"),
    }
}

pub(super) struct OverworldPlugin;
pub(super) fn init_renderer_resources(app: &mut App) {
    shadows::install(app);
    app.init_resource::<Retained>()
        .init_resource::<ResidencyStats>()
        .init_resource::<crate::field_view::Prediction>();
}
impl Plugin for OverworldPlugin {
    fn build(&self, app: &mut App) {
        warm::install(app);
        install_controls(app);
        init_renderer_resources(app);
        app.init_resource::<residency::Suspension>()
            .add_systems(First, residency::resume)
            .add_systems(FixedFirst, residency::resume)
            .add_systems(Last, residency::suspend);
        app.add_systems(
            FixedUpdate,
            advance
                .run_if(super::battle::field_running)
                .before(super::new_game::advance)
                .before(super::field_view::advance_live),
        )
        .add_systems(
            Update,
            residency::resume
                .before(retire)
                .before(super::new_game::transition),
        )
        .add_systems(
            PostUpdate,
            residency::resume.before(pose).before(warm::Draw),
        )
        .add_systems(
            Update,
            (retire, load, prepare, instances, bind, prediction::update)
                .chain()
                .after(super::new_game::transition)
                .after(super::field_view::FieldPreparation)
                .run_if(super::battle::field_presenting),
        )
        .add_systems(
            PostUpdate,
            (pose, residency::sync_hidden, camera, particles::render, ui)
                .chain()
                .before(animate)
                .before(bevy::asset::AssetEventSystems)
                .before(bevy::transform::TransformSystems::Propagate)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
                // The loading cover and scene fades scale the brightness
                // `camera` publishes.
                .before(super::loading::black_hold)
                .run_if(super::battle::field_presenting),
        )
        .add_systems(
            PostUpdate,
            animate
                .before(bevy::transform::TransformSystems::Propagate)
                .run_if(super::battle::field_presenting),
        );
    }
}
#[derive(Resource, Default)]
pub(super) struct Controls(game::Input);
impl Controls {
    pub(crate) fn consume(&mut self) -> game::Input {
        let input = self.0;
        self.0.confirm = false;
        self.0.cancel = false;
        self.0.skit = false;
        self.0.skip_skit = false;
        self.0.travel.toggle_noishe = false;
        self.0.travel.vehicle = false;
        self.0.travel.toggle_perspective = false;
        self.0.travel.cycle_map = false;
        input
    }
}
pub(crate) fn install_controls(app: &mut App) {
    app.init_resource::<Controls>()
        .add_systems(
            PreUpdate,
            controls
                .after(bevy::input::InputSystems)
                .run_if(not(resource_exists::<super::saves::ScenarioInput>)),
        )
        .add_systems(
            FixedPreUpdate,
            controls
                .after(bevy::input::InputSystems)
                .run_if(resource_exists::<super::saves::ScenarioInput>),
        );
}
pub(super) fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    mut controls: ResMut<Controls>,
    session: Option<Res<super::new_game::Session>>,
    preferences: Option<Res<super::config::Preferences>>,
    mut previous_inputs: Local<std::collections::BTreeSet<resonance_content::input::PhysicalInput>>,
) {
    use resonance_content::input::StandardAction as A;
    let settings = crate::input::settings(session.as_deref(), preferences.as_deref());
    let map = &settings.keymap;
    let mut physical = crate::input::PhysicalState::keyboard(&keys);
    for pad in &pads {
        physical.merge(&crate::input::PhysicalState::gamepad(pad));
    }
    physical.track_edges(&mut previous_inputs);
    let input = &mut controls.0;
    input.travel.walk = physical.down(map, A::Walk);
    input.travel.secondary = physical.camera(map).to_array();
    input.travel.throttle = physical.down(map, A::Confirm);
    input.travel.toggle_noishe |= physical.edge(map, A::Alternate);
    input.travel.vehicle |= physical.edge(map, A::Cancel);
    input.travel.toggle_perspective |= physical.edge(map, A::Perspective);
    input.travel.cycle_map |= physical.edge(map, A::Start);
    input.travel.rotate_camera = physical.value(map, A::Next) - physical.value(map, A::Previous);
    input.confirm |= physical.edge(map, A::Confirm);
    input.cancel |= physical.edge(map, A::Cancel);
    input.skit |= physical.edge(map, A::Skit);
    input.skip_skit |= physical.edge(map, A::Start);
    input.accelerate_dialogue = input.travel.throttle;
    let orders = Vec2::new(
        f32::from(physical.down(map, A::OrderRight)) - f32::from(physical.down(map, A::OrderLeft)),
        f32::from(physical.down(map, A::OrderUp)) - f32::from(physical.down(map, A::OrderCancel)),
    );
    let movement = if session
        .as_deref()
        .and_then(|owner| owner.overworld())
        .is_some_and(|scene| scene.session.travel.state().mount.airborne())
    {
        physical.flight_movement(map, &pads)
    } else {
        physical.movement(map)
    };
    input.travel.stick = (movement + orders).clamp_length_max(1.).to_array();
}
#[allow(clippy::too_many_arguments)] // Acknowledge replay input only after the world can consume it.
fn advance(
    mut owner: Option<ResMut<super::new_game::Session>>,
    art: Option<Res<Art>>,
    resident: Res<super::loading::Resident>,
    mut controls: ResMut<Controls>,
    mut menu_controls: ResMut<super::field_view::Controls>,
    mut menu_memory: Option<ResMut<super::battle::MenuMemory>>,
    scenario: Option<ResMut<super::saves::ScenarioInput>>,
    mut exit: Failures,
) {
    let mut input = controls.consume();
    if let Some(scene) = owner.as_ref().and_then(|s| s.overworld()) {
        input = scene.player_input(input, menu_controls.consume());
    }
    if owner.as_ref().is_some_and(|s| s.audio.is_some()) {
        return;
    }
    let Some(scene) = owner.as_mut().and_then(|s| s.overworld_mut()) else {
        return;
    };
    if art.is_none_or(|a| !a.ready) || !resident.active.load(Ordering::Acquire) {
        return;
    }
    if let Some(mut scenario) = scenario {
        scenario.acknowledge_input();
    }
    if let Some(memory) = &menu_memory {
        scene.session.set_item_statistics(memory.item_statistics);
    }
    if let Err(error) = scene.step(input) {
        exit.fail("Overworld update failed", error);
    } else if let Some(memory) = &mut menu_memory {
        memory.item_statistics = scene.session.item_statistics();
    }
}

// Two fixed graphics owners, independent of live travel and field history.
#[derive(Resource, Default)]
struct Retained([Option<Art>; 2]);

#[derive(Resource)]
struct Art {
    package: Arc<game::Prepared>,
    world: game::World,
    cinematic: Option<u16>,
    generation: Arc<()>,
    models: BTreeMap<Model, Vec<Part>>,
    loads: super::loading::LoadTasks,
    ready: bool,
    spawned: bool,
    barriers: usize,
    landmarks: std::collections::BTreeSet<(u16, Model)>,
    since: std::time::Instant,
    ui: Option<super::field_ui::WorldArtwork>,
    particles: particles::Artwork,
    retired: Vec<(Entity, Instance)>,
    dormant: residency::Dormant,
}
#[derive(Component)]
pub(super) struct WorldRoot;
#[derive(Component)]
struct Instance {
    model: Model,
    part: usize,
    landmark: Option<u16>,
    enemy: Option<usize>,
    flight: Option<usize>,
    wake: Option<usize>,
    barrier: Option<usize>,
    prepared: bool,
    materials: Vec<Handle<WorldSurface>>,
    draws: Vec<(Entity, usize)>,
    motion_draws: Vec<Entity>,
    binding: sparse_animation::Binding,
    clip: Option<(u16, u32)>,
    render: interpolation::Cache,
}
#[derive(Component)]
struct TerrainDraw {
    tile: usize,
    material: u32,
    secondary: bool,
}
fn retire(world: &mut World) {
    let current = world
        .get_resource::<super::new_game::Session>()
        .and_then(|s| s.overworld())
        .or_else(|| world.get_resource::<capture::Scene>().map(|s| &s.0));
    let Some(art) = world.get_resource::<Art>() else {
        return;
    };
    if current.is_some_and(|scene| Arc::ptr_eq(&scene.generation, &art.generation)) {
        return;
    }
    let mut art = world.remove_resource::<Art>().unwrap();
    if let Some(ui) = art.ui.take() {
        ui.despawn(world);
    }
    let common = world
        .resource::<super::loading::Resident>()
        .common
        .get()
        .and_then(|common| common.world.as_ref());
    let retain = art.ready
        && art.spawned
        && art.cinematic.is_none()
        && common.is_some_and(|common| Arc::ptr_eq(&common.world, &art.package))
        && world.query::<&Instance>().iter(world).all(|i| i.prepared);
    let entities: Vec<_> = world
        .query_filtered::<Entity, With<Instance>>()
        .iter(world)
        .collect();
    if retain {
        for entity in entities {
            let mut root = world.entity_mut(entity);
            let mut instance = root.take::<Instance>().unwrap();
            instance.clip = None;
            root.insert(Visibility::Hidden);
            art.retired.push((entity, instance));
        }
        art.particles.hide(world);
        art.dormant = residency::Dormant::suspend(
            world,
            art.retired
                .iter()
                .map(|&(entity, _)| entity)
                .chain(art.particles.entities()),
        );
        let index = art.world.index();
        let previous = world.resource_mut::<Retained>().0[index].replace(art);
        if let Some(previous) = previous {
            discard(previous, world);
        }
    } else {
        for entity in entities {
            world.despawn(entity);
        }
        art.particles.despawn(world);
    }
}
fn discard(art: Art, world: &mut World) {
    for (entity, _) in art.retired {
        world.despawn(entity);
    }
    art.particles.despawn(world);
}
fn load(
    mut commands: Commands,
    owner: State,
    art: Option<Res<Art>>,
    mut retained: ResMut<Retained>,
    server: Res<AssetServer>,
) {
    let Some(scene) = owner.get() else {
        return;
    };
    if art.is_some() {
        return;
    }
    let world = scene.session.travel.state().world;
    if scene.session.cinematic.is_none()
        && let Some(mut cached) = retained.0[world.index()].take()
    {
        // Both terrain appearances and skies belong to this immutable package;
        // fresh travel selects their visibility without rebuilding the graph.
        if Arc::ptr_eq(&scene.package, &cached.package) {
            cached.generation = scene.generation.clone();
            let dormant = std::mem::take(&mut cached.dormant);
            commands.queue(move |world: &mut World| dormant.resume(world));
            for (entity, instance) in cached.retired.drain(..) {
                commands.entity(entity).insert(instance);
            }
            commands.insert_resource(cached);
            return;
        }
        commands.queue(move |world: &mut World| discard(cached, world));
    }
    let loads = super::loading::LoadTasks::default();
    commands.insert_resource(Art {
        package: scene.package.clone(),
        world: scene.session.travel.state().world,
        cinematic: scene.session.cinematic.as_ref().map(|c| c.id),
        generation: scene.generation.clone(),
        models: scene
            .models
            .iter()
            .map(|(key, parts)| {
                (
                    *key,
                    parts
                        .iter()
                        .map(|p| Part::load(p.clone(), &server, &loads))
                        .collect(),
                )
            })
            .collect(),
        retired: Vec::new(),
        dormant: Default::default(),
        particles: particles::Artwork::load(
            &scene.package.definition.visuals.dust,
            &server,
            &loads,
        ),
        loads,
        ready: false,
        spawned: false,
        barriers: 0,
        landmarks: Default::default(),
        since: std::time::Instant::now(),
        ui: None,
    });
}
fn prepare(
    mut art: Option<ResMut<Art>>,
    mut assets: super::model_asset::ModelAssets,
    mut exit: Failures,
) {
    let Some(art) = art.as_mut() else {
        return;
    };
    if art.ready {
        return;
    }
    let result = (|| -> Result<()> {
        let mut ready = art.loads.complete() && art.particles.ready(&assets.images);
        for part in art.models.values_mut().flatten() {
            if let Some(error) = part.load_error(&assets.server) {
                anyhow::bail!("{error}");
            }
            ready &= part.resolve(&mut assets)?;
        }
        art.ready = ready;
        anyhow::ensure!(
            ready || art.since.elapsed().as_secs() < 120,
            "world graphics preparation timed out"
        );
        Ok(())
    })();
    if let Err(error) = result {
        exit.fail("World graphics failed", error);
    }
}
#[allow(clippy::too_many_arguments)]
fn instances(
    mut commands: Commands,
    owner: State,
    warming: Option<Res<warm::Draws>>,
    mut art: Option<ResMut<Art>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<WorldSurface>>,
    mut records: ResMut<WorldRecords>,
    server: Res<AssetServer>,
    ui_resident: Res<super::field_ui::Resident>,
    mut ui_materials: ResMut<Assets<super::field_ui::Surface>>,
    mut exit: Failures,
) {
    let Some(scene) = owner.get() else {
        return;
    };
    let Some(art) = art.as_mut().filter(|a| a.ready) else {
        return;
    };
    // Shared UI has its own startup preparation. World warmup only needs models;
    // optional map artwork remains validated when the live world uses it.
    if art.ui.is_none() && warming.is_none() {
        match super::field_ui::WorldArtwork::load(
            &scene.package.files,
            scene
                .package
                .resources
                .skits
                .clone()
                .expect("prepared world skits"),
            &server,
            &mut commands,
            &mut ui_materials,
            &mut images,
            &ui_resident,
        ) {
            Ok(ui) => art.ui = Some(ui),
            Err(error) => {
                exit.fail("World interface failed", error);
                return;
            }
        }
    }
    let mut spawn = |model: Model, landmark, enemy, flight, wake, barrier| {
        let Some(parts) = art.models.get(&model) else {
            return;
        };
        for (index, part) in parts.iter().enumerate() {
            let surfaces = part
                .surfaces()
                .into_iter()
                .map(|mut s| {
                    s.field_fog = false;
                    if matches!(
                        model,
                        Model::Actor(
                            203 | 213 | 214 | effects::BARRIER_MODEL | effects::PORTAL_MODEL
                        )
                    ) {
                        s.blend = Some(Blend::Additive);
                        s.depth_write = false;
                    }
                    if model == Model::Actor(effects::BARRIER_MODEL) {
                        s.depth_equal = true;
                    }
                    if matches!(model, Model::Marker(1 | 17)) {
                        // Draw portals and discovery circles
                        // without depth writes.
                        s.blend = Some(Blend::Alpha);
                        s.depth_write = false;
                    }
                    if let Model::Cinematic(actor) = model {
                        cinematic::surface(
                            &scene.session.cinematic.as_ref().unwrap().definition,
                            actor,
                            &mut s,
                        );
                    }
                    let mut surface = WorldSurface::from(s);
                    surface.receives_shadow = matches!(model, Model::Tile(..));
                    records.add(surface, &mut materials)
                })
                .collect();
            let root = commands
                .spawn((
                    WorldRoot,
                    Transform::default(),
                    Visibility::Hidden,
                    Instance {
                        model,
                        part: index,
                        landmark,
                        enemy,
                        flight,
                        wake,
                        barrier,
                        prepared: false,
                        materials: surfaces,
                        draws: Vec::new(),
                        motion_draws: Vec::new(),
                        binding: Default::default(),
                        clip: None,
                        render: Default::default(),
                    },
                ))
                .id();
            if index == 0 && shadows::is_anchor(model, flight) {
                commands.entity(root).insert(shadows::Anchor);
            }
            crate::model_asset::instantiate(&mut commands, root, part.scene.clone());
        }
    };
    if !art.spawned {
        for &model in art.models.keys() {
            if matches!(model, Model::Sky(_) | Model::Tile(..) | Model::Cinematic(_) | Model::Actor(1..=9 | 201..=202 | 204..=212 | 214))
            {
                spawn(model, None, None, None, None, None);
            }
        }
        for member in 0..4 {
            for id in [200, 203, effects::PORTAL_MODEL] {
                spawn(Model::Actor(id), None, None, Some(member), None, None);
            }
        }
        // Both appearances for each stable simulation slot are resident before
        // activation. Spawning or changing a symbol never starts asset loading.
        for slot in 0..game::enemies::SLOTS {
            for id in 100..=101 {
                spawn(Model::Actor(id), None, Some(slot), None, None, None);
            }
        }
        for index in 0..effects::WAKE_COUNT {
            spawn(Model::Actor(213), None, None, None, Some(index), None);
        }
    }
    // Prepare the first impact on entry and reuse slots after their effects expire.
    let barriers = art.barriers.max(scene.effects.barriers.len()).max(1);
    for index in art.barriers..barriers {
        spawn(
            Model::Actor(effects::BARRIER_MODEL),
            None,
            None,
            None,
            None,
            Some(index),
        );
    }
    let mut added = Vec::new();
    for &id in scene.landmarks.keys() {
        let model = match scene.session.locations.appearance(id).map(|a| a.marker) {
            Some(Marker::Model(id)) => Model::Marker(id),
            Some(Marker::FieldPoint) if scene.session.locations.reward(id).is_some() => {
                Model::Actor(99)
            }
            Some(Marker::FieldPoint) => Model::Marker(17),
            _ => continue,
        };
        if !art.landmarks.contains(&(id, model)) {
            spawn(model, Some(id), None, None, None, None);
            added.push((id, model));
        }
    }
    art.landmarks.extend(added);
    art.barriers = barriers;
    art.spawned = true;
}
#[allow(clippy::too_many_arguments)]
fn bind(
    mut commands: Commands,
    owner: State,
    art: Option<Res<Art>>,
    mut roots: Query<(Entity, &mut Instance, Option<&crate::model_asset::Instance>)>,
    resident: Res<super::loading::Resident>,
    mut exit: Failures,
    images: Res<Assets<Image>>,
    server: Res<AssetServer>,
) {
    let Some(art) = art.filter(|a| a.ready && a.spawned) else {
        return;
    };
    let mut ready = match art
        .ui
        .as_ref()
        .map(|ui| ui.ready(&images, &server))
        .transpose()
    {
        Ok(ready) => ready.unwrap_or(false),
        Err(error) => {
            exit.fail("World interface failed", error);
            return;
        }
    };
    for (_root, mut instance, model) in &mut roots {
        if model.is_none() {
            // Cosmetic impacts may grow their draw pool while travel continues.
            if instance.barrier.is_none() {
                ready = false;
            }
            continue;
        }
        if instance.prepared {
            continue;
        }
        let result = (|| -> Result<()> {
            let part = &art.models[&instance.model][instance.part];
            let model = model.context("world model instance missing")?;
            instance.binding = model.binding(part.spec.bone_names.len())?;
            instance.draws.clear();
            for (entity, draw) in model.draws() {
                {
                    let slot = draw.slot.index(instance.materials.len())?;
                    instance.draws.push((entity, slot));
                    let order = if let Model::Cinematic(actor) = instance.model {
                        // Complete the terrain and water before drawing the scene's
                        // actors, preserving each actor's own material sequence.
                        cinematic::draw_order(
                            &art.package.definition.visuals.cinematics[&art.cinematic.unwrap()],
                            actor,
                            part.spec.materials[slot].draw_order,
                        )
                    } else {
                        super::draw_order::DrawOrder(
                            super::draw_order::Layer::Scene(
                                part.spec.materials[slot].draw_order
                                    + match instance.model {
                                        Model::Sky(_) => 0,
                                        // Water follows opaque scenery and actors.
                                        // Vehicle effects must follow water so it
                                        // cannot paint over their additive light.
                                        Model::Actor(
                                            203
                                            | 213
                                            | 214
                                            | effects::BARRIER_MODEL
                                            | effects::PORTAL_MODEL,
                                        ) => 4 << 20,
                                        Model::Tile(..) if part.spec.resource == 2 => 3 << 20,
                                        Model::Tile(..) => 1 << 20,
                                        _ => 2 << 20,
                                    },
                            ),
                            instance.landmark.map_or(0, usize::from),
                            0,
                        )
                    };
                    commands
                        .entity(entity)
                        .remove::<MeshMaterial3d<TitleSurface>>()
                        .insert((
                            MeshMaterial3d(instance.materials[slot].clone()),
                            order,
                            bevy::mesh::MeshTag::with_type::<Instance>(0),
                        ));
                    if shadows::casts(&instance) {
                        commands.entity(entity).insert(shadows::caster_layers());
                    }
                    if let Model::Tile(tile, _) = instance.model {
                        let material = part.spec.materials[slot].draw_order;
                        anyhow::ensure!(material < 4096, "world tile draw order exceeds its span");
                        commands.entity(entity).insert(TerrainDraw {
                            tile,
                            material,
                            secondary: part.spec.resource == 2,
                        });
                    }
                }
            }
            instance.prepared = true;
            Ok(())
        })();
        if let Err(error) = result {
            exit.fail("World model binding failed", error);
            return;
        }
    }
    if ready
        && owner.get().is_some_and(|scene| {
            scene.session.events.world.field_transition.is_none()
                && scene.session.events.world.world_transition.is_none()
                && scene.session.world_destination().is_none()
        })
    {
        resident.active.store(true, Ordering::Release);
    }
}

pub(super) fn travel_center(current: Position, next: Position, alpha: f32) -> Position {
    let [x, y] = current.displacement_to(next);
    current
        .translated([x * alpha, y * alpha, 0.])
        .expect("finite horizontal travel sample")
}

fn terrain_order(
    scene: &Scene,
    origin: Position,
    direction: Vec2,
    draws: &mut Query<(&TerrainDraw, &mut super::draw_order::DrawOrder)>,
) {
    let mut tiles: Vec<_> = scene
        .models
        .keys()
        .filter_map(|model| match model {
            Model::Tile(index, false) => {
                let center = Position::from_map([
                    (index % 12) as f32 * TILE_SIZE + TILE_SIZE / 2.,
                    (index / 12) as f32 * TILE_SIZE + TILE_SIZE / 2.,
                    0.,
                ])
                .unwrap();
                let [x, y] = origin.displacement_to(center);
                // Submit complete tiles from far to near. Interleaving
                // their material priorities lets a translucent tree edge write
                // depth before the neighboring ground, leaving sky-colored holes.
                let depth = -x.hypot(y) * (x * direction[0] + y * direction[1]);
                Some((*index, depth))
            }
            _ => None,
        })
        .collect();
    tiles.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    let mut rank = [0; 108];
    for (order, (tile, _)) in tiles.into_iter().enumerate() {
        rank[tile] = order as u32;
    }
    for (draw, mut order) in draws {
        let key =
            ((if draw.secondary { 3 } else { 1 }) << 20) + rank[draw.tile] * 4096 + draw.material;
        if order.0 != super::draw_order::Layer::Scene(key) {
            order.0 = super::draw_order::Layer::Scene(key);
        }
    }
}
#[derive(bevy::ecs::system::SystemParam)]
struct PosePublication<'w, 's> {
    roots: Query<
        'w,
        's,
        (
            &'static mut Instance,
            &'static mut Transform,
            &'static mut Visibility,
        ),
    >,
    surfaces: ResMut<'w, Assets<WorldSurface>>,
    records: Res<'w, WorldRecords>,
    shadow_layers: Query<'w, 's, &'static mut bevy::camera::visibility::RenderLayers>,
    draws: Query<
        'w,
        's,
        (&'static mut Visibility, &'static mut bevy::mesh::MeshTag),
        Without<Instance>,
    >,
}

fn pose(
    owner: State,
    clock: Res<super::Clock>,
    prediction: Res<crate::field_view::Prediction>,
    art: Option<Res<Art>>,
    PosePublication {
        mut roots,
        mut surfaces,
        records,
        mut shadow_layers,
        mut draws,
    }: PosePublication,
    warming: Option<Res<warm::Draws>>,
    mut residency: ResMut<ResidencyStats>,
) {
    residency.skipped_publications = 0;
    let Some(scene) = owner.get() else { return };
    let Some(art) = art.filter(|a| a.ready) else {
        return;
    };
    let _timer = crate::performance::smoothing_profile::Timer::start(1);
    let future = prediction
        .world()
        .filter(|next| interpolation::continuous(scene, next));
    let sleep_hidden = warming.is_none();
    let key = interpolation::Key {
        source: owner
            .live
            .as_ref()
            .map(|s| s.last_changed())
            .or_else(|| owner.capture.as_ref().map(|s| s.last_changed()))
            .unwrap(),
        prediction: future.map(|_| prediction.counts()[0]),
        clock: clock.0.tick(),
    };
    let render_origin = render_origin(scene);
    for (mut instance, mut transform, mut visibility) in &mut roots {
        if !instance.prepared {
            continue;
        }
        let part = &art.models[&instance.model][instance.part];
        let endpoints_changed = instance.render.key != Some(key);
        if endpoints_changed {
            let mut cache = std::mem::take(&mut instance.render);
            model_pose(
                scene,
                &instance,
                part,
                clock.0.tick(),
                render_origin,
                &mut cache.from,
            );
            if let Some(next) = future {
                model_pose(
                    next,
                    &instance,
                    part,
                    clock.0.tick().wrapping_add(1),
                    render_origin,
                    &mut cache.to,
                );
            }
            cache.key = Some(key);
            instance.render = cache;
            let slot = instance.render.from.slot;
            if instance.clip.map(|c| c.0) != slot {
                instance.clip = slot.map(|slot| (slot, scene.session.events.tick()));
            }
        }
        let cache = &instance.render;
        if sleep_hidden && !cache.from.visible {
            // Native simulation and clip clocks continue. Publish the fresh
            // transform/material/skin state on the first visible frame.
            visibility.set_if_neq(Visibility::Hidden);
            residency.skipped_publications += 1;
            continue;
        }
        let continuous = future.is_some() && cache.from.continuous(&cache.to);
        let alpha = if continuous { prediction.alpha } else { 0. };
        let mut render_transform = cache.from.transform;
        if alpha > 0. {
            render_transform.translation = render_transform
                .translation
                .lerp(cache.to.transform.translation, alpha);
            render_transform.rotation = render_transform
                .rotation
                .slerp(cache.to.transform.rotation, alpha);
            render_transform.scale = render_transform.scale.lerp(cache.to.transform.scale, alpha);
        }
        transform.set_if_neq(render_transform);
        visibility.set_if_neq(if cache.from.visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if endpoints_changed {
            for (index, handle) in instance.materials.iter().enumerate() {
                let from = &cache.from.materials[index];
                let target = continuous.then(|| &cache.to.materials[index]);
                let motion = target.map_or(Vec4::ZERO, |to| {
                    crate::field_view::prediction::uv_scrolls(
                        from.offsets,
                        to.offsets,
                        from.scrolls,
                        1.,
                    ) - from.offsets
                });
                let tint_motion = target.map_or(Vec4::ZERO, |to| to.tint - from.tint);
                // Visibility/camera discontinuities keep their committed fog. The
                // ordinary draws share one interpolated range in the camera buffer.
                let view_fog = cache.from.fog_range != Vec4::ZERO
                    && (future.is_none()
                        || continuous
                        || cache.from.fog_range == cache.to.fog_range);
                let fog_range = if view_fog {
                    Vec4::ZERO
                } else {
                    cache.from.fog_range
                };
                if surfaces.get(handle).is_some_and(|surface| {
                    surface.uv_offsets != from.offsets
                        || surface.uv_motion != motion
                        || surface.tint != from.tint
                        || surface.tint_motion != tint_motion
                        || surface.fog_range != fog_range
                        || surface.world_fog != view_fog
                        || from.blend.is_some_and(|blend| surface.blend != blend)
                }) {
                    let surface = surfaces.get_mut_untracked(handle).unwrap();
                    surface.uv_offsets = from.offsets;
                    surface.uv_motion = motion;
                    surface.tint = from.tint;
                    surface.tint_motion = tint_motion;
                    surface.fog_color = FOG_COLOR;
                    surface.fog_range = fog_range;
                    surface.world_fog = view_fog;
                    if let Some(blend) = from.blend {
                        surface.blend = blend;
                    }
                    records.update(surface);
                }
            }
            let mut moving = std::mem::take(&mut instance.motion_draws);
            moving.clear();
            moving.extend(instance.draws.iter().filter_map(|&(entity, slot)| {
                surfaces
                    .get(&instance.materials[slot])
                    .is_some_and(|surface| {
                        surface.uv_motion != Vec4::ZERO || surface.tint_motion != Vec4::ZERO
                    })
                    .then_some(entity)
            }));
            instance.motion_draws = moving;
        }
        for &entity in &instance.motion_draws {
            if let Ok((_, mut tag)) = draws.get_mut(entity) {
                tag.set_if_neq(bevy::mesh::MeshTag::with_type::<Instance>(alpha.to_bits()));
            }
        }
        if !endpoints_changed {
            continue;
        }
        shadows::update_range(scene, &instance, &mut shadow_layers);
        let session = &scene.session;
        let character = match instance.model {
            Model::Actor(id @ 1..=9) => Some(u32::from(id)),
            Model::Actor(id @ 204..=212) => Some(u32::from(id - 203)),
            _ => None,
        };
        let hidden = character.and_then(|character| {
            resonance_content::appearance::hidden_accessory(
                character,
                &session.events.world.event_flags,
            )
        });
        if character.is_none() {
            continue;
        }
        for &(entity, slot) in &instance.draws {
            if let Ok((mut visibility, _)) = draws.get_mut(entity) {
                // Hide accessory geometry without removing its animated bones.
                let hide = part.spec.material_nodes.get(slot).is_some_and(|nodes| {
                    nodes.iter().any(|&node| {
                        let name = part.spec.bone_names[usize::from(node)].as_str();
                        name.starts_with("kk") || hidden == Some(name)
                    })
                });
                visibility.set_if_neq(if hide {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                });
            }
        }
    }
}
fn model_pose(
    scene: &Scene,
    instance: &Instance,
    part: &Part,
    clock: u32,
    render_origin: Option<Position>,
    out: &mut interpolation::ModelPose,
) {
    out.materials.clear();
    let mut transform = Transform::IDENTITY;
    let session = &scene.session;
    let state = session.travel.state();
    let mount = session.travel.displayed_mount();
    let tick = session.events.tick();
    let formation = &session.events.world.party.as_ref().unwrap().formation;
    let cinema = session.cinematic.as_ref();
    let portal = session.portal();
    let portal_age = portal.and_then(game::Portal::effect_ticks);
    let origin = cinema.map_or(state.position, cinematic::origin);
    let angel_progress = session
        .events
        .memory()
        .read(
            resonance_content::appearance::ANGEL_PROGRESS,
            symphonia_script::Width::S32,
        )
        .expect("angel progress is a valid global");
    let character = match instance.model {
        Model::Actor(id @ 1..=9) => Some(u32::from(id)),
        Model::Actor(id @ 204..=212) => Some(u32::from(id - 203)),
        _ => None,
    };
    let mut visible = true;
    let mut slot = None;
    let mut heading = 0.;
    let mut scale = Vec3::ONE;
    let mut uv_offset = 0.;
    let mut brightness = 1.;
    let mut alpha = 1.;
    let position = if let Some(index) = instance.barrier {
        if let Some(barrier) = scene.effects.barriers.get(index).and_then(Option::as_ref) {
            heading = barrier.heading;
            uv_offset = barrier.uv_offset();
            barrier.position
        } else {
            visible = false;
            state.position
        }
    } else if let Some(index) = instance.wake {
        if let Some(wake) = &scene.effects.wakes[index] {
            let fraction = wake.age as f32 / wake.duration as f32;
            scale = Vec3::splat(0.6 * (1. + fraction));
            let fade_in = fraction * 5.;
            let fade_out = (1. - fraction) * 1.25;
            brightness = fade_in.min(fade_out);
            uv_offset = (tick & 255) as f32 / 256.;
            slot = Some(0);
            wake.position
        } else {
            visible = false;
            state.position
        }
    } else if let Some(member) = instance.flight {
        visible = mount == Mount::Rheairds && member < formation.len();
        let (position, lift) = flight_position(session, member);
        scale = Vec3::splat(lift);
        if instance.model == Model::Actor(effects::PORTAL_MODEL) {
            visible &= portal_age.is_some();
            scale = Vec3::ONE;
            slot = portal_age.map(|_| 0);
        } else if instance.model == Model::Actor(203) {
            let fraction = session.travel.speed_fraction();
            scale *= Vec3::new(
                0.5 + 0.5 * fraction,
                0.25 + 0.75 * fraction,
                0.5 + 0.5 * fraction,
            );
            uv_offset = (tick & 127) as f32 / 128.;
            brightness = (64. + 64. * fraction) / 255.;
            slot = Some(0);
        } else {
            uv_offset = member as f32 * 0.25;
        }
        position
    } else if let Some(index) = instance.enemy {
        if let Some(symbol) = session.enemies.get(index) {
            alpha = f32::from(session.travel.enemy_opacity(symbol.position)) / 255.;
            visible = instance.model == Model::Actor(100 + u16::from(symbol.variant)) && alpha > 0.;
            heading = symbol.display_heading();
            slot = Some(symbol.animation);
            symbol.position
        } else {
            visible = false;
            state.position
        }
    } else if let Some(id) = instance.landmark {
        visible = session
            .locations
            .appearance(id)
            .is_some_and(|a| match a.marker {
                Marker::Model(id) => instance.model == Model::Marker(id),
                Marker::FieldPoint => {
                    matches!(instance.model, Model::Actor(99) | Model::Marker(17))
                        && a.interaction != resonance_content::overworld::Interaction::Disabled
                }
                _ => false,
            });
        visible |= instance.model == Model::Actor(99)
            && session
                .discovery()
                .is_some_and(|(location, _)| location == id);
        if part.spec.autoplay || matches!(instance.model, Model::Actor(99) | Model::Marker(1)) {
            slot = Some(0);
        }
        if instance.model == Model::Marker(17) {
            let [near, far] = scene
                .package
                .definition
                .movement
                .camera_distances
                .for_view(state.alternate_perspective);
            alpha = ((far - session.travel.camera_distance()) / (far - near)).clamp(0., 1.);
            visible &= !mount.long_range() && alpha > 0.;
        }
        if instance.model == Model::Marker(1) {
            let landmark = session.locations.definition(id).unwrap();
            let position = scene.landmarks[&id];
            // The portal archive also contains reference spheres more than
            // 22,000 units from its origin. Gate this
            // model at 10,000 + entrance radius, before mesh culling.
            visible &= origin.distance_to(position) < 10000. + landmark.radius;
            Position::from_map([position.map()[0], position.map()[1], 0.]).unwrap()
        } else {
            scene.landmarks[&id]
        }
    } else {
        match instance.model {
            Model::Sky(variant) => {
                visible = variant == scene.sky && cinema.is_none_or(|c| !matches!(c.id, 521 | 526));
                cinema.map_or_else(
                    || Position::from_map([origin.map()[0], origin.map()[1], -100.]).unwrap(),
                    cinematic::sky_position,
                )
            }
            Model::Tile(index, alternate) => {
                visible = scene.alternates.contains(&index) == alternate;
                if part.spec.autoplay {
                    slot = Some(0);
                }
                Position::from_map([
                    (index % 12) as f32 * TILE_SIZE + TILE_SIZE / 2.,
                    (index / 12) as f32 * TILE_SIZE + TILE_SIZE / 2.,
                    0.,
                ])
                .unwrap()
            }
            Model::Actor(id) => {
                heading = state.heading;
                visible = match mount {
                    Mount::Foot => id == scene.leader(),
                    Mount::Noishe => id == scene.leader() || id == 202,
                    Mount::Rheairds => {
                        (204..=212).contains(&id)
                            && formation.iter().take(4).any(|&c| u16::from(c) + 203 == id)
                    }
                    Mount::Ship => {
                        id == 201
                            || id == 214
                            || (state.mount == Mount::Foot && id == scene.leader())
                    }
                };
                slot = Some(
                    if let Some(animation) = &scene.animation
                        && id == scene.leader()
                    {
                        animation.slot
                    } else if mount == Mount::Noishe && id == scene.leader() {
                        4
                    } else {
                        locomotion_slot(mount, session.travel.speed())
                    },
                );
                if id == 201 {
                    let (position, size) =
                        session.travel.ship_pose().unwrap_or((state.position, 0.));
                    scale = Vec3::splat(size);
                    Position::from_map([position.map()[0], position.map()[1], 0.]).unwrap()
                } else if id == 214 {
                    visible &= state.mount == Mount::Ship && session.travel.player_has_control();
                    let fraction = session.travel.speed_fraction();
                    scale = Vec3::splat(0.3 * (1. + fraction));
                    brightness = fraction;
                    uv_offset = (tick & 63) as f32 / 64.;
                    slot = Some(0);
                    Position::from_map([state.position.map()[0], state.position.map()[1], 0.])
                        .unwrap()
                } else if mount == Mount::Rheairds && (204..=212).contains(&id) {
                    let member = formation
                        .iter()
                        .position(|&c| u16::from(c) + 203 == id)
                        .unwrap_or(0);
                    flight_position(session, member).0
                } else {
                    Position::from_map([
                        state.position.map()[0],
                        state.position.map()[1],
                        state.altitude,
                    ])
                    .unwrap()
                }
            }
            Model::Cinematic(actor) => {
                let playback = cinema.unwrap();
                slot = Some(0);
                alpha = cinematic::opacity(playback, actor);
                visible = alpha > 0.;
                if cinematic::background(&playback.definition, actor) {
                    cinematic::sky_position(playback)
                } else {
                    state.position
                }
            }
            Model::Marker(_) => unreachable!(),
        }
    };
    let fading_vehicle = matches!(instance.model, Model::Actor(200 | 203 | 204..=212));
    if fading_vehicle {
        alpha *= portal.map_or(1., |p| f32::from(p.vehicle_opacity()) / 255.);
        visible &= alpha > 0.;
    }
    let delta = origin.displacement_to(position);
    if instance.model == Model::Actor(99) {
        // Keep discoveries visible across the same ground horizon as other
        // landmarks; the contact radius must not become their draw distance.
        // Long-range vehicle travel still suppresses their interaction/model.
        let distance = delta[0].hypot(delta[1]);
        alpha *= ((10000. - distance) / 2000.).clamp(0., 1.);
        visible &= !mount.long_range() && alpha > 0.;
    }
    if matches!(instance.model, Model::Actor(_)) && cinema.is_some() {
        visible = false;
    }
    // Cull the mesh bounds and place each part relative to the actor.
    transform.translation = render_origin.map_or_else(
        || Vec3::new(delta[0], delta[1], position.map()[2]),
        |anchor| interpolation::render_position(anchor, origin, position),
    ) + Vec3::from_array(part.spec.translation);
    transform.scale = scale;
    let background = matches!(instance.model, Model::Sky(_))
        || matches!(instance.model, Model::Cinematic(actor)
                    if cinematic::background(&cinema.unwrap().definition, actor));
    let fog_range = if !background {
        let far = if cinema.is_some() {
            cinematic::FAR_CLIP
        } else {
            session.travel.camera_distance() + 10000.
        };
        Vec4::new(far * 0.5, far * 0.75, 0., 0.)
    } else {
        Vec4::ZERO
    };
    out.fog_range = fog_range;
    {
        for binding in &part.spec.materials {
            let mut offset = Vec4::new(
                0.,
                if binding.color.as_ref().is_some_and(|b| b.texture == 0) {
                    uv_offset
                } else {
                    0.
                },
                0.,
                if binding.multiply.as_ref().is_some_and(|b| b.texture == 0) {
                    uv_offset
                } else {
                    0.
                },
            );
            if let Some(character) = character
                && let Some(channels) = &part.spec.appearance
            {
                for (stage, texture) in [&binding.color, &binding.multiply].into_iter().enumerate()
                {
                    let Some(texture) = texture else { continue };
                    if channels.costume == Some(texture.texture) {
                        offset[stage * 2 + 1] +=
                            f32::from(resonance_content::appearance::costume_frame(
                                character,
                                &session.events.world.event_flags,
                            )) / 4.;
                    }
                    if channels.eyes == Some(texture.texture) {
                        offset[stage * 2 + 1] += f32::from(
                            resonance_content::appearance::forced_face(character, angel_progress)
                                .unwrap_or(0),
                        ) / 16.;
                    }
                }
            }
            if let Model::Sky(variant) = instance.model {
                let uv = [&binding.color, &binding.multiply].map(|binding| {
                    binding.as_ref().map_or(0., |binding| {
                        effects::sky_scroll(variant, binding.texture, tick)
                    })
                });
                offset = Vec4::new(uv[0], 0., uv[1], 0.);
            } else if instance.model == Model::Actor(effects::PORTAL_MODEL) {
                let uv = [&binding.color, &binding.multiply].map(|binding| {
                    binding.as_ref().map_or(0., |b| {
                        effects::portal_uv(portal_age.unwrap_or(0), b.texture)
                    })
                });
                offset = Vec4::new(0., uv[0], 0., uv[1]);
            } else if instance.model == Model::Actor(effects::BARRIER_MODEL) {
                offset = Vec4::new(0., uv_offset, 0., 0.);
            } else if instance.model == Model::Marker(17) {
                let scroll = (tick & 127) as f32 / 128.;
                offset = Vec4::new(scroll, 0., scroll, 0.);
            } else if let Model::Cinematic(actor) = instance.model {
                let uv = [&binding.color, &binding.multiply].map(|binding| {
                    binding.as_ref().map_or(Vec2::ZERO, |b| {
                        cinematic::uv(cinema.unwrap(), actor, b.texture, clock)
                    })
                });
                offset = Vec4::new(uv[0].x, uv[0].y, uv[1].x, uv[1].y);
            } else if matches!(instance.model, Model::Tile(..)) {
                let uv = [&binding.color, &binding.multiply].map(|binding| {
                    binding
                        .as_ref()
                        .and_then(|binding| {
                            part.spec
                                .texture_animations
                                .iter()
                                .find(|animation| animation.texture == binding.texture)
                        })
                        .map_or([0.; 2], |animation| animation.offset(u64::from(tick)))
                });
                offset = Vec4::new(uv[0][0], uv[0][1], uv[1][0], uv[1][1]);
            }
            let tint = part.spec.outline_color_for(binding).map_or(Vec4::ONE, |c| {
                Vec4::from_array(c.map(|v| f32::from(v) / 255.))
            }) * Vec4::new(brightness, brightness, brightness, alpha);
            let vehicle_blend = if instance.model == Model::Actor(203) {
                Some(Blend::Additive)
            } else {
                (alpha < 1. || binding.blend).then_some(Blend::Alpha)
            };
            out.materials.push(interpolation::SurfacePose {
                offsets: offset,
                tint,
                blend: (fading_vehicle || instance.enemy.is_some()).then_some(vehicle_blend),
                scrolls: std::array::from_fn(|stage| {
                    let texture = [&binding.color, &binding.multiply][stage]
                        .as_ref()
                        .map(|b| b.texture);
                    interpolation::scroll(scene, instance, part, texture)
                }),
            });
        }
    }
    transform.rotation = if instance.barrier.is_some() {
        Quat::from_rotation_z(heading)
    } else if instance.landmark.is_none()
        && instance.enemy.is_none()
        && matches!(instance.model, Model::Actor(_))
    {
        match mount {
            Mount::Rheairds => flight_rotation(
                state.camera_yaw,
                session.travel.pitch(),
                session.travel.bank(),
            ),
            Mount::Ship => Quat::from_rotation_z(
                std::f32::consts::PI
                    - state.camera_yaw
                    - (0.75 * session.travel.bank()).to_radians(),
            ),
            _ => Quat::from_rotation_z(heading),
        }
    } else {
        Quat::from_rotation_z(heading)
    };
    out.transform = transform;
    out.visible = visible;
    out.slot = slot;
}

fn flight_rotation(yaw: f32, pitch: f32, bank: f32) -> Quat {
    // Pitch and roll belong to the craft's local axes, before world heading.
    Quat::from_rotation_z(std::f32::consts::PI - yaw - (0.5 * bank).to_radians())
        * Quat::from_rotation_y(-0.015 * bank)
        * Quat::from_rotation_x((pitch / 3.).to_radians())
}

/// Native flight formation expands as the craft lifts clear of the terrain.
fn flight_position(session: &game::Session, member: usize) -> (Position, f32) {
    let state = session.travel.state();
    let lift = ((state.altitude - state.position.map()[2]) / 100.).clamp(0.05, 1.);
    let (radius, angle) = match member {
        1 => (450., 120f32.to_radians()),
        2 => (450., -120f32.to_radians()),
        3 => (575., std::f32::consts::PI),
        _ => (0., 0.),
    };
    let angle = angle + state.camera_yaw + (0.5 * session.travel.bank()).to_radians();
    (
        Position::from_map([
            state.position.map()[0] + radius * lift * angle.sin(),
            state.position.map()[1] - radius * lift * angle.cos(),
            state.altitude,
        ])
        .unwrap(),
        lift,
    )
}
fn locomotion_slot(mount: Mount, speed: f32) -> u16 {
    let speed = speed.abs();
    let running = match mount {
        Mount::Foot | Mount::Noishe => Gait::at(speed, 1.) == Gait::Run,
        _ => speed > 8.,
    };
    if speed <= 0.01 {
        0
    } else if running {
        2
    } else {
        1
    }
}

fn gait_rate(slot: u16, speed: f32) -> f32 {
    if slot == 2 { Gait::Run } else { Gait::Walk }.rate(speed, 1.)
}

fn animation_sample<'a>(
    scene: &Scene,
    instance: &Instance,
    part: &'a Part,
    slot: u16,
    start: u32,
) -> Option<(&'a Arc<resonance_content::animation::Motion>, f32)> {
    let index = part
        .spec
        .clips
        .iter()
        .position(|c| c.resource_slot == slot)?;
    let clip = &part.motions[index];
    let elapsed_ticks = scene.session.events.tick().saturating_sub(start);
    let elapsed = elapsed_ticks as f32 / resonance_content::ANIMATION_HZ;
    let duration = part.spec.clips[index].duration_seconds;
    let seconds = if matches!(instance.model, Model::Cinematic(_)) {
        scene
            .session
            .cinematic
            .as_ref()
            .unwrap()
            .seconds()
            .min(duration)
    } else if instance.model == Model::Actor(effects::PORTAL_MODEL) {
        scene
            .session
            .portal()
            .and_then(game::Portal::effect_ticks)
            .unwrap_or(0) as f32
            / resonance_content::ANIMATION_HZ
    } else if let Some(index) = instance.wake {
        let Some(wake) = &scene.effects.wakes[index] else {
            return None;
        };
        (wake.age as f32 / resonance_content::ANIMATION_HZ * effects::WAKE_RATE).min(duration)
    } else if instance.model == Model::Actor(99) {
        scene
            .session
            .discovery()
            .filter(|(id, _)| Some(*id) == instance.landmark)
            .map_or(0., |(_, start)| {
                (scene.session.events.tick().saturating_sub(start) as f32
                    / resonance_content::ANIMATION_HZ)
                    .min(duration)
            })
    } else if slot >= 4 {
        if scene.animation.is_none() {
            duration
        } else {
            elapsed.min(duration)
        }
    } else if let Model::Actor(actor) = instance.model
        && let Some(gait) = scene.effects.particles.gait_elapsed(actor, slot)
    {
        gait / resonance_content::ANIMATION_HZ
    } else {
        resonance_events::AnimationClip::from(&part.spec.clips[index])
            .sample_tick(elapsed_ticks, true) as f32
            / resonance_content::ANIMATION_HZ
    };
    Some((clip, seconds))
}
#[allow(clippy::too_many_arguments)] // Independent Bevy resources and queries for visual publication.
fn animate(
    owner: State,
    art: Option<Res<Art>>,
    prediction: Res<crate::field_view::Prediction>,
    mut roots: Query<&mut Instance>,
    mut nodes: Query<&mut Transform>,
    mut affine: ResMut<sparse_animation::affine::Locals>,
    mut exit: Failures,
) {
    let Some(scene) = owner.get() else { return };
    let Some(art) = art.filter(|a| a.ready) else {
        return;
    };
    let _timer = crate::performance::smoothing_profile::Timer::start(1);
    let future = prediction
        .world()
        .filter(|next| interpolation::continuous(scene, next));
    for mut instance in &mut roots {
        if !instance.prepared {
            continue;
        }
        // Native animation sampling is absolute in time. Hidden models can
        // sample the current endpoints immediately on becoming visible again.
        if !instance.render.from.visible {
            continue;
        }
        let Some((slot, start)) = instance.clip else {
            continue;
        };
        let part = &art.models[&instance.model][instance.part];
        let Some(current) = animation_sample(scene, &instance, part, slot, start) else {
            continue;
        };
        let next = future
            .filter(|_| instance.render.from.continuous(&instance.render.to))
            .and_then(|scene| {
                let slot = instance.render.to.slot?;
                let start = instance
                    .clip
                    .filter(|clip| clip.0 == slot)
                    .map_or(scene.session.events.tick(), |clip| clip.1);
                animation_sample(scene, &instance, part, slot, start)
            });
        if instance.render.bones_key != instance.render.key {
            let mut poses = std::mem::take(&mut instance.render.bones);
            let next = next.unwrap_or(current);
            let result = instance.binding.sample_endpoints(
                (current.0.as_ref(), current.1),
                (next.0.as_ref(), next.1),
                &mut poses,
            );
            instance.render.bones = poses;
            if let Err(error) = result {
                exit.fail("World animation failed", error);
                return;
            }
            instance.render.bones_key = instance.render.key;
        }
        let alpha = if next.is_some() { prediction.alpha } else { 0. };
        for pose in &instance.render.bones {
            if let Ok(mut transform) = nodes.get_mut(pose.entity) {
                let sampled = pose.poses.sample(alpha);
                if affine.get(pose.entity, *transform) != sampled {
                    affine.set(pose.entity, &mut transform, sampled);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct CameraPose {
    transform: Transform,
    fov: f32,
    far: f32,
    brightness: Vec4,
}
// Scenery stays fixed within a map tile. Move the view instead of moving every
// mesh for each render fraction, keeping the toroidal world close to zero.
fn render_origin(scene: &Scene) -> Option<Position> {
    scene
        .session
        .cinematic
        .is_none()
        .then(|| interpolation::render_origin(scene.session.travel.state().position))
}

fn camera_pose(
    scene: &Scene,
    render_origin: Option<Position>,
    allow_departure_fade: bool,
) -> CameraPose {
    let state = scene.session.travel.state();
    let distance = scene.session.travel.camera_distance();
    let angle = scene.session.camera.angle();
    let direction = Vec3::new(state.camera_yaw.sin(), state.camera_yaw.cos(), 0.);
    let lead = scene.session.camera.lead(state.alternate_perspective);
    let target = -direction * lead + Vec3::Z * (state.altitude * 0.75 + 85.);
    let eye = target + direction * distance * angle.cos() + Vec3::Z * distance * angle.sin();
    let bank = if scene.session.travel.displayed_mount().airborne() {
        scene.session.travel.bank() / 400.
    } else {
        0.
    };
    let up = Vec3::new(-bank * direction.y, bank * direction.x, 1.);
    let (mut eye, rotation, fov, far) = if let Some(playback) = &scene.session.cinematic {
        let camera = playback.camera();
        let mut eye = Vec3::from_array(camera.position);
        let mut target = Vec3::from_array(camera.target);
        let mut rotation = Quat::from_array(camera.orientation);
        let center = Vec3::new(eye.x, eye.y, 0.);
        if playback.id == 520 || (playback.id == 517 && playback.ticks() >= 1620) {
            // Cosmetic shake is deterministic without consuming encounter RNG.
            let jitter = |axis: u32| {
                let value = playback
                    .ticks()
                    .wrapping_mul(1664525)
                    .wrapping_add(axis.wrapping_mul(1013904223));
                ((value ^ (value >> 16)) % 500) as f32 - 250.
            };
            eye += Vec3::new(jitter(0), jitter(1), jitter(2)) / 500.;
            target += Vec3::new(jitter(3), jitter(4), jitter(5)) / 50.;
            rotation = Quat::from_rotation_arc(
                (Vec3::from_array(camera.target) - Vec3::from_array(camera.position)).normalize(),
                (target - eye).normalize(),
            ) * rotation;
        }
        (eye - center, rotation, 18.9f32, cinematic::FAR_CLIP)
    } else {
        (
            eye,
            Transform::from_translation(eye)
                .looking_at(target, up)
                .rotation,
            31.668,
            distance + 10000.,
        )
    };
    if let Some(anchor) = render_origin {
        let delta = anchor.displacement_to(state.position);
        eye += Vec3::new(delta[0], delta[1], 0.);
    }
    let (fade, white) =
        if allow_departure_fade && let Some(fade) = scene.session.field_departure_fade() {
            (f32::from(fade) / 255., false)
        } else if let Some(portal) = scene.session.portal() {
            (f32::from(portal.fade()) / 255., true)
        } else {
            scene
                .session
                .cinematic
                .as_ref()
                .map_or((0., false), |c| c.fade())
        };
    CameraPose {
        transform: Transform::from_translation(eye).with_rotation(rotation),
        fov,
        far,
        brightness: Vec4::new(1. - fade, if white { fade } else { 0. }, 0., 0.),
    }
}
#[allow(clippy::too_many_arguments)] // Publishes the camera and its terrain submission order together.
fn camera(
    owner: State,
    warming: Option<Res<warm::Draws>>,
    transition_failure: Option<Res<crate::new_game::TransitionFailure>>,
    prediction: Res<crate::field_view::Prediction>,
    display: Res<super::display::Display>,
    mut cameras: Query<
        (&mut Transform, &mut Projection, &mut DistanceFog),
        With<super::FieldCamera>,
    >,
    mut terrain: Query<(&TerrainDraw, &mut super::draw_order::DrawOrder)>,
    mut outputs: ResMut<Assets<TitleOutput>>,
    mut clear: ResMut<ClearColor>,
) {
    let Some(scene) = owner.get() else {
        return;
    };
    let state = scene.session.travel.state();
    let mut center = state.position;
    let mut direction = Vec2::new(state.camera_yaw.sin(), state.camera_yaw.cos());
    if warming.is_some() {
        terrain_order(scene, center, direction, &mut terrain);
        return;
    }
    clear.0 = Color::linear_rgb(60. / 255., 130. / 255., 30. / 255.);
    let render_origin = render_origin(scene);
    let mut pose = camera_pose(scene, render_origin, transition_failure.is_none());
    let mut fog_range = Vec2::new(pose.far * 0.5, pose.far * 0.75);
    if let Some(next_scene) = prediction
        .world()
        .filter(|next| interpolation::continuous(scene, next))
    {
        let next = camera_pose(next_scene, render_origin, transition_failure.is_none());
        fog_range = fog_range.lerp(Vec2::new(next.far * 0.5, next.far * 0.75), prediction.alpha);
        if pose
            .transform
            .translation
            .distance(next.transform.translation)
            < 1024.
        {
            pose.transform.translation = pose
                .transform
                .translation
                .lerp(next.transform.translation, prediction.alpha);
            pose.transform.rotation = pose
                .transform
                .rotation
                .slerp(next.transform.rotation, prediction.alpha);
            if scene.session.cinematic.is_none() && prediction.alpha > 0. {
                let next_state = next_scene.session.travel.state();
                center = travel_center(center, next_state.position, prediction.alpha);
                if state.camera_yaw != next_state.camera_yaw {
                    direction = pose.transform.back().as_vec3().truncate();
                }
            }
            pose.fov += (next.fov - pose.fov) * prediction.alpha;
            pose.far += (next.far - pose.far) * prediction.alpha;
            pose.brightness = pose.brightness.lerp(next.brightness, prediction.alpha);
        }
    }
    terrain_order(scene, center, direction, &mut terrain);
    for (mut transform, mut projection, mut fog) in &mut cameras {
        *fog = DistanceFog {
            color: Color::linear_rgb(FOG_COLOR.x, FOG_COLOR.y, FOG_COLOR.z),
            start: fog_range.x,
            end: fog_range.y,
        };
        *transform = pose.transform;
        *projection = Projection::custom(super::camera::TitleProjection(PerspectiveProjection {
            fov: pose.fov.to_radians(),
            aspect_ratio: display.0.aspect(),
            near: 100.,
            far: pose.far,
            ..default()
        }));
    }
    TitleOutput::update(&mut outputs, |value| *value = pose.brightness);
}

#[allow(clippy::too_many_arguments)]
fn ui(
    mut commands: Commands,
    owner: State,
    warming: Option<Res<warm::Draws>>,
    mut art: Option<ResMut<Art>>,
    mut prediction: ResMut<crate::field_view::Prediction>,
    display: Res<super::display::Display>,
    mut images: ResMut<Assets<Image>>,
    server: Res<AssetServer>,
    mut materials: ResMut<Assets<super::field_ui::Surface>>,
    mut exit: Failures,
    prompt_device: Res<crate::input_icons::DeviceTracker>,
) {
    let Some(scene) = owner.get().filter(|_| warming.is_none()) else {
        return;
    };
    let Some(ui) = art.as_mut().and_then(|a| a.ui.as_mut()) else {
        return;
    };
    match ui.ready(&images, &server) {
        Ok(true) => {}
        Ok(false) => return,
        Err(error) => {
            exit.fail("World interface failed", error);
            return;
        }
    }
    let _timer = crate::performance::smoothing_profile::Timer::start(2);
    ui.set_prompt_device(prompt_device.device());
    if let Err(error) = ui.render(
        &scene.session,
        Some(&mut prediction),
        &scene.package.resources.text,
        display.0,
        &mut commands,
        &mut images,
        &mut materials,
    ) {
        exit.fail("World interface failed", error);
    }
}

pub(super) fn ready(world: &mut World) -> bool {
    world
        .get_resource::<Art>()
        .is_some_and(|a| a.ready && a.spawned)
        && world
            .resource::<super::loading::Resident>()
            .active
            .load(Ordering::Acquire)
        && world.query::<&Instance>().iter(world).all(|p| p.prepared)
}

#[cfg(test)]
pub(crate) fn residency_roots(world: &mut World) -> std::collections::BTreeSet<Entity> {
    let retained = world.resource::<Retained>();
    for art in retained.0.iter().flatten() {
        art.dormant.assert_suspended(world);
        for (entity, instance) in &art.retired {
            assert!(world.get::<Instance>(*entity).is_none());
            assert_eq!(world.get::<Visibility>(*entity), Some(&Visibility::Hidden));
            assert!(
                instance.clip.is_none(),
                "retired world retained animation playback"
            );
        }
    }
    world
        .query_filtered::<Entity, With<Instance>>()
        .iter(world)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locomotion_runs_above_the_walking_limit_for_foot_and_noishe_only() {
        let limit = resonance_events::stride::MAXIMUM_WALK_SPEED;
        for mount in [Mount::Foot, Mount::Noishe] {
            for (speed, expected) in [
                (0., 0),
                (0.01, 0),
                (0.02, 1),
                (limit, 1),
                (limit + 0.001, 2),
                (10., 2),
            ] {
                assert_eq!(locomotion_slot(mount, speed), expected);
            }
        }
        for mount in [Mount::Ship, Mount::Rheairds] {
            assert_eq!(locomotion_slot(mount, 8.), 1);
            assert_eq!(locomotion_slot(mount, 8.001), 2);
        }
        assert!((gait_rate(1, limit) - Gait::Walk.rate(limit, 1.)).abs() < 1e-6);
        assert!((gait_rate(2, 10.) - Gait::Run.rate(10., 1.)).abs() < 1e-6);
    }

    #[test]
    fn flight_pitch_and_bank_follow_local_axes_at_every_heading() {
        for yaw in [0., std::f32::consts::FRAC_PI_2, std::f32::consts::PI] {
            let pitch = flight_rotation(yaw, 30., 0.);
            assert!(
                (pitch * Vec3::Y).z > 0.1,
                "pitch must lift the nose at yaw {yaw}"
            );
            assert!(
                (pitch * Vec3::X).z.abs() < 0.0001,
                "pitch must not roll the wings"
            );
            let bank = flight_rotation(yaw, 0., 10.);
            assert!(
                (bank * Vec3::X).z > 0.1,
                "bank must roll the wings at yaw {yaw}"
            );
            assert!(
                (bank * Vec3::Y).z.abs() < 0.0001,
                "bank must not pitch the nose"
            );
        }
    }
}

#[cfg(test)]
mod keymap_tests {
    use super::*;
    use resonance_content::input::{AxisDirection, PhysicalInput, StandardAction};
    #[test]
    fn a_remapped_stick_direction_can_start_skits_without_repeating_while_held() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Controls>()
            .init_resource::<crate::config::Preferences>()
            .add_systems(Update, controls);
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .keymap
            .assign(
                StandardAction::Skit,
                PhysicalInput::Axis(AxisDirection::RightUp),
            );
        let mut pad = Gamepad::default();
        pad.analog_mut().set(GamepadAxis::RightStickY, 0.9);
        let entity = app.world_mut().spawn(pad).id();
        app.update();
        assert!(app.world().resource::<Controls>().0.skit);
        app.world_mut().resource_mut::<Controls>().0.skit = false;
        app.update();
        assert!(!app.world().resource::<Controls>().0.skit);
        app.world_mut()
            .get_mut::<Gamepad>(entity)
            .unwrap()
            .analog_mut()
            .set(GamepadAxis::RightStickY, 0.);
        app.update();
        app.world_mut()
            .get_mut::<Gamepad>(entity)
            .unwrap()
            .analog_mut()
            .set(GamepadAxis::RightStickY, 0.9);
        app.update();
        assert!(app.world().resource::<Controls>().0.skit);
    }
}
