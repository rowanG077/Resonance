//! Standard glTF animation tracks and renderer-independent skeletal poses.
mod codec;
pub use crate::media::validate_reference;
pub use codec::{Bank, BankWriter};
mod named;
pub use named::NamedMotion;
mod tracks;
pub use tracks::{Channel, Interpolation, Motion, NodeTrack, Track};
pub mod pose;
mod skeleton;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
pub use skeleton::joint_names_from_glb;
pub(crate) use skeleton::scene_nodes_from_glb;
pub(crate) use skeleton::{node_parents, rest_transform};

/// The game animation clock. glTF timestamps are stored in seconds.
pub const FRAME_HZ: f32 = 30.;

/// A resolved motion selects a clip within the GLB supplied by its layer.
#[derive(Debug, Clone, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct MotionRef {
    pub source: crate::media::StorageKey,
    pub clip: Option<String>,
}

/// Capture the binding and GLB without changing the authored reference.
pub(crate) fn capture(snapshot: &mut crate::library::Snapshot, reference: &str) -> Result<()> {
    snapshot.resolve(reference)?.motion()?;
    snapshot
        .read(reference, crate::preparation::ASSET_LIMIT)
        .with_context(|| format!("capture motion {reference}"))?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skeleton {
    pub bones: Vec<Bone>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bone {
    /// An authored label; repeated labels do not merge indexed bones or tracks.
    pub name: String,
    /// Include this joint in the animated body footprint. Read from GLB extras;
    /// renaming a joint must not change its contribution.
    #[serde(
        default = "crate::defaults::enabled",
        skip_serializing_if = "crate::defaults::is_enabled"
    )]
    pub shadow_bounds: bool,
    pub parent: Option<u16>,
    /// Static GLB nodes between this joint and its indexed parent. Kept apart
    /// from the local rest pose so animation cannot overwrite an editor's group
    /// transform. This is prepared from the model, never a cooked sidecar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_transform: Option<Matrix>,
    pub bind: Transform,
}

/// Authored transform presence, independent of its numerical defaults.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TransformChannels(pub u8);

impl TransformChannels {
    pub fn scale(self) -> bool {
        self.0 & 1 != 0
    }

    fn rotation(self) -> bool {
        self.0 & 4 != 0
    }
    fn translation(self) -> bool {
        self.0 & 8 != 0
    }

    pub fn any(self) -> bool {
        self.0 != 0
    }
}

#[symphonia_script::asset(Copy, PartialEq)]
#[serde(default)]
pub struct Transform {
    pub translation: [f32; 3],
    /// Quaternion components are x, y, z, w.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translation: [0.; 3],
            rotation: [0., 0., 0., 1.],
            scale: [1.; 3],
        }
    }
}

/// Column-major affine matrix, in the model's authored coordinate system.
pub type Matrix = [[f32; 4]; 4];

#[derive(Debug, Clone)]
pub struct Pose {
    pub local: Vec<Transform>,
    pub global: Vec<Matrix>,
}

/// Walk a forest once in parent-first order, even when node IDs are unsorted.
/// Check each starting node in file order before inspecting its ancestors.
/// The reusable path avoids recursion on deep editor hierarchies.
pub fn walk_forest(
    count: usize,
    cycle: &str,
    parent: impl Fn(usize) -> Option<usize>,
    check: impl Fn(usize) -> Result<()>,
    mut visit: impl FnMut(usize, Option<usize>),
) -> Result<()> {
    let mut state = vec![0_u8; count];
    let mut path = Vec::new();
    for start in 0..count {
        check(start)?;
        let mut cursor = Some(start);
        while let Some(node) = cursor {
            let mark = state.get_mut(node).context("invalid bone parent")?;
            if *mark == 2 {
                break;
            }
            ensure!(*mark == 0, "{cycle}");
            *mark = 1;
            path.push(node);
            cursor = parent(node);
        }
        while let Some(node) = path.pop() {
            visit(node, parent(node));
            state[node] = 2;
        }
    }
    Ok(())
}

impl Bone {
    fn local_matrix(&self, local: Matrix) -> Matrix {
        self.parent_transform.map_or(local, |m| multiply(m, local))
    }
}

impl Skeleton {
    fn walk(
        &self,
        check: impl Fn(usize) -> Result<()>,
        visit: impl FnMut(usize, Option<usize>),
    ) -> Result<()> {
        walk_forest(
            self.bones.len(),
            "cyclic bone hierarchy",
            |i| self.bones[i].parent.map(usize::from),
            check,
            visit,
        )
    }

    pub fn single(name: impl Into<String>) -> Self {
        Self::roots([name])
    }

    pub fn roots(names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let bones = names
            .into_iter()
            .map(|name| Bone {
                name: name.into(),
                parent: None,
                parent_transform: None,
                shadow_bounds: true,
                bind: Transform::default(),
            })
            .collect();
        Self { bones }
    }

    pub fn validate(&self) -> Result<()> {
        requirements!("invalid bone count" =>
            !self.bones.is_empty(), self.bones.len() <= u16::MAX as usize
        );
        self.walk(
            |index| {
                let bone = &self.bones[index];
                ensure!(!bone.name.is_empty(), "empty name for bone {index}");
                bone.bind.validate()?;
                if let Some(matrix) = bone.parent_transform {
                    requirements!("invalid parent transform for bone {index}" =>
                        matrix.iter().flatten().all(|value| value.is_finite())
                    );
                }
                Ok(())
            },
            |_, _| {},
        )
    }

    pub(crate) fn names(&self) -> impl ExactSizeIterator<Item = &String> + Clone {
        self.bones.iter().map(|bone| &bone.name)
    }

    pub fn bone(&self, name: &str) -> Option<u16> {
        self.bones
            .iter()
            .position(|bone| bone.name == name)
            .map(|i| i as u16)
    }

    pub fn bind_pose(&self) -> Result<Pose> {
        self.pose(self.bones.iter().map(|b| b.bind).collect())
    }

    pub fn sample(&self, motion: &Motion, frame: f32) -> Result<Pose> {
        motion.check_frame(frame)?;
        let mut local = self.bones.iter().map(|bone| bone.bind).collect::<Vec<_>>();
        for track in &motion.tracks {
            let bind = local
                .get_mut(usize::from(track.bone))
                .context("motion bone outside skeleton")?;
            *bind = track.sample(frame, *bind)?;
        }
        self.pose(local)
    }

    /// Attachment queries evaluate the original curves, including affine keys,
    /// without materializing a TRS pose or sampling unrelated branches.
    pub fn sample_point(
        &self,
        motion: &Motion,
        frame: f32,
        bone: u16,
        point: [f32; 3],
    ) -> Result<[f32; 3]> {
        let point = transform_point(self.sample_matrix(motion, frame, bone)?, point);
        requirements!("invalid attachment position" => point.iter().all(|v| v.is_finite()));
        Ok(point)
    }

    pub fn sample_matrix(&self, motion: &Motion, frame: f32, bone: u16) -> Result<Matrix> {
        self.sample_adjusted_matrix(&[(motion, frame)], bone, false, &|_, _, local| local)
    }

    /// Apply local joint adjustments before composing the attachment's ancestor chain.
    /// Without channel composition, each layer replaces only the bones it animates.
    pub fn sample_adjusted_matrix(
        &self,
        layers: &[(&Motion, f32)],
        bone: u16,
        compose_channels: bool,
        adjust: &impl Fn(u16, &Bone, pose::LocalPose) -> pose::LocalPose,
    ) -> Result<Matrix> {
        for &(motion, frame) in layers {
            motion.check_frame(frame)?;
        }
        // Evaluate adjustments from the requested joint upwards, then compose
        // parent first to retain the authored floating-point multiplication order.
        let mut path = Vec::new();
        let mut cursor = Some(bone);
        while let Some(index) = cursor {
            ensure!(path.len() < self.bones.len(), "cyclic attachment hierarchy");
            let bone = self
                .bones
                .get(usize::from(index))
                .context("missing attachment bone")?;
            let mut tracks = layers.iter().filter_map(|&(motion, frame)| {
                motion
                    .tracks
                    .iter()
                    .find(|track| track.bone == index)
                    .map(|track| (track, frame))
            });
            let mut local = pose::LocalPose::Trs(bone.bind);
            if compose_channels {
                for (track, frame) in tracks {
                    let bind = match local {
                        pose::LocalPose::Trs(previous) => previous,
                        pose::LocalPose::Affine(_) => bone.bind,
                    };
                    local = track.sample_pose(frame, bind)?;
                }
            } else if let Some((track, frame)) = tracks.next_back() {
                local = track.sample_pose(frame, bone.bind)?;
            }
            path.push(bone.local_matrix(adjust(index, bone, local).matrix()));
            cursor = bone.parent;
        }
        path.into_iter()
            .rev()
            .reduce(multiply)
            .context("missing attachment bone")
    }

    /// Blend local transforms, then compose the hierarchy. The combat clock
    /// supplies the transition weight; this function does not advance time.
    pub fn blend(&self, from: &Pose, to: &Pose, weight: f32) -> Result<Pose> {
        requirements!("invalid pose blend" =>
            from.local.len() == self.bones.len(),
            to.local.len() == self.bones.len(),
            weight.is_finite(),
            (0. ..=1.).contains(&weight)
        );
        self.pose(
            from.local
                .iter()
                .zip(&to.local)
                .map(|(a, b)| a.blend(*b, weight))
                .collect(),
        )
    }

    pub fn pose(&self, local: Vec<Transform>) -> Result<Pose> {
        let global = self.compose(local.iter().map(|t| t.matrix()))?;
        Ok(Pose { local, global })
    }

    fn compose(&self, local: impl ExactSizeIterator<Item = Matrix>) -> Result<Vec<Matrix>> {
        requirements!("pose bone count differs from skeleton" => local.len() == self.bones.len());
        let mut global: Vec<_> = local.collect();
        self.walk(
            |_| Ok(()),
            |i, parent| {
                let local = self.bones[i].local_matrix(global[i]);
                global[i] = parent.map_or(local, |p| multiply(global[p], local));
            },
        )?;
        Ok(global)
    }
}

impl Pose {
    pub fn point(&self, bone: u16, point: [f32; 3]) -> Result<[f32; 3]> {
        let matrix = self
            .global
            .get(usize::from(bone))
            .context("missing posed bone")?;
        Ok(transform_point(*matrix, point))
    }
}

impl Transform {
    /// Pose transitions use a shortest arc with a linear near-angle fallback.
    /// This differs from the authored spherical cubic curves inside a motion.
    pub fn blend(self, to: Self, weight: f32) -> Self {
        let rotation = if dot(self.rotation, to.rotation) < 0. {
            to.rotation.map(|v| -v)
        } else {
            to.rotation
        };
        let dot = dot(self.rotation, rotation).clamp(-1., 1.);
        let (a, b) = if 1. - dot > 0.001 {
            let angle = dot.acos();
            (
                ((1. - weight) * angle).sin() / angle.sin(),
                (weight * angle).sin() / angle.sin(),
            )
        } else {
            (1. - weight, weight)
        };
        Self {
            translation: std::array::from_fn(|i| {
                (1. - weight) * self.translation[i] + weight * to.translation[i]
            }),
            rotation: std::array::from_fn(|i| a * self.rotation[i] + b * rotation[i]),
            scale: std::array::from_fn(|i| (1. - weight) * self.scale[i] + weight * to.scale[i]),
        }
    }

    pub fn validate(&self) -> Result<()> {
        requirements!("invalid bone transform" =>
            self.translation
                .iter()
                .chain(&self.scale)
                .chain(&self.rotation)
                .all(|v| v.is_finite()),
            dot(self.rotation, self.rotation) > 0.5
        );
        Ok(())
    }

    fn represents(self, matrix: Matrix) -> bool {
        self.matrix()
            .into_iter()
            .flatten()
            .zip(matrix.into_iter().flatten())
            .all(|(value, original)| (value - original).abs() <= 0.0001 * (1. + original.abs()))
    }

    pub fn matrix(self) -> Matrix {
        // Cyclic coordinate order keeps the quaternion expansion and multiplication
        // order identical for all three scaled basis columns.
        let q = normalize(self.rotation);
        let mut matrix = [[0.; 4]; 4];
        for i in 0..3 {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            let scale = self.scale[i];
            matrix[i][i] = (1. - 2. * (q[j] * q[j] + q[k] * q[k])) * scale;
            matrix[i][j] = 2. * (q[i] * q[j] + q[k] * q[3]) * scale;
            matrix[i][k] = 2. * (q[i] * q[k] - q[j] * q[3]) * scale;
        }
        matrix[3][..3].copy_from_slice(&self.translation);
        matrix[3][3] = 1.;
        matrix
    }
}

/// Extract a normalized quaternion from the 3x3 basis; translation is ignored.
pub fn matrix_rotation(matrix: Matrix) -> Result<[f32; 4]> {
    let m = |row: usize, col: usize| matrix[col][row];
    let trace = m(0, 0) + m(1, 1) + m(2, 2);
    let mut q = [0.; 4];
    if trace > 0. {
        let scale = (1. + trace).sqrt();
        q[3] = 0.5 * scale;
        let scale = 0.5 / scale;
        q[0] = (m(2, 1) - m(1, 2)) * scale;
        q[1] = (m(0, 2) - m(2, 0)) * scale;
        q[2] = (m(1, 0) - m(0, 1)) * scale;
    } else {
        let mut i = usize::from(m(1, 1) > m(0, 0));
        if m(2, 2) > m(i, i) {
            i = 2;
        }
        let j = (i + 1) % 3;
        let k = (j + 1) % 3;
        let mut scale = ((m(i, i) - (m(j, j) + m(k, k))) + 1.).sqrt();
        q[i] = 0.5 * scale;
        if scale != 0. {
            scale = 0.5 / scale;
        }
        q[3] = (m(k, j) - m(j, k)) * scale;
        q[j] = (m(i, j) + m(j, i)) * scale;
        q[k] = (m(i, k) + m(k, i)) * scale;
    }
    let length = q.iter().map(|v| v * v).sum::<f32>();
    requirements!("invalid native matrix rotation" =>
        q.iter().all(|v| v.is_finite()), length.is_finite(), length > 0.
    );
    Ok(q.map(|v| v / length.sqrt()))
}

// The sums below are written out in `Iterator::sum` order, starting from its
// -0.0, so results are bit-identical; the generic fold was not inlined and
// dominated skeleton composition.
#[inline]
pub fn multiply(a: Matrix, b: Matrix) -> Matrix {
    std::array::from_fn(|column| {
        let b = b[column];
        std::array::from_fn(|row| {
            -0.0 + a[0][row] * b[0] + a[1][row] * b[1] + a[2][row] * b[2] + a[3][row] * b[3]
        })
    })
}

/// glTF uses Y-up. Field cameras and collision meshes use X/Y followed by height.
pub(crate) fn to_gltf([x, y, height]: [f32; 3]) -> [f32; 3] {
    [x, height, -y]
}
pub(crate) fn from_gltf([x, height, z]: [f32; 3]) -> [f32; 3] {
    [x, -z, height]
}

#[inline]
pub fn transform_point(matrix: Matrix, point: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|row| {
        matrix[3][row]
            + (-0.0
                + matrix[0][row] * point[0]
                + matrix[1][row] * point[1]
                + matrix[2][row] * point[2])
    })
}

pub fn euler_rotation(degrees: [f32; 3]) -> [f32; 4] {
    let [x, y, z] = degrees.map(|value| (value.to_radians() * 0.5).sin_cos());
    [
        x.0 * y.1 * z.1 - x.1 * y.0 * z.0,
        x.1 * y.0 * z.1 + x.0 * y.1 * z.0,
        x.1 * y.1 * z.0 - x.0 * y.0 * z.1,
        x.1 * y.1 * z.1 + x.0 * y.0 * z.0,
    ]
}

fn dot(a: [f32; 4], b: [f32; 4]) -> f32 {
    (0..4).map(|i| a[i] * b[i]).sum()
}
fn normalize(q: [f32; 4]) -> [f32; 4] {
    let length = dot(q, q).sqrt();
    q.map(|v| v / length)
}

#[cfg(test)]
mod multiply_tests {
    use super::*;

    fn reference(a: Matrix, b: Matrix) -> Matrix {
        std::array::from_fn(|column| {
            std::array::from_fn(|row| (0..4).map(|i| a[i][row] * b[column][i]).sum())
        })
    }

    #[test]
    fn written_out_products_match_the_iterator_sum_bit_for_bit() {
        let mut state = 0x9e37_79b9_u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            // Mix signs, zeros and magnitudes, including -0.0.
            match state % 7 {
                0 => 0.0,
                1 => -0.0,
                _ => f32::from_bits(state) % 1.0e6,
            }
        };
        for _ in 0..20_000 {
            let a: Matrix = std::array::from_fn(|_| std::array::from_fn(|_| next()));
            let b: Matrix = std::array::from_fn(|_| std::array::from_fn(|_| next()));
            let point = [next(), next(), next()];
            let expected = reference(a, b);
            let actual = multiply(a, b);
            for (e, x) in expected.iter().flatten().zip(actual.iter().flatten()) {
                assert!(e.to_bits() == x.to_bits() || (e.is_nan() && x.is_nan()));
            }
            let expected: [f32; 3] = std::array::from_fn(|row| {
                a[3][row] + (0..3).map(|i| a[i][row] * point[i]).sum::<f32>()
            });
            for (e, x) in expected.iter().zip(transform_point(a, point)) {
                assert!(e.to_bits() == x.to_bits() || (e.is_nan() && x.is_nan()));
            }
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod fixture {
    use super::*;
    use glam::Quat;

    /// A single joint, with optional helper nodes between it and its parent.
    pub fn clip(duration_frames: f32, nodes: impl IntoIterator<Item = NodeTrack>) -> Motion {
        let nodes = nodes.into_iter().map(Into::into).collect::<Vec<_>>();
        let mut tracks = Vec::new();
        if !nodes.is_empty() {
            tracks.push(Track { bone: 0, nodes });
        }
        Motion {
            duration_frames,
            tracks,
        }
    }

    pub fn keys<const N: usize>(
        interpolation: Interpolation,
        times: impl Into<Vec<f32>>,
        values: impl Into<Vec<[f32; N]>>,
    ) -> Channel<N> {
        Channel {
            interpolation,
            times: times.into(),
            values: values.into(),
        }
    }

    pub fn rotation(to: Quat) -> Channel<4> {
        keys(
            Interpolation::Linear,
            [0., 1.],
            [Quat::IDENTITY.to_array(), to.to_array()],
        )
    }

    pub fn cubic<const N: usize>(
        end: f32,
        start: [f32; N],
        out: [f32; N],
        finish: [f32; N],
    ) -> Channel<N> {
        keys(
            Interpolation::CubicSpline,
            [0., end],
            [[0.; N], start, out, [0.; N], finish, [0.; N]],
        )
    }
}
