//! Sparse channels and affine keys keep their native mode through a cross-fade.
use super::{Matrix, Motion, Skeleton, Track, Transform, TransformChannels};
use crate::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LocalPose {
    Trs(Transform),
    Affine(Matrix),
}

impl LocalPose {
    /// Bitwise equality, under which a pose computed from equal values gives
    /// equal results: unlike `==`, 0.0 and -0.0 differ and NaN equals itself.
    fn same_bits(&self, other: &Self) -> bool {
        fn bits<const N: usize>(a: &[f32; N], b: &[f32; N]) -> bool {
            a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
        }
        match (self, other) {
            (Self::Trs(a), Self::Trs(b)) => {
                bits(&a.translation, &b.translation)
                    && bits(&a.rotation, &b.rotation)
                    && bits(&a.scale, &b.scale)
            }
            (Self::Affine(a), Self::Affine(b)) => a.iter().zip(b).all(|(a, b)| bits(a, b)),
            _ => false,
        }
    }
}

/// Published bones retain their local poses as well as the model-space matrices
/// consumed by skinning and simulation attachments. Rendering can interpolate
/// the hierarchy without recovering authored channels from matrix inverses.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Palette {
    /// Joints hidden by the current clip. Descendants inherit this at draw time.
    pub hidden: Vec<usize>,
    pub joints: Vec<JointPose>,
    pub global: Vec<Matrix>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointPose {
    pub parent: Option<usize>,
    /// Authored local channels, even when dynamics override the skinning matrix.
    pub local: LocalPose,
    /// Simulated joints share their pinned root; terminal guides remain authored.
    pub secondary: Option<usize>,
}

impl std::ops::Deref for Palette {
    type Target = [Matrix];
    fn deref(&self) -> &Self::Target {
        &self.global
    }
}

impl Palette {
    pub fn new(skeleton: &Skeleton, local: Vec<LocalPose>) -> Result<Self> {
        (local.len() == skeleton.bones.len()).require("pose bone count differs from skeleton")?;
        let joints: Vec<_> = skeleton
            .bones
            .iter()
            .zip(local)
            .map(|(bone, local)| JointPose {
                parent: bone.parent.map(usize::from),
                secondary: None,
                local: bone.in_parent(local),
            })
            .collect();
        let mut global = vec![Matrix::default(); joints.len()];
        skeleton.walk(
            |_| Ok(()),
            |i, parent| {
                let local = joints[i].local.matrix();
                global[i] = parent.map_or(local, |p| super::multiply(global[p], local));
            },
        )?;
        Ok(Self {
            hidden: Vec::new(),
            joints,
            global,
        })
    }

    /// Compare a fresh authored pose with an unmodified palette, including
    /// static editor groups between a joint and its parent.
    pub fn matches(&self, skeleton: &Skeleton, local: &[LocalPose], hidden: &[usize]) -> bool {
        self.hidden == hidden
            && self.joints.len() == local.len()
            && self.joints.len() == skeleton.bones.len()
            && self
                .joints
                .iter()
                .zip(skeleton.bones.iter())
                .zip(local)
                .all(|((joint, bone), &value)| {
                    joint.parent == bone.parent.map(usize::from)
                        && joint.local.same_bits(&bone.in_parent(value))
                })
    }

    pub fn with_hidden(mut self, hidden: Vec<usize>) -> Self {
        self.hidden = hidden;
        self
    }

    pub fn is_hidden(&self, joint: u16) -> bool {
        if self.hidden.is_empty() {
            return false;
        }
        let mut cursor = Some(usize::from(joint));
        while let Some(index) = cursor {
            if self.hidden.contains(&index) {
                return true;
            }
            cursor = self.joints.get(index).and_then(|joint| joint.parent);
        }
        false
    }

    /// Resolve a motion directly to its drawable palette, retaining hidden joints.
    pub fn sample(skeleton: &Skeleton, motion: &Motion, frame: f32) -> Result<Self> {
        Self::from_bones(skeleton, sample(skeleton, motion, frame)?)
    }

    pub fn from_bones(
        skeleton: &Skeleton,
        bones: impl IntoIterator<Item = BonePose>,
    ) -> Result<Self> {
        let (values, hidden) = targets(bones);
        Ok(Self::new(skeleton, values)?.with_hidden(hidden))
    }

    pub fn bind(skeleton: &Skeleton) -> Result<Self> {
        Self::new(
            skeleton,
            skeleton
                .bones
                .iter()
                .map(|b| LocalPose::Trs(b.bind))
                .collect(),
        )
    }

    /// Explicit model-space bones, without a parent relationship.
    pub fn independent(global: Vec<Matrix>) -> Self {
        Self {
            hidden: Vec::new(),
            joints: global
                .iter()
                .map(|&matrix| JointPose {
                    parent: None,
                    local: LocalPose::Affine(matrix),
                    secondary: None,
                })
                .collect(),
            global,
        }
    }

    pub fn append(&mut self, next: Self) {
        let offset = self.len();
        self.hidden
            .extend(next.hidden.into_iter().map(|bone| bone + offset));
        self.joints.extend(next.joints.into_iter().map(|mut joint| {
            joint.parent = joint.parent.map(|parent| parent + offset);
            joint.secondary = joint.secondary.map(|root| root + offset);
            joint
        }));
        self.global.extend(next.global);
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BonePose {
    hidden: bool,
    value: LocalPose,
    authored: Option<TransformChannels>,
}

pub fn sample(skeleton: &Skeleton, motion: &Motion, frame: f32) -> Result<Vec<BonePose>> {
    let mut poses = skeleton
        .bones
        .iter()
        .map(|bone| sample_bone(bone.bind, None, frame))
        .collect::<Result<Vec<_>>>()?;
    for track in &motion.tracks {
        let index = usize::from(track.bone);
        // A selected effect mesh may use a subset of its motion source's rig.
        // The motion is validated against that source before being shared.
        let Some(bone) = skeleton.bones.get(index) else {
            continue;
        };
        poses[index] = sample_bone(bone.bind, Some(track), frame)?;
    }
    Ok(poses)
}

impl Track {
    /// Resolve the transform independently of the discrete visibility track.
    pub fn sample_pose(&self, frame: f32, bind: Transform) -> Result<LocalPose> {
        if self.is_affine() {
            Ok(LocalPose::Affine(self.sample_matrix(frame, bind)?))
        } else {
            Ok(LocalPose::Trs(self.sample(frame, bind)?))
        }
    }
}

/// Sample only authored channels. Callers may retain the unwritten channels
/// from their last displayed pose before starting a new cross-fade.
pub fn sample_bone(bind: Transform, track: Option<&Track>, frame: f32) -> Result<BonePose> {
    let authored = track.map(Track::channels);
    let value = match track {
        Some(track) => track.sample_pose(frame, bind)?,
        None => LocalPose::Trs(bind),
    };
    Ok(BonePose {
        value,
        authored,
        hidden: track.is_some_and(|t| t.hidden(frame)),
    })
}

impl LocalPose {
    pub fn matrix(self) -> Matrix {
        match self {
            Self::Trs(t) => t.matrix(),
            Self::Affine(m) => m,
        }
    }
    /// Rotate locally without changing translation or decomposing an affine basis.
    pub fn rotate(self, rotation: [f32; 4]) -> Self {
        match self {
            Self::Trs(mut value) => {
                value.rotation = (glam::Quat::from_array(value.rotation)
                    * glam::Quat::from_array(rotation))
                .to_array();
                Self::Trs(value)
            }
            Self::Affine(matrix) => Self::Affine(super::multiply(
                matrix,
                Transform {
                    rotation,
                    ..Transform::default()
                }
                .matrix(),
            )),
        }
    }

    /// Return the original translation before suppressing axes used for placement.
    pub fn suppress_translation(&mut self, axes: [bool; 3]) -> [f32; 3] {
        let translation: &mut [f32; 3] = match self {
            Self::Trs(transform) => &mut transform.translation,
            Self::Affine(matrix) => (&mut matrix[3][..3]).try_into().unwrap(),
        };
        let original = *translation;
        for (value, suppress) in translation.iter_mut().zip(axes) {
            if suppress {
                *value = 0.;
            }
        }
        original
    }

    /// Set axis lengths, retaining affine axis directions (including shear).
    /// A collapsed axis has no direction until a new authored pose supplies one.
    pub fn with_scale(self, scale: [f32; 3]) -> Self {
        match self {
            Self::Trs(mut value) => {
                value.scale = scale;
                Self::Trs(value)
            }
            Self::Affine(mut matrix) => {
                for (column, scale) in matrix[..3].iter_mut().zip(scale) {
                    let axis = glam::Vec3::from_slice(&column[..3]).normalize_or_zero() * scale;
                    column[..3].copy_from_slice(&axis.to_array());
                }
                Self::Affine(matrix)
            }
        }
    }

    /// TRS transforms blend smoothly; arbitrary affine bases step at the final
    /// endpoint so valid rotations and shear never pass through a singular mix.
    pub fn mix(self, to: Self, weight: f32) -> Self {
        if weight <= 0. {
            return self;
        }
        if weight >= 1. {
            return to;
        }
        match (self, to) {
            (Self::Trs(from), Self::Trs(to)) => Self::Trs(from.blend(to, weight)),
            _ => self,
        }
    }
}

/// Extract display channels and their visibility in one joint-order pass.
pub fn targets(local: impl IntoIterator<Item = BonePose>) -> (Vec<LocalPose>, Vec<usize>) {
    let mut hidden = Vec::new();
    let values = local
        .into_iter()
        .enumerate()
        .map(|(index, bone)| {
            if bone.hidden {
                hidden.push(index);
            }
            bone.value
        })
        .collect();
    (values, hidden)
}

impl BonePose {
    pub fn blended(self, value: LocalPose) -> Self {
        Self {
            hidden: self.hidden,
            ..Self::complete(value)
        }
    }

    pub fn complete(value: LocalPose) -> Self {
        Self {
            value,
            hidden: false,
            authored: Some(TransformChannels(1 | 4 | 8)),
        }
    }

    pub fn has_track(self) -> bool {
        self.authored.is_some()
    }

    pub fn with_value(self, value: LocalPose) -> Self {
        Self { value, ..self }
    }

    pub fn value(self) -> LocalPose {
        self.value
    }

    pub fn retain_unwritten(&mut self, previous: Self) {
        let Some(authored) = self.authored else {
            self.value = previous.value;
            return;
        };
        match (&mut self.value, previous.value) {
            (LocalPose::Trs(value), LocalPose::Trs(from)) => {
                if !authored.scale() {
                    value.scale = from.scale;
                }
                if !authored.translation() {
                    value.translation = from.translation;
                }
                if !authored.rotation() {
                    value.rotation = from.rotation;
                }
            }
            (LocalPose::Trs(value), LocalPose::Affine(mut from)) => {
                if !authored.scale() && !authored.rotation() {
                    if authored.translation() {
                        from[3][..3].copy_from_slice(&value.translation);
                    }
                    self.value = LocalPose::Affine(from);
                } else if !authored.translation() {
                    // Explicit basis channels select TRS without decomposing shear;
                    // translation is independent and can still be retained exactly.
                    value.translation.copy_from_slice(&from[3][..3]);
                }
            }
            // Authored affine keys supply the complete matrix.
            _ => {}
        }
    }

    pub fn mix(self, mut to: Self, weight: f32) -> Self {
        to.value = self.value.mix(to.value, weight);
        to.retain_unwritten(self);
        to
    }

    pub fn matrix(&self) -> Matrix {
        self.value.matrix()
    }
    pub fn translation(&self) -> [f32; 3] {
        match self.value {
            LocalPose::Trs(t) => t.translation,
            LocalPose::Affine(matrix) => matrix[3][..3].try_into().unwrap(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{
        Interpolation::{Linear, Step},
        NodeTrack,
        fixture::{clip, keys},
        transform_point,
    };
    fn hierarchy() -> Skeleton {
        let mut skeleton = Skeleton::roots(["root", "child"]);
        skeleton.bones_mut()[1].parent = Some(0);
        skeleton
    }

    #[test]
    fn appending_palettes_rebases_parents_and_cloth_pins() -> Result<()> {
        let mut skeleton = hierarchy();
        skeleton.bones_mut()[1].name = "root".into();
        let mut palette = Palette::bind(&skeleton)?;
        palette.joints[1].secondary = Some(0);
        palette.global[1][3][0] = 4.;
        palette.append(palette.clone());
        assert_eq!(palette.joints[3].parent, Some(2));
        assert_eq!(palette.joints[3].secondary, Some(2));
        assert_eq!(palette.global[3], palette.global[1]);
        Ok(())
    }

    fn rotation_pose(step: bool, degrees: f32) -> BonePose {
        let mode = if step { Step } else { Linear };
        let turn = glam::Quat::from_rotation_z(degrees.to_radians()).to_array();
        let mut node = NodeTrack::default();
        node.rotation = Some(keys(mode, [0., 1. / 30.], [turn; 2]));
        sample(&Skeleton::single("root"), &clip(1., [node]), 0.).unwrap()[0]
    }

    #[test]
    fn fractional_pose_blends_before_composing_scaled_parents() -> Result<()> {
        let mut skeleton = hierarchy();
        skeleton.bones_mut()[0].bind.scale = [2.; 3];
        skeleton.bones_mut()[1].bind.translation = [3., 0., 0.];
        let movement = keys(Linear, [0., 2. / 30.], [[0.; 3], [8., 0., 0.]]);
        let motion = clip(
            2.,
            [NodeTrack {
                translation: Some(movement),
                ..Default::default()
            }],
        );
        let pose = Palette::sample(&skeleton, &motion, 0.25)?;
        let point = |pose: &Palette| transform_point(pose[1], [1., 0., 0.]);
        assert_eq!(point(&pose), [9., 0., 0.]);
        let local = skeleton
            .bones
            .iter()
            .zip(pose.joints)
            .map(|(bone, joint)| LocalPose::Trs(bone.bind).mix(joint.local, 0.5))
            .collect();
        assert_eq!(point(&Palette::new(&skeleton, local)?), [8.5, 0., 0.]);
        Ok(())
    }

    #[test]
    fn rotation_cross_fades_are_independent_of_curve_encoding() {
        for from_step in [false, true] {
            for to_step in [false, true] {
                for (start, end, middle) in [(30., 150., 90.), (170., -170., 180.)] {
                    let from = rotation_pose(from_step, start);
                    let to = rotation_pose(to_step, end);
                    for (weight, degrees) in [(0., start), (0.5, middle), (1., end)] {
                        let point = transform_point(from.mix(to, weight).matrix(), [1., 0., 0.]);
                        let (sin, cos) = degrees.to_radians().sin_cos();
                        assert!(
                            point
                                .into_iter()
                                .zip([cos, sin, 0.])
                                .all(|(a, b)| (a - b).abs() < 0.00001)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn affine_root_suppression_and_stepped_transitions_preserve_the_basis() {
        let matrix = [
            [1., 0., 0., 0.],
            [0.5, 1., 0., 0.],
            [0., 0., 1., 0.],
            [10., 20., 30., 1.],
        ];
        let mut affine = BonePose {
            hidden: false,
            value: LocalPose::Affine(matrix),
            authored: Some(TransformChannels::default()),
        };
        crate::observe!(
            affine.translation() => [10., 20., 30.],
            affine.value.suppress_translation([false, true, false]) => [10., 20., 30.],
            affine.translation() => [10., 0., 30.],
            &affine.matrix()[..3] => &matrix[..3],
        );
        let from = rotation_pose(false, 0.);
        assert_eq!(from.mix(affine, 0.).matrix(), from.matrix());
        let mixed = from.mix(affine, 0.5);
        assert_eq!(mixed.matrix(), from.matrix());
        assert_eq!(from.mix(affine, 1.).matrix(), affine.matrix());

        let mut rotated = rotation_pose(false, 45.);
        rotated.retain_unwritten(affine);
        assert_eq!(rotated.translation(), affine.translation());
        assert!(matches!(rotated.value(), LocalPose::Trs(_)));
        let mut untracked = sample_bone(Transform::default(), None, 0.).unwrap();
        untracked.retain_unwritten(affine);
        assert_eq!(untracked.matrix(), affine.matrix());
    }

    #[test]
    fn affine_half_turn_transition_never_collapses_the_model() {
        let from = rotation_pose(false, 0.);
        let to = BonePose {
            hidden: false,
            value: LocalPose::Affine([
                [-1., 0., 0., 0.],
                [0., -1., 0., 0.],
                [0., 0., 1., 0.],
                [0., 0., 0., 1.],
            ]),
            authored: Some(TransformChannels::default()),
        };
        for weight in [0., 0.25, 0.5, 0.75, 1.] {
            let matrix = from.mix(to, weight).matrix();
            assert_eq!(
                matrix,
                if weight < 1. {
                    from.matrix()
                } else {
                    to.matrix()
                }
            );
            assert!(glam::Mat4::from_cols_array_2d(&matrix).determinant().abs() > 0.99);
        }
    }
}
