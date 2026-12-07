//! Replace opted-in equipment placeholders, including separately staged props.
//! The original prop still owns choreography, visibility, flight and lifetime.
mod choreography;
mod equipment;
use equipment::Equipment;
#[cfg(test)]
use equipment::capture;
pub(super) use equipment::{EquipmentCache, prepare};
mod props;
mod publication;
mod ropes;
use super::{
    draw_order::DrawOrder,
    field_view::{ActorPart, Art, Failures, ModelDraw, Part, State},
    materials::TitleSurface,
    sparse_animation::affine::Locals,
};
use crate::sparse_animation::affine::{PoseEndpoint, PoseWorkspace};
use anyhow::{Context as ContextExt, Result};
use bevy::{
    ecs::{schedule::ScheduleConfigs, system::ScheduleSystem},
    prelude::*,
};
use choreography::apply as choreograph;
pub(super) use publication::publish;
use resonance_content::items::Key as ItemKey;
use resonance_events::effect::Blend;
pub(super) use ropes::render as strings;
use std::collections::{BTreeMap, BTreeSet};
use symphonia_constants::{EquipmentSlot, PartyCharacterId};

fn carried(
    actor: &resonance_events::Actor,
    world: &resonance_events::GameWorld,
) -> Option<resonance_events::FieldWeapon> {
    actor.resource?;
    symphonia_constants::FieldEquipmentModelId::try_from(actor.native_resource?).ok()?;
    actor.field_weapon.or_else(|| {
        let attachment = actor.attachment.as_ref()?;
        let owner = world.field_model_actor(attachment.actor)?;
        resonance_events::FieldWeapon::from_attachment(
            actor.native_resource?,
            owner.native_resource?,
            &attachment.bone,
        )
    })
}

/// Both live simulation and captures wait for the actual replacement scenes.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Readiness<'w, 's> {
    cache: Option<Res<'w, EquipmentCache>>,
    actors: Query<'w, 's, (Entity, &'static ActorPart)>,
    roots: Query<'w, 's, &'static Instance>,
}
impl Readiness<'_, '_> {
    pub(super) fn ready(&self, world: &resonance_events::GameWorld) -> bool {
        let Some(cache) = &self.cache else {
            return false;
        };
        if !cache.assets_ready(world) {
            return false;
        }
        let layers: Vec<_> = self.roots.iter().collect();
        self.actors.iter().all(|(owner, part)| {
            let Some((actor, request)) = cache.request(part, world) else {
                return true;
            };
            part.current(actor) && (part.disabled || request.complete(owner, &layers))
        })
    }
}

/// For tests that inject renderer readiness: the live field's equipment has
/// no models to wait for.
#[cfg(test)]
pub(crate) fn without_models_for_test(world: &mut World) {
    let mut cache = EquipmentCache::default();
    for item in equipment::equipped(
        &world
            .resource::<crate::new_game::Session>()
            .field()
            .events
            .world,
    ) {
        cache.equipment.insert(item.clone(), Equipment::default());
    }
    world.insert_resource(cache);
}

pub(super) fn retire(world: &mut World) {
    super::field_view::retire_models::<Instance>(world);
}

fn selection<'a>(
    actor: &resonance_events::Actor,
    world: &'a resonance_events::GameWorld,
    props: &props::Bindings,
) -> Option<(resonance_events::FieldWeapon, Option<&'a ItemKey>)> {
    let (binding, owner) = if let Some(binding) = carried(actor, world) {
        let owner = actor.field_weapon_owner.as_ref().or_else(|| {
            world
                .actors
                .get(&actor.attachment.as_ref()?.actor)?
                .character
                .as_ref()
        })?;
        (binding, owner)
    } else {
        props.staged(actor)?
    };
    let member = world.party.as_ref()?.member(owner)?;
    let slot = match (binding.character, binding.slot) {
        (PartyCharacterId::Zelos | PartyCharacterId::Kratos, 1) => EquipmentSlot::Arm,
        _ => EquipmentSlot::Weapon,
    };
    let item = member.equipment[slot.index()].as_ref();
    Some((binding, item))
}

/// An empty selection suppresses the generic prop immediately. A pending
/// selection keeps its previous published layers through a cold swap.
enum Request<'a> {
    Empty,
    Pending,
    Model(&'a ItemKey, u8, &'a Equipment, u8),
}

impl Request<'_> {
    fn complete(&self, owner: Entity, states: &[&Instance]) -> bool {
        match *self {
            Self::Empty => true,
            Self::Pending => false,
            Self::Model(item, slot, model, part) => model
                .layers
                .iter()
                .enumerate()
                .filter(|(_, l)| l.part == part)
                .all(|(i, _)| {
                    states
                        .iter()
                        .any(|root| root.prepared && root.matches(owner, item, slot, i))
                }),
        }
    }
}

impl EquipmentCache {
    // Only primary props choose equipment. Outline and wing passes inherit the result.
    fn request<'a>(
        &'a self,
        part: &ActorPart,
        world: &'a resonance_events::GameWorld,
    ) -> Option<(&'a resonance_events::Actor, Request<'a>)> {
        if part.part != 0 || part.pass != 0 {
            return None;
        }
        let actor = world.field_model_actor(part.actor)?;
        let (binding, item) = selection(actor, world, &self.props)?;
        let request = match item {
            None => Request::Empty,
            Some(item) => match self.loaded(item) {
                None => Request::Pending,
                Some(model) => model.part(binding).map_or(Request::Empty, |part| {
                    Request::Model(item, binding.slot, model, part)
                }),
            },
        };
        Some((actor, request))
    }
}
impl Equipment {
    fn has_dynamics(&self, layer: usize) -> bool {
        let layer = &self.layers[layer];
        layer.art.spec.secondary_motion.has_active_chains()
            && self.layers[layer.rig_layer]
                .art
                .spec
                .secondary_motion
                .has_active_chains()
    }

    fn part(&self, binding: resonance_events::FieldWeapon) -> Option<u8> {
        let part = if self.shield {
            binding.slot.checked_sub(1)?
        } else if binding.character == PartyCharacterId::Sheena {
            if binding.slot >= 4 {
                return None;
            }
            binding.slot / 2
        } else {
            binding.slot
        };
        self.layers
            .iter()
            .any(|layer| layer.part == part)
            .then_some(part)
    }
}

#[derive(Component)]
pub(super) struct Instance {
    owner: Entity,
    actor: i32,
    item: ItemKey,
    slot: u8,
    layer: usize,
    birth: u32,
    playback: super::sparse_animation::Clip<[u32; 2]>,
    camera_facing: Vec<Entity>,
    materials: Vec<Handle<TitleSurface>>,
    winding: super::field_pose::Winding,
    geometry: Vec<ModelDraw>,
    ages: [u32; 2],
    continuous: bool,
    dynamics: Option<super::secondary_motion::Rig>,
    future: Option<(u64, Vec<PoseEndpoint>)>,
    choreography: Option<choreography::Mapping>,
    prepared: bool,
    sampled: bool,
    active: bool,
    rope: Option<(Entity, crate::materials::GeometryData, Handle<TitleSurface>)>,
}
impl Instance {
    fn rig_key(&self, cache: &EquipmentCache) -> (Entity, ItemKey, u8, usize) {
        let rig = cache.equipment[&self.item].layers[self.layer].rig_layer;
        (self.owner, self.item.clone(), self.slot, rig)
    }

    fn matches(&self, owner: Entity, item: &ItemKey, slot: u8, layer: usize) -> bool {
        self.owner == owner && &self.item == item && self.slot == slot && self.layer == layer
    }

    fn new(
        (owner, item, slot, layer): (Entity, ItemKey, u8, usize),
        actor: i32,
        birth: u32,
        materials: Vec<Handle<TitleSurface>>,
    ) -> Self {
        Self {
            owner,
            actor,
            item,
            slot,
            layer,
            birth,
            materials,
            playback: default(),
            camera_facing: Vec::new(),
            winding: Default::default(),
            geometry: Vec::new(),
            ages: [0; 2],
            continuous: false,
            dynamics: None,
            future: None,
            choreography: None,
            prepared: false,
            sampled: false,
            active: false,
            rope: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn instances(
    mut commands: Commands,
    state: State,
    cache: Res<EquipmentCache>,
    actors: Query<(Entity, &ActorPart, Option<&crate::field_animation::Rig>)>,
    roots: Query<(Entity, &Instance)>,
    art: Res<Art>,
    mut failures: Failures,
    mut surfaces: ResMut<Assets<TitleSurface>>,
) {
    let field = state.field();
    let world = &field.events.world;
    let mut remaining: BTreeMap<_, _> = roots
        .iter()
        .map(|(entity, r)| ((r.owner, &r.item, r.slot, r.layer), (entity, r.active)))
        .collect();
    let mut holding = BTreeSet::new();
    for (owner, part, rig) in &actors {
        if part.disabled {
            continue;
        }
        let Some((_, request)) = cache.request(part, world) else {
            continue;
        };
        if matches!(request, Request::Empty) {
            continue;
        }
        holding.insert(owner);
        let Request::Model(item, slot, model, model_part) = request else {
            continue;
        };
        for (index, layer) in model
            .layers
            .iter()
            .enumerate()
            .filter(|(_, layer)| layer.part == model_part)
        {
            if remaining.remove(&(owner, item, slot, index)).is_some() {
                continue;
            }
            let key = (owner, item.clone(), slot, index);
            let materials = layer.art.field_materials(&mut surfaces, |_, _| {});
            let (entity, live) = layer.art.spawn(
                &mut commands,
                (
                    Transform::from_translation(Vec3::from_array(layer.art.spec.translation)),
                    Visibility::Hidden,
                ),
            );
            let mut root = Instance::new(key, part.actor, field.effect_clock.tick(), materials);
            let spec = &layer.art.spec;
            root.playback.binding = live
                .binding(spec.bone_names.len())
                .expect("validated equipment skeleton");
            root.camera_facing = live.facing();
            if let Some(rig) = rig {
                let source = &art.models[&part.resource][part.part];
                let grip = cache.props.grip(part.resource);
                match choreography::Mapping::bind(source, layer, grip, rig, &live) {
                    Ok(mapping) => root.choreography = Some(mapping),
                    Err(error) => {
                        failures.skip("field weapon choreography", error);
                        commands.entity(entity).despawn();
                        continue;
                    }
                }
            }
            root.geometry = ModelDraw::bind(
                &mut commands,
                part.actor,
                &layer.art,
                &live,
                &root.materials,
            );
            if model.has_dynamics(index)
                && let Ok(chains) = spec.secondary_motion.prepare(&spec.bone_names)
            {
                root.dynamics = super::secondary_motion::Rig::bind(entity, spec, chains, |name| {
                    live.indexed_joint(spec, name)
                });
            }
            commands.entity(entity).insert(root);
        }
    }
    for ((owner, ..), (entity, active)) in remaining {
        if !(active && holding.contains(&owner)) {
            commands.entity(entity).despawn();
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    prediction: Res<super::field_view::Prediction>,
    state: State,
    cache: Res<EquipmentCache>,
    actors: Query<&ActorPart>,
    mut roots: Query<&mut Instance>,
    mut orders: Query<&mut DrawOrder>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut failures: Failures,
) {
    let field = state.field();
    let world = &field.events.world;
    for mut root in &mut roots {
        root.sampled = false;
        root.prepared = false;
        let Some(actor) = world.field_model_actor(root.actor) else {
            continue;
        };
        let pose = actor.field_model_pose();
        let Ok(owner) = actors.get(root.owner) else {
            continue;
        };
        let Some(model) = cache.equipment.get(&root.item) else {
            continue;
        };
        let layer = &model.layers[root.layer];
        // Material, clip and dynamics visits consume the same endpoints. A
        // replacement or discontinuous prop holds the original age at both.
        let next = prediction.field().filter(|next| {
            let Some(future) = next.events.world.field_model_actor(root.actor) else {
                return false;
            };
            super::field_view::prediction::continuous_pose(actor, future)
                && selection(actor, world, &cache.props)
                    == selection(future, &next.events.world, &cache.props)
        });
        root.continuous = next.is_some();
        let age = field.effect_clock.tick().wrapping_sub(root.birth);
        let end = next.map_or(age, |n| n.effect_clock.tick().wrapping_sub(root.birth));
        root.ages = [age, end];
        let fraction = if end == age.wrapping_add(1) {
            prediction.alpha
        } else {
            0.
        };
        let animation = layer
            .animation
            .as_ref()
            .map(|a| a.sample(u64::from(age), fraction));
        if let Some(draw) = owner.geometry.first()
            && let Ok(order) = orders.get(draw.entity)
        {
            let actor = order.1;
            let pass = 2 + 4 * u32::from(root.slot);
            for draw in &root.geometry {
                draw.order(&mut orders, actor, pose.draw_layer, None, pass);
            }
        }
        let body = owner
            .materials
            .first()
            .and_then(|h| surfaces.get(h))
            .cloned();
        let base = body.as_ref().map_or_else(
            || Vec3::ONE.extend(f32::from(pose.opacity) / 255.),
            |b| b.tint,
        );
        root.sampled = true;
        for (index, spec) in layer.art.spec.materials.iter().enumerate() {
            let Some(mut surface) = surfaces.get_mut(&root.materials[index]) else {
                failures.skip(
                    "field weapon rendering",
                    anyhow::anyhow!("missing field weapon material"),
                );
                root.sampled = false;
                break;
            };
            let tint = base * layer.art.outline_tint(spec);
            if let Some(body) = &body {
                crate::materials::update_surface!(
                    surface,
                    field_light: body.field_light,
                    shade_colors: body.shade_colors,
                    ambient_color: body.ambient_color,
                    ambient_modulation: body.ambient_modulation,
                    scenery_lighting: body.scenery_lighting,
                );
            }
            let ramp = match &body {
                _ if layer.art.spec.outline_color_for(spec).is_some() => None,
                Some(_) if layer.additive => None,
                Some(body) => body.toon_ramp.clone(),
                None => surface.toon_ramp.clone(),
            };
            let blend = if layer.additive {
                Some(Blend::Additive)
            } else {
                pose.blend
                    .or_else(|| crate::materials::scene_blend(spec, tint.w < 1.))
            };
            let mut offsets = layer
                .uv_offsets
                .get(index)
                .copied()
                .map(Vec4::from_array)
                .unwrap_or_default();
            if let Some(sample) = animation {
                for (i, binding) in spec.stages() {
                    if binding.texture == sample.texture {
                        offsets[i * 2] += sample.offset[0];
                        offsets[i * 2 + 1] += sample.offset[1];
                    }
                }
            }
            crate::materials::update_surface!(
                surface,
                tint: tint,
                toon_ramp: ramp,
                blend: blend,
                uv_offsets: offsets,
                depth_write: spec.depth_write && pose.depth_write && !layer.additive,
            );
        }
    }
}

const COMMITTED: u8 = 0;
const FUTURE: u8 = 1;
const DRAW: u8 = 2;

/// Only equipment with a secondary chain needs exact physics visits. Cache the
/// solved poses for all draws that share this pair of actor endpoints.
pub(super) fn physics_endpoints() -> ScheduleConfigs<ScheduleSystem> {
    (
        visit::<COMMITTED>(),
        super::field_animation::present::<true>,
        visit::<FUTURE>(),
    )
        .chain()
        .run_if(needs_physics_endpoints)
}

fn needs_physics_endpoints(
    prediction: Res<super::field_view::Prediction>,
    cache: Res<EquipmentCache>,
    roots: Query<&Instance>,
) -> bool {
    prediction.poses().is_some()
        && roots.iter().filter(|root| root.sampled).any(|root| {
            cache.equipment[&root.item].has_dynamics(root.layer)
                && root
                    .future
                    .as_ref()
                    .is_none_or(|(key, _)| *key != prediction.counts()[0])
        })
}

fn visit<const VISIT: u8>() -> ScheduleConfigs<ScheduleSystem> {
    (sample::<VISIT>, choreograph::<VISIT>, dynamics::<VISIT>).chain()
}

pub(super) fn present() -> ScheduleConfigs<ScheduleSystem> {
    visit::<DRAW>()
}

fn sample<const VISIT: u8>(
    state: State,
    prediction: Res<super::field_view::Prediction>,
    cache: Res<EquipmentCache>,
    mut roots: Query<&mut Instance>,
    mut transforms: Query<&mut Transform>,
    mut affine: ResMut<Locals>,
    mut failures: Failures,
) {
    let current = state.field();
    let fraction = match VISIT {
        FUTURE => 1.,
        DRAW => prediction.alpha,
        _ => 0.,
    };
    let rotation = current.events.world.field_camera.as_ref().map(|camera| {
        if VISIT == DRAW {
            return prediction.camera_transform(camera).rotation;
        }
        let camera = if VISIT == FUTURE {
            prediction.camera(camera).unwrap_or(camera)
        } else {
            camera
        };
        super::field_view::camera_transform(camera).rotation
    });
    for mut root in &mut roots {
        if !root.sampled {
            continue;
        }
        let model = &cache.equipment[&root.item];
        if VISIT != DRAW && !model.has_dynamics(root.layer) {
            continue;
        }
        let layer = &model.layers[root.layer];
        let root = &mut *root;
        let result = (|| -> Result<()> {
            if let Some(index) = layer.clip {
                let clip = &layer.art.spec.clips[index];
                let motion = layer.art.motions[index].as_ref();
                let ages = root.ages;
                root.playback.sample(ages, || {
                    let duration = motion.duration_frames * resonance_content::ANIMATION_HZ
                        / resonance_content::animation::FRAME_HZ;
                    let clock = resonance_events::Animation::new(
                        u32::from(layer.art.spec.resource),
                        clip.resource_slot,
                        duration.ceil() as u32,
                        0,
                    );
                    ages.map(|tick| {
                        (
                            motion,
                            clock.sample(tick, 0, duration) / resonance_content::ANIMATION_HZ,
                        )
                    })
                })?;
                root.playback.apply(fraction, &mut transforms, &mut affine);
            } else {
                for &(entity, rest) in &root.playback.binding.0 {
                    affine.replace_for_render(
                        entity,
                        &mut *transforms.get_mut(entity)?,
                        rest.into(),
                    );
                }
            }
            if let Some(rotation) = rotation {
                for &entity in &root.camera_facing {
                    affine.face_camera(entity, &mut *transforms.get_mut(entity)?, rotation);
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            root.sampled = false;
            failures.skip("field equipment pose", error);
        }
    }
}

#[allow(clippy::type_complexity)]
fn dynamics<const VISIT: u8>(
    (mut overlays, mut workspace): (Local<Vec<PoseEndpoint>>, Local<PoseWorkspace>),
    prediction: Res<super::field_view::Prediction>,
    state: State,
    capture: Option<Res<crate::field_view::Checkpoint>>,
    cache: Res<EquipmentCache>,
    mut roots: Query<(Entity, &mut Instance)>,
    mut transforms: ParamSet<(
        super::sparse_animation::affine::Helper,
        (Query<&mut Transform>, ResMut<Locals>),
    )>,
) {
    let field = state.field();
    let mut poses = BTreeMap::new();
    let mut locals = Vec::new();
    let mut future = BTreeMap::new();
    overlays.clear();
    {
        let helper = transforms.p0();
        for (entity, mut root) in &mut roots {
            if !root.prepared {
                continue;
            }
            let model = &cache.equipment[&root.item];
            let layer = &model.layers[root.layer];
            if !model.has_dynamics(root.layer) {
                continue;
            }
            let root = &mut *root;
            let key = root.rig_key(&cache);
            let Some(live) = &mut root.dynamics else {
                continue;
            };
            if VISIT == DRAW && prediction.poses().is_some() {
                if let Some((_, cached)) = root
                    .future
                    .as_ref()
                    .filter(|(key, _)| *key == prediction.counts()[0])
                {
                    overlays.extend_from_slice(cached);
                }
                continue;
            }
            // Shared layers consume their rig's solved joints.
            if layer.rig_layer != root.layer {
                continue;
            }
            let actor_id = root.actor;
            let field = if VISIT == FUTURE && root.continuous {
                prediction.field().unwrap()
            } else {
                field
            };
            let mut branch = (VISIT == FUTURE).then(|| live.clone());
            let rig = branch.as_mut().unwrap_or(live);
            if let Some(actor) = field.events.world.field_model_actor(actor_id) {
                rig.controls(actor, &field.events.world);
            }
            let rotation = helper
                .compute_global_transform(entity)
                .map(|world| super::sparse_animation::affine::rotation(world.affine()))
                .unwrap_or(Quat::IDENTITY);
            if rig
                .advance(
                    &helper,
                    rotation,
                    None,
                    field.events.tick(),
                    capture.is_some(),
                    layer.art.pose_chains(layer.clip),
                )
                .is_none()
            {
                continue;
            }
            if VISIT == DRAW {
                poses.insert(key.clone(), entity);
            }
            if let Some(branch) = branch {
                future.insert(key, live.overlay_endpoints(&branch));
            }
        }
        if VISIT == FUTURE {
            for (_, mut root) in &mut roots {
                if let Some(rig) = &root.dynamics
                    && let Some(pose) = future.get(&root.rig_key(&cache))
                {
                    root.future = Some((prediction.counts()[0], rig.bind_overlay(pose)));
                }
            }
        }
        if VISIT != DRAW {
            return;
        }
        for (_, root) in &roots {
            if let Some(rig) = &root.dynamics
                && let Some(&primary) = poses.get(&root.rig_key(&cache))
            {
                let primary = roots.get(primary).unwrap().1.dynamics.as_ref().unwrap();
                locals.extend(rig.locals(&helper, &primary.pose));
            }
        }
    }
    if !overlays.is_empty() {
        super::sparse_animation::affine::apply_poses(
            &overlays,
            prediction.alpha,
            &mut transforms,
            &mut workspace,
        );
    }
    super::secondary_motion::publish(locals, transforms.p1(), false);
}

#[cfg(test)]
mod tests;
