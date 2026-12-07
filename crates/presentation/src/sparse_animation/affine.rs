//! Affine local poses for authored matrix keys and their attached scene instances.
use bevy::{
    ecs::{entity::EntityHashMap, query::QueryEntityError, system::SystemParam},
    math::Affine3A,
    prelude::*,
};
use resonance_content::animation::Matrix;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(crate) struct MatrixEndpoint {
    pub poses: PosePair,
}

impl MatrixEndpoint {
    pub fn new(from: &Matrix, to: &Matrix) -> Self {
        let pose = |m| Pose::Affine(Affine3A::from_mat4(Mat4::from_cols_array_2d(m)));
        Self {
            poses: PosePair::new(pose(from), pose(to)),
        }
    }

    pub fn sample(&self, alpha: f32) -> Matrix {
        self.poses
            .sample(alpha)
            .global()
            .to_matrix()
            .to_cols_array_2d()
    }
}

pub(crate) struct Matrices {
    joints: Vec<(usize, Option<usize>, MatrixEndpoint)>,
    from: Vec<Matrix>,
    to: Vec<Matrix>,
}

impl Matrices {
    pub fn new(
        from: &resonance_content::animation::pose::Palette,
        to: &resonance_content::animation::pose::Palette,
    ) -> Self {
        assert_eq!(
            from.len(),
            to.len(),
            "matrix endpoints require matching skeletons"
        );
        let mut joints = Vec::with_capacity(from.len());
        // Different parent frames can only be compared in model space.
        let local = |i: usize| from.joints[i].parent == to.joints[i].parent;
        resonance_content::animation::walk_forest(
            from.len(),
            "cyclic sampled skeleton",
            |i| from.joints[i].parent.filter(|_| local(i)),
            |_| Ok(()),
            |i, parent| {
                let endpoint = if local(i) {
                    MatrixEndpoint {
                        poses: PosePair::new(
                            from.joints[i].local.into(),
                            to.joints[i].local.into(),
                        ),
                    }
                } else {
                    MatrixEndpoint::new(&from[i], &to[i])
                };
                joints.push((i, parent, endpoint));
            },
        )
        .expect("validated skeletons");
        Self {
            joints,
            from: from.global.clone(),
            to: to.global.clone(),
        }
    }

    pub fn endpoint(&self, bone: usize, future: bool) -> Matrix {
        if future {
            self.to[bone]
        } else {
            self.from[bone]
        }
    }

    pub fn sample(&self, alpha: f32, output: &mut [Matrix]) {
        assert_eq!(self.joints.len(), output.len());
        if alpha <= 0. {
            output.copy_from_slice(&self.from);
        } else if alpha >= 1. {
            output.copy_from_slice(&self.to);
        } else {
            for (i, parent, pair) in &self.joints {
                let local = pair.sample(alpha);
                output[*i] = parent.map_or(local, |parent| {
                    resonance_content::animation::multiply(output[parent], local)
                });
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pose {
    Trs(Transform),
    Affine(Affine3A),
}

#[derive(Clone, Copy)]
pub(crate) struct PoseEndpoint {
    pub entity: Entity,
    pub poses: PosePair,
    pub space: PoseSpace,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum PoseSpace {
    Local,
    World,
    /// Apply scripted world-axis displacements after composing the pose.
    LocalOffset([Vec3; 2]),
    WorldOffset([Vec3; 2]),
    /// Recover a local pose after sampling the complete authored hierarchy.
    Guide(Entity),
    Dynamic(Entity),
    Pinned([Vec3; 2]),
}

impl PoseSpace {
    fn is_overlay(self) -> bool {
        matches!(self, Self::Guide(_) | Self::Dynamic(_) | Self::Pinned(_))
    }
}

impl PoseEndpoint {
    pub fn apply(self, alpha: f32, nodes: &mut Query<&mut Transform>, affine: &mut Locals) {
        assert!(!self.space.is_overlay());
        if let Ok(mut transform) = nodes.get_mut(self.entity) {
            let pose = self.poses.sample(alpha);
            affine.replace_for_render(self.entity, &mut transform, pose);
            if let PoseSpace::LocalOffset([a, b]) | PoseSpace::WorldOffset([a, b]) = self.space {
                affine.translate(self.entity, a.lerp(b, alpha.clamp(0., 1.)));
            }
            if matches!(self.space, PoseSpace::World | PoseSpace::WorldOffset(_)) {
                affine.set_raw_world(self.entity, pose.global());
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct PoseWorkspace {
    cache: EntityHashMap<GlobalTransform>,
    pins: EntityHashMap<Vec3>,
    worlds: Vec<(Entity, GlobalTransform)>,
    locals: Vec<(Entity, Pose, Option<GlobalTransform>)>,
}

/// Compose all authored locals before overlaying simulated worlds. A guide
/// keeps that composed pose, and free joints follow only the pin's displacement.
#[allow(clippy::type_complexity)]
pub(crate) fn apply_poses(
    endpoints: &[PoseEndpoint],
    alpha: f32,
    transforms: &mut ParamSet<(Helper, (Query<&mut Transform>, ResMut<Locals>))>,
    work: &mut PoseWorkspace,
) {
    let (mut nodes, mut affine) = transforms.p1();
    let mut has_overlays = false;
    for &endpoint in endpoints {
        if endpoint.space.is_overlay() {
            has_overlays = true;
        } else {
            endpoint.apply(alpha, &mut nodes, &mut affine);
        }
    }
    if !has_overlays {
        return;
    }
    let helper = transforms.p0();
    work.cache.clear();
    work.pins.clear();
    work.worlds.clear();
    work.locals.clear();
    for endpoint in endpoints {
        if let PoseSpace::Pinned([from, to]) = endpoint.space
            && let Ok(world) = helper.global(endpoint.entity, Layer::Live, Some(&mut work.cache))
        {
            work.pins.insert(
                endpoint.entity,
                world.translation() - from.lerp(to, alpha.clamp(0., 1.)),
            );
        }
    }
    for endpoint in endpoints {
        let entity = endpoint.entity;
        let pin = match endpoint.space {
            PoseSpace::Guide(guide) => {
                if let Ok(world) = helper.global(guide, Layer::Live, Some(&mut work.cache)) {
                    work.worlds.push((entity, world));
                }
                continue;
            }
            PoseSpace::Dynamic(pin) => pin,
            PoseSpace::Pinned(_) => entity,
            _ => continue,
        };
        let mut world = endpoint.poses.sample(alpha).global().affine();
        world.translation +=
            bevy::math::Vec3A::from(work.pins.get(&pin).copied().unwrap_or_default());
        work.worlds.push((entity, world.into()));
    }
    work.cache.clear();
    for &(entity, world) in &work.worlds {
        helper.cache_world(&mut work.cache, entity, world);
    }
    for &(entity, _) in &work.worlds {
        // The cache excludes each joint's world-axis offset. Recover the local
        // pose in that same space so propagation adds the sampled offset once.
        let world = work.cache[&entity];
        let parent = helper
            .parent(entity)
            .and_then(|p| helper.raw(p, Layer::Live, Some(&mut work.cache)).ok())
            .and_then(inverse);
        work.locals.push((
            entity,
            Pose::Affine(parent.map_or(world.affine(), |p| p * world.affine())),
            parent.is_none().then_some(world),
        ));
    }
    let (mut nodes, mut affine) = transforms.p1();
    for &(entity, pose, world) in &work.locals {
        if let Ok(mut transform) = nodes.get_mut(entity) {
            affine.set(entity, &mut transform, pose);
            if let Some(world) = world {
                affine.set_raw_world(entity, world);
            } else {
                affine.worlds.remove(&entity);
            }
        }
    }
}

fn inverse(pose: GlobalTransform) -> Option<Affine3A> {
    let matrix = pose.affine();
    (matrix.matrix3.determinant() != 0.)
        .then(|| matrix.inverse())
        .filter(|matrix| matrix.is_finite())
}

impl From<Transform> for Pose {
    fn from(value: Transform) -> Self {
        Self::Trs(value)
    }
}

/// Rotation and the remaining affine basis are factored once per endpoint.
/// Authored TRS poses retain their signed scales without decomposition.
#[derive(Clone, Copy)]
pub(crate) struct PosePair {
    pub from: Pose,
    pub to: Pose,
    basis: Option<[(Quat, bevy::math::Mat3A); 2]>,
}

impl PosePair {
    pub fn new(from: Pose, to: Pose) -> Self {
        let basis = if matches!((from, to), (Pose::Trs(_), Pose::Trs(_)))
            || from.global().affine().matrix3 == to.global().affine().matrix3
        {
            None
        } else {
            let a = from.global().affine().matrix3;
            let b = to.global().affine().matrix3;
            let ra = orthogonal_basis(a);
            let rb = orthogonal_basis(b);
            let ra = ra.unwrap_or_else(|| collapsed_rotation(a, rb.unwrap_or(Quat::IDENTITY)));
            let mut rb = rb.unwrap_or_else(|| collapsed_rotation(b, ra));
            if (a.determinant() < 0.) != (b.determinant() < 0.) {
                // QR can assign a changed scale sign to a different axis at each
                // end. Flipping two basis axes leaves a proper rotation. Pick the
                // closest equivalent basis and let the residual carry the scale.
                let basis = rb;
                for half_turn in [Vec4::X, Vec4::Y, Vec4::Z] {
                    let candidate = basis * Quat::from_vec4(half_turn);
                    if ra.dot(candidate).abs() > ra.dot(rb).abs() {
                        rb = candidate;
                    }
                }
            }
            Some([
                (ra, bevy::math::Mat3A::from_quat(ra.inverse()) * a),
                (rb, bevy::math::Mat3A::from_quat(rb.inverse()) * b),
            ])
        };
        Self { from, to, basis }
    }

    pub fn sample(&self, weight: f32) -> Pose {
        if weight <= 0. || self.from == self.to {
            return self.from;
        }
        if weight >= 1. {
            return self.to;
        }
        if matches!((self.from, self.to), (Pose::Trs(_), Pose::Trs(_))) {
            return self.from.mix(self.to, weight);
        }
        let a = self.from.global().affine();
        let b = self.to.global().affine();
        Pose::Affine(Affine3A {
            matrix3: self.basis.map_or(a.matrix3, |[(ra, a), (rb, b)]| {
                bevy::math::Mat3A::from_quat(ra.slerp(rb, weight))
                    * (a * (1. - weight) + b * weight)
            }),
            translation: a.translation.lerp(b.translation, weight),
        })
    }
}

/// QR decomposition gives a proper orthonormal rotation while keeping shear and
/// reflection in the residual. Normalize first so small model scales are valid.
fn orthogonal_basis(matrix: bevy::math::Mat3A) -> Option<Quat> {
    let axes = [matrix.x_axis, matrix.y_axis, matrix.z_axis].map(|v| Vec3::from(v).try_normalize());
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        let (Some(x), Some(y)) = (axes[a], axes[b]) else {
            continue;
        };
        let perpendicular = y - x * x.dot(y);
        if perpendicular.length_squared() <= 1e-12 {
            continue;
        }
        let y = perpendicular.normalize();
        let mut basis = [Vec3::ZERO; 3];
        basis[a] = x;
        basis[b] = y;
        basis[(b + 1) % 3] = x.cross(y);
        return Some(Quat::from_mat3(&Mat3::from_cols(basis[0], basis[1], basis[2])).normalize());
    }
    None
}

/// A rank-zero/one matrix does not define a complete orientation. Retain the
/// other endpoint's unobservable axes instead of introducing an arbitrary spin.
fn collapsed_rotation(matrix: bevy::math::Mat3A, reference: Quat) -> Quat {
    for (axis, value) in
        [Vec3::X, Vec3::Y, Vec3::Z]
            .into_iter()
            .zip([matrix.x_axis, matrix.y_axis, matrix.z_axis])
    {
        if let Some(direction) = Vec3::from(value).try_normalize() {
            return (Quat::from_rotation_arc(reference * axis, direction) * reference).normalize();
        }
    }
    reference
}

/// Accessories inherit only rotation. As in TRS decomposition, a reflection
/// belongs to the X scale. At a zero scale use the remaining observable axes.
pub(crate) fn unscaled_rotation(mut matrix: bevy::math::Mat3A) -> Quat {
    if matrix.determinant() < 0. {
        matrix.x_axis = -matrix.x_axis;
    }
    orthogonal_basis(matrix).unwrap_or_else(|| collapsed_rotation(matrix, Quat::IDENTITY))
}

pub(crate) fn interpolate(from: Transform, to: Transform, weight: f32) -> Transform {
    Transform {
        translation: from.translation.lerp(to.translation, weight),
        rotation: from.rotation.slerp(to.rotation, weight),
        scale: from.scale.lerp(to.scale, weight),
    }
}
impl Pose {
    pub fn with_scale(self, scale: Vec3) -> Self {
        match self {
            Self::Trs(value) => value.with_scale(scale).into(),
            Self::Affine(mut value) => {
                let matrix = &mut value.matrix3;
                for (axis, length) in [&mut matrix.x_axis, &mut matrix.y_axis, &mut matrix.z_axis]
                    .into_iter()
                    .zip(scale.to_array())
                {
                    *axis = axis.normalize_or_zero() * length;
                }
                Self::Affine(value)
            }
        }
    }

    pub fn global(self) -> GlobalTransform {
        match self {
            Self::Trs(value) => value.into(),
            Self::Affine(value) => value.into(),
        }
    }

    pub fn mix(self, to: Self, weight: f32) -> Self {
        match (self, to) {
            (Self::Trs(from), Self::Trs(to)) => Self::Trs(interpolate(from, to, weight)),
            // Matrix keys carry no matching TRS channels for cross-fades.
            _ => to,
        }
    }
}

impl From<resonance_content::animation::pose::LocalPose> for Pose {
    fn from(value: resonance_content::animation::pose::LocalPose) -> Self {
        use resonance_content::animation::pose::LocalPose;
        match value {
            LocalPose::Trs(value) => Self::Trs(Transform {
                translation: Vec3::from_array(value.translation),
                // Normalize blended rotations before constructing the transform.
                rotation: Quat::from_array(value.rotation).normalize(),
                scale: Vec3::from_array(value.scale),
            }),
            LocalPose::Affine(value) => {
                Self::Affine(Affine3A::from_mat4(Mat4::from_cols_array_2d(&value)))
            }
        }
    }
}

pub(crate) fn rotation(matrix: Affine3A) -> Quat {
    Quat::from_array(
        resonance_content::animation::matrix_rotation(Mat4::from(matrix).to_cols_array_2d())
            .expect("invalid matrix rotation"),
    )
}

#[derive(Resource, Default)]
pub(crate) struct Locals {
    authored: EntityHashMap<Pose>,
    poses: EntityHashMap<(Affine3A, Transform)>,
    worlds: EntityHashMap<GlobalTransform>,
    translations: EntityHashMap<Vec3>,
}

impl Locals {
    pub(crate) fn is_empty(&self) -> bool {
        self.poses.is_empty() && self.worlds.is_empty() && self.translations.is_empty()
    }

    pub(crate) fn propagation_parts(
        &self,
        entity: Entity,
        local: Transform,
        parent: GlobalTransform,
        inherited_translation: Vec3,
    ) -> (GlobalTransform, Vec3, bool) {
        let world = self.worlds.get(&entity);
        let local_pose = world.is_none().then(|| self.poses.get(&entity)).flatten();
        let translation = self.translations.get(&entity);
        let pose = world.copied().unwrap_or_else(|| {
            parent
                * local_pose.map_or_else(
                    || GlobalTransform::from(local),
                    |&(matrix, _)| matrix.into(),
                )
        });
        let authored = world.is_some() || local_pose.is_some() || translation.is_some();
        (
            pose,
            translation.copied().unwrap_or(inherited_translation),
            authored,
        )
    }

    pub fn remember_authored(&mut self, entity: Entity, transform: Transform) {
        let pose = self.get(entity, transform);
        self.authored.insert(entity, pose);
    }

    pub fn has_translation(&self, entity: Entity) -> bool {
        self.translations.contains_key(&entity)
    }
    pub fn replace_for_render(&mut self, entity: Entity, transform: &mut Transform, pose: Pose) {
        self.worlds.remove(&entity);
        self.translations.remove(&entity);
        self.set(entity, transform, pose);
    }
    /// Dynamics and outline copying can write a world matrix even when
    /// an ancestor has zero scale. No local matrix can represent that result.
    pub fn set_world(&mut self, entity: Entity, pose: GlobalTransform) {
        let mut matrix = pose.affine();
        matrix.translation -=
            bevy::math::Vec3A::from(self.translations.get(&entity).copied().unwrap_or_default());
        self.set_raw_world(entity, matrix.into());
    }

    fn set_raw_world(&mut self, entity: Entity, pose: GlobalTransform) {
        assert!(pose.affine().is_finite(), "nonfinite world pose");
        self.worlds.insert(entity, pose);
    }

    pub fn get(&self, entity: Entity, transform: Transform) -> Pose {
        self.poses
            .get(&entity)
            .map_or(Pose::Trs(transform), |&(matrix, reference)| {
                assert_eq!(
                    transform, reference,
                    "affine bone changed without an explicit pose operation"
                );
                Pose::Affine(matrix)
            })
    }

    pub fn set(&mut self, entity: Entity, transform: &mut Transform, pose: Pose) {
        match pose {
            Pose::Trs(value) => {
                self.poses.remove(&entity);
                *transform = value;
            }
            Pose::Affine(matrix) => {
                self.poses.insert(entity, (matrix, *transform));
            }
        }
    }

    /// Rotate about the bone origin in its parent's axes, retaining scale and shear.
    pub fn rotate(&mut self, entity: Entity, transform: &mut Transform, delta: Quat) {
        let pose = match self.get(entity, *transform) {
            Pose::Trs(mut value) => {
                value.rotation = delta * value.rotation;
                value.into()
            }
            Pose::Affine(mut value) => {
                value.matrix3 = bevy::math::Mat3A::from_quat(delta) * value.matrix3;
                Pose::Affine(value)
            }
        };
        self.set(entity, transform, pose);
    }

    pub fn face_camera(&mut self, entity: Entity, transform: &mut Transform, camera: Quat) {
        self.rotate(entity, transform, camera);
    }

    /// Joint adjustments follow the joint's own axes, including its bind rotation.
    pub fn rotate_local(&mut self, entity: Entity, transform: &mut Transform, delta: Quat) {
        let pose = match self.get(entity, *transform) {
            Pose::Trs(mut value) => {
                value.rotation *= delta;
                value.into()
            }
            Pose::Affine(mut value) => {
                value.matrix3 *= bevy::math::Mat3A::from_quat(delta);
                Pose::Affine(value)
            }
        };
        self.set(entity, transform, pose);
    }

    pub fn scale(&mut self, entity: Entity, transform: &mut Transform, scale: Vec3) {
        let pose = self.get(entity, *transform).with_scale(scale);
        self.set(entity, transform, pose);
    }
    pub fn translation_boundary(&mut self, entity: Entity) {
        self.translations.entry(entity).or_default();
    }

    pub fn translate(&mut self, entity: Entity, delta: Vec3) {
        *self.translations.entry(entity).or_default() += delta;
    }

    fn clear(&mut self, mut changed: impl FnMut(Entity)) {
        for &entity in self
            .poses
            .keys()
            .chain(self.worlds.keys())
            .chain(self.translations.keys())
        {
            changed(entity);
        }
        self.authored.clear();
        self.poses.clear();
        self.worlds.clear();
        self.translations.clear();
    }
}

/// A disposable endpoint holds its own authored joints, script offsets and
/// solved worlds. Bind all matching outline joints before projecting a frame.
#[derive(Default)]
pub(crate) struct ProjectedPose {
    pub locals: BTreeMap<Entity, Pose>,
    pub adjustments: Locals,
    pub dynamics: BTreeMap<Entity, GlobalTransform>,
    pub driven: BTreeMap<Entity, Entity>,
}

/// Which edits to apply over the live skeleton. Current layers can inherit
/// simulation results. Prediction is isolated and carries its own offsets.
#[derive(Clone, Copy)]
enum Layer<'a> {
    Live,
    Authored,
    Attached(&'a BTreeMap<Entity, Pose>),
    Prediction(
        &'a BTreeMap<Entity, Pose>,
        &'a Locals,
        &'a BTreeMap<Entity, GlobalTransform>,
    ),
}

type Worlds = EntityHashMap<GlobalTransform>;
type WorldPose = Result<GlobalTransform, QueryEntityError>;

/// The same current local pose feeds attachment queries and final propagation.
#[derive(SystemParam)]
pub(crate) struct Helper<'w, 's> {
    parents: Query<'w, 's, &'static ChildOf>,
    transforms: Query<'w, 's, &'static Transform>,
    affine: Option<Res<'w, Locals>>,
}
impl Helper<'_, '_> {
    /// Resolve endpoints once. Driven joints interpolate in world space, with
    /// only their root's translation constrained by the animated attachment.
    pub fn pose_endpoints<'a>(
        &'a self,
        entities: impl Iterator<Item = Entity> + 'a,
        pose: &'a ProjectedPose,
    ) -> impl Iterator<Item = Result<PoseEndpoint, QueryEntityError>> + 'a {
        let ProjectedPose {
            locals,
            adjustments,
            dynamics,
            driven,
        } = pose;
        let empty = BTreeMap::new();
        let mut current_cache = EntityHashMap::default();
        let mut future_cache = EntityHashMap::default();
        let mut solved_cache = EntityHashMap::default();
        entities
            .map(move |entity| {
                let next = Layer::Prediction(locals, adjustments, &empty);
                let current = self.authored(entity);
                let from = current.map_or_else(|| self.local(entity), Ok)?;
                let to = locals.get(&entity).copied().unwrap_or(from);
                let mut base = PoseEndpoint {
                    entity,
                    poses: PosePair::new(from, to),
                    space: PoseSpace::Local,
                };
                if current.is_none()
                    && let Some(a) = self.world_override(entity)
                {
                    let b = match dynamics.get(&entity) {
                        Some(world) => self.untranslated(entity, next, *world),
                        None => self.raw(entity, next, Some(&mut future_cache))?.affine(),
                    };
                    let parents = self.parent(entity).and_then(|p| {
                        let a = self
                            .raw(p, Layer::Authored, Some(&mut current_cache))
                            .ok()?;
                        let b = self.raw(p, next, Some(&mut future_cache)).ok()?;
                        Some((inverse(a)?, inverse(b)?))
                    });
                    let (a, b) = if let Some((pa, pb)) = parents {
                        (pa * a.affine(), pb * b)
                    } else {
                        base.space = PoseSpace::World;
                        (a.affine(), b)
                    };
                    base.poses = PosePair::new(Pose::Affine(a), Pose::Affine(b));
                }
                if self.has_world_translation(entity) || adjustments.has_translation(entity) {
                    // An absent boundary inherits the nearest ancestor's offset.
                    let offsets = [self.offset(entity, Layer::Live), self.offset(entity, next)];
                    base.space = if base.space == PoseSpace::World {
                        PoseSpace::WorldOffset(offsets)
                    } else {
                        PoseSpace::LocalOffset(offsets)
                    };
                }
                let overlay = if let Some(&to) = dynamics.get(&entity) {
                    let space = match driven.get(&entity).copied() {
                        Some(pin) if pin == entity => PoseSpace::Pinned([
                            self.global(entity, Layer::Authored, Some(&mut current_cache))?
                                .translation(),
                            self.global(entity, next, Some(&mut future_cache))?
                                .translation(),
                        ]),
                        Some(pin) => PoseSpace::Dynamic(pin),
                        None => PoseSpace::Guide(entity),
                    };
                    let from = self.global(entity, Layer::Live, Some(&mut solved_cache))?;
                    Some(PoseEndpoint {
                        entity,
                        space,
                        poses: PosePair::new(
                            Pose::Affine(from.affine()),
                            Pose::Affine(to.affine()),
                        ),
                    })
                } else {
                    None
                };
                Ok([Some(base), overlay])
            })
            .flat_map(|result| {
                match result {
                    Ok([base, overlay]) => [base.map(Ok), overlay.map(Ok)],
                    Err(error) => [Some(Err(error)), None],
                }
                .into_iter()
                .flatten()
            })
    }

    /// A disposable authored pose supplies its own translation boundaries.
    /// Current secondary world overrides must not feed into the next solver step.
    pub fn predicted_global(
        &self,
        entity: Entity,
        pose: &ProjectedPose,
        cache: Option<&mut Worlds>,
    ) -> WorldPose {
        self.global(
            entity,
            Layer::Prediction(&pose.locals, &pose.adjustments, &pose.dynamics),
            cache,
        )
    }

    fn authored(&self, entity: Entity) -> Option<Pose> {
        self.affine.as_ref()?.authored.get(&entity).copied()
    }

    pub fn predicted_has_affine(&self, entity: Entity, locals: &BTreeMap<Entity, Pose>) -> bool {
        std::iter::once(entity)
            .chain(self.parents.iter_ancestors(entity))
            .any(|e| {
                locals
                    .get(&e)
                    .copied()
                    .or_else(|| self.local(e).ok())
                    .is_some_and(|p| matches!(p, Pose::Affine(_)))
            })
    }

    pub fn parent(&self, entity: Entity) -> Option<Entity> {
        self.parents.get(entity).ok().map(ChildOf::parent)
    }

    pub fn local(&self, entity: Entity) -> Result<Pose, QueryEntityError> {
        let transform = *self.transforms.get(entity)?;
        Ok(self
            .affine
            .as_ref()
            .map_or(Pose::Trs(transform), |a| a.get(entity, transform)))
    }

    pub fn has_affine(&self, entity: Entity) -> bool {
        self.affine.as_ref().is_some_and(|affine| {
            !affine.poses.is_empty()
                && std::iter::once(entity)
                    .chain(self.parents.iter_ancestors(entity))
                    .any(|e| affine.poses.contains_key(&e))
        })
    }

    fn world_override(&self, entity: Entity) -> Option<GlobalTransform> {
        self.affine.as_ref()?.worlds.get(&entity).copied()
    }

    pub fn has_world_translation(&self, entity: Entity) -> bool {
        self.affine
            .as_ref()
            .is_some_and(|affine| affine.translations.contains_key(&entity))
    }

    fn offset(&self, entity: Entity, layer: Layer) -> Vec3 {
        let translations = match layer {
            Layer::Prediction(_, edits, _) => Some(&edits.translations),
            _ => self.affine.as_ref().map(|a| &a.translations),
        };
        let Some(translations) = translations.filter(|values| !values.is_empty()) else {
            return Vec3::ZERO;
        };
        std::iter::once(entity)
            .chain(self.parents.iter_ancestors(entity))
            .find_map(|entity| translations.get(&entity).copied())
            .unwrap_or_default()
    }

    // Solver results include the offset. Hierarchy products must exclude it
    // because a descendant can replace its parent's translation boundary.
    fn untranslated(&self, entity: Entity, layer: Layer, pose: GlobalTransform) -> Affine3A {
        let mut matrix = pose.affine();
        matrix.translation -= bevy::math::Vec3A::from(self.offset(entity, layer));
        matrix
    }

    pub fn cache_world(&self, cache: &mut Worlds, entity: Entity, world: GlobalTransform) {
        cache.insert(entity, self.untranslated(entity, Layer::Live, world).into());
    }

    pub fn compute_global_transform(&self, entity: Entity) -> WorldPose {
        self.global(entity, Layer::Live, None)
    }

    /// Resolve a batch against this unchanged pose, sharing ancestor products.
    /// The cache is local to the batch: bone adjustments between systems must
    /// always be visible to subsequent attachment and outline queries.
    pub fn compute_global_transforms(
        &self,
        entities: impl IntoIterator<Item = Entity>,
    ) -> Result<Vec<GlobalTransform>, QueryEntityError> {
        let mut cache = EntityHashMap::default();
        entities
            .into_iter()
            .map(|entity| self.global(entity, Layer::Live, Some(&mut cache)))
            .collect()
    }

    /// Parent overrides let attached actors resolve in dependency order.
    pub fn global_with(
        &self,
        entity: Entity,
        locals: &BTreeMap<Entity, Pose>,
        cache: Option<&mut Worlds>,
    ) -> WorldPose {
        self.global(entity, Layer::Attached(locals), cache)
    }

    fn global(&self, entity: Entity, layer: Layer, cache: Option<&mut Worlds>) -> WorldPose {
        let mut matrix = self.raw(entity, layer, cache)?.affine();
        matrix.translation += bevy::math::Vec3A::from(self.offset(entity, layer));
        Ok(matrix.into())
    }

    /// One walk and one cache convention for attachments, solver input and
    /// final drawing. A world-space edit terminates the walk at that joint.
    fn raw(&self, entity: Entity, layer: Layer, mut cache: Option<&mut Worlds>) -> WorldPose {
        if let Some(&pose) = cache.as_deref().and_then(|cache| cache.get(&entity)) {
            return Ok(pose);
        }
        let world = self.world_override(entity);
        let (local, world) = match layer {
            Layer::Live => (None, world),
            Layer::Authored => (self.authored(entity), world),
            Layer::Attached(locals) => (locals.get(&entity).copied(), world),
            Layer::Prediction(locals, _, overrides) => match overrides.get(&entity) {
                Some(&pose) => (None, Some(self.untranslated(entity, layer, pose).into())),
                None => (locals.get(&entity).copied(), None),
            },
        };
        let pose = match (local, world) {
            (None, Some(world)) => world,
            _ => {
                let pose = local.map_or_else(|| self.local(entity), Ok)?.global();
                match self.parent(entity) {
                    Some(parent) => self.raw(parent, layer, cache.as_deref_mut())? * pose,
                    None => pose,
                }
            }
        };
        if let Some(cache) = cache {
            cache.insert(entity, pose);
        }
        Ok(pose)
    }
}

pub(crate) fn install(app: &mut App) {
    app.init_resource::<Locals>().add_systems(
        PreUpdate,
        // Keep the outgoing pose until the battle transition hides the field.
        clear.run_if(crate::battle::field_presenting.or_else(field_camera_hidden)),
    );
}

/// New affine overrides may appear without a TRS edit, so mark their ancestors
/// before the integrated walk. `clear` separately marks overrides being removed.
pub(crate) fn mark_current(affine: Option<Res<Locals>>, mut transforms: Query<&mut Transform>) {
    let Some(affine) = affine else { return };
    for &entity in affine
        .poses
        .keys()
        .chain(affine.worlds.keys())
        .chain(affine.translations.keys())
    {
        if let Ok(mut transform) = transforms.get_mut(entity) {
            transform.set_changed();
        }
    }
}

fn field_camera_hidden(cameras: Query<&Camera, With<crate::FieldCamera>>) -> bool {
    !cameras.iter().any(|camera| camera.is_active)
}

fn clear(mut affine: ResMut<Locals>, mut transforms: Query<&mut Transform>) {
    affine.clear(|entity| {
        if let Ok(mut transform) = transforms.get_mut(entity) {
            transform.set_changed();
        }
    });
}

/// Battle disposal can resume field publication after this frame's PreUpdate.
pub(crate) fn reset(world: &mut World) {
    if !world.contains_resource::<Locals>() {
        return;
    }
    world.resource_scope(|world, mut affine: Mut<Locals>| {
        affine.clear(|entity| {
            if let Some(mut transform) = world.get_mut::<Transform>(entity) {
                transform.set_changed();
            }
        });
    });
}

#[cfg(test)]
pub(crate) fn transform_app() -> App {
    let mut app = App::new();
    app.add_plugins(crate::renderer::SerialTransformPlugin);
    install(&mut app);
    app
}
#[cfg(test)]
pub(crate) trait PoseFixture: crate::test_support::TestApp {
    /// Spawn each successive joint under the preceding one.
    fn hierarchy<const N: usize>(
        &mut self,
        mut parent: Entity,
        locals: [Transform; N],
    ) -> [Entity; N] {
        locals.map(|local| {
            parent = self.spawn_node((local, ChildOf(parent)));
            parent
        })
    }

    #[track_caller]
    fn expect_global(&self, entity: Entity, expected: Affine3A) {
        let actual = self.global_pose(entity).affine();
        assert!(
            actual.abs_diff_eq(expected, 0.0001),
            "joint {entity:?} {actual:?} != {expected:?}"
        );
    }

    fn set_local_matrix(&mut self, entity: Entity, value: Affine3A) {
        self.run_once(
            move |mut locals: ResMut<Locals>, mut nodes: Query<&mut Transform>| {
                locals.set(
                    entity,
                    &mut nodes.get_mut(entity).unwrap(),
                    Pose::Affine(value),
                );
            },
        );
    }

    fn sampled_globals<const N: usize>(&mut self, entities: [Entity; N]) -> Vec<GlobalTransform> {
        self.run_once(move |helper: Helper| helper.compute_global_transforms(entities).unwrap())
    }
}
#[cfg(test)]
impl<A: crate::test_support::TestApp> PoseFixture for A {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sparse_animation::Binding, test_support::TestApp};
    use bevy::ecs::system::SystemState;
    use resonance_content::animation::{FRAME_HZ, Motion, Transform as Bind};

    /// Reuse a single pair of predicted frames. A sampled pose must never be
    /// taken as input to the next sample, including when alpha goes backwards.
    fn sampler<const N: usize>(
        world: &mut World,
        entities: [Entity; N],
        pose: ProjectedPose,
        expected_world: Option<(usize, bool)>,
    ) -> impl FnMut(&mut World, f32) + use<N> {
        let endpoints = world.run_once(move |helper: Helper| {
            helper
                .pose_endpoints(entities.into_iter(), &pose)
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        });
        if let Some((index, expected)) = expected_world {
            assert_eq!(endpoints[index].space == PoseSpace::World, expected);
        }
        let mut transforms =
            SystemState::<ParamSet<(Helper, (Query<&mut Transform>, ResMut<Locals>))>>::new(world);
        let mut work = PoseWorkspace::default();
        move |world, alpha| {
            apply_poses(
                &endpoints,
                alpha,
                &mut transforms.get_mut(world).unwrap(),
                &mut work,
            )
        }
    }

    fn sheared(translation: Vec3) -> Affine3A {
        Affine3A::from_cols(
            Vec3::X.into(),
            Vec3::new(0.5, 1., 0.).into(),
            Vec3::Z.into(),
            translation.into(),
        )
    }

    #[derive(Resource)]
    struct Playback(Option<f32>);

    #[test]
    fn battle_holds_the_outgoing_pose_until_the_field_camera_is_hidden() {
        let mut app = transform_app();
        app.init_resource::<crate::loading::Resident>();
        let camera = app.spawn_node((crate::FieldCamera, Camera::default()));
        let bone = app.spawn_node(Transform::IDENTITY);
        app.update();

        let last_pose = GlobalTransform::from_translation(Vec3::Y);
        app.edit_resource::<Locals>().set_world(bone, last_pose);
        app.world_mut().run_schedule(PostUpdate);
        app.read_resource::<crate::loading::Resident>()
            .battle
            .store(true, std::sync::atomic::Ordering::Release);
        app.update();
        assert_eq!(app.global_pose(bone), last_pose);

        app.edit_component::<Camera>(camera).is_active = false;
        app.update();
        assert_eq!(app.global_pose(bone), GlobalTransform::IDENTITY);
    }

    #[test]
    fn reset_restores_all_overrides_before_same_frame_actor_retirement() {
        let mut app = transform_app();
        let matrix_bone = app.spawn_node(Transform::IDENTITY);
        let world_bone = app.spawn_node(Transform::from_scale(Vec3::ZERO));
        let translated_bone = app.spawn_node(Transform::IDENTITY);
        app.update();
        let matrix = sheared(Vec3::new(1., 2., 3.));
        let held_world = GlobalTransform::from_translation(Vec3::new(10., 20., 30.));
        let translation = Vec3::new(40., 50., 60.);
        app.set_local_matrix(matrix_bone, matrix);
        app.edit_resource::<Locals>()
            .set_world(world_bone, held_world);
        app.edit_resource::<Locals>()
            .translate(translated_bone, translation);
        app.world_mut().run_schedule(PostUpdate);
        for (bone, expected) in [
            (matrix_bone, matrix),
            (world_bone, held_world.affine()),
            (
                translated_bone,
                Transform::from_translation(translation).compute_affine(),
            ),
        ] {
            app.expect_global(bone, expected);
        }
        reset(app.world_mut());
        // Field return can retire actors before the next pose propagation.
        app.world_mut().despawn(world_bone);
        // Disposal resumes this frame without another PreUpdate clear.
        app.world_mut().run_schedule(PostUpdate);
        for bone in [matrix_bone, translated_bone] {
            assert_eq!(app.global_pose(bone), GlobalTransform::IDENTITY);
        }
        reset(&mut World::new());
    }

    #[test]
    fn turning_actor_moves_cloth_only_by_its_pin_and_keeps_guides_authored() {
        let actor = |t: f32| {
            Transform::from_xyz(t * 20., 5., 0.).with_rotation(Quat::from_rotation_y(2.5 * t))
        };
        let cloth = |t: f32, position| {
            GlobalTransform::from(
                Transform::from_translation(position).with_rotation(Quat::from_rotation_z(0.7 * t)),
            )
        };
        let mut world = World::new();
        world.init_resource::<Locals>();
        let root = world.spawn_node(actor(0.));
        let [pin, _, free, nested_pin, guide] = world.hierarchy(
            root,
            [
                Vec3::X * 5.,
                Vec3::Z * 3.,
                Vec3::Z * 7.,
                Vec3::Z * 10.,
                Vec3::Z * 10.,
            ]
            .map(Transform::from_translation),
        );
        let joints = [pin, free, nested_pin, guide];
        let pin_at = |t| actor(t).transform_point(Vec3::X * 5.);
        let free_at = Vec3::new(5., 5., 10.);
        let bend = |t: f32| Quat::from_rotation_x(std::f32::consts::FRAC_PI_2 * t);
        let expected = |t| {
            [
                cloth(t, pin_at(t)),
                cloth(t, crate::test_support::inertial_joint(free_at, pin_at, t)),
                cloth(
                    t,
                    actor(t).transform_point(Vec3::X * 5. + bend(t) * Vec3::Z * 20.),
                ),
                GlobalTransform::from(actor(t))
                    * Transform::from_translation(Vec3::X * 5.).with_rotation(bend(t))
                    * Transform::from_xyz(0., 0., 30.),
            ]
        };
        for (joint, pose) in joints.into_iter().zip(expected(0.)) {
            let local = *world.component::<Transform>(joint);
            world
                .resource_mut::<Locals>()
                .remember_authored(joint, local);
            world.resource_mut::<Locals>().set_world(joint, pose);
        }
        let locals = [
            (root, actor(1.).into()),
            (
                pin,
                Transform::from_translation(Vec3::X * 5.)
                    .with_rotation(bend(1.))
                    .into(),
            ),
        ]
        .into();
        let dynamics = joints.into_iter().zip(expected(1.)).collect();
        let driven = [(pin, pin), (free, pin), (nested_pin, nested_pin)].into();
        let mut sample = sampler(
            &mut world,
            [root, pin, free, nested_pin, guide],
            ProjectedPose {
                locals,
                dynamics,
                driven,
                ..default()
            },
            None,
        );
        let attachment =
            Transform::from_xyz(100., -30., 50.).with_rotation(Quat::from_rotation_z(0.7));
        for t in [0., 0.5, 1., 0.25] {
            sample(&mut world, t);
            // Attach the sampled actor just as the field does, then reuse the same endpoints.
            *world.edit_component::<Transform>(root) =
                attachment * *world.component::<Transform>(root);
            let actual = world.sampled_globals(joints);
            for ((joint, actual), expected) in joints.into_iter().zip(actual).zip(expected(t)) {
                let expected = attachment.compute_affine() * expected.affine();
                assert!(
                    actual.affine().abs_diff_eq(expected, 0.001),
                    "joint {joint:?} at {t}"
                );
            }
        }
    }

    #[test]
    fn pose_endpoints_keep_dynamic_children_attached_and_handle_collapsed_parents() {
        for collapsed in [false, true] {
            let mut world = World::new();
            world.init_resource::<Locals>();
            let scale = if collapsed { Vec3::ZERO } else { Vec3::ONE };
            let root = world.spawn_node(Transform::from_scale(scale));
            let child = world.spawn_node((Transform::from_xyz(50., 0., 0.), ChildOf(root)));
            world
                .resource_mut::<Locals>()
                .set_world(child, GlobalTransform::from_translation(Vec3::X * 50.));
            let next = Transform::from_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))
                .with_scale(scale);
            let locals = [(root, next.into())].into();
            let dynamics = [(child, GlobalTransform::from_translation(Vec3::Y * 50.))].into();
            let mut sample = sampler(
                &mut world,
                [root, child],
                ProjectedPose {
                    locals,
                    dynamics,
                    ..default()
                },
                Some((1, collapsed)),
            );
            // Reusing endpoints must not feed a previous rendered pose back into prediction.
            for alpha in [0., 0.25, 0.5, 0.75, 0.999] {
                sample(&mut world, alpha);
                let position = world.sampled_globals([child])[0].translation();
                let expected = if collapsed {
                    (Vec3::X * 50.).lerp(Vec3::Y * 50., alpha)
                } else {
                    Quat::from_rotation_z(std::f32::consts::FRAC_PI_2 * alpha) * Vec3::X * 50.
                };
                assert!(
                    position.distance(expected) < 0.001,
                    "{position:?} != {expected:?}"
                );
            }
        }
    }

    #[test]
    fn platform_and_child_effect_receive_independent_world_translations() {
        for scale in [Vec3::ONE, Vec3::new(0., 1., 1.)] {
            let mut app = transform_app();
            let world = app.world_mut();
            let root = world.spawn_node(Transform::from_scale(scale));
            let [platform, effect, child] =
                world.hierarchy(root, [0., 20., 30.].map(|z| Transform::from_xyz(0., 0., z)));
            let [mesh] = world.hierarchy(effect, [Transform::IDENTITY]);
            // The platform stays 100 units along world X while the parent turns.
            // The effect releases its offset and its child gains a zero boundary.
            let platform_offset = Vec3::X * 100.;
            let effect_offset = Vec3::Y * 40.;
            let mut current = world.resource_mut::<Locals>();
            current.translate(platform, platform_offset);
            current.translate(effect, effect_offset);
            let mut next_offsets = Locals::default();
            next_offsets.translate(platform, platform_offset);
            next_offsets.translation_boundary(child);
            let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
            let next = [
                (
                    root,
                    Transform::from_rotation(turn).with_scale(scale).into(),
                ),
                (platform, Transform::from_xyz(10., 0., 0.).into()),
            ]
            .into();
            let mut helper = SystemState::<Helper>::new(world);
            let authored = helper.get(world).unwrap();
            let mut pose = ProjectedPose {
                locals: next,
                adjustments: next_offsets,
                ..default()
            };
            let guide = authored.predicted_global(effect, &pose, None).unwrap();
            pose.dynamics.insert(effect, guide);
            let mut sample = sampler(world, [root, platform, effect, child], pose, None);
            for t in [0., 0.5, 1., 0.] {
                sample(world, t);
                world.run_schedule(PostUpdate);
                let movement = Quat::IDENTITY.slerp(turn, t) * (scale * Vec3::X * (10. * t));
                let inherited = effect_offset.lerp(platform_offset, t) + Vec3::Z * 20.;
                let entities = [platform, effect, mesh, child];
                let offsets = [
                    platform_offset,
                    inherited,
                    inherited,
                    effect_offset * (1. - t) + Vec3::Z * 50.,
                ];
                let computed = world.sampled_globals(entities);
                for ((entity, pose), offset) in entities.into_iter().zip(computed).zip(offsets) {
                    assert_eq!(world.global_pose(entity), pose);
                    assert!(
                        pose.translation().abs_diff_eq(movement + offset, 0.001),
                        "{} at {t}",
                        pose.translation()
                    );
                }
            }
            let driven = GlobalTransform::from_translation(Vec3::new(10., 20., 900.));
            world.resource_mut::<Locals>().set_world(effect, driven);
            assert_eq!(world.sampled_globals([mesh, effect, mesh]), [driven; 3]);
            // Releasing the controllers restores ordinary propagation.
            app.update();
            assert_eq!(app.global_pose(effect).translation(), Vec3::Z * 20.);
        }
    }

    #[test]
    #[ignore = "requires locally cooked Thoda scenery; no devices"]
    fn thoda_platform_and_teleporter_bones_rise_by_the_same_amount() -> anyhow::Result<()> {
        let (_, skeleton) = crate::field_test::scenery(9, |_| true)?;
        // The platform and both teleporters must rise together.
        let targets = ["AQU_D03_BASE00", "AQU_D03_PO00", "AQU_D03_PO01"]
            .map(|name| skeleton.bone(name).unwrap());
        assert_eq!(skeleton.bones[targets[1] as usize].parent, Some(targets[0]));
        assert_eq!(skeleton.bones[targets[2] as usize].parent, Some(targets[0]));
        let mut app = transform_app();
        let actor = app.spawn_node(
            Transform::from_rotation(Quat::from_rotation_x(0.5)).with_scale(Vec3::new(2., 3., 4.)),
        );
        let binding = Binding::spawn(app.world_mut(), actor, &skeleton, None);
        let entities: Vec<_> = binding.0.into_iter().map(|(e, _)| e).collect();
        app.update();
        let before: Vec<_> = entities.iter().map(|e| app.global_pose(*e)).collect();
        for height in [600. / 180., 300., 600.] {
            let mut offsets = app.edit_resource::<Locals>();
            for &node in &entities {
                offsets.translation_boundary(node);
            }
            for target in targets {
                offsets.translate(entities[target as usize], Vec3::Z * height);
            }
            app.world_mut().run_schedule(PostUpdate);
            for (i, &entity) in entities.iter().enumerate() {
                let expected = before[i].translation()
                    + if targets.contains(&(i as u16)) {
                        Vec3::Z * height
                    } else {
                        Vec3::ZERO
                    };
                let actual = app.global_pose(entity).translation();
                assert!(
                    actual.distance(expected) < 0.001,
                    "{}: {actual:?} != {expected:?}",
                    skeleton.bones[i].name
                );
            }
        }
        Ok(())
    }

    #[test]
    fn world_pose_survives_collapsed_parent_and_restores_after_release() {
        let mut app = transform_app();
        let collapsed = Transform::from_scale(Vec3::new(0., 0., 3.));
        let root = app.spawn_node(collapsed);
        let rest = Transform::from_xyz(1., 2., 3.);
        let offset = Transform::from_xyz(4., 5., 6.);
        let [bone, child] = app.hierarchy(root, [rest, offset]);
        // Dynamics can place the bone outside the collapsed parent's Z axis;
        // no local transform under that parent could reproduce this matrix.
        let driven = GlobalTransform::from_translation(Vec3::new(20., 30., 40.));
        app.edit_resource::<Locals>().set_world(bone, driven);
        app.world_mut().run_schedule(PostUpdate);
        let expected = driven.mul_transform(offset);
        assert_eq!(app.global_pose(child), expected);
        app.run_once(move |helper: Helper| {
            resonance_content::observe!(
                helper.compute_global_transform(child).unwrap() => expected,
                helper.global_with(child, &BTreeMap::new(), None).unwrap() => expected,
            );
        });
        assert_eq!(*app.component::<Transform>(bone), rest);
        app.update();
        assert_eq!(
            app.global_pose(child),
            GlobalTransform::from(collapsed)
                .mul_transform(rest)
                .mul_transform(offset)
        );
        app.world_mut().entity_mut(root).insert(Transform::IDENTITY);
        app.update();
        assert_eq!(
            app.global_pose(child),
            GlobalTransform::from(rest).mul_transform(offset)
        );
    }

    #[test]
    fn affine_adjustments_preserve_position_and_other_components() {
        let entity = Entity::PLACEHOLDER;
        let mut transform = Transform::IDENTITY;
        let mut poses = Locals::default();
        let matrix = sheared(Vec3::splat(10.));
        poses.set(entity, &mut transform, Pose::Affine(matrix));
        poses.rotate(entity, &mut transform, Quat::from_rotation_z(1.));
        let rotated = poses.get(entity, transform).global().affine();
        assert_eq!(rotated.translation, matrix.translation);
        assert!((rotated.matrix3.y_axis.length() - matrix.matrix3.y_axis.length()).abs() < 0.0001);
        poses.scale(entity, &mut transform, Vec3::splat(2.));
        let scaled = poses.get(entity, transform).global().affine();
        assert_eq!(scaled.translation, matrix.translation);
        assert!(
            scaled
                .matrix3
                .y_axis
                .normalize()
                .abs_diff_eq(rotated.matrix3.y_axis.normalize(), 0.0001)
        );
        assert!((scaled.matrix3.y_axis.length() - 2.).abs() < 0.0001);
    }

    #[test]
    #[allow(clippy::type_complexity)] // Exercise the same separated read/write queries as attachments.
    fn matrix_keys_preserve_shear_through_hierarchy_and_attachment() {
        use resonance_content::animation::{Channel, Interpolation, NodeTrack, Track};
        fn stepped<const N: usize>(values: Vec<[f32; N]>) -> Option<Channel<N>> {
            Some(Channel {
                interpolation: Interpolation::Step,
                times: (0..values.len()).map(|i| i as f32 / FRAME_HZ).collect(),
                values,
            })
        }
        // Cooked shear is split across two TRS nodes per bone. The second parent
        // key reverses the y/z components of each quaternion.
        let track = |bone, translations: Vec<[f32; 3]>, scale, parent, child| {
            let count = translations.len();
            let node = |values, [x, y, z, w]: [f32; 4], scale| {
                let keys = [[x, y, z, w], [x, -y, -z, w]];
                std::sync::Arc::new(NodeTrack {
                    translation: stepped(values),
                    rotation: stepped(keys[..count].to_vec()),
                    scale: stepped(vec![scale; count]),
                    ..NodeTrack::new(default())
                })
            };
            Track {
                bone,
                nodes: vec![
                    node(translations, parent, scale),
                    node(vec![[0.; 3]; count], child, [1.; 3]),
                ],
            }
        };
        let motion = Motion {
            duration_frames: 2.,
            tracks: vec![
                track(
                    0,
                    vec![[3., 4., 5.], [6., 7., 8.]],
                    [1.280_776_4, 1., 0.780_776_4],
                    [0.668_619, 0.230_105_71, 0.230_105_71, 0.668_619],
                    [-0.635_494_35, -0.310_075_7, -0.310_075_7, 0.635_494_35],
                ),
                track(
                    1,
                    vec![[1., 2., 3.]],
                    [1.104_987_6, 1., 0.904_987_6],
                    [-0.286_790_28, 0.646_336_85, 0.646_336_85, -0.286_790_28],
                    [-0.254_237_8, 0.659_820_56, 0.659_820_56, 0.254_237_8],
                ),
            ],
        };
        let mut skeleton = resonance_content::animation::Skeleton::roots(["parent", "child"]);
        skeleton.bones[1].parent = Some(0);
        let motion = Motion::decode(&motion.encode(&skeleton).unwrap()).unwrap();
        let mut app = transform_app();
        let parent_pose = Transform::from_xyz(10., 20., 30.)
            .with_scale(Vec3::new(2., 3., 4.))
            .with_rotation(Quat::from_rotation_z(0.4));
        let root = app.spawn_node(parent_pose);
        let rest = Transform::from_xyz(2., 4., 6.);
        let child_pose = Transform::from_xyz(2., 3., 4.);
        let [bone, nested, child] = app.hierarchy(root, [rest, Transform::IDENTITY, child_pose]);
        let attachment = app.spawn_node(Transform::IDENTITY);
        let attachment_child = app.spawn_node((child_pose, ChildOf(attachment)));
        let offset = Transform::from_xyz(4., 5., 6.);
        let mut clip = Binding(vec![(bone, rest), (nested, Transform::IDENTITY)]).clip();
        let sampled = motion.clone();
        app.insert_resource(Playback(Some(0.125))).add_systems(
            Update,
            (
                move |frame: Res<Playback>,
                      mut transforms: Query<&mut Transform>,
                      mut affine: ResMut<Locals>| {
                    if let Some(frame) = frame.0 {
                        clip.sample(frame, || [(&sampled, frame / FRAME_HZ); 2])
                            .unwrap();
                        clip.apply(0., &mut transforms, &mut affine);
                    }
                },
                move |mut poses: ParamSet<(Helper, (Query<&mut Transform>, ResMut<Locals>))>| {
                    let global = poses
                        .p0()
                        .compute_global_transform(child)
                        .unwrap()
                        .mul_transform(offset);
                    let (mut transforms, mut affine) = poses.p1();
                    affine.set(
                        attachment,
                        &mut transforms.get_mut(attachment).unwrap(),
                        Pose::Affine(global.affine()),
                    );
                },
            )
                .chain(),
        );
        for frame in [0.125, 1., 1.75] {
            app.edit_resource::<Playback>().0 = Some(frame);
            app.update();
            let matrix = |index: usize| {
                Affine3A::from_mat4(Mat4::from_cols_array_2d(
                    &motion.tracks[index]
                        .sample_matrix(frame, Bind::default())
                        .unwrap(),
                ))
            };
            let expected =
                parent_pose.compute_affine() * matrix(0) * matrix(1) * child_pose.compute_affine();
            app.expect_global(child, expected);
            app.expect_global(
                attachment_child,
                expected * offset.compute_affine() * child_pose.compute_affine(),
            );
        }
        app.edit_resource::<Playback>().0 = None;
        app.update();
        let ordinary =
            parent_pose.compute_affine() * rest.compute_affine() * child_pose.compute_affine();
        app.expect_global(child, ordinary);
        assert_eq!(*app.component::<Transform>(bone), rest);
    }
}

#[cfg(test)]
mod interpolation_tests {
    use super::*;
    use crate::test_support::TestApp;
    #[test]
    fn skeletons_preserve_local_offsets_through_turns_and_collapsed_parent_scales() {
        use resonance_content::animation::{
            Skeleton, Transform as Trs,
            pose::{LocalPose, Palette},
        };
        // Children need not precede their parents in the source palette.
        let mut skeleton = Skeleton::roots(["child", "parent"]);
        skeleton.bones[0].parent = Some(1);
        let child = Trs {
            translation: [50., 0., 0.],
            ..Default::default()
        };
        for scale in [Vec3::ONE, Vec3::ZERO, Vec3::new(-2., 3., 0.5)] {
            let from = Trs {
                scale: scale.to_array(),
                ..Default::default()
            };
            let to = Trs {
                rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array(),
                ..Default::default()
            };
            let palette = |parent| {
                Palette::new(
                    &skeleton,
                    vec![LocalPose::Trs(child), LocalPose::Trs(parent)],
                )
                .unwrap()
            };
            let a = palette(from);
            let b = palette(to);
            let matrices = Matrices::new(&a, &b);
            let mut output = vec![Mat4::IDENTITY.to_cols_array_2d(); 2];
            for alpha in [0., 0.25, 0.5, 0.75, 1.] {
                matrices.sample(alpha, &mut output);
                let parent = Mat4::from_cols_array_2d(&from.blend(to, alpha).matrix());
                let expected = parent * Mat4::from_cols_array_2d(&child.matrix());
                assert!(Mat4::from_cols_array_2d(&output[0]).abs_diff_eq(expected, 0.0001));
            }
        }
    }
    #[test]
    fn rotating_affine_poses_preserve_scale_shear_and_reflection() {
        for scale in [
            Vec3::splat(0.1),
            Vec3::new(0.001, 3., 12.),
            Vec3::new(-2., 3., 0.5),
            Vec3::new(0., 3., 0.5),
            Vec3::new(2., 0., 0.),
            Vec3::ZERO,
        ] {
            for shear in [0., 0.7] {
                let mut basis = Mat3::from_diagonal(scale);
                basis.y_axis.x += shear;
                let start = Quat::from_euler(EulerRot::XYZ, 0.1, -0.2, 0.3);
                let turn = 120_f32.to_radians();
                let end = Quat::from_rotation_z(turn) * start;
                let pose = |rotation| {
                    Pose::Affine(Affine3A {
                        matrix3: (Mat3::from_quat(rotation) * basis).into(),
                        translation: Vec3::new(12., 3., -4.).into(),
                    })
                };
                let pair = PosePair::new(pose(start), pose(end));
                let gram = basis.transpose() * basis;
                for alpha in [0., 0.1, 0.5, 0.9, 1.] {
                    let actual = Mat3::from(pair.sample(alpha).global().affine().matrix3);
                    assert!(
                        (actual.transpose() * actual).abs_diff_eq(gram, 0.0001),
                        "scale={scale:?}, shear={shear}, alpha={alpha}"
                    );
                    assert!((actual.determinant() - basis.determinant()).abs() < 0.0001);
                    // Gram matrices and determinants alone accept any rotation,
                    // including a pose frozen at its first endpoint. Two
                    // independent columns distinguish the turn from scale changes.
                    if scale.y != 0. && scale.z != 0. {
                        let expected =
                            Mat3::from_quat(Quat::from_rotation_z(turn * alpha) * start) * basis;
                        assert!(
                            actual.abs_diff_eq(expected, 0.0001),
                            "rotation: scale={scale:?}, shear={shear}, alpha={alpha}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn collapsed_endpoint_borrows_orientation_without_spinning() {
        let rotation = Quat::from_euler(EulerRot::XYZ, 0.3, -0.6, 1.8);
        let pose = |scale| {
            Pose::Affine(Affine3A::from_scale_rotation_translation(
                scale,
                rotation,
                Vec3::ZERO,
            ))
        };
        let size = Vec3::new(0.1, 3., 2.);
        let pair = PosePair::new(pose(Vec3::ZERO), pose(size));
        for alpha in [0.1, 0.5, 0.9] {
            let expected = pose(size * alpha).global().affine();
            let actual = pair.sample(alpha).global().affine();
            assert!(actual.abs_diff_eq(expected, 0.00001), "{alpha}: {actual:?}");
        }
    }
    #[test]
    fn stationary_affine_poses_do_not_drift_between_ticks() {
        let mut matrix = Transform::from_xyz(127., -23., 81.)
            .with_rotation(Quat::from_euler(EulerRot::ZYX, 0.23, 0.91, -0.1))
            .with_scale(Vec3::new(-1.3, 0.9, 2.4))
            .compute_affine();
        matrix.matrix3.y_axis.x += 0.13;
        let pose = Pose::Affine(matrix);
        let translated = Pose::Affine(Affine3A {
            translation: matrix.translation + bevy::math::Vec3A::Z,
            ..matrix
        });
        let still = PosePair::new(pose, pose);
        let moved = PosePair::new(pose, translated);
        for alpha in [0.01, 0.25, 0.5, 0.9, 0.99] {
            resonance_content::observe! { format_args!("stationary basis at {alpha}");
                still.sample(alpha) => pose;
                moved.sample(alpha).global().affine().matrix3 => matrix.matrix3;
            }
        }
    }
    #[test]
    fn predicted_solver_poses_respect_independent_translation_boundaries() {
        let mut world = World::new();
        let parent = world.spawn_node(Transform::IDENTITY);
        let child = world.spawn_node((Transform::from_xyz(0., 0., 10.), ChildOf(parent)));
        world.run_once(move |helper: Helper| {
            let mut adjustments = Locals::default();
            adjustments.translate(parent, Vec3::Z * 600.);
            adjustments.translation_boundary(child);
            let mut pose = ProjectedPose {
                adjustments,
                ..default()
            };
            pose.dynamics
                .insert(parent, GlobalTransform::from_translation(Vec3::Z * 900.));
            let sample = |entity, cache: Option<&mut Worlds>| {
                helper.predicted_global(entity, &pose, cache).unwrap()
            };
            for order in [[parent, child], [child, parent]] {
                let mut cache = Worlds::default();
                for entity in order {
                    assert_eq!(sample(entity, Some(&mut cache)), sample(entity, None));
                }
            }
            resonance_content::observe! {
                sample(parent, None).translation().z => 900.,
                sample(child, None).translation().z => 310.,
            }
        });
    }

    #[test]
    fn matrices_preserve_endpoints_and_stay_finite_with_shear_reflection_and_zero_scale() {
        for scale in [Vec3::ONE, Vec3::new(-2., 3., 0.5), Vec3::ZERO] {
            let from = Pose::Affine(
                Transform::from_rotation(Quat::from_rotation_z(359_f32.to_radians()))
                    .with_scale(scale)
                    .compute_affine(),
            );
            let mut to = Transform::from_xyz(8., 2., -4.)
                .with_rotation(Quat::from_rotation_z(1_f32.to_radians()))
                .with_scale(scale)
                .compute_affine();
            to.matrix3.y_axis.x += 0.4;
            let to = Pose::Affine(to);
            assert_eq!(PosePair::new(from, to).sample(0.), from);
            assert_eq!(PosePair::new(from, to).sample(1.), to);
            for alpha in [0.25, 0.5, 0.75] {
                let pose = PosePair::new(from, to).sample(alpha).global();
                assert!(pose.affine().is_finite());
                assert!(
                    pose.translation()
                        .abs_diff_eq(Vec3::new(8., 2., -4.) * alpha, 0.0001)
                );
            }
        }
    }
}
