//! Affine local poses for authored matrix keys and their attached scene instances.
use bevy::platform::collections::HashMap;
use bevy::{
    ecs::{query::QueryEntityError, system::SystemParam},
    math::Affine3A,
    prelude::*,
};
use resonance_content::animation::Matrix;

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
    pub entity: Joint,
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
    Guide(Joint),
    Dynamic(Joint),
    Pinned([Vec3; 2]),
}

impl PoseSpace {
    fn is_overlay(self) -> bool {
        matches!(self, Self::Guide(_) | Self::Dynamic(_) | Self::Pinned(_))
    }
}

impl PoseEndpoint {
    pub fn overlay(
        entity: Joint,
        space: PoseSpace,
        from: GlobalTransform,
        to: GlobalTransform,
    ) -> Self {
        Self {
            entity,
            space,
            poses: PosePair::new(Pose::Affine(from.affine()), Pose::Affine(to.affine())),
        }
    }
    fn sample(self, alpha: f32) -> Option<(Joint, Cell)> {
        if self.space.is_overlay() {
            return None;
        }
        let mut row = Cell::new(self.poses.sample(alpha));
        if let PoseSpace::LocalOffset([a, b]) | PoseSpace::WorldOffset([a, b]) = self.space {
            row.offset = Some(a.lerp(b, alpha.clamp(0., 1.)));
        }
        if matches!(self.space, PoseSpace::World | PoseSpace::WorldOffset(_)) {
            row.world = Some(row.pose.global());
        }
        Some((self.entity, row))
    }
}

#[derive(Default)]
pub(crate) struct PoseWorkspace {
    cache: Worlds,
    pins: HashMap<Joint, Vec3>,
    worlds: HashMap<Joint, GlobalTransform>,
    locals: Vec<(Joint, Cell)>,
}

impl PoseWorkspace {
    /// Compose all authored locals before overlaying simulated worlds. A guide
    /// keeps that composed pose, and free joints follow only the pin's displacement.
    fn solve(&mut self, helper: &Helper, endpoints: &[PoseEndpoint], alpha: f32, edits: &Cells) {
        self.pins.clear();
        self.worlds.clear();
        self.locals.clear();
        self.cache.clear();
        let mut world = |key| {
            helper
                .place(
                    key,
                    |k, row| (edits.get(&k).copied().unwrap_or(row), None),
                    Some(&mut self.cache),
                )
                .ok()
                .map(Placed::global)
        };
        for endpoint in endpoints {
            if let PoseSpace::Pinned([from, to]) = endpoint.space
                && let Some(pose) = world(endpoint.entity)
            {
                self.pins.insert(
                    endpoint.entity,
                    pose.translation() - from.lerp(to, alpha.clamp(0., 1.)),
                );
            }
        }
        for endpoint in endpoints {
            let key = endpoint.entity;
            let pin = match endpoint.space {
                PoseSpace::Guide(guide) => {
                    if let Some(pose) = world(guide) {
                        self.worlds.insert(key, pose);
                    }
                    continue;
                }
                PoseSpace::Dynamic(pin) => pin,
                PoseSpace::Pinned(_) => key,
                _ => continue,
            };
            let mut pose = endpoint.poses.sample(alpha).global().affine();
            pose.translation +=
                bevy::math::Vec3A::from(self.pins.get(&pin).copied().unwrap_or_default());
            self.worlds.insert(key, pose.into());
        }
        self.resolve(helper, edits, |row, _, placed, parent| {
            let world = placed.raw;
            let parent = parent.and_then(|p| inverse(p.raw));
            row.pose = Pose::Affine(parent.map_or(world.affine(), |p| p * world.affine()));
            row.world = parent.is_none().then_some(world);
            Some(())
        });
    }

    /// Independent rigs share capacity only. The previous solution may have
    /// contained joints missing from this rig (or this one may be empty).
    pub fn replace_worlds(&mut self, worlds: impl Iterator<Item = (Joint, GlobalTransform)>) {
        self.worlds.clear();
        self.worlds.extend(worlds);
    }
    /// Convert one complete solution to locals against the new parent worlds.
    /// Accumulate the resulting edits across all models before publishing.
    pub fn resolve(
        &mut self,
        helper: &Helper,
        edits: &Cells,
        mut patch: impl FnMut(&mut Cell, GlobalTransform, Placed, Option<Placed>) -> Option<()>,
    ) {
        self.cache.clear();
        let lookup = |key, cell| {
            (
                edits.get(&key).copied().unwrap_or(cell),
                self.worlds.get(&key).copied(),
            )
        };
        for (&joint, &world) in &self.worlds {
            let Ok(placed) = helper.place(joint, lookup, Some(&mut self.cache)) else {
                continue;
            };
            let parent = helper
                .parent(joint)
                .and_then(|p| self.cache.get(&p).copied());
            let (mut row, _) = lookup(joint, helper.row(joint).expect("placed joint"));
            if patch(&mut row, world, placed, parent).is_some() {
                self.locals.push((joint, row));
            }
        }
    }
}

type PoseWrites<'w, 's> = (
    Query<'w, 's, &'static mut Transform>,
    Query<'w, 's, &'static mut Locals>,
);
/// Read the retained hierarchy or publish edits after all dependent reads.
/// Direct draws stream the base pose into packed locals. Only a speculative
/// equipment visit needs a private copy of that entire pose.
#[derive(SystemParam)]
pub(crate) struct Poses<'w, 's> {
    pub actors: ParamSet<'w, 's, (Helper<'w, 's>, PoseWrites<'w, 's>)>,
    pub work: Local<'s, PoseWorkspace>,
}
impl Poses<'_, '_> {
    pub fn forecast(&mut self, endpoints: &[PoseEndpoint], rows: &mut Cells) {
        rows.clear();
        rows.extend(endpoints.iter().filter_map(|p| p.sample(1.)));
        self.work.solve(&self.actors.p0(), endpoints, 1., rows);
        rows.extend(self.work.locals.drain(..));
    }
    pub fn apply(&mut self, endpoints: &[PoseEndpoint], alpha: f32) {
        self.publish(endpoints.iter().filter_map(|p| p.sample(alpha)));
        if endpoints.iter().any(|e| e.space.is_overlay()) {
            self.work
                .solve(&self.actors.p0(), endpoints, alpha, &default());
            self.flush();
        }
    }
    pub fn flush(&mut self) {
        Self::commit(self.actors.p1(), self.work.locals.drain(..));
    }
    pub fn publish(&mut self, rows: impl IntoIterator<Item = (Joint, Cell)>) {
        Self::commit(self.actors.p1(), rows);
    }
    fn commit(
        (mut transforms, mut rigs): PoseWrites<'_, '_>,
        rows: impl IntoIterator<Item = (Joint, Cell)>,
    ) {
        for (key, row) in rows {
            if key.index.is_none() {
                if let Pose::Trs(t) = row.pose
                    && let Ok(mut root) = transforms.get_mut(key.root)
                {
                    root.set_if_neq(t);
                }
                if let Ok(mut rig) = rigs.get_mut(key.root) {
                    rig.root = matches!(row.pose, Pose::Affine(_)).then_some(row.pose);
                    rig.world = row.world;
                }
            } else if let Ok(mut rig) = rigs.get_mut(key.root) {
                *rig.cell(key) = row;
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

/// A model node is addressed by its owner and the immutable scene layout.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) struct Joint {
    pub root: Entity,
    pub index: Option<usize>,
}
impl Joint {
    pub fn new(root: Entity, index: usize) -> Self {
        Self {
            root,
            index: Some(index),
        }
    }
    pub fn slot(self) -> usize {
        self.index.expect("a model node")
    }
}
impl From<Entity> for Joint {
    fn from(root: Entity) -> Self {
        Self { root, index: None }
    }
}
/// Parent a model's lifetime to the owner, and its pose to this socket.
#[derive(Component)]
pub(crate) struct Socket(pub Joint);

#[derive(Clone, Copy)]
pub(crate) struct Cell {
    pub pose: Pose,
    pub authored: Option<Pose>,
    pub world: Option<GlobalTransform>,
    pub offset: Option<Vec3>,
}
impl Cell {
    pub fn new(pose: impl Into<Pose>) -> Self {
        Self {
            pose: pose.into(),
            authored: None,
            world: None,
            offset: None,
        }
    }
    /// Dynamics and outline copying may write a world matrix even when an
    /// ancestor has zero scale. No local matrix can represent that result.
    pub fn set_world(&mut self, world: GlobalTransform) {
        let mut matrix = world.affine();
        matrix.translation -= bevy::math::Vec3A::from(self.offset.unwrap_or_default());
        assert!(matrix.is_finite(), "nonfinite world pose");
        self.world = Some(matrix.into());
    }
    pub fn trs(&self, rest: Transform) -> Transform {
        match self.pose {
            Pose::Trs(t) => t,
            Pose::Affine(_) => match self.authored {
                Some(Pose::Trs(t)) => t,
                _ => rest,
            },
        }
    }
    pub fn rotate_local(&mut self, rotation: Quat) {
        match &mut self.pose {
            Pose::Trs(t) => t.rotation *= rotation,
            Pose::Affine(a) => a.matrix3 *= bevy::math::Mat3A::from_quat(rotation),
        }
    }

    pub fn face_camera(&mut self, camera: Quat) {
        match &mut self.pose {
            Pose::Trs(t) => t.rotation = camera * t.rotation,
            Pose::Affine(a) => a.matrix3 = bevy::math::Mat3A::from_quat(camera) * a.matrix3,
        }
    }
}

/// Authored, simulated and rendered poses share one packed model-local buffer.
/// Bulk passes index this slice directly. Socket lookups can also walk a
/// partial hierarchy before the final packet is published.
#[derive(Component)]
pub(crate) struct Locals {
    pub data: std::sync::Arc<crate::model_asset::Data>,
    pub rows: Vec<Cell>,
    pub root: Option<Pose>,
    pub world: Option<GlobalTransform>,
}
impl Locals {
    pub fn new(data: std::sync::Arc<crate::model_asset::Data>) -> Self {
        let rows = data.nodes.iter().map(|n| Cell::new(n.transform)).collect();
        Self {
            data,
            rows,
            root: None,
            world: None,
        }
    }
    pub fn cell(&mut self, joint: Joint) -> &mut Cell {
        &mut self.rows[joint.slot()]
    }
    fn clear(&mut self) {
        self.root = None;
        self.world = None;
        for (row, node) in self.rows.iter_mut().zip(&self.data.nodes) {
            *row = Cell::new(row.trs(node.transform));
        }
    }

    /// Compose once in parent-first order. A script's world-axis displacement is
    /// inherited until a new boundary, so add it only after the raw products.
    pub fn publish(
        &self,
        root: GlobalTransform,
        matrices: &mut Vec<GlobalTransform>,
        offsets: &mut Vec<Vec3>,
    ) {
        matrices.resize(self.rows.len(), GlobalTransform::IDENTITY);
        offsets.resize(self.rows.len(), Vec3::ZERO);
        for &i in &self.data.order {
            let parent = self.data.nodes[i].parent;
            let row = self.rows[i];
            matrices[i] = row
                .world
                .unwrap_or_else(|| parent.map_or(root, |p| matrices[p]) * row.pose.global());
            offsets[i] = row
                .offset
                .unwrap_or_else(|| parent.map_or(Vec3::ZERO, |p| offsets[p]));
        }
        for (pose, &offset) in matrices.iter_mut().zip(offsets.iter()) {
            if offset != Vec3::ZERO {
                let mut world = pose.affine();
                world.translation += bevy::math::Vec3A::from(offset);
                *pose = world.into();
            }
        }
    }
}

pub(crate) type Cells = HashMap<Joint, Cell>;
pub(crate) type Placement = Result<Placed, QueryEntityError>;

/// A single endpoint is assembled before solving any attached chain. The
/// sampled cells include script translation boundaries, even explicit zeroes.
/// Actor rows omitted during culling retain the live pose. Other channels
/// start from animation, without the previous solver's world overrides.
#[derive(Default)]
pub(crate) struct ActorFrame {
    projected: bool,
    pub rows: Cells,
    /// Solved world and controlling pin. A guide has no controlling pin.
    pub solved: HashMap<Joint, (GlobalTransform, Option<Joint>)>,
}
impl ActorFrame {
    pub fn prediction() -> Self {
        Self {
            projected: true,
            ..default()
        }
    }
    pub fn write(&mut self, joint: impl Into<Joint>, value: impl Into<Pose>) {
        self.rows.insert(joint.into(), Cell::new(value));
    }
    pub fn local(&self, helper: &Helper, key: impl Into<Joint>) -> Result<Pose, QueryEntityError> {
        let key = key.into();
        self.rows
            .get(&key)
            .map_or_else(|| helper.local(key), |row| Ok(row.pose))
    }
    pub fn reader(&self, helper: &Helper) -> impl FnMut(Joint) -> Placement {
        // A live solve already reads packed locals. Cache ancestor products
        // only for samples which also look up a separate frame of edits.
        let mut cache = (!self.rows.is_empty()).then(Worlds::default);
        move |key| helper.place(key, |k, row| self.read(k, row), cache.as_mut())
    }
    fn read(&self, joint: Joint, row: Cell) -> (Cell, Option<GlobalTransform>) {
        if self.projected {
            (
                self.target(joint, row),
                self.solved.get(&joint).map(|p| p.0),
            )
        } else {
            (self.rows.get(&joint).copied().unwrap_or(row), None)
        }
    }
    fn target(&self, joint: Joint, current: Cell) -> Cell {
        self.rows
            .get(&joint)
            .copied()
            .unwrap_or_else(|| Cell::new(current.pose))
    }
}

/// Keep the unshifted product so a child can replace a scripted offset.
/// A solved world already includes that offset and must lose it exactly once.
#[derive(Clone, Copy, Default)]
pub(crate) struct Placed {
    raw: GlobalTransform,
    offset: Vec3,
    pub affine: bool,
}
impl Placed {
    pub fn global(self) -> GlobalTransform {
        let mut world = self.raw.affine();
        world.translation += bevy::math::Vec3A::from(self.offset);
        world.into()
    }
    fn unshift(self, pose: GlobalTransform) -> Affine3A {
        let mut raw = pose.affine();
        raw.translation -= bevy::math::Vec3A::from(self.offset);
        raw
    }
}
type Worlds = HashMap<Joint, Placed>;
type WorldPose = Result<GlobalTransform, QueryEntityError>;

/// Root transforms and packed joint cells are retained by the ECS. Edits
/// outside the committed pose live only for one prediction or equipment pass.
#[derive(SystemParam)]
pub(crate) struct Helper<'w, 's> {
    parents: Query<'w, 's, (&'static ChildOf, Option<&'static Socket>)>,
    transforms: Query<'w, 's, &'static Transform>,
    rigs: Query<'w, 's, &'static Locals>,
}
impl Helper<'_, '_> {
    /// Resolve endpoints once. Driven joints interpolate in world space, with
    /// only their root's translation constrained by the animated attachment.
    pub fn pose_endpoints<'a>(
        &'a self,
        keys: impl Iterator<Item = Joint> + 'a,
        pose: &'a ActorFrame,
    ) -> impl Iterator<Item = Result<PoseEndpoint, QueryEntityError>> + 'a {
        let mut current_pose = self.reader(|_, mut row| {
            if let Some(authored) = row.authored {
                row.pose = authored;
                row.world = None;
            }
            (row, None)
        });
        let mut future_pose = self.reader(|key, row| (pose.target(key, row), None));
        let mut solved = self.reader(live);
        keys.map(move |entity| {
            let row = self.row(entity)?;
            let target = pose.rows.get(&entity);
            let mut space = PoseSpace::Local;
            let simulated = pose.solved.get(&entity);
            let poses = if row.authored.is_none()
                && let Some(a) = row.world
            {
                let placed = future_pose(entity)?;
                let b = simulated.map_or(placed.raw.affine(), |(w, _)| placed.unshift(*w));
                let parents = self.parent(entity).and_then(|p| {
                    Some((
                        inverse(current_pose(p).ok()?.raw)?,
                        inverse(future_pose(p).ok()?.raw)?,
                    ))
                });
                let (a, b) = if let Some((pa, pb)) = parents {
                    (pa * a.affine(), pb * b)
                } else {
                    space = PoseSpace::World;
                    (a.affine(), b)
                };
                PosePair::new(Pose::Affine(a), Pose::Affine(b))
            } else {
                PosePair::new(
                    row.authored.unwrap_or(row.pose),
                    target.map_or(row.authored.unwrap_or(row.pose), |c| c.pose),
                )
            };
            if row.offset.is_some() || target.and_then(|c| c.offset).is_some() {
                let offsets = [current_pose(entity)?.offset, future_pose(entity)?.offset];
                space = if space == PoseSpace::World {
                    PoseSpace::WorldOffset(offsets)
                } else {
                    PoseSpace::LocalOffset(offsets)
                };
            }
            let base = PoseEndpoint {
                entity,
                poses,
                space,
            };
            let overlay = if let Some(&(to, pin)) = simulated {
                let space = match pin {
                    Some(pin) if pin == entity => PoseSpace::Pinned([
                        current_pose(entity)?.global().translation(),
                        future_pose(entity)?.global().translation(),
                    ]),
                    Some(pin) => PoseSpace::Dynamic(pin),
                    None => PoseSpace::Guide(entity),
                };
                Some(Ok(PoseEndpoint::overlay(
                    entity,
                    space,
                    solved(entity)?.global(),
                    to,
                )))
            } else {
                None
            };
            Ok([Some(Ok(base)), overlay])
        })
        .flat_map(|next: Result<_, QueryEntityError>| {
            next.unwrap_or_else(|error| [Some(Err(error)), None])
                .into_iter()
                .flatten()
        })
    }

    pub fn name(&self, entity: Joint) -> Option<&str> {
        self.rigs
            .get(entity.root)
            .ok()?
            .data
            .nodes
            .get(entity.slot())?
            .name
            .as_ref()
            .map(Name::as_str)
    }

    pub fn socket(&self, root: Entity, matches: impl Fn(&str) -> bool) -> Option<Joint> {
        let data = &self.rigs.get(root).ok()?.data;
        data.order
            .iter()
            .copied()
            .find(|&i| {
                !data.nodes[i].geometry_leaf
                    && data.nodes[i]
                        .name
                        .as_ref()
                        .is_some_and(|n| matches(n.as_str()))
            })
            .map(|i| Joint::new(root, i))
    }

    /// The ECS root, a packed model joint and a forecast all expose the
    /// same pose channels before any overrides for this read are applied.
    pub fn row(&self, entity: Joint) -> Result<Cell, QueryEntityError> {
        if let Some(i) = entity.index {
            return Ok(self.rigs.get(entity.root)?.rows[i]);
        }
        let mut root = Cell::new(*self.transforms.get(entity.root)?);
        if let Ok(rig) = self.rigs.get(entity.root) {
            root.pose = rig.root.unwrap_or(root.pose);
            root.world = rig.world;
        }
        Ok(root)
    }
    fn parent(&self, entity: Joint) -> Option<Joint> {
        if let Some(i) = entity.index {
            return Some(Joint {
                root: entity.root,
                index: self.rigs.get(entity.root).ok()?.data.nodes[i].parent,
            });
        }
        let (parent, socket) = self.parents.get(entity.root).ok()?;
        Some(socket.map_or_else(|| parent.parent().into(), |s| s.0))
    }

    pub fn local(&self, entity: impl Into<Joint>) -> Result<Pose, QueryEntityError> {
        Ok(self.row(entity.into())?.pose)
    }

    pub fn attached(&self, parents: &Cells, base: &Cells) -> impl FnMut(Joint) -> Placement {
        self.reader(move |key, cell| {
            (
                parents
                    .get(&key)
                    .or_else(|| base.get(&key))
                    .copied()
                    .unwrap_or(cell),
                None,
            )
        })
    }
    pub fn compute_global_transform(&self, joint: impl Into<Joint>) -> WorldPose {
        Ok(self.place(joint.into(), live, None)?.global())
    }

    pub fn compute_global_transforms(
        &self,
        entities: impl IntoIterator<Item = Joint>,
    ) -> Result<Vec<GlobalTransform>, QueryEntityError> {
        let mut read = self.reader(live);
        entities
            .into_iter()
            .map(|joint| read(joint).map(Placed::global))
            .collect()
    }
    /// Cache only within a single immutable read. Reading another set of edits
    /// must never return a parent from a previous simulation or display sample.
    pub fn reader(
        &self,
        edit: impl Fn(Joint, Cell) -> (Cell, Option<GlobalTransform>) + Copy,
    ) -> impl FnMut(Joint) -> Result<Placed, QueryEntityError> {
        let mut cache = Worlds::default();
        move |key| self.place(key, edit, Some(&mut cache))
    }

    fn place(
        &self,
        entity: Joint,
        edit: impl Fn(Joint, Cell) -> (Cell, Option<GlobalTransform>) + Copy,
        mut cache: Option<&mut Worlds>,
    ) -> Result<Placed, QueryEntityError> {
        if let Some(&pose) = cache.as_deref().and_then(|c| c.get(&entity)) {
            return Ok(pose);
        }
        let (row, fixed) = edit(entity, self.row(entity)?);
        let parent = self
            .parent(entity)
            .map(|p| self.place(p, edit, cache.as_deref_mut()));
        let is_root = parent.is_none();
        let mut placed = match parent {
            Some(Err(_)) if fixed.is_some() || row.world.is_some() => Placed::default(),
            Some(p) => p?,
            None => Placed::default(),
        };
        placed.offset = row.offset.unwrap_or(placed.offset);
        placed.affine |= matches!(row.pose, Pose::Affine(_));
        placed.raw = match (fixed, row.world) {
            (Some(w), _) => placed.unshift(w).into(),
            (_, Some(w)) => w,
            _ if is_root => row.pose.global(),
            _ => placed.raw * row.pose.global(),
        };
        if let Some(cache) = cache {
            cache.insert(entity, placed);
        }
        Ok(placed)
    }
}

fn live(_: Joint, row: Cell) -> (Cell, Option<GlobalTransform>) {
    (row, None)
}
pub(crate) fn install(app: &mut App) {
    app.add_systems(
        PreUpdate,
        // Keep the outgoing pose until the battle transition hides the field.
        clear.run_if(crate::battle::field_presenting.or_else(field_camera_hidden)),
    );
}

fn field_camera_hidden(cameras: Query<&Camera, With<crate::FieldCamera>>) -> bool {
    !cameras.iter().any(|camera| camera.is_active)
}

fn clear(mut rigs: Query<&mut Locals, Changed<Locals>>) {
    for mut rig in &mut rigs {
        rig.bypass_change_detection().clear();
    }
}

/// Battle disposal can resume field publication after this frame's PreUpdate.
pub(crate) fn reset(world: &mut World) {
    for mut rig in world.query::<&mut Locals>().iter_mut(world) {
        rig.clear();
    }
}

#[cfg(test)]
pub(crate) fn transform_app() -> App {
    let mut app = App::new();
    app.add_plugins(crate::renderer::SerialTransformPlugin);
    install(&mut app);
    app
}
#[cfg(test)]
use crate::model_asset::{Batch, Data, Instance};
#[cfg(test)]
pub(crate) trait PoseFixture: crate::test_support::TestApp {
    fn mount(&mut self, root: Entity, data: Data) -> Instance {
        let model = data.instance(root);
        let batch = Batch::<crate::TitleSurface>::fixture(model.data.clone(), &[default()]);
        self.fixture_world_mut()
            .entity_mut(root)
            .insert((Locals::new(model.data.clone()), batch));
        model
    }

    fn joints<const N: usize>(
        &mut self,
        root: Entity,
        locals: [(Option<usize>, Transform); N],
    ) -> [Joint; N] {
        let mut data = crate::model_asset::Data::fixture([0; N]);
        for (node, (parent, local)) in data.nodes.iter_mut().zip(locals) {
            node.parent = parent;
            node.transform = local;
        }
        self.mount(root, data);
        std::array::from_fn(|i| Joint::new(root, i))
    }

    fn hierarchy<const N: usize>(&mut self, root: Entity, locals: [Transform; N]) -> [Joint; N] {
        self.joints(root, std::array::from_fn(|i| (i.checked_sub(1), locals[i])))
    }

    fn published(&self, joint: Joint) -> GlobalTransform {
        self.component::<crate::model_asset::Batch>(joint.root)
            .transforms[joint.slot()]
    }

    fn joint_transform(&self, joint: Joint) -> Transform {
        let rig = self.component::<Locals>(joint.root);
        rig.rows[joint.slot()].trs(rig.data.nodes[joint.slot()].transform)
    }

    #[track_caller]
    fn expect_global(&self, entity: Joint, expected: Affine3A) {
        let actual = self.published(entity).affine();
        assert!(
            actual.abs_diff_eq(expected, 0.0001),
            "joint {entity:?} {actual:?} != {expected:?}"
        );
    }

    fn set_local_matrix(&mut self, entity: impl Into<Joint>, value: Affine3A) {
        let entity = entity.into();
        let mut rig = self.edit_component::<Locals>(entity.root);
        if let Some(i) = entity.index {
            rig.rows[i].pose = Pose::Affine(value)
        } else {
            rig.root = Some(Pose::Affine(value))
        }
    }

    fn sampled_globals<const N: usize>(&mut self, entities: [Joint; N]) -> Vec<GlobalTransform> {
        self.run_once(move |helper: Helper| helper.compute_global_transforms(entities).unwrap())
    }
}
#[cfg(test)]
impl<A: crate::test_support::TestApp> PoseFixture for A {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestApp;
    use bevy::ecs::system::SystemState;
    use resonance_content::animation::{FRAME_HZ, Motion, Transform as Bind};

    /// Reuse a single pair of predicted frames. A sampled pose must never be
    /// taken as input to the next sample, including when alpha goes backwards.
    fn sampler<const N: usize>(
        world: &mut World,
        entities: [Joint; N],
        pose: ActorFrame,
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
        let mut transforms = SystemState::<Poses>::new(world);
        let committed = world.sampled_globals(entities);
        let mut rows = Cells::default();
        transforms
            .get_mut(world)
            .unwrap()
            .forecast(&endpoints, &mut rows);
        let forecast = world.run_once(move |helper: Helper| {
            let attachments = Cells::default();
            let mut read = helper.attached(&attachments, &rows);
            entities.map(|key| read(key).unwrap().global()).to_vec()
        });
        assert_eq!(world.sampled_globals(entities), committed);
        transforms.get_mut(world).unwrap().apply(&endpoints, 1.);
        assert_eq!(world.sampled_globals(entities), forecast);
        move |world, alpha| transforms.get_mut(world).unwrap().apply(&endpoints, alpha)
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
        let root = app.spawn_node(Transform::IDENTITY);
        let [bone] = app.hierarchy(root, [Transform::IDENTITY]);
        app.update();

        let last_pose = GlobalTransform::from_translation(Vec3::Y);
        app.edit_component::<Locals>(root)
            .cell(bone)
            .set_world(last_pose);
        app.world_mut().run_schedule(PostUpdate);
        app.read_resource::<crate::loading::Resident>()
            .battle
            .store(true, std::sync::atomic::Ordering::Release);
        app.update();
        assert_eq!(app.published(bone), last_pose);

        app.edit_component::<Camera>(camera).is_active = false;
        app.update();
        assert_eq!(app.published(bone), GlobalTransform::IDENTITY);
    }

    #[test]
    fn reset_restores_all_overrides_before_same_frame_actor_retirement() {
        let mut app = transform_app();
        let [matrix_bone, world_bone, translated_bone] = [
            Transform::IDENTITY,
            Transform::from_scale(Vec3::ZERO),
            Transform::IDENTITY,
        ]
        .map(|t| {
            let root = app.spawn_node(Transform::IDENTITY);
            app.hierarchy(root, [t])[0]
        });
        app.update();
        let matrix = sheared(Vec3::new(1., 2., 3.));
        let held_world = GlobalTransform::from_translation(Vec3::new(10., 20., 30.));
        let translation = Vec3::new(40., 50., 60.);
        app.set_local_matrix(matrix_bone, matrix);
        app.edit_component::<Locals>(world_bone.root)
            .cell(world_bone)
            .set_world(held_world);
        app.edit_component::<Locals>(translated_bone.root)
            .cell(translated_bone)
            .offset = Some(translation);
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
        app.world_mut().despawn(world_bone.root);
        // Disposal resumes this frame without another PreUpdate clear.
        app.world_mut().run_schedule(PostUpdate);
        for bone in [matrix_bone, translated_bone] {
            assert_eq!(app.published(bone), GlobalTransform::IDENTITY);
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
            let mut rig = world.edit_component::<Locals>(root);
            let row = rig.cell(joint);
            row.authored = Some(row.pose);
            row.set_world(pose);
        }
        let mut pose = ActorFrame::prediction();
        pose.write(root, actor(1.));
        pose.write(
            pin,
            Transform::from_translation(Vec3::X * 5.).with_rotation(bend(1.)),
        );
        let pins = [Some(pin), Some(pin), Some(nested_pin), None];
        pose.solved
            .extend(joints.into_iter().zip(expected(1.).into_iter().zip(pins)));
        let mut sample = sampler(
            &mut world,
            [root.into(), pin, free, nested_pin, guide],
            pose,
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

            let scale = if collapsed { Vec3::ZERO } else { Vec3::ONE };
            let root = world.spawn_node(Transform::from_scale(scale));
            let [child] = world.hierarchy(root, [Transform::from_xyz(50., 0., 0.)]);
            world
                .edit_component::<Locals>(root)
                .cell(child)
                .set_world(GlobalTransform::from_translation(Vec3::X * 50.));
            let next = Transform::from_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))
                .with_scale(scale);
            let mut pose = ActorFrame::prediction();
            pose.write(root, next);
            pose.solved.insert(
                child,
                (GlobalTransform::from_translation(Vec3::Y * 50.), None),
            );
            let mut sample = sampler(&mut world, [root.into(), child], pose, Some((1, collapsed)));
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
            let [platform, effect, child, mesh] = world.joints(
                root,
                [
                    (None, Transform::IDENTITY),
                    (Some(0), Transform::from_xyz(0., 0., 20.)),
                    (Some(1), Transform::from_xyz(0., 0., 30.)),
                    (Some(1), Transform::IDENTITY),
                ],
            );
            // The platform stays 100 units along world X while the parent turns.
            // The effect releases its offset and its child gains a zero boundary.
            let platform_offset = Vec3::X * 100.;
            let effect_offset = Vec3::Y * 40.;
            let mut current = world.edit_component::<Locals>(root);
            current.cell(platform).offset = Some(platform_offset);
            current.cell(effect).offset = Some(effect_offset);
            let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
            let mut helper = SystemState::<Helper>::new(world);
            let authored = helper.get(world).unwrap();
            let mut pose = ActorFrame::prediction();
            pose.write(root, Transform::from_rotation(turn).with_scale(scale));
            pose.write(platform, Transform::from_xyz(10., 0., 0.));
            pose.rows.get_mut(&platform).unwrap().offset = Some(platform_offset);
            let mut row = authored.row(child).unwrap();
            row.offset = Some(Vec3::ZERO);
            pose.rows.insert(child, row);
            let guide = authored
                .place(effect, |key, row| pose.read(key, row), None)
                .unwrap()
                .global();
            pose.solved.insert(effect, (guide, None));
            let mut sample = sampler(world, [root.into(), platform, effect, child], pose, None);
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
                    assert_eq!(world.published(entity), pose);
                    assert!(
                        pose.translation().abs_diff_eq(movement + offset, 0.001),
                        "{} at {t}",
                        pose.translation()
                    );
                }
            }
            let driven = GlobalTransform::from_translation(Vec3::new(10., 20., 900.));
            world
                .edit_component::<Locals>(root)
                .cell(effect)
                .set_world(driven);
            assert_eq!(world.sampled_globals([mesh, effect, mesh]), [driven; 3]);
            // Releasing the controllers restores ordinary propagation.
            app.update();
            assert_eq!(app.published(effect).translation(), Vec3::Z * 20.);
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
        let binding = Instance::spawn(app.world_mut(), actor, &skeleton, None);
        let entities: Vec<_> = binding.bones().map(|(e, _)| e).collect();
        app.update();
        let before: Vec<_> = entities.iter().map(|e| app.published(*e)).collect();
        for height in [600. / 180., 300., 600.] {
            let mut offsets = app.edit_component::<Locals>(actor);
            for &node in &entities {
                offsets.cell(node).offset = Some(Vec3::ZERO);
            }
            for target in targets {
                offsets.cell(entities[target as usize]).offset = Some(Vec3::Z * height);
            }
            app.world_mut().run_schedule(PostUpdate);
            for (i, &entity) in entities.iter().enumerate() {
                let expected = before[i].translation()
                    + if targets.contains(&(i as u16)) {
                        Vec3::Z * height
                    } else {
                        Vec3::ZERO
                    };
                let actual = app.published(entity).translation();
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
        app.edit_component::<Locals>(root)
            .cell(bone)
            .set_world(driven);
        app.world_mut().run_schedule(PostUpdate);
        let expected = driven.mul_transform(offset);
        assert_eq!(app.published(child), expected);
        app.run_once(move |helper: Helper| {
            resonance_content::observe!(
                helper.compute_global_transform(child).unwrap() => expected,
                helper.attached(&default(),&default())(child).unwrap().global() => expected,
            );
        });
        assert_eq!(app.joint_transform(bone), rest);
        app.update();
        assert_eq!(
            app.published(child),
            GlobalTransform::from(collapsed)
                .mul_transform(rest)
                .mul_transform(offset)
        );
        app.world_mut().entity_mut(root).insert(Transform::IDENTITY);
        app.update();
        assert_eq!(
            app.published(child),
            GlobalTransform::from(rest).mul_transform(offset)
        );
    }

    #[test]
    fn affine_adjustments_preserve_position_and_other_components() {
        let matrix = sheared(Vec3::splat(10.));
        let mut row = Cell::new(Pose::Affine(matrix));
        row.face_camera(Quat::from_rotation_z(1.));
        let rotated = row.pose.global().affine();
        assert_eq!(rotated.translation, matrix.translation);
        assert!((rotated.matrix3.y_axis.length() - matrix.matrix3.y_axis.length()).abs() < 0.0001);
        let scaled = row.pose.with_scale(Vec3::splat(2.)).global().affine();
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
                values: values.into(),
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
                ]
                .into(),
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
        skeleton.bones_mut()[1].parent = Some(0);
        let motion = Motion::decode(&motion.encode(&skeleton).unwrap()).unwrap();
        let mut app = transform_app();
        let parent_pose = Transform::from_xyz(10., 20., 30.)
            .with_scale(Vec3::new(2., 3., 4.))
            .with_rotation(Quat::from_rotation_z(0.4));
        let root = app.spawn_node(parent_pose);
        let rest = Transform::from_xyz(2., 4., 6.);
        let child_pose = Transform::from_xyz(2., 3., 4.);
        let [bone, _, child] = app.hierarchy(root, [rest, Transform::IDENTITY, child_pose]);
        let attachment = app.spawn_node(Transform::IDENTITY);
        let [attachment_child] = app.hierarchy(attachment, [child_pose]);
        let offset = Transform::from_xyz(4., 5., 6.);
        let mut clip = Instance::fixture(root, [rest, Transform::IDENTITY]).clip();
        let sampled = motion.clone();
        app.insert_resource(Playback(Some(0.125))).add_systems(
            Update,
            (
                move |frame: Res<Playback>, mut affine: Query<&mut Locals>| {
                    if let Some(frame) = frame.0 {
                        clip.sample(frame, || [(&sampled, frame / FRAME_HZ); 2])
                            .unwrap();
                        clip.apply(0., &mut affine.get_mut(root).unwrap());
                    }
                },
                move |mut poses: ParamSet<(Helper, Query<&mut Locals>)>| {
                    let global = poses
                        .p0()
                        .compute_global_transform(child)
                        .unwrap()
                        .mul_transform(offset);
                    poses.p1().get_mut(attachment).unwrap().root =
                        Some(Pose::Affine(global.affine()));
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
        assert_eq!(app.joint_transform(bone), rest);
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
        skeleton.bones_mut()[0].parent = Some(1);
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
        let root = world.spawn_node(Transform::IDENTITY);
        let [parent, child] = world.hierarchy(
            root,
            [Transform::IDENTITY, Transform::from_xyz(0., 0., 10.)],
        );
        world.run_once(move |helper: Helper| {
            let mut pose = ActorFrame::prediction();
            for (key, offset) in [(parent, Vec3::Z * 600.), (child, Vec3::ZERO)] {
                let mut row = helper.row(key).unwrap();
                row.offset = Some(offset);
                pose.rows.insert(key, row);
            }
            pose.solved.insert(
                parent,
                (GlobalTransform::from_translation(Vec3::Z * 900.), None),
            );
            let sample = |entity, cache: Option<&mut Worlds>| {
                helper
                    .place(entity, |key, row| pose.read(key, row), cache)
                    .unwrap()
                    .global()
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
