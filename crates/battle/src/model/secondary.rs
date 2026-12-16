use crate::Actor;
use anyhow::{Result, ensure};
use glam::{Mat4, Quat, Vec3};
use resonance_content::{
    animation::{Matrix, pose::Palette},
    secondary_motion::{Chain, Environment, SegmentRotation, Simulation, UpAxis},
};

/// Fighter and equipment channels turn on each joint's local axes. Animated
/// effect models transport their orientation through successive directions.
#[derive(Debug, Clone, Copy)]
pub(super) enum Rotation {
    Fighter(Quat),
    Equipment,
    Transported(Quat),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Placement {
    pub world: Matrix,
    pub rotation: Rotation,
    pub acceleration: Vec3,
}

impl Placement {
    pub fn actor(actor: &Actor) -> Self {
        Self {
            world: super::world(actor),
            rotation: Rotation::Fighter(
                Quat::from_rotation_y(actor.heading.to_radians())
                    * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            ),
            acceleration: Vec3::from_array(actor.secondary_wind.force),
        }
    }
}

type Attraction<'a> = dyn Fn(usize, &Chain) -> f32 + 'a;

pub(super) fn apply(
    chains: &[Chain],
    simulations: &mut [Simulation],
    pose: &mut Palette,
    placement: Placement,
    advance: bool,
    body_attraction: Option<&Attraction<'_>>,
) -> Result<()> {
    if simulations.is_empty() {
        return Ok(());
    }
    let world = Mat4::from_cols_array_2d(&placement.world);
    ensure!(world.is_finite(), "invalid secondary model placement");
    let Some(inverse) = (world.determinant() != 0.)
        .then(|| world.inverse())
        .filter(|inverse| inverse.is_finite())
    else {
        // A size animation may collapse the model. Keep its authored pose and
        // restart dynamics at the new placement when it becomes visible again.
        simulations.fill_with(Simulation::default);
        return Ok(());
    };
    let authored: Vec<_> = pose
        .iter()
        .map(|matrix| world * Mat4::from_cols_array_2d(matrix))
        .collect();
    for (index, (chain, simulation)) in chains.iter().zip(simulations).enumerate() {
        let targets: Vec<_> = chain
            .joints
            .iter()
            .map(|joint| authored[usize::from(joint.node)].w_axis.truncate())
            .collect();
        let plane = chain.collision_plane.as_ref().map(|plane| {
            let matrix = authored[usize::from(plane.anchor)];
            let normal = Vec3::from_array(plane.normal);
            let tangent = normal.any_orthonormal_vector();
            let normal = matrix
                .transform_vector3(tangent)
                .cross(matrix.transform_vector3(normal.cross(tangent)))
                .normalize_or_zero();
            (normal, plane.offset, plane.strength)
        });
        simulation.advance(
            chain,
            &targets,
            plane,
            body_attraction.map_or(chain.attraction, |gain| gain(index, chain)),
            u32::from(advance),
            Environment {
                // Tassels fall along world Z. The battle floor stays on Y.
                up: if matches!(placement.rotation, Rotation::Equipment) {
                    UpAxis::Z
                } else {
                    UpAxis::Y
                },
                acceleration: placement.acceleration,
                floor: Some((UpAxis::Y, 5.)),
                relaxed_constraints: !matches!(placement.rotation, Rotation::Transported(_)),
            },
        );
        deform(
            chain,
            &authored,
            simulation.deformation(),
            pose,
            placement,
            inverse,
        )?;
    }
    Ok(())
}

fn deform(
    chain: &resonance_content::secondary_motion::Chain,
    authored: &[Mat4],
    (positions, rotations): (&[Vec3], &mut [SegmentRotation]),
    pose: &mut Palette,
    placement: Placement,
    inverse: Mat4,
) -> Result<()> {
    for (index, joint) in chain.joints.iter().enumerate().take(chain.joints.len() - 1) {
        let bone = usize::from(joint.node);
        let matrix = authored[bone];
        ensure!(
            matrix.is_finite(),
            "secondary bone {bone} has an invalid transform"
        );
        let mut driven = matrix;
        if !chain.preserve_rotation {
            let target = authored[usize::from(chain.joints[index + 1].node)]
                .w_axis
                .truncate()
                - matrix.w_axis.truncate();
            let simulated = positions[index + 1] - positions[index];
            let frame = match placement.rotation {
                Rotation::Fighter(frame) | Rotation::Transported(frame) => frame,
                Rotation::Equipment => Quat::IDENTITY,
            };
            let from_world = frame.inverse();
            let (from, to) = (from_world * target, from_world * simulated);
            if matches!(placement.rotation, Rotation::Transported(_)) {
                let correction = rotations[index].update(chain, from, to);
                driven = Mat4::from_quat(frame * correction * from_world) * driven;
            } else {
                driven *= Mat4::from_quat(joint_rotation(chain.rotation_locks, from, to));
            }
        }
        driven.w_axis = positions[index].extend(1.);
        // Dynamics overwrite driven joints only. Terminal guides keep the
        // composed target matrix; other children keep their ordinary pose.
        pose.global[bone] = (inverse * driven).to_cols_array_2d();
        pose.joints[bone].secondary = Some(usize::from(chain.joints[0].node));
    }
    Ok(())
}

/// Each enabled channel follows the difference between the authored and simulated angles.
fn joint_rotation(locks: [bool; 2], from: Vec3, to: Vec3) -> Quat {
    if from.length_squared() < 1e-12 || to.length_squared() < 1e-12 {
        return Quat::IDENTITY;
    }
    let elevation = |v: Vec3| v.y.atan2(v.x.hypot(v.z));
    let azimuth = |v: Vec3| v.x.atan2(v.z);
    let pitch = if locks[0] {
        0.
    } else {
        elevation(to) - elevation(from)
    };
    let yaw = if locks[1] {
        0.
    } else {
        azimuth(to) - azimuth(from)
    };
    Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fighter_chain_rotation_follows_each_unlocked_direction_channel() {
        let from = Vec3::Z;
        let to = Vec3::new(1., std::f32::consts::SQRT_2, 1.);
        let pitch = Quat::from_rotation_x(std::f32::consts::FRAC_PI_4);
        let yaw = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
        for (locks, expected) in [
            ([false, false], yaw * pitch),
            ([false, true], pitch),
            ([true, false], yaw),
            ([true, true], Quat::IDENTITY),
        ] {
            assert!(joint_rotation(locks, from, to).abs_diff_eq(expected, 1e-6));
        }
    }

    #[test]
    fn equipped_spring_uses_world_z_gravity_and_rotates_on_the_authored_joint_axes() -> Result<()> {
        use resonance_content::secondary_motion::Joint;
        let chain = Chain {
            joints: [0, 1]
                .map(|node| Joint {
                    node,
                    gravity: 1.,
                    damping: 0.,
                })
                .to_vec(),
            attraction: 0.03,
            preserve_rotation: false,
            rotation_locks: [false; 2],
            collision_plane: None,
        };
        let root = Vec3::new(0., 60., -30.);
        let authored = Mat4::from_rotation_translation(Quat::from_rotation_x(0.7), root);
        let guide = Mat4::from_translation(root + Vec3::X * 10.);
        let mut pose =
            Palette::independent(vec![authored.to_cols_array_2d(), guide.to_cols_array_2d()]);
        let mut simulation = [Simulation::default()];
        apply(
            &[chain],
            &mut simulation,
            &mut pose,
            Placement {
                world: Mat4::IDENTITY.to_cols_array_2d(),
                rotation: Rotation::Equipment,
                acceleration: Vec3::ZERO,
            },
            true,
            None,
        )?;
        let positions = simulation[0].positions();
        let delta = positions[1] - positions[0];
        assert!(delta.z < -0.9 && delta.y.abs() < 1e-5);
        let yaw = delta.x.atan2(delta.z) - std::f32::consts::FRAC_PI_2;
        let mut expected = authored * Mat4::from_rotation_y(yaw);
        expected.w_axis = positions[0].extend(1.);
        assert!(Mat4::from_cols_array_2d(&pose[0]).abs_diff_eq(expected, 1e-5));
        assert_eq!(pose[1], guide.to_cols_array_2d());
        Ok(())
    }

    #[test]
    fn secondary_targets_keep_the_composed_pose_and_authored_attraction() -> Result<()> {
        use resonance_content::secondary_motion::Joint;
        let chain = Chain {
            joints: (0..3)
                .map(|node| Joint {
                    node,
                    gravity: 0.,
                    damping: 0.,
                })
                .collect(),
            attraction: 0.03,
            preserve_rotation: true,
            rotation_locks: [false; 2],
            collision_plane: None,
        };
        let placement = Placement {
            world: Mat4::IDENTITY.to_cols_array_2d(),
            rotation: Rotation::Fighter(Quat::IDENTITY),
            acceleration: Vec3::ZERO,
        };
        let mut simulations = vec![Simulation::default()];
        let mut expected = Simulation::default();
        for (offset, gain) in [(Vec3::ZERO, 0.03), (Vec3::X * 3., 0.2), (Vec3::Y * 2., 0.2)] {
            let targets: Vec<_> = (0..3)
                .map(|i| Vec3::new(10., 20. + i as f32 * 8., 5.) + offset)
                .collect();
            let mut bones = Palette::independent(
                targets
                    .iter()
                    .map(|&position| Mat4::from_translation(position).to_cols_array_2d())
                    .collect(),
            );
            let guide = bones[2];
            expected.advance(
                &chain,
                &targets,
                None,
                gain,
                1,
                Environment {
                    up: UpAxis::Y,
                    acceleration: Vec3::ZERO,
                    floor: Some((UpAxis::Y, 5.)),
                    relaxed_constraints: true,
                },
            );
            apply(
                std::slice::from_ref(&chain),
                &mut simulations,
                &mut bones,
                placement,
                true,
                Some(&|_, _| gain),
            )?;
            assert_eq!(simulations[0].positions(), expected.positions());
            assert_eq!(bones[0][3][..3], expected.positions()[0].to_array());
            assert_eq!(bones[2], guide);
            assert!(bones.iter().flatten().flatten().all(|v| v.is_finite()));
        }
        Ok(())
    }

    #[test]
    fn deformed_joints_follow_simulation_without_moving_guides_or_unrelated_bones() -> Result<()> {
        use resonance_content::secondary_motion::Joint;
        let mut actor = crate::tests::actor(crate::Side::Party);
        actor.position = [12., 5., -3.];
        actor.heading = 30.;
        actor.body.scale = 2.;
        let placement = Placement::actor(&actor);
        let world = Mat4::from_cols_array_2d(&placement.world);
        for scale in [Vec3::new(2., 3., 4.), Vec3::new(0., 3., 4.)] {
            let local: Vec<_> = (0..4)
                .map(|index| {
                    let mut bone = Mat4::from_scale(scale);
                    bone.y_axis.x = 0.75;
                    bone.w_axis = (Vec3::Y * index as f32 * 8.).extend(1.);
                    bone
                })
                .collect();
            let authored: Vec<_> = local.iter().map(|matrix| world * matrix).collect();
            let positions = [
                authored[0].w_axis.truncate(),
                authored[1].w_axis.truncate() + Vec3::X * 2.,
                authored[2].w_axis.truncate() + Vec3::Y * 3.,
            ];
            for preserve_rotation in [false, true] {
                let chain = Chain {
                    joints: (0..3)
                        .map(|node| Joint {
                            node,
                            gravity: 0.,
                            damping: 0.,
                        })
                        .collect(),
                    attraction: 0.,
                    preserve_rotation,
                    rotation_locks: [false; 2],
                    collision_plane: None,
                };
                let mut bones =
                    Palette::independent(local.iter().map(Mat4::to_cols_array_2d).collect());
                deform(
                    &chain,
                    &authored,
                    (&positions, &mut [SegmentRotation::default(); 3]),
                    &mut bones,
                    Placement {
                        rotation: Rotation::Transported(Quat::from_rotation_y(0.5)),
                        ..placement
                    },
                    world.inverse(),
                )?;
                for (index, bone) in bones[..2].iter().enumerate() {
                    let driven = world * Mat4::from_cols_array_2d(bone);
                    assert!(driven.is_finite());
                    let basis = glam::Mat3::from_mat4(driven);
                    let original = glam::Mat3::from_mat4(authored[index]);
                    assert!(
                        (basis.transpose() * basis)
                            .abs_diff_eq(original.transpose() * original, 0.001)
                    );
                    assert!(
                        driven
                            .w_axis
                            .truncate()
                            .abs_diff_eq(positions[index], 0.001)
                    );
                    if preserve_rotation {
                        assert!(driven.x_axis.abs_diff_eq(authored[index].x_axis, 0.001));
                        assert!(driven.y_axis.abs_diff_eq(authored[index].y_axis, 0.001));
                    }
                }
                assert_eq!(bones[2], local[2].to_cols_array_2d());
                assert_eq!(bones[3], local[3].to_cols_array_2d());
            }
        }
        Ok(())
    }
}
