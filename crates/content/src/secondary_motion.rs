//! Cooked bone chains for hair and cloth, ready for the shared native solver.
mod simulation;
pub use simulation::{Environment, Forces, Simulation, UpAxis};

use anyhow::Result;
use glam::{Quat, Vec3};

mod document;
pub use document::Definition;

const POSE_ATTRACTION: f32 = 0.2;

/// Editing and simulation use the same chain. Only the joint identifiers change
/// when the selected GLB skeleton is bound.
#[symphonia_script::asset(
    strict,
    sparse(attraction, preserve_rotation, rotation_locks),
    omit_none,
    PartialEq,
    symphonia_script::TryMap
)]
#[serde(bound(deserialize = "Node: serde::Deserialize<'de>"))]
pub struct Chain<Node = u16> {
    pub name: String,
    /// Keep a rig's animation bindings without simulating this chain.
    #[initial(true)]
    pub enabled: bool,
    /// Ordered skeleton joints, including the terminal guide joint.
    pub joints: Vec<Joint<Node>>,
    pub attraction: f32,
    #[initial(POSE_ATTRACTION)]
    pub pose_attraction: f32,
    pub preserve_rotation: bool,
    pub rotation_locks: [bool; 2],
    pub collision_plane: Option<CollisionPlane<Node>>,
}

#[symphonia_script::asset(strict, PartialEq, symphonia_script::TryMap)]
pub struct Joint<Node = u16> {
    pub node: Node,
    pub gravity: f32,
    /// Signed velocity feedback; negative values reverse the previous displacement.
    pub damping: f32,
}

#[symphonia_script::asset(sparse(offset), strict, PartialEq, symphonia_script::TryMap)]
pub struct CollisionPlane<Node = u16> {
    /// Rotation comes from this animated bone; the chain root supplies position.
    pub anchor: Node,
    pub normal: [f32; 3],
    pub offset: f32,
    #[initial(1.)]
    pub strength: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SegmentRotation(Quat);

impl SegmentRotation {
    pub fn orientation(self) -> Quat {
        self.0
    }

    pub fn update(&mut self, chain: &Chain, authored: Vec3, simulated: Vec3) -> Quat {
        self.0 = chain.rotation(self.0, authored, simulated);
        self.0
    }
}

/// Shortest rotation between unit directions, including an exactly reversed segment.
fn swing(from: Vec3, to: Vec3) -> (Quat, f32) {
    let cross = from.cross(to);
    let dot = from.dot(to);
    if let Some(axis) = cross.try_normalize() {
        let angle = cross.length().atan2(dot);
        (Quat::from_axis_angle(axis, angle), angle)
    } else if dot < 0. {
        let angle = std::f32::consts::PI;
        (
            Quat::from_axis_angle(from.any_orthonormal_vector(), angle),
            angle,
        )
    } else {
        (Quat::IDENTITY, 0.)
    }
}

impl Chain {
    pub fn uniform(nodes: impl IntoIterator<Item = u16>, gravity: f32, damping: f32) -> Self {
        Self {
            name: String::new(),
            enabled: true,
            joints: nodes
                .into_iter()
                .map(|node| Joint {
                    node,
                    gravity,
                    damping,
                })
                .collect(),
            attraction: 0.,
            pose_attraction: POSE_ATTRACTION,
            preserve_rotation: false,
            rotation_locks: [false; 2],
            collision_plane: None,
        }
    }

    /// Rigid correction between segment directions in actor coordinates. Taking
    /// the rotation directly avoids the azimuth jump at an Euler pitch pole.
    fn rotation(&self, previous: Quat, authored: Vec3, simulated: Vec3) -> Quat {
        if self.preserve_rotation {
            return Quat::IDENTITY;
        }
        let (Some(from), Some(to)) = (authored.try_normalize(), simulated.try_normalize()) else {
            return previous;
        };
        let axis = match self.rotation_locks {
            [false, false] => {
                // Transport the previous basis by the segment's actual change.
                // Choosing a fresh shortest arc from the rest pose loses twist
                // whenever the segment crosses its antipode.
                let direction = previous * from;
                if direction.abs_diff_eq(to, 1e-6) {
                    return previous;
                }
                let (direct, _) = swing(from, to);
                if previous == Quat::IDENTITY {
                    return direct;
                }
                let (step, travel) = swing(direction, to);
                let transported = (step * previous).normalize();
                // Recover the authored twist as the segment moves away from
                // reversal. A closed loop can otherwise leave a permanent roll.
                let recovery = travel * (1. + from.dot(to)).max(0.);
                return transported.rotate_towards(direct, recovery).normalize();
            }
            [false, true] => Vec3::X,
            [true, false] => Vec3::Y,
            [true, true] => return Quat::IDENTITY,
        };
        let from = from - axis * from.dot(axis);
        let to = to - axis * to.dot(axis);
        if from.length_squared() < 1e-12 || to.length_squared() < 1e-12 {
            return previous;
        }
        Quat::from_axis_angle(axis, axis.dot(from.cross(to)).atan2(from.dot(to)))
    }

    pub fn validate(&self, bone_count: usize) -> Result<()> {
        requirements! {
            "invalid secondary chain length" => (2..=128).contains(&self.joints.len());
            "invalid pose attraction" => (0. ..=1.).contains(&self.pose_attraction);
            "invalid chain attraction" =>
                self.attraction.is_finite(), (0. ..=1.).contains(&self.attraction);
        }
        let mut seen = std::collections::BTreeSet::new();
        for joint in &self.joints {
            requirements! {
                "invalid secondary chain joint" =>
                    usize::from(joint.node) < bone_count, seen.insert(joint.node);
                "invalid secondary chain dynamics" =>
                    joint.gravity.is_finite(), joint.gravity.abs() <= 100.,
                    joint.damping.is_finite(),
                    (-2. ..=2.).contains(&joint.damping);
            }
        }
        if let Some(plane) = &self.collision_plane {
            requirements! {
                "invalid chain collision plane" =>
                    usize::from(plane.anchor) < bone_count,
                    plane.normal.iter().all(|v| v.is_finite()),
                    (plane.normal.iter().map(|v| v * v).sum::<f32>() - 1.).abs() < 0.001;
                "invalid chain collision response" =>
                    plane.offset.is_finite(), plane.offset.abs() <= 100.,
                    plane.strength.is_finite(),
                    (0. ..=1.).contains(&plane.strength);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_rotation_crosses_the_pitch_pole_without_flipping_and_respects_locks() {
        let mut chain = Chain::uniform([], 0., 0.);
        // Lloyd's cape crosses actor-local -Y: less than seven degrees of
        // segment motion used to produce a 176-degree rotation of the cloth.
        let directions = [
            Vec3::new(0.0452571, -9.982_372, -0.0526428),
            Vec3::new(-0.7683182, -9.786_379, 0.7983093),
        ];
        let rotations = directions.map(|to| chain.rotation(Quat::IDENTITY, Vec3::Z, to));
        assert!(rotations[0].angle_between(rotations[1]) < 0.2);
        for direction in directions.into_iter().chain([Vec3::Z, -Vec3::Z]) {
            assert!(
                (chain.rotation(Quat::IDENTITY, Vec3::Z, direction) * Vec3::Z)
                    .abs_diff_eq(direction.normalize(), 1e-5)
            );
        }
        for (from, to) in [(Vec3::ZERO, Vec3::Z), (Vec3::Z, Vec3::ZERO)] {
            assert_eq!(chain.rotation(Quat::IDENTITY, from, to), Quat::IDENTITY);
        }
        let mut previous = Quat::IDENTITY;
        for x in [-0.02, -0.01, 0., 0.01, 0.02] {
            let direction = Vec3::new(x, 0.01, -1.).normalize();
            let rotation = chain.rotation(previous, Vec3::Z, direction);
            assert!((rotation * Vec3::Z).abs_diff_eq(direction, 1e-5));
            if x > -0.02 {
                assert!(rotation.angle_between(previous) < 0.011);
            }
            previous = rotation;
        }
        for to in [Vec3::X, Vec3::Y, Vec3::Z] {
            previous = chain.rotation(previous, Vec3::Z, to);
        }
        assert!(previous.angle_between(Quat::IDENTITY) < 1e-4);
        for (locks, axis) in [([false, true], Vec3::X), ([true, false], Vec3::Y)] {
            chain.rotation_locks = locks;
            let expected = Quat::from_axis_angle(axis, 0.7);
            let rotation = chain.rotation(Quat::IDENTITY, Vec3::Z, expected * Vec3::Z + axis * 0.4);
            assert!(rotation.abs_diff_eq(expected, 1e-5));
            assert!((rotation * axis).abs_diff_eq(axis, 1e-5));
        }
        for preserve in [false, true] {
            chain.rotation_locks = [!preserve; 2];
            chain.preserve_rotation = preserve;
            assert_eq!(
                chain.rotation(Quat::IDENTITY, Vec3::Z, Vec3::X),
                Quat::IDENTITY
            );
        }
    }
}
