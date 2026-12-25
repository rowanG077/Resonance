//! Fixed-tick secondary bone motion, applied after skeletal animation.
//! The inverted outline hull consumes the primary skeleton's result.
use super::field_view::{ActorPart, Art, State};
use super::sparse_animation::affine::{Helper as TransformHelper, Locals, Pose, rotation};
use bevy::prelude::*;
use resonance_content::secondary_motion::Chain;
use std::collections::{BTreeMap, BTreeSet};

const SETTLE_UPDATES: u32 = 300;

#[derive(Component, Clone)]
pub(super) struct Rig {
    root: Entity,
    bones: BTreeMap<u16, Bone>,
    authored_nodes: Vec<u16>,
    chains: Vec<DrivenChain>,
    tick: Option<u32>,
    pub(super) pose: BTreeMap<u16, GlobalTransform>,
    impulses: BTreeMap<u32, Vec3>,
    disabled: bool,
}
#[derive(Clone)]
struct DrivenChain {
    name: String,
    pose_attraction: f32,
    chain: Chain,
    simulation: Simulation,
}

#[derive(Clone)]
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

/// A solver works in bone indices. Each rendered copy binds those indices to
/// its own entities, just as the committed preview and its outline do.
pub(super) struct PredictedPose {
    worlds: BTreeMap<u16, GlobalTransform>,
    pins: BTreeMap<u16, u16>,
}

impl PredictedPose {
    pub(super) fn bind(
        &self,
        rig: &Rig,
        worlds: &mut BTreeMap<Entity, GlobalTransform>,
        pins: &mut BTreeMap<Entity, Entity>,
    ) {
        for (node, &world) in &self.worlds {
            let Some(bone) = rig.bones.get(node) else {
                continue;
            };
            worlds.insert(bone.entity, world);
            if let Some(pin) = self.pins.get(node).and_then(|root| rig.bones.get(root)) {
                pins.insert(bone.entity, pin.entity);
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

    pub(super) fn predict(
        &self,
        actor: &resonance_events::Actor,
        world: &resonance_events::GameWorld,
        scale: Vec3,
        carrier: Option<GlobalTransform>,
        pose_chains: &[String],
        authored_pose: impl FnMut(Entity) -> Option<(GlobalTransform, bool)>,
    ) -> Option<PredictedPose> {
        self.tick?;
        let authored = self.authored(authored_pose)?;
        let mut branch = self.clone();
        branch.controls(actor, world);
        let forces = branch.forces(world.tick, false);
        let model_rotation = model_rotation(actor);
        let worlds = branch.evaluate(
            authored,
            scale,
            model_rotation,
            carrier,
            pose_chains,
            &forces,
        );
        let pins = self
            .chains
            .iter()
            .flat_map(|driven| {
                let joints = &driven.chain.joints;
                joints[..joints.len() - 1]
                    .iter()
                    .map(|joint| (joint.node, joints[0].node))
            })
            .collect();
        Some(PredictedPose { worlds, pins })
    }
    pub(super) fn new(
        root: Entity,
        spec: &resonance_content::ScenePart,
        names: &BTreeMap<String, (Entity, Transform, Entity)>,
    ) -> Option<Self> {
        let bones: BTreeMap<_, _> = spec
            .bone_names
            .iter()
            .enumerate()
            .filter_map(|(index, name)| {
                let &(entity, _, parent) = names.get(name)?;
                Some((index as u16, Bone { entity, parent }))
            })
            .collect();
        let chains = spec.secondary_motion.prepare(&spec.bone_names).ok()?;
        if chains.is_empty() {
            return None;
        }
        if chains.iter().any(|chain| {
            chain.joints.iter().any(|j| !bones.contains_key(&j.node))
                || chain
                    .collision_plane
                    .as_ref()
                    .is_some_and(|p| !bones.contains_key(&p.anchor))
        }) {
            return None;
        }
        // Dynamics only samples its joints and collision-plane anchors. Model
        // rigs also contain many facial, limb and attachment bones that never
        // participate in these chains; walking all their ancestors per render
        // frame adds no information to the simulation.
        let authored_nodes = chains
            .iter()
            .flat_map(|chain| {
                chain
                    .joints
                    .iter()
                    .map(|joint| joint.node)
                    .chain(chain.collision_plane.iter().map(|plane| plane.anchor))
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Some(Self {
            root,
            bones,
            authored_nodes,
            chains: spec
                .secondary_motion
                .active()
                .zip(chains)
                .map(|(definition, chain)| DrivenChain {
                    name: definition.name.clone(),
                    pose_attraction: definition.pose_attraction,
                    chain,
                    simulation: Simulation::default(),
                })
                .collect(),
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
        let authored = self.authored(|entity| {
            Some((
                helper.compute_global_transform(entity).ok()?,
                helper.has_affine(entity),
            ))
        })?;
        let forces = self.forces(tick, settle);
        self.pose = self.evaluate(
            authored,
            actor.scale,
            model_rotation,
            carrier,
            pose_chains,
            &forces,
        );
        self.tick = Some(tick);
        Some(())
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
        let mut cache = bevy::ecs::entity::EntityHashMap::default();
        let authored = self.authored(|entity| {
            Some((
                helper.global_with(entity, &locals, Some(&mut cache)).ok()?,
                helper.predicted_has_affine(entity, &locals),
            ))
        })?;
        let forces = self.forces(tick, true);
        self.pose = self.evaluate(
            authored,
            root.scale,
            root.rotation,
            None,
            pose_chains,
            &forces,
        );
        self.tick = Some(tick);
        Some(())
    }

    /// A change of render origin moves all stored points equally, never velocity.
    /// A newly visible model has no continuous history to carry across.
    pub(super) fn rebase(&mut self, offset: Option<Vec3>) {
        if offset.is_none() {
            self.tick = None;
        }
        for driven in &mut self.chains {
            let simulation = &mut driven.simulation;
            let Some(delta) = offset else {
                *simulation = Simulation::default();
                continue;
            };
            for point in simulation
                .positions
                .iter_mut()
                .chain(&mut simulation.previous)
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
        for (from, to) in self.chains.iter().zip(&future.chains) {
            let joints = &from.chain.joints;
            let pin = joints[0].node;
            let guide = joints.last().unwrap().node;
            let targets = from
                .simulation
                .targets
                .first()
                .zip(to.simulation.targets.first());
            for joint in joints {
                let node = joint.node;
                let entity = self.bones[&node].entity;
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
                    PoseSpace::Dynamic(self.bones[&pin].entity)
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
                let entity = self.bones.get(&node)?.entity;
                if entity != endpoint.entity && matches!(endpoint.space, PoseSpace::Pinned(_)) {
                    endpoint.space = PoseSpace::Dynamic(endpoint.entity);
                }
                endpoint.entity = entity;
                Some(endpoint)
            })
            .collect()
    }

    fn authored(
        &self,
        mut sample: impl FnMut(Entity) -> Option<(GlobalTransform, bool)>,
    ) -> Option<BTreeMap<u16, Authored>> {
        self.authored_nodes
            .iter()
            .map(|&node| {
                let (world, affine) = sample(self.bones[&node].entity)?;
                Some((node, Authored { world, affine }))
            })
            .collect()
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
        for driven in &mut self.chains {
            let chain = &driven.chain;
            let simulation = &mut driven.simulation;
            let targets: Vec<_> = chain
                .joints
                .iter()
                .map(|joint| authored[&joint.node].world.translation())
                .collect();
            if self.disabled {
                // Pin disabled joints to the animated pose.
                if simulation.positions.len() != targets.len() {
                    simulation.reset(&targets);
                }
                simulation.positions[1..].copy_from_slice(&targets[1..]);
                simulation.previous[1..].copy_from_slice(&targets[1..]);
                simulation.rotations.fill(Default::default());
                simulation.targets = targets;
                simulation.heading = Some(model_rotation);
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
            let attraction = if pose_chains.contains(&driven.name) {
                driven.pose_attraction
            } else {
                chain.attraction
            };
            simulation.advance(chain, &targets, plane, attraction, forces, model_rotation);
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
            if let Some(bone) = self.bones.get(&node) {
                helper.cache_world(&mut cache, bone.entity, world);
            }
        }
        for (&node, world) in pose {
            let Some(bone) = self.bones.get(&node) else {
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
            "nodes":rig.bones.iter().filter_map(|(node,bone)|world.get::<GlobalTransform>(bone.entity).map(|pose|serde_json::json!({"node":node,"world":pose.to_matrix().to_cols_array()}))).collect::<Vec<_>>(),
            "chains":rig.chains.iter().map(|driven| {
            let chain = &driven.chain;
            let simulation = &driven.simulation;
            serde_json::json!({"root":chain.joints[0].node,"positions":simulation.positions.iter().map(|p|p.to_array()).collect::<Vec<_>>(),
                "targets":simulation.targets.iter().map(|p|p.to_array()).collect::<Vec<_>>(),
                "velocity":simulation.velocity.iter().map(|p|p.to_array()).collect::<Vec<_>>()})
        }).collect::<Vec<_>>()})
    }).collect::<Vec<_>>())
}

pub(super) fn bind(
    mut commands: Commands,
    art: Res<Art>,
    actors: Query<(Entity, &ActorPart, &crate::model_asset::Instance), Without<Rig>>,
) {
    for (root, actor, model) in &actors {
        let spec = &art.models[&actor.resource][actor.part].spec;
        if !actor.prepared || !spec.secondary_motion.has_active_chains() {
            continue;
        }
        let names = model.named_bones();
        if let Some(rig) = Rig::new(root, spec, &names) {
            commands.entity(root).insert(rig);
        }
    }
}

#[allow(clippy::type_complexity)] // Snapshot authored world poses before writing local bones.
pub(super) fn apply(
    state: State,
    art: Res<Art>,
    mut rigs: Query<(&ActorPart, &mut Rig)>,
    parts: Query<&ActorPart>,
    attachments: crate::field_pose::AttachedActors,
    mut transforms: ParamSet<(TransformHelper, (Query<&mut Transform>, ResMut<Locals>))>,
    mut applied: ResMut<super::field_audit::Applied>,
) {
    let tick = state.get().events.tick();
    let mut primary = BTreeMap::new();
    {
        let helper = transforms.p0();
        let mut frames = None;
        for (part, mut rig) in &mut rigs {
            if part.part != 0 {
                continue;
            }
            let Some(actor) = state.get().events.world.field_model_actor(part.actor) else {
                continue;
            };
            rig.controls(actor, &state.get().events.world);
            // Offscreen actors keep their last model pose and dynamics. Move
            // the clock forward so returning onscreen does not catch up the
            // skipped simulation ticks; a new rig still evaluates once.
            let culled = actor.animation_culled && rig.tick.is_some();
            if culled {
                rig.tick = Some(tick);
            }
            let pose_chains = part
                .active_clip
                .and_then(|index| art.models[&part.resource][part.part].spec.clips.get(index))
                .map(|clip| clip.pose_chains.as_slice())
                .unwrap_or_default();
            let model_rotation = model_rotation(actor);
            let carrier = if !culled && actor.attachment.is_some() {
                frames
                    .get_or_insert_with(|| {
                        attachments.carrier_frames(
                            &state.get().events.world,
                            |root, _| helper.local(root).ok(),
                            |_, bone, parents| helper.global_with(bone, parents, None).ok(),
                        )
                    })
                    .get(&rig.root)
                    .copied()
            } else {
                None
            };
            if culled
                || rig
                    .advance(
                        &helper,
                        model_rotation,
                        carrier,
                        tick,
                        state.checkpoint.is_some(),
                        pose_chains,
                    )
                    .is_some()
            {
                primary.insert(part.actor, rig.root);
            }
        }
    }
    // Parent transforms must also use the deformed pose. Copying the same
    // world joints to the outline prevents a second, independently moving hull.
    let helper = transforms.p0();
    let mut locals = Vec::new();
    for (part, rig) in &rigs {
        let Some(&entity) = primary.get(&part.actor) else {
            // Outline scenes can finish loading before their primary scene.
            // They consume that primary skeleton's dynamics, so propagate
            // its bounded loading dependency instead of treating it as lost.
            if parts.iter().any(|primary| {
                primary.actor == part.actor && primary.part == 0 && !primary.prepared
            }) {
                applied.loading(super::field_audit::Request::SecondaryMotion(
                    part.actor, part.part,
                ));
            }
            continue;
        };
        locals.extend(rig.locals(&helper, &rigs.get(entity).unwrap().1.pose));
        applied.ack(super::field_audit::Request::SecondaryMotion(
            part.actor, part.part,
        ));
    }
    let (mut transforms, mut affine) = transforms.p1();
    for (entity, local) in locals {
        if let Ok(mut transform) = transforms.get_mut(entity) {
            affine.remember_authored(entity, *transform);
            local.apply(entity, &mut transform, &mut affine);
        }
    }
}

#[derive(Default, Clone)]
struct Simulation {
    positions: Vec<Vec3>,
    previous: Vec<Vec3>,
    rotations: Vec<resonance_content::secondary_motion::SegmentRotation>,
    velocity: Vec<Vec3>,
    targets: Vec<Vec3>,
    heading: Option<Quat>,
}
impl Simulation {
    fn reset(&mut self, targets: &[Vec3]) {
        self.positions = targets.to_vec();
        self.previous = targets.to_vec();
        self.rotations = vec![Default::default(); targets.len()];
        self.velocity = vec![Vec3::ZERO; targets.len()];
        self.targets = targets.to_vec();
    }
    fn advance(
        &mut self,
        chain: &Chain,
        targets: &[Vec3],
        plane: Option<(Vec3, f32, f32)>,
        attraction: f32,
        forces: &[Vec3],
        heading: Quat,
    ) {
        if self.positions.len() != targets.len() {
            self.reset(targets);
        }
        let previous_targets = std::mem::take(&mut self.targets);
        let previous_heading = self.heading.unwrap_or(heading);
        for (step, force) in forces.iter().enumerate() {
            // Catch-up ticks consume interpolated authored targets; rendering
            // additional frames without a field tick does not advance physics.
            let t = (step + 1) as f32 / forces.len() as f32;
            let targets: Vec<_> = previous_targets
                .iter()
                .zip(targets)
                .map(|(a, b)| a.lerp(*b, t))
                .collect();
            for (index, joint) in chain.joints.iter().enumerate() {
                let position = self.positions[index];
                self.positions[index] += (targets[index] - position) * attraction
                    + Vec3::new(0., 0., -0.98 * joint.gravity);
            }
            // Attraction can pull a large displacement within the chain's
            // recovery radius. Test afterwards, before applying momentum.
            if self.positions[0].distance(targets[0]) > 100. {
                self.reset(&targets);
            } else {
                for (position, velocity) in self.positions.iter_mut().zip(&mut self.velocity) {
                    *velocity += *force;
                    *position += *velocity;
                }
            }
            let lengths: Vec<_> = targets.windows(2).map(|p| p[0].distance(p[1])).collect();
            for _ in 0..10 {
                self.positions[0] = targets[0];
                self.previous[0] = targets[0];
                for (index, length) in lengths.iter().enumerate() {
                    let delta = self.positions[index + 1] - self.positions[index];
                    let distance = delta.length();
                    if distance > 1e-6 {
                        let correction = delta * (0.45 * (length - distance) / distance);
                        self.positions[index] -= correction;
                        self.positions[index + 1] += correction;
                    }
                }
            }
            if let Some((normal, offset, strength)) = plane {
                let root = self.positions[0];
                for position in self.positions.iter_mut().skip(1) {
                    let distance = (*position - root).dot(normal) - offset;
                    if distance < 0. {
                        *position -= normal * distance * strength;
                    }
                }
            }
            for (index, joint) in chain.joints.iter().enumerate() {
                self.velocity[index] =
                    (self.positions[index] - self.previous[index]) * joint.damping;
                self.previous[index] = self.positions[index];
            }
            if !chain.preserve_rotation && chain.rotation_locks == [false; 2] {
                // Transport the basis through every simulated direction, including catch-up ticks.
                let inverse = previous_heading.slerp(heading, t).inverse();
                for ((rotation, rest), solved) in self
                    .rotations
                    .iter_mut()
                    .zip(targets.windows(2))
                    .zip(self.positions.windows(2))
                {
                    rotation.update(
                        chain,
                        (inverse * (rest[1] - rest[0])).to_array().into(),
                        (inverse * (solved[1] - solved[0])).to_array().into(),
                    );
                }
            }
        }
        self.heading = Some(heading);
        self.targets = targets.to_vec();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Affine3A;
    use resonance_content::secondary_motion::Joint;

    #[test]
    fn speculative_physics_matches_a_real_step_without_mutation_or_heap_calls() {
        let mut world = World::new();
        let root = world.spawn_empty().id();
        let entities = std::array::from_fn::<_, 3, _>(|_| world.spawn_empty().id());
        let chain = Chain {
            joints: (0..3)
                .map(|node| Joint {
                    node,
                    gravity: 0.333,
                    damping: 0.766,
                })
                .collect(),
            attraction: 0.2,
            preserve_rotation: false,
            rotation_locks: [false; 2],
            collision_plane: None,
        };
        let targets = [Vec3::ZERO, Vec3::Z * 10., Vec3::Z * 20.];
        let mut simulation = Simulation::default();
        simulation.advance(
            &chain,
            &targets,
            None,
            chain.attraction,
            &[Vec3::ZERO; 30],
            Quat::IDENTITY,
        );
        let rig = Rig {
            root,
            bones: entities
                .iter()
                .enumerate()
                .map(|(i, &entity)| {
                    (
                        i as u16,
                        Bone {
                            entity,
                            parent: root,
                        },
                    )
                })
                .collect(),
            authored_nodes: vec![0, 1, 2],
            chains: vec![DrivenChain {
                name: "test".into(),
                pose_attraction: chain.attraction,
                chain,
                simulation,
            }],
            tick: Some(30),
            pose: BTreeMap::new(),
            impulses: BTreeMap::new(),
            disabled: false,
        };
        let actor = resonance_events::Actor::new(1, [0.; 3]);
        let authored: BTreeMap<_, _> = targets
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                (
                    i as u16,
                    Authored {
                        world: Transform::from_translation(p + Vec3::X * 2.).into(),
                        affine: false,
                    },
                )
            })
            .collect();
        // The carried rig returns poses relative to its carrier, while the
        // reference advances the same joints directly in field coordinates.
        let carrier = GlobalTransform::from(
            Transform::from_xyz(5., -3., 7.).with_rotation(Quat::from_rotation_x(0.75)),
        );
        let field_targets = authored
            .iter()
            .map(|(&node, bone)| {
                (
                    node,
                    Authored {
                        world: carrier * bone.world,
                        affine: bone.affine,
                    },
                )
            })
            .collect();
        let mut real = rig.clone();
        let expected = real.evaluate(
            field_targets,
            Vec3::ONE,
            Quat::IDENTITY,
            None,
            &[],
            &[Vec3::ZERO],
        );
        let mut next_world = resonance_events::GameWorld::default();
        next_world.tick = 31;
        let mut storage = resonance_game::field::PredictionBuffer::new().unwrap();
        let counts = resonance_simulation_memory::system_calls();
        for _ in 0..120 {
            let pose = storage
                .execute(|| {
                    rig.predict(&actor, &next_world, Vec3::ONE, Some(carrier), &[], |e| {
                        let i = entities.iter().position(|&n| n == e)?;
                        Some((authored[&(i as u16)].world, false))
                    })
                    .unwrap()
                })
                .unwrap();
            for (node, target) in &expected {
                assert!(
                    (carrier * pose.worlds[node])
                        .affine()
                        .abs_diff_eq(target.affine(), 1e-5)
                );
            }
        }
        assert_eq!(counts, resonance_simulation_memory::system_calls());
        assert_eq!(rig.tick, Some(30));
        assert_ne!(
            rig.chains[0].simulation.positions,
            real.chains[0].simulation.positions
        );
        assert_eq!(rig.chains[0].simulation.targets, targets);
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
        use bevy::ecs::system::SystemState;
        let mut world = World::new();
        world.init_resource::<Locals>();
        let root = world.spawn(Transform::IDENTITY).id();
        let parent = world
            .spawn((Transform::from_xyz(0., 0., 10.), ChildOf(root)))
            .id();
        let tip = world
            .spawn((Transform::from_xyz(0., 0., 5.), ChildOf(parent)))
            .id();
        let rig = Rig {
            root,
            bones: [
                (
                    0,
                    Bone {
                        entity: parent,
                        parent: root,
                    },
                ),
                (
                    1,
                    Bone {
                        entity: tip,
                        parent,
                    },
                ),
            ]
            .into(),
            authored_nodes: vec![0, 1],
            chains: vec![DrivenChain {
                name: "hair".into(),
                pose_attraction: 0.2,
                chain: Chain {
                    joints: (0..2)
                        .map(|node| Joint {
                            node,
                            gravity: 0.,
                            damping: 0.,
                        })
                        .collect(),
                    attraction: 0.,
                    preserve_rotation: true,
                    rotation_locks: [false; 2],
                    collision_plane: None,
                },
                simulation: Simulation::default(),
            }],
            tick: None,
            pose: BTreeMap::new(),
            impulses: BTreeMap::new(),
            disabled: false,
        };
        let poses = [
            (0, GlobalTransform::from_xyz(2., 0., 10.)),
            (1, GlobalTransform::from_xyz(0., 0., 15.)),
        ]
        .into();
        let mut helper = SystemState::<TransformHelper>::new(&mut world);
        let deformations = rig.locals(&helper.get(&world).unwrap(), &poses);
        world.resource_scope(|world, mut locals: Mut<Locals>| {
            for (entity, deformation) in deformations {
                deformation.apply(
                    entity,
                    &mut world.get_mut::<Transform>(entity).unwrap(),
                    &mut locals,
                );
            }
        });
        for x in [100., 150., 240.] {
            let attachment =
                Transform::from_xyz(x, 30., 50.).with_rotation(Quat::from_rotation_z(0.7));
            world.resource_scope(|world, mut locals: Mut<Locals>| {
                locals.set(
                    root,
                    &mut world.get_mut::<Transform>(root).unwrap(),
                    Pose::Affine(attachment.compute_affine()),
                );
            });
            let tip_world = helper
                .get(&world)
                .unwrap()
                .compute_global_transform(tip)
                .unwrap();
            assert!(
                tip_world
                    .translation()
                    .abs_diff_eq(attachment.transform_point(Vec3::new(0., 0., 15.)), 0.0001)
            );
        }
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
        let mut driven = driven_pose(authored, actor_scale, false);
        assert_eq!(driven.scale, actor_scale);
        driven.translation += Vec3::new(1., -2., 3.);
        driven.rotation *= Quat::from_rotation_y(0.2);
        let local = local_pose(driven.into(), parent, false, actor_scale);
        assert!(
            (parent * local.global())
                .affine()
                .abs_diff_eq(driven.compute_affine(), 0.0001)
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
        let mut driven = driven_pose(authored, actor_scale, true);
        assert_eq!(driven.scale, actor_scale);
        assert_eq!(driven.translation, authored.translation());
        driven.translation += Vec3::new(1., -2., 3.);
        driven.rotation *= Quat::from_rotation_x(0.4);
        let local = local_pose(driven.into(), parent, true, actor_scale);
        assert!(matches!(local, Pose::Affine(_)));
        let restored = parent * local.global();
        assert!(
            restored
                .affine()
                .abs_diff_eq(driven.compute_affine(), 0.00001)
        );
        assert!(
            plane_normal(parent, Vec3::Z, true)
                .abs_diff_eq(Vec3::new(3., 0.5, -6.).normalize(), 0.00001)
        );
        let attachment = Vec3::new(2., 3., 4.);
        assert!(
            restored
                .transform_point(attachment)
                .abs_diff_eq(driven.transform_point(attachment), 0.00001)
        );
    }

    #[test]
    fn chain_impulses_preserve_their_order_during_render_catchup() {
        let chain = Chain {
            joints: (0..2)
                .map(|node| Joint {
                    node,
                    gravity: 0.,
                    damping: 0.,
                })
                .collect(),
            attraction: 0.,
            preserve_rotation: false,
            rotation_locks: [false; 2],
            collision_plane: None,
        };
        let targets = [Vec3::ZERO, Vec3::Z];
        let forces = [Vec3::new(-0.02, 0.01, -2.), Vec3::new(0.04, 0., 0.)];
        let mut per_tick = Simulation::default();
        let mut caught_up = Simulation::default();
        for force in forces {
            per_tick.advance(&chain, &targets, None, 0., &[force], Quat::IDENTITY);
        }
        caught_up.advance(&chain, &targets, None, 0., &forces, Quat::IDENTITY);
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
        let chain = Chain {
            joints: (0..4)
                .map(|node| Joint {
                    node,
                    gravity: 0.333,
                    damping: 0.766,
                })
                .collect(),
            attraction: 0.03,
            preserve_rotation: false,
            rotation_locks: [false; 2],
            collision_plane: None,
        };
        let targets: Vec<_> = (0..4).map(|n| Vec3::new(n as f32 * 8., 0., 40.)).collect();
        let mut simulation = Simulation::default();
        simulation.advance(
            &chain,
            &targets,
            Some((Vec3::NEG_Y, 0., 1.)),
            chain.attraction,
            &[Vec3::ZERO; 300],
            Quat::IDENTITY,
        );
        assert!(simulation.positions[3].z < targets[3].z - 5.);
        assert!(
            simulation
                .positions
                .iter()
                .all(|p| p.is_finite() && p.y <= 0.0001)
        );
        let saved = simulation.positions.clone();
        for _ in 0..100 {
            simulation.advance(
                &chain,
                &targets,
                Some((Vec3::NEG_Y, 0., 1.)),
                chain.attraction,
                &[],
                Quat::IDENTITY,
            );
        }
        assert_eq!(simulation.positions, saved);
        let pulled: Vec<_> = targets.iter().map(|p| *p + Vec3::X * 150.).collect();
        simulation.reset(&targets);
        simulation.advance(&chain, &pulled, None, 0.5, &[Vec3::ZERO], Quat::IDENTITY);
        assert!(simulation.positions[3].distance(pulled[3]) > 1.);
        let moved: Vec<_> = targets.iter().map(|p| *p + Vec3::X * 1000.).collect();
        simulation.advance(
            &chain,
            &moved,
            None,
            chain.attraction,
            &[Vec3::ZERO],
            Quat::IDENTITY,
        );
        assert_eq!(simulation.positions, moved);
        assert!(simulation.velocity.iter().all(|v| *v == Vec3::ZERO));
    }
}

#[test]
fn named_pose_selection_uses_the_chain_setting_without_changing_the_solver() {
    use resonance_content::secondary_motion::Joint;
    let chain = Chain {
        joints: [7, 9, 13]
            .map(|node| Joint {
                node,
                gravity: 0.333,
                damping: 0.766,
            })
            .to_vec(),
        attraction: 0.03,
        preserve_rotation: true,
        rotation_locks: [false; 2],
        collision_plane: None,
    };
    let targets = [
        Vec3::new(0., 0., 40.),
        Vec3::new(8., 0., 40.),
        Vec3::new(16., 0., 40.),
    ];
    let forces = [Vec3::X; 30];
    let mut results = Vec::new();
    for selected in [vec![], vec!["cape-left".into()]] {
        let mut rig = Rig {
            root: Entity::PLACEHOLDER,
            bones: BTreeMap::new(),
            authored_nodes: vec![],
            chains: vec![DrivenChain {
                name: "cape-left".into(),
                pose_attraction: 0.7,
                chain: chain.clone(),
                simulation: Simulation::default(),
            }],
            tick: None,
            pose: BTreeMap::new(),
            impulses: BTreeMap::new(),
            disabled: false,
        };
        let authored = chain
            .joints
            .iter()
            .zip(targets)
            .map(|(joint, p)| {
                (
                    joint.node,
                    Authored {
                        world: GlobalTransform::from_translation(p),
                        affine: false,
                    },
                )
            })
            .collect();
        rig.evaluate(
            authored,
            Vec3::ONE,
            Quat::IDENTITY,
            None,
            &selected,
            &forces,
        );
        let mut direct = Simulation::default();
        direct.advance(
            &chain,
            &targets,
            None,
            if selected.is_empty() { 0.03 } else { 0.7 },
            &forces,
            Quat::IDENTITY,
        );
        assert_eq!(rig.chains[0].simulation.positions, direct.positions);
        assert_eq!(rig.chains[0].simulation.velocity, direct.velocity);
        results.push(direct.positions);
    }
    assert_ne!(results[0], results[1]);
}
