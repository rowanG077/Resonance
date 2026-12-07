//! Fixed-tick secondary bone motion, applied after skeletal animation.
//! The inverted outline hull consumes the primary skeleton's result.
use super::field_audit::Request::SecondaryMotion;
use super::field_view::{ActorPart, Art, State};
use super::sparse_animation::affine::{
    Helper as TransformHelper, Locals, Pose, ProjectedPose, rotation,
};
use bevy::prelude::*;
use resonance_content::secondary_motion::{Chain, Forces};
type Simulation = resonance_content::secondary_motion::Simulation<Vec3>;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const SETTLE_UPDATES: u32 = 300;

#[derive(Component, Clone)]
pub(super) struct Rig {
    root: Entity,
    binding: Arc<Binding>,
    simulations: Vec<Simulation>,
    tick: Option<u32>,
    pub(super) pose: BTreeMap<u16, GlobalTransform>,
    impulses: BTreeMap<u32, Vec3>,
    disabled: bool,
}
/// Predictions copy only evolving state. The live pose and every speculative
/// branch refer to the same validated joint map and chain definitions.
struct Binding {
    bones: BTreeMap<u16, Bone>,
    authored_nodes: Vec<u16>,
    chains: Vec<Chain>,
}
struct Bone {
    entity: Entity,
    parent: Entity,
}
struct Authored {
    world: GlobalTransform,
    affine: bool,
}
pub(super) enum Deformation {
    Local(Pose),
    World(GlobalTransform),
}
impl Deformation {
    pub(super) fn apply(self, entity: Entity, transform: &mut Transform, poses: &mut Locals) {
        match self {
            Self::Local(pose) => poses.set(entity, transform, pose),
            Self::World(pose) => poses.set_world(entity, pose),
        }
    }
}

/// A committed solver may retain the authored pose for prediction. Equipment
/// already visits committed and predicted frames independently.
pub(super) fn publish(
    locals: Vec<(Entity, Deformation)>,
    (mut nodes, mut affine): (Query<&mut Transform>, ResMut<Locals>),
    remember: bool,
) {
    for (entity, local) in locals {
        if let Ok(mut transform) = nodes.get_mut(entity) {
            if remember {
                affine.remember_authored(entity, *transform);
            }
            local.apply(entity, &mut transform, &mut affine);
        }
    }
}

impl ProjectedPose {
    /// Solve from the authored hierarchy before overlaying the projected joints.
    pub fn predict(
        &self,
        helper: &TransformHelper,
        rig: &Rig,
        tick: u32,
        field: Option<(&resonance_events::Actor, &resonance_events::GameWorld)>,
        carrier: Option<GlobalTransform>,
        chains: &[String],
    ) -> Option<Rig> {
        rig.tick?;
        let Pose::Trs(mut root) = self.locals[&rig.root] else {
            return None;
        };
        let mut branch = rig.clone();
        if let Some((actor, world)) = field {
            branch.controls(actor, world);
            root.rotation = model_rotation(actor);
        }
        let mut cache = default();
        branch.solve(root, carrier, tick, false, chains, |e| {
            let world = helper.predicted_global(e, self, Some(&mut cache)).ok()?;
            Some((world, helper.predicted_has_affine(e, &self.locals)))
        })?;
        Some(branch)
    }

    /// The primary and its outline bind the same joint indices to their own entities.
    pub fn bind(&mut self, rig: &Rig, solved: &Rig) {
        let joint = |node: &u16| rig.binding.bones.get(node).map(|bone| bone.entity);
        for (node, &world) in &solved.pose {
            if let Some(entity) = joint(node) {
                self.dynamics.insert(entity, world);
            }
        }
        for chain in &solved.binding.chains {
            let joints = &chain.joints;
            let Some(pin) = joint(&joints[0].node) else {
                continue;
            };
            for target in &joints[..joints.len() - 1] {
                if solved.pose.contains_key(&target.node)
                    && let Some(entity) = joint(&target.node)
                {
                    self.driven.insert(entity, pin);
                }
            }
        }
    }
}

impl Rig {
    pub(super) fn controls(
        &mut self,
        actor: &resonance_events::Actor,
        world: &resonance_events::GameWorld,
    ) {
        self.disabled = actor.field_model_pose().secondary_motion_disabled;
        self.impulses = actor
            .chain_impulses
            .iter()
            .map(|(&tick, impulse)| (tick, Vec3::from_array(impulse.acceleration)))
            .collect();
        for (&tick, &wind) in &world.environment_wind {
            let force = self.impulses.entry(tick).or_default();
            if *force == Vec3::ZERO {
                *force = Vec3::from_array(wind);
            }
        }
    }

    pub(super) fn new(
        root: Entity,
        spec: &resonance_content::ScenePart,
        model: &crate::model_asset::Instance,
    ) -> Option<Self> {
        let chains = spec.secondary_motion.prepare(&spec.bone_names).ok()?;
        Self::bind(root, spec, chains, |name| model.joint(name))
    }

    pub(super) fn bind(
        root: Entity,
        spec: &resonance_content::ScenePart,
        chains: Vec<Chain>,
        joint: impl Fn(&str) -> Option<(Entity, Entity)>,
    ) -> Option<Self> {
        if chains.is_empty() {
            return None;
        }
        let bones: BTreeMap<_, _> = spec
            .bone_names
            .iter()
            .enumerate()
            .filter_map(|(index, name)| {
                let (entity, parent) = joint(name)?;
                Some((index as u16, Bone { entity, parent }))
            })
            .collect();
        Self::assembled(root, bones, chains)
    }

    fn assembled(root: Entity, bones: BTreeMap<u16, Bone>, chains: Vec<Chain>) -> Option<Self> {
        // Only chain joints and collision-plane anchors need authored world
        // transforms. Validate that same set before allocating the simulation.
        let mut active = BTreeSet::new();
        for chain in &chains {
            active.extend(chain.joints.iter().map(|j| j.node));
            if let Some(plane) = &chain.collision_plane {
                active.insert(plane.anchor);
            }
        }
        if !active.iter().all(|node| bones.contains_key(node)) {
            return None;
        }
        Some(Self {
            root,
            simulations: vec![Simulation::default(); chains.len()],
            binding: Arc::new(Binding {
                bones,
                authored_nodes: active.into_iter().collect(),
                chains,
            }),
            tick: None,
            pose: BTreeMap::new(),
            impulses: BTreeMap::new(),
            disabled: false,
        })
    }

    pub(super) fn advance(
        &mut self,
        helper: &TransformHelper,
        model_rotation: Quat,
        carrier: Option<GlobalTransform>,
        tick: u32,
        settle: bool,
        pose_chains: &[String],
    ) -> Option<()> {
        let Pose::Trs(actor) = helper.local(self.root).ok()? else {
            panic!("secondary-motion actor root must expose its scale")
        };
        self.solve(
            actor.with_rotation(model_rotation),
            carrier,
            tick,
            settle,
            pose_chains,
            |entity| {
                Some((
                    helper.compute_global_transform(entity).ok()?,
                    helper.has_affine(entity),
                ))
            },
        )
    }

    /// Sample a complete animation endpoint without publishing it to the live hierarchy.
    pub(super) fn advance_sample(
        &mut self,
        helper: &TransformHelper,
        root: Transform,
        tick: u32,
        pose_chains: &[String],
        mut locals: BTreeMap<Entity, Pose>,
    ) -> Option<()> {
        locals.insert(self.root, root.into());
        let mut cache = default();
        self.solve(root, None, tick, true, pose_chains, |entity| {
            Some((
                helper.global_with(entity, &locals, Some(&mut cache)).ok()?,
                helper.predicted_has_affine(entity, &locals),
            ))
        })
    }

    /// A change of render origin moves all stored points equally, never velocity.
    /// A newly visible model has no continuous history to carry across.
    pub(super) fn rebase(&mut self, offset: Option<Vec3>) {
        if offset.is_none() {
            self.tick = None;
        }
        for simulation in &mut self.simulations {
            let Some(delta) = offset else {
                *simulation = Simulation::default();
                continue;
            };
            for point in simulation
                .positions
                .iter_mut()
                .chain(&mut simulation.targets)
            {
                *point += delta;
            }
        }
    }

    fn forces(&self, tick: u32, settle: bool) -> Vec<Vec3> {
        let steps = if self.tick.is_none() && settle {
            SETTLE_UPDATES
        } else {
            self.tick.map_or(1, |previous| {
                tick.saturating_sub(previous)
                    .min(resonance_events::projectile::CHAIN_HISTORY_TICKS)
            })
        };
        (0..steps)
            .map(|step| {
                tick.checked_sub(steps - step - 1)
                    .and_then(|tick| self.impulses.get(&tick))
                    .copied()
                    .unwrap_or_default()
            })
            .collect()
    }

    /// The same world-space overlay can be bound to a matching outline.
    /// Pins and terminal guides on both layers use the primary authored skeleton.
    pub(super) fn overlay_endpoints(
        &self,
        future: &Self,
    ) -> Vec<(u16, crate::sparse_animation::affine::PoseEndpoint)> {
        use crate::sparse_animation::affine::{PoseEndpoint, PosePair, PoseSpace};
        let mut endpoints = BTreeMap::new();
        for ((chain, from), to) in self
            .binding
            .chains
            .iter()
            .zip(&self.simulations)
            .zip(&future.simulations)
        {
            let joints = &chain.joints;
            let pin = joints[0].node;
            let guide = joints.last().unwrap().node;
            let targets = from.targets.first().zip(to.targets.first());
            for joint in joints {
                let node = joint.node;
                let entity = self.binding.bones[&node].entity;
                let Some((a, b)) = self.pose.get(&node).zip(future.pose.get(&node)) else {
                    continue;
                };
                let space = if node == guide {
                    if endpoints.contains_key(&node) {
                        continue;
                    }
                    PoseSpace::Guide(entity)
                } else if node == pin
                    && let Some((&a, &b)) = targets
                {
                    PoseSpace::Pinned([a, b])
                } else {
                    PoseSpace::Dynamic(self.binding.bones[&pin].entity)
                };
                endpoints.insert(
                    node,
                    PoseEndpoint {
                        entity,
                        space,
                        poses: PosePair::new(Pose::Affine(a.affine()), Pose::Affine(b.affine())),
                    },
                );
            }
        }
        endpoints.into_iter().collect()
    }

    pub(super) fn bind_overlay(
        &self,
        endpoints: &[(u16, crate::sparse_animation::affine::PoseEndpoint)],
    ) -> Vec<crate::sparse_animation::affine::PoseEndpoint> {
        use crate::sparse_animation::affine::PoseSpace;
        endpoints
            .iter()
            .filter_map(|&(node, mut endpoint)| {
                let entity = self.binding.bones.get(&node)?.entity;
                if entity != endpoint.entity && matches!(endpoint.space, PoseSpace::Pinned(_)) {
                    endpoint.space = PoseSpace::Dynamic(endpoint.entity);
                }
                endpoint.entity = entity;
                Some(endpoint)
            })
            .collect()
    }

    /// Committed, predicted and world-map samples differ only in which
    /// hierarchy supplies authored joints and how the actor is placed.
    fn solve(
        &mut self,
        root: Transform,
        carrier: Option<GlobalTransform>,
        tick: u32,
        settle: bool,
        chains: &[String],
        mut sample: impl FnMut(Entity) -> Option<(GlobalTransform, bool)>,
    ) -> Option<()> {
        let authored = self
            .binding
            .authored_nodes
            .iter()
            .map(|&node| {
                let (world, affine) = sample(self.binding.bones[&node].entity)?;
                Some((node, Authored { world, affine }))
            })
            .collect::<Option<_>>()?;
        let forces = self.forces(tick, settle);
        self.pose = self.evaluate(
            authored,
            root.scale,
            root.rotation,
            carrier,
            chains,
            &forces,
        );
        self.tick = Some(tick);
        Some(())
    }

    fn evaluate(
        &mut self,
        mut authored: BTreeMap<u16, Authored>,
        actor_scale: Vec3,
        model_rotation: Quat,
        carrier: Option<GlobalTransform>,
        pose_chains: &[String],
        forces: &[Vec3],
    ) -> BTreeMap<u16, GlobalTransform> {
        // The actor root is attached after skinning. Solve under the moving
        // carrier so gravity and inertia act in the same field as free actors.
        if let Some(frame) = carrier {
            for bone in authored.values_mut() {
                bone.world = frame * bone.world;
            }
        }
        let mut output = BTreeMap::new();
        for (chain, simulation) in self.binding.chains.iter().zip(&mut self.simulations) {
            let targets: Vec<_> = chain
                .joints
                .iter()
                .map(|joint| authored[&joint.node].world.translation())
                .collect();
            if self.disabled {
                // Pin disabled joints to the animated pose.
                simulation.pin(targets, model_rotation);
                continue;
            }
            let plane = chain.collision_plane.as_ref().map(|p| {
                (
                    plane_normal(
                        authored[&p.anchor].world,
                        Vec3::from_array(p.normal),
                        authored[&p.anchor].affine || nonuniform_scale(actor_scale),
                    ),
                    p.offset,
                    p.strength,
                )
            });
            let attraction = if pose_chains.contains(&chain.name) {
                chain.pose_attraction
            } else {
                chain.attraction
            };
            simulation.advance(
                chain,
                &targets,
                plane,
                attraction,
                Forces::Field(forces, model_rotation.to_array()),
            );
            // Keep the terminal guide at its animated world pose.
            let tip = chain.joints.last().unwrap().node;
            output.entry(tip).or_insert(authored[&tip].world);
            for (index, joint) in chain.joints.iter().enumerate().take(chain.joints.len() - 1) {
                let mut pose = driven_pose(
                    authored[&joint.node].world,
                    actor_scale,
                    authored[&joint.node].affine,
                );
                pose.translation = simulation.positions[index];
                if !chain.preserve_rotation {
                    let inverse = model_rotation.inverse();
                    if chain.rotation_locks == [false; 2] {
                        let correction = simulation.rotations[index].orientation().to_array();
                        pose.rotation =
                            model_rotation * Quat::from_array(correction) * inverse * pose.rotation;
                    } else {
                        let rest = inverse * (targets[index + 1] - targets[index]);
                        let solved = inverse
                            * (simulation.positions[index + 1] - simulation.positions[index]);
                        pose.rotation *= locked_rotation(chain.rotation_locks, rest, solved);
                    }
                }
                output.insert(joint.node, GlobalTransform::from(pose));
            }
        }

        if let Some(frame) = carrier {
            let inverse = GlobalTransform::from(frame.affine().inverse());
            for world in output.values_mut() {
                *world = inverse * *world;
            }
        }

        output
    }

    pub(super) fn locals(
        &self,
        helper: &TransformHelper,
        pose: &BTreeMap<u16, GlobalTransform>,
    ) -> Vec<(Entity, Deformation)> {
        let mut locals = Vec::new();
        let Ok(Pose::Trs(actor)) = helper.local(self.root) else {
            panic!("secondary-motion actor root must expose its scale")
        };
        let mut cache = bevy::ecs::entity::EntityHashMap::default();
        let empty = BTreeMap::new();
        for (&node, &world) in pose {
            if let Some(bone) = self.binding.bones.get(&node) {
                helper.cache_world(&mut cache, bone.entity, world);
            }
        }
        for (&node, world) in pose {
            let Some(bone) = self.binding.bones.get(&node) else {
                continue;
            };
            if let Ok(parent) = helper.global_with(bone.parent, &empty, Some(&mut cache)) {
                // Retain the guide's authored position relative to its deformed
                // parent, so attaching the model also moves the complete chain.
                let pose = if helper.has_world_translation(bone.entity)
                    || parent.affine().matrix3.determinant() == 0.
                    || world.affine().matrix3.determinant() == 0.
                {
                    Deformation::World(*world)
                } else {
                    Deformation::Local(local_pose(
                        *world,
                        parent,
                        helper.has_affine(bone.entity),
                        actor.scale,
                    ))
                };
                locals.push((bone.entity, pose));
            }
        }

        locals
    }
}

fn model_rotation(actor: &resonance_events::Actor) -> Quat {
    let [x, y] = actor.tilt_degrees();
    Quat::from_euler(
        EulerRot::ZYX,
        actor.model_heading().to_radians(),
        y.to_radians(),
        x.to_radians(),
    )
}

/// A locked segment measures its change of elevation or azimuth in model
/// coordinates, then turns about the corresponding axis of the authored bone.
fn locked_rotation(locks: [bool; 2], rest: Vec3, solved: Vec3) -> Quat {
    match locks {
        [false, true] => {
            let elevation = |v: Vec3| v.y.atan2(v.x.hypot(v.z));
            Quat::from_rotation_x(elevation(solved) - elevation(rest))
        }
        [true, false] => {
            let azimuth = |v: Vec3| v.x.atan2(v.z);
            Quat::from_rotation_y(azimuth(solved) - azimuth(rest))
        }
        _ => Quat::IDENTITY,
    }
}

fn nonuniform_scale(scale: Vec3) -> bool {
    scale.x != scale.y || scale.y != scale.z
}

fn driven_pose(world: GlobalTransform, actor_scale: Vec3, affine: bool) -> Transform {
    if affine || nonuniform_scale(actor_scale) || world.affine().matrix3.determinant() == 0. {
        // Dynamics build a fresh world TRS from actor scale and the quaternion
        // extracted from the complete authored world matrix.
        Transform::from_translation(world.translation())
            .with_rotation(rotation(world.affine()))
            .with_scale(actor_scale)
    } else {
        world.compute_transform()
    }
}

fn local_pose(
    world: GlobalTransform,
    parent: GlobalTransform,
    affine: bool,
    actor_scale: Vec3,
) -> Pose {
    if affine || nonuniform_scale(actor_scale) {
        // Unequal actor scaling and a rotated bone produce local shear even
        // when every authored animation key uses TRS.
        let local = parent.affine().inverse() * world.affine();
        assert!(
            local.is_finite(),
            "secondary-motion parent must be invertible"
        );
        Pose::Affine(local)
    } else {
        world.reparented_to(&parent).into()
    }
}

fn plane_normal(world: GlobalTransform, normal: Vec3, affine: bool) -> Vec3 {
    if affine || world.affine().matrix3.determinant() == 0. {
        // Equivalent to transforming the plane's three points before their
        // cross product, including reflection and nonuniform scale.
        let tangent = normal.any_orthonormal_vector();
        let bitangent = normal.cross(tangent);
        world
            .affine()
            .transform_vector3(tangent)
            .cross(world.affine().transform_vector3(bitangent))
            .normalize_or_zero()
    } else {
        world.rotation() * normal
    }
}

/// Read-only solver evidence for silent replay checkpoints.
pub(super) fn diagnostic(world: &mut World) -> serde_json::Value {
    let mut query = world.query::<(&ActorPart, &Rig)>();
    serde_json::json!(query.iter(world).filter(|(part, _)| part.part == 0).map(|(part, rig)| {
        serde_json::json!({"actor":part.actor,"tick":rig.tick,
            "nodes":rig.binding.bones.iter().filter_map(|(node,bone)|world.get::<GlobalTransform>(bone.entity).map(|pose|serde_json::json!({"node":node,"world":pose.to_matrix().to_cols_array()}))).collect::<Vec<_>>(),
            "chains":rig.binding.chains.iter().zip(&rig.simulations).map(|(chain,simulation)| {
            serde_json::json!({"root":chain.joints[0].node,"positions":simulation.positions.iter().map(|p|p.to_array()).collect::<Vec<_>>(),
                "targets":simulation.targets.iter().map(|p|p.to_array()).collect::<Vec<_>>(),
                "velocity":simulation.velocity.iter().map(|p|p.to_array()).collect::<Vec<_>>()})
        }).collect::<Vec<_>>()})
    }).collect::<Vec<_>>())
}

#[allow(clippy::type_complexity)] // Snapshot authored world poses before writing local bones.
pub(super) fn apply(
    state: State,
    capture: Option<Res<crate::field_view::Checkpoint>>,
    art: Res<Art>,
    mut rigs: Query<(&ActorPart, &mut Rig)>,
    parts: Query<&ActorPart>,
    attachments: crate::field_pose::AttachedActors,
    mut transforms: ParamSet<(TransformHelper, (Query<&mut Transform>, ResMut<Locals>))>,
    mut applied: ResMut<super::field_audit::Applied>,
) {
    let events = &state.events;
    let world = &events.world;
    let tick = events.tick();
    let settle = capture.is_some();
    let mut primary = BTreeMap::new();
    let helper = transforms.p0();
    let mut frames = None;
    for (part, mut rig) in &mut rigs {
        if part.part != 0 {
            continue;
        }
        let Some(actor) = world.field_model_actor(part.actor) else {
            continue;
        };
        rig.controls(actor, world);
        // Offscreen actors retain dynamics without catching up missed ticks;
        // new rigs still evaluate once before they can be culled.
        if actor.animation_culled && rig.tick.is_some() {
            rig.tick = Some(tick);
        } else {
            let carrier = actor.attachment.as_ref().and_then(|_| {
                let frames = frames.get_or_insert_with(|| {
                    attachments.carrier_frames(
                        world,
                        |root, _| helper.local(root).ok(),
                        |_, bone, parents| helper.global_with(bone, parents, None).ok(),
                    )
                });
                frames.get(&rig.root).copied()
            });
            let model = &art.models[&part.resource][part.part];
            let chains = model.pose_chains(part.active_clip);
            let heading = model_rotation(actor);
            if rig
                .advance(&helper, heading, carrier, tick, settle, chains)
                .is_none()
            {
                continue;
            }
        }
        primary.insert(part.actor, rig.root);
    }
    // Parent transforms must also use the deformed pose. Copying the same
    // world joints to the outline prevents a second, independently moving hull.
    let mut locals = Vec::new();
    for (part, rig) in &rigs {
        let request = SecondaryMotion(part.actor, part.part);
        let Some(&entity) = primary.get(&part.actor) else {
            // Outline scenes can finish loading before their primary scene.
            // They consume that primary skeleton's dynamics, so propagate
            // its bounded loading dependency instead of treating it as lost.
            if parts.iter().any(|primary| {
                primary.actor == part.actor && primary.part == 0 && !primary.prepared
            }) {
                applied.loading(request);
            }
            continue;
        };
        locals.extend(rig.locals(&helper, &rigs.get(entity).unwrap().1.pose));
        applied.ack(request);
    }
    publish(locals, transforms.p1(), true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        sparse_animation::affine::PoseFixture,
        test_support::{TestApp, observe},
    };
    use bevy::math::Affine3A;

    pub(super) fn impulses(forces: &[Vec3]) -> Forces<'_, Vec3> {
        Forces::Field(forces, Quat::IDENTITY.to_array())
    }

    /// Evaluate the specified world-space targets directly, bypassing carrier transforms.
    pub(super) fn driven(
        rig: &mut Rig,
        targets: impl IntoIterator<Item = GlobalTransform>,
        selected: &[String],
        forces: &[Vec3],
    ) -> BTreeMap<u16, GlobalTransform> {
        let authored = rig.binding.chains[0]
            .joints
            .iter()
            .zip(targets)
            .map(|(joint, world)| {
                (
                    joint.node,
                    Authored {
                        world,
                        affine: false,
                    },
                )
            })
            .collect();
        rig.evaluate(authored, Vec3::ONE, Quat::IDENTITY, None, selected, forces)
    }

    pub(super) fn chain(
        nodes: impl IntoIterator<Item = u16>,
        gravity: f32,
        damping: f32,
        attraction: f32,
        preserve_rotation: bool,
    ) -> Chain {
        Chain {
            attraction,
            preserve_rotation,
            ..Chain::uniform(nodes, gravity, damping)
        }
    }

    pub(super) fn rig(
        root: Entity,
        bones: &[(Entity, Entity)],
        name: &str,
        chain: Chain,
        pose_attraction: f32,
    ) -> Rig {
        let bones = chain
            .joints
            .iter()
            .zip(bones)
            .map(|(joint, &(entity, parent))| (joint.node, Bone { entity, parent }))
            .collect();
        let chain = Chain {
            name: name.into(),
            pose_attraction,
            ..chain
        };
        Rig::assembled(root, bones, vec![chain]).unwrap()
    }
    #[test]
    fn speculative_physics_matches_a_real_step_without_mutation_or_heap_calls() {
        let mut world = World::new();
        let root = world.spawn_empty().id();
        let entities = std::array::from_fn::<_, 3, _>(|_| world.spawn_empty().id());
        let chain = chain(0..3, 0.333, 0.766, 0.2, false);
        let targets = [Vec3::ZERO, Vec3::Z * 10., Vec3::Z * 20.];
        let mut simulation = Simulation::default();
        simulation.advance(
            &chain,
            &targets,
            None,
            chain.attraction,
            impulses(&[Vec3::ZERO; 30]),
        );
        let mut rig = rig(root, &entities.map(|e| (e, root)), "test", chain, 0.2);
        rig.simulations[0] = simulation;
        rig.tick = Some(30);
        let actor = resonance_events::Actor::new(1, [0.; 3]);
        let targets_now = targets.map(|p| Transform::from_translation(p + Vec3::X * 2.));
        let mut frame = ProjectedPose::default();
        frame.locals.insert(root, Transform::IDENTITY.into());
        frame
            .locals
            .extend(entities.into_iter().zip(targets_now.map(Pose::from)));
        let mut helpers = bevy::ecs::system::SystemState::<TransformHelper>::new(&mut world);
        let helper = helpers.get(&world).unwrap();
        // The carried rig returns poses relative to its carrier, while the
        // reference advances the same joints directly in field coordinates.
        let carrier = GlobalTransform::from(
            Transform::from_xyz(5., -3., 7.).with_rotation(Quat::from_rotation_x(0.75)),
        );
        let mut real = rig.clone();
        let field_targets = targets_now.map(|transform| carrier * GlobalTransform::from(transform));
        let expected = driven(&mut real, field_targets, &[], &[Vec3::ZERO]);
        let mut next_world = resonance_events::GameWorld::default();
        next_world.tick = 31;
        let mut storage = resonance_game::field::PredictionBuffer::new().unwrap();
        let predict = || {
            frame
                .predict(
                    &helper,
                    &rig,
                    next_world.tick,
                    Some((&actor, &next_world)),
                    Some(carrier),
                    &[],
                )
                .unwrap()
        };
        let counts = resonance_game::simulation_memory::system_calls();
        for _ in 0..120 {
            let pose = storage.execute(&predict).unwrap();
            for (node, target) in &expected {
                let solved = (carrier * pose.pose[node]).affine();
                assert!(solved.abs_diff_eq(target.affine(), 1e-5), "node {node}");
            }
        }
        observe! {"field prediction";
            resonance_game::simulation_memory::system_calls()=>counts;
            rig.tick=>Some(30);
            rig.simulations[0].positions!=real.simulations[0].positions;
        }
        assert_eq!(rig.simulations[0].targets, targets);
    }

    #[test]
    fn locked_hair_measures_elevation_when_the_segment_swings_past_the_shoulder() {
        // During the Ozette abduction the segment crosses the model's XY
        // plane. Its elevation rises slightly as its azimuth changes sharply.
        let rest = Vec3::new(5.663, 1.596, 9.864);
        let solved = Vec3::new(10.423, 3.984, -2.717);
        let rotation = locked_rotation([false, true], rest, solved);
        assert!(rotation.abs_diff_eq(Quat::from_rotation_x(12.31_f32.to_radians()), 0.0001));
    }

    #[test]
    fn terminal_joint_follows_the_models_moving_attachment() {
        let mut world = World::new();
        world.init_resource::<Locals>();
        let root = world.spawn_node(Transform::IDENTITY);
        let [parent, tip] =
            world.hierarchy(root, [10., 5.].map(|z| Transform::from_xyz(0., 0., z)));
        let rig = rig(
            root,
            &[(parent, root), (tip, parent)],
            "hair",
            chain(0..2, 0., 0., 0., true),
            0.2,
        );
        let poses = [
            (0, GlobalTransform::from_xyz(2., 0., 10.)),
            (1, GlobalTransform::from_xyz(0., 0., 15.)),
        ]
        .into();
        let mut solved = world.run_once(move |helper: TransformHelper| rig.locals(&helper, &poses));
        world.run_once(move |transforms: (Query<&mut Transform>, ResMut<Locals>)| {
            publish(std::mem::take(&mut solved), transforms, false)
        });
        for x in [100., 150., 240.] {
            let attachment =
                Transform::from_xyz(x, 30., 50.).with_rotation(Quat::from_rotation_z(0.7));
            world.set_local_matrix(root, attachment.compute_affine());
            let tip_world = world.sampled_globals([tip])[0];
            assert!(
                tip_world
                    .translation()
                    .abs_diff_eq(attachment.transform_point(Vec3::new(0., 0., 15.)), 0.0001)
            );
        }
    }

    fn displace(
        parent: GlobalTransform,
        authored: GlobalTransform,
        scale: Vec3,
        turn: Quat,
        affine: bool,
        tolerance: f32,
    ) -> (GlobalTransform, Transform) {
        let mut driven = driven_pose(authored, scale, affine);
        assert_eq!(driven.scale, scale);
        if affine {
            assert_eq!(driven.translation, authored.translation());
        }
        driven.translation += Vec3::new(1., -2., 3.);
        driven.rotation *= turn;
        let local = local_pose(driven.into(), parent, affine, scale);
        if affine {
            assert!(matches!(local, Pose::Affine(_)));
        }
        let restored = parent * local.global();
        assert!(
            restored
                .affine()
                .abs_diff_eq(driven.compute_affine(), tolerance)
        );
        (restored, driven)
    }
    #[test]
    fn stretched_actor_keeps_secondary_bone_scale_and_world_pose() {
        let actor_scale = Vec3::new(0.4, 0.4, 2.2);
        let parent = GlobalTransform::from(
            Transform::from_xyz(-2120., -150., 305.)
                .with_rotation(Quat::from_rotation_z(std::f32::consts::PI))
                .with_scale(actor_scale),
        );
        let authored = parent.mul_transform(
            Transform::from_xyz(4., 5., 120.).with_rotation(Quat::from_rotation_x(0.6)),
        );
        displace(
            parent,
            authored,
            actor_scale,
            Quat::from_rotation_y(0.2),
            false,
            0.0001,
        );
    }

    #[test]
    fn affine_dynamics_rebuild_world_trs_and_keep_exact_parent_inverse() {
        let parent = GlobalTransform::from(Affine3A::from_cols(
            Vec3::new(2., 0., 1.).into(),
            Vec3::new(0.5, -3., 0.).into(),
            Vec3::new(0., 0., 4.).into(),
            Vec3::splat(10.).into(),
        ));
        let authored = parent.mul_transform(Transform::from_xyz(4., 5., 6.));
        let actor_scale = Vec3::splat(2.);
        let (restored, driven) = displace(
            parent,
            authored,
            actor_scale,
            Quat::from_rotation_x(0.4),
            true,
            1e-5,
        );
        let attachment = Vec3::new(2., 3., 4.);
        observe! {"affine dynamics";
            plane_normal(parent, Vec3::Z, true).abs_diff_eq(Vec3::new(3.,0.5,-6.).normalize(),1e-5);
            restored.transform_point(attachment).abs_diff_eq(driven.transform_point(attachment),1e-5);
        }
    }

    #[test]
    fn chain_impulses_preserve_their_order_during_render_catchup() {
        let chain = chain(0..2, 0., 0., 0., false);
        let targets = [Vec3::ZERO, Vec3::Z];
        let forces = [Vec3::new(-0.02, 0.01, -2.), Vec3::new(0.04, 0., 0.)];
        let mut per_tick = Simulation::default();
        let mut caught_up = Simulation::default();
        for force in forces {
            per_tick.advance(&chain, &targets, None, 0., impulses(&[force]));
        }
        caught_up.advance(&chain, &targets, None, 0., impulses(&forces));
        assert_eq!(caught_up.positions, per_tick.positions);
        let expected = per_tick.rotations[0].orientation();
        assert_eq!(caught_up.rotations[0].orientation(), expected);
        let direction = caught_up.positions[1] - caught_up.positions[0];
        let direct = resonance_content::secondary_motion::SegmentRotation::default().update(
            &chain,
            Vec3::Z.to_array().into(),
            direction.to_array().into(),
        );
        assert!(
            expected.angle_between(direct) > 1.,
            "fixture must cross the reversal"
        );
    }

    #[test]
    fn chain_settles_without_render_rate_drift_and_resets_after_teleport() {
        let chain = chain(0..4, 0.333, 0.766, 0.03, false);
        let targets = [0., 8., 16., 24.].map(|x| Vec3::new(x, 0., 40.));
        let mut simulation = Simulation::default();
        let settle = |simulation: &mut Simulation, ticks: &[_]| {
            let plane = Some((Vec3::NEG_Y, 0., 1.));
            simulation.advance(&chain, &targets, plane, chain.attraction, impulses(ticks));
        };
        settle(&mut simulation, &[Vec3::ZERO; 300]);
        let saved = simulation.positions.clone();
        observe! {"settled chain";
            saved[3].z < targets[3].z-5.;
            saved.iter().all(|p|p.is_finite()&&p.y<=0.0001);
        }
        for _ in 0..100 {
            settle(&mut simulation, &[]);
        }
        assert_eq!(simulation.positions, saved);
        simulation.reset(&targets);
        let tick = impulses(&[Vec3::ZERO]);
        let pulled = targets.map(|p| p + Vec3::X * 150.);
        simulation.advance(&chain, &pulled, None, 0.5, tick);
        assert!(simulation.positions[3].distance(pulled[3]) > 1.);
        let moved = targets.map(|p| p + Vec3::X * 1000.);
        simulation.advance(&chain, &moved, None, chain.attraction, tick);
        observe! {"teleport";
            simulation.positions=>moved;
            simulation.velocity.iter().all(|v|*v==Vec3::ZERO);
        }
    }
}

#[test]
fn named_pose_selection_uses_the_chain_setting_without_changing_the_solver() {
    let chain = tests::chain([7, 9, 13], 0.333, 0.766, 0.03, true);
    let targets = [
        Vec3::new(0., 0., 40.),
        Vec3::new(8., 0., 40.),
        Vec3::new(16., 0., 40.),
    ];
    let forces = [Vec3::X; 30];
    let mut results = Vec::new();
    for selected in [vec![], vec!["cape-left".into()]] {
        let mut rig = tests::rig(
            Entity::PLACEHOLDER,
            &[(Entity::PLACEHOLDER, Entity::PLACEHOLDER); 3],
            "cape-left",
            chain.clone(),
            0.7,
        );
        tests::driven(
            &mut rig,
            targets.map(GlobalTransform::from_translation),
            &selected,
            &forces,
        );
        let mut direct = Simulation::default();
        direct.advance(
            &chain,
            &targets,
            None,
            if selected.is_empty() { 0.03 } else { 0.7 },
            tests::impulses(&forces),
        );
        assert_eq!(rig.simulations[0].positions, direct.positions);
        assert_eq!(rig.simulations[0].velocity, direct.velocity);
        results.push(direct.positions);
    }
    assert_ne!(results[0], results[1]);
}
