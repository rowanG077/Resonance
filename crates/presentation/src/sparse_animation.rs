//! Shared authored curves: loaded once, evaluated at the requested clip time.
pub(crate) mod affine;
use anyhow::{Context as ContextExt, Result};
use bevy::prelude::*;
use resonance_content::Required;
use resonance_content::animation::{FRAME_HZ, Motion, Transform as PoseTransform};

use crate::model_asset::Instance;

/// Retain local animation endpoints once per source revision.
pub(super) struct Clip<K> {
    pub model: Instance,
    pub key: Option<K>,
    pairs: Vec<affine::PosePair>,
}

impl<K: PartialEq> Clip<K> {
    pub fn sample<'a>(
        &mut self,
        key: K,
        endpoints: impl FnOnce() -> [(&'a Motion, f32); 2],
    ) -> Result<bool> {
        if self.key.as_ref() == Some(&key) {
            return Ok(false);
        }
        let [from, to] = endpoints();
        [from.1, to.1]
            .into_iter()
            .all(|t| t.is_finite() && t >= 0.)
            .require("invalid animation endpoint time")?;
        self.key = None;
        self.pairs.clear();
        self.pairs.extend(
            self.model
                .bones()
                .map(|(_, rest)| affine::PosePair::new(rest.into(), rest.into())),
        );
        let same = std::ptr::eq(from.0, to.0) && from.1 == to.1;
        self.model
            .sample_tracks(from.0, from.1 * FRAME_HZ, |i, pose| {
                self.pairs[i].from = pose;
                if same {
                    self.pairs[i].to = pose;
                }
            })?;
        if !same {
            self.model
                .sample_tracks(to.0, to.1 * FRAME_HZ, |i, pose| self.pairs[i].to = pose)?;
            for pair in &mut self.pairs {
                *pair = affine::PosePair::new(pair.from, pair.to);
            }
        }
        self.key = Some(key);
        Ok(true)
    }

    pub fn iter(&self) -> impl Iterator<Item = (affine::Joint, &affine::PosePair)> {
        self.model
            .channels()
            .iter()
            .map(|&i| self.model.node(i))
            .zip(&self.pairs)
    }

    pub fn apply(&self, alpha: f32, rig: &mut affine::Locals) {
        for (entity, pair) in self.iter() {
            *rig.cell(entity) = affine::Cell::new(pair.sample(alpha));
        }
    }
}

impl Instance {
    #[cfg(test)]
    pub(crate) fn spawn(
        world: &mut World,
        parent: Entity,
        skeleton: &resonance_content::animation::Skeleton,
        extras: Option<&serde_json::Value>,
    ) -> Self {
        use affine::PoseFixture;
        let mut data =
            crate::model_asset::Data::fixture(std::iter::repeat_n(0, skeleton.bones.len()));
        for (i, (node, bone)) in data.nodes.iter_mut().zip(skeleton.bones.iter()).enumerate() {
            node.parent = bone.parent.map(usize::from);
            node.name = Some(Name::new(bone.name.clone()));
            node.camera_facing = extras
                .is_some_and(|doc| doc["nodes"][i]["extras"]["resonance_camera_facing"] == true);
            node.transform = Transform {
                translation: Vec3::from_array(bone.bind.translation),
                rotation: Quat::from_array(bone.bind.rotation),
                scale: Vec3::from_array(bone.bind.scale),
            };
            data.bones.push(i);
        }
        data.order
            .sort_by_key(|&i| std::iter::successors(Some(i), |&n| data.nodes[n].parent).count());
        world.mount(parent, data)
    }

    #[cfg(test)]
    pub(crate) fn fixture<const N: usize>(root: Entity, rest: [Transform; N]) -> Self {
        let mut data = crate::model_asset::Data::fixture([0; N]);
        data.bones.extend(0..N);
        for (node, transform) in data.nodes.iter_mut().zip(rest) {
            node.transform = transform;
        }
        data.instance(root)
    }

    pub fn clip<K>(&self) -> Clip<K> {
        Clip {
            model: self.clone(),
            key: None,
            pairs: Vec::new(),
        }
    }

    /// Start with the rest pose, then write each indexed track exactly once.
    pub fn sample_poses(
        &self,
        animation: Option<(&Motion, f32)>,
        poses: &mut Vec<affine::Pose>,
    ) -> Result<()> {
        poses.clear();
        poses.extend(self.bones().map(|(_, rest)| affine::Pose::from(rest)));
        if let Some((motion, frame)) = animation {
            self.sample_tracks(motion, frame, |i, pose| poses[i] = pose)?;
        }
        Ok(())
    }

    fn sample_tracks(
        &self,
        motion: &Motion,
        frame: f32,
        mut write: impl FnMut(usize, affine::Pose),
    ) -> Result<()> {
        (frame.is_finite() && frame >= 0.).require("invalid animation sample time")?;
        for track in &motion.tracks {
            let index = usize::from(track.bone);
            let &node = self
                .channels()
                .get(index)
                .context("animation bone outside bound model")?;
            let rest = self.data.nodes[node].transform;
            write(
                index,
                sample_track(track, frame.min(motion.duration_frames), rest)?,
            );
        }
        Ok(())
    }
}

pub(super) fn sample_track(
    track: &resonance_content::animation::Track,
    frame: f32,
    rest: Transform,
) -> Result<affine::Pose> {
    let bind = PoseTransform {
        translation: rest.translation.to_array(),
        rotation: rest.rotation.to_array(),
        scale: rest.scale.to_array(),
    };
    Ok(track.sample_pose(frame, bind)?.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sparse_animation::affine::PoseFixture, test_support::TestApp};

    #[test]
    fn joint_twist_uses_the_bind_axes_without_moving_its_origin() {
        let rest = Transform::from_xyz(4., 5., 6.)
            .with_rotation(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2));
        for local in [
            affine::Pose::Trs(rest),
            affine::Pose::Affine(rest.compute_affine()),
        ] {
            let mut row = affine::Cell::new(local);
            row.rotate_local(Quat::from_rotation_x(0.5));
            let pose = row.pose.global();
            assert!(pose.translation().abs_diff_eq(rest.translation, 0.00001));
            assert!(
                pose.affine()
                    .transform_vector3(Vec3::X)
                    .abs_diff_eq(Vec3::Z, 0.00001)
            );
        }
    }

    #[test]
    fn sparse_playback_evaluates_fractional_curves_and_restores_omitted_channels() {
        use resonance_content::animation::{Interpolation, NodeTrack, Track, keys};
        let motion = Motion {
            duration_frames: 2.0,
            tracks: vec![Track::single(
                0,
                NodeTrack {
                    translation: Some(keys(
                        Interpolation::CubicSpline,
                        [0.0, 0.066_666_67],
                        [
                            [0.0, 0.0, 0.0],
                            [0.0, 0.0, 0.0],
                            [0.0, 180.0, 0.0],
                            [-0.0, -0.0, -0.0],
                            [8.0, 0.0, 0.0],
                            [0.0, 0.0, 0.0],
                        ],
                    )),
                    ..NodeTrack::new(default())
                },
            )],
        };
        motion.validate_bones(1).unwrap();
        let translation = motion.tracks[0].nodes[0].translation.as_ref().unwrap();
        assert_eq!(translation.times.len(), 2);
        let expected = motion.tracks[0]
            .sample(0.125, PoseTransform::default())
            .unwrap();
        let mut world = World::new();
        let root = world.spawn_node(Transform::IDENTITY);
        let [bone] = world.hierarchy(
            root,
            [Transform::from_xyz(99., 99., 99.).with_scale(Vec3::splat(5.))],
        );
        let mut clip = Instance::fixture(root, [Transform::IDENTITY]).clip();
        clip.sample((), || [(&motion, 0.125 / FRAME_HZ); 2])
            .unwrap();
        clip.apply(0., &mut world.edit_component::<affine::Locals>(root));
        let actual = world.joint_transform(bone);
        resonance_content::observe! {"fractional animation";
            actual.translation.abs_diff_eq(Vec3::from_array(expected.translation), 0.000001);
            actual.scale => Vec3::ONE;
            actual.rotation => Quat::IDENTITY;
        }
    }
}
