//! Shared authored curves: loaded once, evaluated at the requested clip time.
pub(crate) mod affine;
use anyhow::{Context as ContextExt, Result};
use bevy::prelude::*;
use resonance_content::animation::{FRAME_HZ, Motion, Transform as PoseTransform};
use resonance_content::requirements;

/// Indexed model bindings retain separate transforms for body, outline and instances.
#[derive(Default)]
pub(super) struct Binding(pub Vec<(Entity, Transform)>);
/// Retain local animation endpoints once per source revision. The binding is
/// the sole owner of entity IDs; local clips need no world-space override tags.
pub(super) struct Clip<K> {
    pub binding: Binding,
    pub key: Option<K>,
    pairs: Vec<affine::PosePair>,
}

impl<K> Default for Clip<K> {
    fn default() -> Self {
        Self {
            binding: default(),
            key: None,
            pairs: Vec::new(),
        }
    }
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
        requirements!("invalid animation endpoint time" =>
            [from.1, to.1].into_iter().all(|t| t.is_finite() && t >= 0.)
        );
        self.key = None;
        self.pairs.clear();
        self.pairs.extend(
            self.binding
                .0
                .iter()
                .map(|&(_, rest)| affine::PosePair::new(rest.into(), rest.into())),
        );
        let same = std::ptr::eq(from.0, to.0) && from.1 == to.1;
        self.binding
            .sample_tracks(from.0, from.1 * FRAME_HZ, |i, pose| {
                self.pairs[i].from = pose;
                if same {
                    self.pairs[i].to = pose;
                }
            })?;
        if !same {
            self.binding
                .sample_tracks(to.0, to.1 * FRAME_HZ, |i, pose| self.pairs[i].to = pose)?;
            for pair in &mut self.pairs {
                *pair = affine::PosePair::new(pair.from, pair.to);
            }
        }
        self.key = Some(key);
        Ok(true)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Entity, &affine::PosePair)> {
        self.binding
            .0
            .iter()
            .map(|&(entity, _)| entity)
            .zip(&self.pairs)
    }

    pub fn apply(
        &self,
        alpha: f32,
        nodes: &mut Query<&mut Transform>,
        affine: &mut affine::Locals,
    ) {
        for (entity, pair) in self.iter() {
            if let Ok(mut transform) = nodes.get_mut(entity) {
                affine.replace_for_render(entity, &mut transform, pair.sample(alpha));
            }
        }
    }
}

impl Binding {
    #[cfg(test)]
    pub(crate) fn spawn(
        world: &mut World,
        parent: Entity,
        skeleton: &resonance_content::animation::Skeleton,
        extras: Option<&serde_json::Value>,
    ) -> Self {
        let bones: Vec<_> = skeleton
            .bones
            .iter()
            .enumerate()
            .map(|(i, bone)| {
                let bind = bone.bind;
                let rest = Transform {
                    translation: Vec3::from_array(bind.translation),
                    rotation: Quat::from_array(bind.rotation),
                    scale: Vec3::from_array(bind.scale),
                };
                let mut node = world.spawn(rest);
                if let Some(model) = extras {
                    node.insert(bevy::gltf::GltfExtras {
                        value: model["nodes"][i]["extras"].to_string(),
                    });
                }
                (node.id(), rest)
            })
            .collect();
        for (bone, &(entity, _)) in skeleton.bones.iter().zip(&bones) {
            world.entity_mut(entity).insert(ChildOf(
                bone.parent.map_or(parent, |i| bones[usize::from(i)].0),
            ));
        }
        Self(bones)
    }

    pub fn clip<K>(self) -> Clip<K> {
        Clip {
            binding: self,
            ..default()
        }
    }

    /// Start with the rest pose, then write each indexed track exactly once.
    pub fn sample_poses(
        &self,
        animation: Option<(&Motion, f32)>,
        poses: &mut Vec<affine::Pose>,
    ) -> Result<()> {
        poses.clear();
        poses.extend(self.0.iter().map(|&(_, rest)| affine::Pose::from(rest)));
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
        requirements!("invalid animation sample time" => frame.is_finite(), frame >= 0.);
        for track in &motion.tracks {
            let index = usize::from(track.bone);
            let &(_, rest) = self
                .0
                .get(index)
                .context("animation bone outside bound model")?;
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
    use crate::test_support::TestApp;

    #[test]
    fn joint_twist_uses_the_bind_axes_without_moving_its_origin() {
        let mut world = World::new();
        let entity = world.spawn_empty().id();
        let mut transform = Transform::from_xyz(4., 5., 6.)
            .with_rotation(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2));
        let mut locals = affine::Locals::default();
        for affine_pose in [false, true] {
            let rest = transform;
            if affine_pose {
                locals.set(
                    entity,
                    &mut transform,
                    affine::Pose::Affine(rest.compute_affine()),
                );
            }
            locals.rotate_local(entity, &mut transform, Quat::from_rotation_x(0.5));
            let pose = locals.get(entity, transform).global();
            assert!(pose.translation().abs_diff_eq(rest.translation, 0.00001));
            assert!(
                pose.affine()
                    .transform_vector3(Vec3::X)
                    .abs_diff_eq(Vec3::Z, 0.00001)
            );
            transform = rest;
            locals = affine::Locals::default();
        }
    }

    #[test]
    fn indexed_binding_keeps_distinct_bones_with_repeated_names() {
        let mut world = World::new();
        let root = world.spawn(Transform::IDENTITY).id();
        let bones: Vec<_> = [1, 0]
            .into_iter()
            .map(|index| {
                world
                    .spawn((
                        Name::new("repeated"),
                        Transform::IDENTITY,
                        ChildOf(root),
                        bevy::gltf::GltfExtras {
                            value: format!("{{\"resonance_bone\":{index}}}"),
                        },
                    ))
                    .id()
            })
            .collect();
        let instance = crate::model_asset::Instance::skeleton(&world, root).unwrap();
        let bound: Vec<_> = instance
            .binding(2)
            .unwrap()
            .0
            .iter()
            .map(|&(e, _)| e)
            .collect();
        assert_eq!(bound, [bones[1], bones[0]]);
    }

    #[test]
    fn sparse_playback_evaluates_fractional_curves_and_restores_omitted_channels() {
        use resonance_content::animation::{Channel, Interpolation, NodeTrack, Track};
        let motion = Motion {
            duration_frames: 2.0,
            tracks: vec![Track {
                bone: 0,
                nodes: vec![std::sync::Arc::new(NodeTrack {
                    translation: Some(Channel {
                        interpolation: Interpolation::CubicSpline,
                        times: vec![0.0, 0.066_666_67],
                        values: vec![
                            [0.0, 0.0, 0.0],
                            [0.0, 0.0, 0.0],
                            [0.0, 180.0, 0.0],
                            [-0.0, -0.0, -0.0],
                            [8.0, 0.0, 0.0],
                            [0.0, 0.0, 0.0],
                        ],
                    }),
                    ..NodeTrack::new(default())
                })],
            }],
        };
        motion.validate_bones(1).unwrap();
        let translation = motion.tracks[0].nodes[0].translation.as_ref().unwrap();
        assert_eq!(translation.times.len(), 2);
        let expected = motion.tracks[0]
            .sample(0.125, PoseTransform::default())
            .unwrap();
        let mut world = World::new();
        let bone = world
            .spawn(Transform::from_xyz(99., 99., 99.).with_scale(Vec3::splat(5.)))
            .id();
        let mut clip = Binding(vec![(bone, Transform::IDENTITY)]).clip();
        world.run_once(move |mut nodes: Query<&mut Transform>| {
            clip.sample((), || [(&motion, 0.125 / FRAME_HZ); 2])
                .unwrap();
            clip.apply(0., &mut nodes, &mut affine::Locals::default());
        });
        let actual = world.get::<Transform>(bone).unwrap();
        resonance_content::observe! {"fractional animation";
            actual.translation.abs_diff_eq(Vec3::from_array(expected.translation), 0.000001);
            actual.scale => Vec3::ONE;
            actual.rotation => Quat::IDENTITY;
        }
    }
}
