//! Blend skeletal poses before script adjustments and secondary motion.
#[cfg(test)]
mod camera_tests;
#[cfg(test)]
mod continuity_tests;
mod frame;
mod prediction;
use super::sparse_animation::affine::{Locals, Pose};
use super::{
    field_audit::{Applied, Request},
    field_view::{ActorPart, Part, State},
};
use bevy::prelude::*;
use frame::Frame;
pub(super) use prediction::{prepare as prepare_prediction, present};
use resonance_events::{Animation, Wings};
use std::collections::BTreeSet;

type ClipKey = (resonance_events::animation::AnimationSource, u32, u16, u32);

#[derive(Component)]
pub(super) struct Rig {
    /// At least one animated pose has been evaluated.
    pub(super) sampled: bool,
    bones: Vec<(Entity, Transform)>,
    camera_facing: Vec<Entity>,
    secondary_bones: BTreeSet<usize>,
    from: Vec<Frame>,
    presented: Vec<Frame>,
    clip: Option<ClipKey>,
}

pub(super) fn bind(
    commands: &mut Commands,
    world: &resonance_events::GameWorld,
    root: Entity,
    part: &ActorPart,
    artwork: &Part,
    model: &crate::model_asset::Instance,
) {
    let spec = &artwork.spec;
    let mut rig = Rig::from_scene(model, spec.bone_names.len())
        .expect("prepared animation skeleton must contain every bone");
    let chains = spec
        .secondary_motion
        .prepare(&spec.bone_names)
        .expect("prepared dynamics must reference existing bones");
    rig.secondary_bones.extend(
        chains
            .iter()
            .flat_map(|chain| chain.joints.iter().map(|joint| usize::from(joint.node))),
    );
    if let Some(dynamics) =
        crate::secondary_motion::Rig::bind(root, spec, chains, |name| model.joint(name))
    {
        commands.entity(root).insert(dynamics);
    }
    if let Some(start) = world.field_model_start(part.actor) {
        let sample = ActorSample {
            part,
            wings: start.wings.as_ref(),
            tick: start.tick,
            effect_tick: start.effect_tick,
        };
        let weight = sample.blend_weight(start.animation.as_ref(), false);
        let echo = sample
            .wings
            .and_then(|w| w.layer(part.pass, sample.effect_tick).echo);
        let clips = start
            .animation
            .iter()
            .chain(&start.scenery_animations)
            .filter_map(|animation| sample.clip(artwork, animation, echo));
        let mut output = Sample::default();
        rig.sample_layers(clips, spec.reset_pose, &rig.from, weight, &mut output);
        rig.presented = output.poses;
        rig.sampled = output.animated;
    }
    commands.entity(root).insert(rig);
}

struct SampledClip<'a> {
    animation: &'a resonance_events::Animation,
    motion: &'a resonance_content::animation::Motion,
    time: f32,
    echo_weight: Option<f32>,
}

#[derive(Clone, Copy)]
struct ActorSample<'a> {
    part: &'a ActorPart,
    wings: Option<&'a Wings>,
    tick: u32,
    effect_tick: u32,
}

impl<'a> ActorSample<'a> {
    fn blend_weight(self, animation: Option<&Animation>, sampled: bool) -> f32 {
        let Some(a) = animation else { return 1. };
        if let Some(start) = self
            .wings
            .and_then(|w| w.entrance(self.part.pass, self.tick.saturating_sub(a.start_tick)))
        {
            start.weight
        } else if sampled {
            a.blend_weight(self.tick)
        } else {
            1.
        }
    }

    fn clip(
        self,
        model: &'a Part,
        animation: &'a Animation,
        echo: Option<&resonance_events::WingEcho>,
    ) -> Option<SampledClip<'a>> {
        let delay = if echo.is_some() {
            -1.
        } else {
            self.wings
                .map_or(0., |w| w.layer(self.part.pass, self.effect_tick).pose_delay)
        };
        let echo_weight = echo.and_then(|e| e.entrance_weight(self.tick));
        let index = self.part.clip_index(animation, &model.spec.clips)?;
        let spec = &model.spec.clips[index];
        let duration = spec.duration_seconds * resonance_content::ANIMATION_HZ;
        let mut time = animation.sample(self.tick, 0, duration);
        let delay = self
            .wings
            .and_then(|w| {
                w.entrance(
                    self.part.pass,
                    self.tick.saturating_sub(animation.start_tick),
                )
            })
            .map_or(delay, |entrance| entrance.delay);
        if delay != 0. && duration > 0. {
            time -= delay;
            if time < 0. || time > duration {
                let phase = time.rem_euclid(duration);
                time = if phase == 0. && time > 0. {
                    duration
                } else {
                    phase
                };
            }
        }
        Some(SampledClip {
            animation,
            motion: &model.motions[index],
            time: if echo_weight.is_some() {
                0.
            } else {
                time * resonance_content::animation::FRAME_HZ / resonance_content::ANIMATION_HZ
            },
            echo_weight,
        })
    }
}

#[derive(Default)]
pub(super) struct Sample {
    poses: Vec<Frame>,
    animated: bool,
}

/// Evaluate each authored clip once for both the skeletal pose and the visible
/// geometry of this pass. Scratch buffers are shared across the actor traversal.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Sampling<'w, 's> {
    rigs: Query<'w, 's, &'static mut Rig>,
    nodes: Query<'w, 's, &'static mut Transform, Without<ActorPart>>,
    affine: ResMut<'w, Locals>,
    output: Local<'s, Sample>,
    hidden: Local<'s, Vec<usize>>,
    names: Query<'w, 's, &'static Name>,
    pub(super) applied: ResMut<'w, Applied>,
}
impl Sampling<'_, '_> {
    pub(super) fn commit(
        &mut self,
        (root, part): (Entity, &ActorPart),
        model: &Part,
        actor: &resonance_events::Actor,
        world: &resonance_events::GameWorld,
        echo: Option<&resonance_events::WingEcho>,
        camera: Option<Quat>,
    ) -> &[usize] {
        let Ok(mut rig) = self.rigs.get_mut(root) else {
            return &[];
        };
        self.hidden.clear();
        let key = rig.sample_pose(part, model, actor, world, echo, &mut self.output, |clip| {
            // Visibility is discrete even while transforms blend between poses.
            for track in &clip.motion.tracks {
                let index = usize::from(track.bone);
                if track.hidden(clip.time) {
                    self.hidden.push(index);
                } else if model.spec.reset_pose
                    && !self.hidden.is_empty()
                    && track.nodes.iter().any(|node| node.visibility.is_some())
                {
                    self.hidden.retain(|&bone| bone != index);
                }
            }
            self.applied.ack(Request::Animation {
                actor: part.actor,
                part: part.part,
                resource: clip.animation.resource,
                slot: clip.animation.slot,
            });
        });
        if key != rig.clip {
            rig.start_blend();
            rig.clip = key;
        }
        rig.presented.clone_from(&self.output.poses);
        // The first visible sample has no earlier pose to blend from.
        if !rig.sampled {
            rig.from.clone_from(&self.output.poses);
        }
        rig.sampled |= self.output.animated;
        // Apply the camera orientation before authored corrections. Camera-facing
        // nodes can exist even on models without a bound animation skeleton.
        rig.write_pose(&self.output, camera, &mut self.nodes, &mut self.affine);
        if part.prepared && super::field_pose::has_relative_translation(actor) {
            for &(entity, _) in &rig.bones {
                self.affine.translation_boundary(entity);
            }
        }
        for (&slot, adjustment) in &actor.appearance.bone_adjustments {
            let request = Request::Bone(part.actor, part.part, slot);
            if !part.prepared {
                self.applied.loading(request);
                continue;
            }
            let bone = match &adjustment.bone {
                resonance_events::BoneTarget::Index(index) => rig.bone_at(*index),
                resonance_events::BoneTarget::Name(name) => {
                    rig.bone(name, &self.names).ok().flatten()
                }
            };
            if let Some(bone) = bone
                && let Ok(mut transform) = self.nodes.get_mut(bone)
            {
                let scale = rig.bind_scale(bone).expect("resolved rig bone");
                super::field_pose::adjust_bone(
                    bone,
                    &mut transform,
                    &mut self.affine,
                    adjustment,
                    scale,
                    world.tick,
                );
                self.applied.ack(request);
            }
        }
        &self.hidden
    }
}

impl Rig {
    fn write_pose(
        &self,
        sample: &Sample,
        camera: Option<Quat>,
        nodes: &mut Query<&mut Transform, Without<ActorPart>>,
        affine: &mut Locals,
    ) {
        for (&(entity, rest), pose) in self.bones.iter().zip(&sample.poses) {
            if let Ok(mut transform) = nodes.get_mut(entity) {
                // Absolute script setters require the authored TRS fallback,
                // independent of the previous rendered pose.
                let mut local = rest;
                affine.set(entity, &mut local, pose.pose);
                transform.set_if_neq(local);
            }
        }
        if let Some(rotation) = camera {
            for &entity in &self.camera_facing {
                if let Ok(mut transform) = nodes.get_mut(entity) {
                    affine.face_camera(entity, &mut transform, rotation);
                }
            }
        }
    }

    fn from_scene(model: &crate::model_asset::Instance, count: usize) -> anyhow::Result<Self> {
        let mut rig = Self::new(model.binding(count)?.0);
        rig.camera_facing = model.facing();
        Ok(rig)
    }

    pub(super) fn bind_scale(&self, entity: Entity) -> Option<Vec3> {
        self.bones
            .iter()
            .find(|(id, _)| *id == entity)
            .map(|(_, t)| t.scale)
    }

    pub(super) fn bone_at(&self, index: u16) -> Option<Entity> {
        self.bones
            .get(usize::from(index))
            .map(|&(entity, _)| entity)
    }

    pub(super) fn new(bones: Vec<(Entity, Transform)>) -> Self {
        let rest: Vec<_> = bones
            .iter()
            .map(|&(_, transform)| Frame::sample(transform.into(), 0))
            .collect();
        Self {
            sampled: false,
            bones,
            camera_facing: Vec::new(),
            secondary_bones: BTreeSet::new(),
            from: rest.clone(),
            presented: rest,
            clip: None,
        }
    }

    /// Search the authored node order, excluding geometry copies of bone names.
    pub(super) fn bone(
        &self,
        name: &str,
        names: &Query<&Name>,
    ) -> Result<Option<Entity>, bevy::ecs::query::QueryEntityError> {
        for &(entity, _) in &self.bones {
            if names.get(entity)?.as_str() == name {
                return Ok(Some(entity));
            }
        }
        Ok(None)
    }

    /// Committed and speculative poses share clip selection, omitted-channel
    /// behavior and blend sources. Sampling never changes the source rig.
    #[allow(clippy::too_many_arguments)]
    fn sample_pose(
        &self,
        part: &ActorPart,
        model: &Part,
        actor: &resonance_events::Actor,
        world: &resonance_events::GameWorld,
        echo: Option<&resonance_events::WingEcho>,
        output: &mut Sample,
        sampled: impl FnMut(&SampledClip),
    ) -> Option<ClipKey> {
        let key = actor
            .field_model_animation()
            .map(|a| (a.source, a.resource, a.slot, a.start_tick));
        let source = if key == self.clip {
            &self.from
        } else {
            &self.presented
        };
        let sample = ActorSample {
            part,
            wings: actor.wings.as_ref(),
            tick: world.tick,
            effect_tick: world.effect_tick,
        };
        let primary = actor.field_model_animation();
        let weight = sample.blend_weight(primary, self.sampled);
        // Predictions retain the current echo when the slot shifts.
        let clips = primary
            .into_iter()
            .chain(actor.scenery_animations.values())
            .filter_map(|animation| sample.clip(model, animation, echo))
            .inspect(sampled);
        self.sample_layers(clips, model.spec.reset_pose, source, weight, output);
        key
    }

    fn sample_layers<'a>(
        &self,
        clips: impl IntoIterator<Item = SampledClip<'a>>,
        reset_pose: bool,
        source: &[Frame],
        weight: f32,
        output: &mut Sample,
    ) {
        output.poses.clear();
        output.poses.extend(
            self.bones
                .iter()
                .map(|(_, rest)| Frame::sample((*rest).into(), 0)),
        );
        output.animated = false;
        for clip in clips {
            for track in &clip.motion.tracks {
                let i = usize::from(track.bone);
                let rest = self.bones[i].1;
                // A reset happens once per pose. Unkeyed components come from
                // the preceding controller, even on a partially keyed joint.
                let bind = match output.poses[i].pose {
                    Pose::Trs(previous) if reset_pose => previous,
                    _ => rest,
                };
                let authored = output.poses[i].authored | track.channels().0;
                output.animated |= authored != 0;
                let pose = super::sparse_animation::sample_track(track, clip.time, bind)
                    .expect("validated animation must evaluate");
                let mut frame = Frame::sample(pose, authored);
                if let Some(weight) = clip.echo_weight {
                    frame = Frame::sample(rest.into(), 0).mix(frame, rest, weight);
                }
                output.poses[i] = frame;
            }
        }
        for (i, pose) in output.poses.iter_mut().enumerate() {
            // Match the authored channel mask after all overlapping controllers.
            *pose = self.blended_bone(
                i,
                Frame::sample(pose.pose, pose.authored),
                source[i],
                weight,
                reset_pose || pose.authored != 0,
            );
        }
    }

    fn start_blend(&mut self) {
        self.from.copy_from_slice(&self.presented);
    }

    /// The committed and predicted poses use the same omitted-channel rules.
    fn blended_bone(
        &self,
        index: usize,
        pose: Frame,
        source: Frame,
        weight: f32,
        animated: bool,
    ) -> Frame {
        // Cloth and hair resume their rest target when explicit motion ends;
        // carrying a previous clip's bend would pin the dynamics to that pose.
        if !animated && !self.secondary_bones.contains(&index) {
            self.presented[index]
        } else if weight < 1. {
            source.mix(pose, self.bones[index].1, weight)
        } else {
            pose
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn secondary_bones_return_to_rest_when_the_next_clip_omits_them() {
        let rest = Transform::from_xyz(0., 10., 0.);
        let mut rig = Rig::new(vec![(Entity::PLACEHOLDER, rest); 2]);
        rig.secondary_bones.insert(0);
        let folded = rest.with_rotation(Quat::from_rotation_x(1.));
        rig.presented.fill(Frame::from(folded));
        rig.start_blend();
        for (weight, angle) in [(0.5, 0.5), (1., 0.)] {
            for i in 0..2 {
                let pose =
                    rig.blended_bone(i, Frame::sample(rest.into(), 0), rig.from[i], weight, false);
                rig.presented[i] = pose;
                let expected = if i == 0 { angle } else { 1. };
                let rotation =
                    super::super::sparse_animation::affine::rotation(pose.pose.global().affine());
                assert!(rotation.angle_between(Quat::from_rotation_x(expected)) < 0.001);
                assert_eq!(pose.pose.global().translation(), rest.translation);
            }
        }
    }

    #[test]
    fn first_animation_has_no_unseen_bind_pose_to_blend_from() {
        let mut rig = Rig::new(vec![(Entity::PLACEHOLDER, Transform::IDENTITY)]);
        let mut actor = resonance_events::Actor::new(1, [0.; 3]);
        let mut animation = resonance_events::Animation::new(1, 0, 60, 10);
        animation.blend_ticks = 9;
        actor.animation = Some(animation);
        let part = ActorPart::new(0, &actor, 0, 0, vec![]);
        let sample = ActorSample {
            part: &part,
            wings: None,
            tick: 10,
            effect_tick: 0,
        };
        assert_eq!(
            sample.blend_weight(actor.field_model_animation(), rig.sampled),
            1.
        );
        rig.sampled = true;
        assert_eq!(
            sample.blend_weight(actor.field_model_animation(), rig.sampled),
            0.
        );
    }

    #[test]
    fn interrupted_blends_start_from_the_visible_pose_and_omitted_bones_stay_put() {
        let mut rig = Rig::new(vec![(Entity::PLACEHOLDER, Transform::IDENTITY)]);
        let target = Frame::from(Transform::from_xyz(10., 0., 0.));
        let mut pose = rig.blended_bone(0, target, rig.from[0], 0.5, true);
        rig.presented[0] = pose;
        assert_eq!(pose.pose.global().translation().x, 5.);
        rig.start_blend();
        pose = rig.blended_bone(
            0,
            Frame::from(Transform::from_xyz(-5., 0., 0.)),
            rig.from[0],
            0.5,
            true,
        );
        rig.presented[0] = pose;
        assert_eq!(pose.pose.global().translation().x, 0.);
        pose = rig.blended_bone(0, pose, rig.from[0], 1., false);
        assert_eq!(pose.pose.global().translation().x, 0.);
    }
}
