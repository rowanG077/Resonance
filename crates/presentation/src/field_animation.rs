//! Blend skeletal poses before script adjustments and secondary motion.
#[cfg(test)]
mod camera_tests;
#[cfg(test)]
mod continuity_tests;
mod frame;
mod prediction;
use super::sparse_animation::affine::{Cell, Helper, Joint, Locals, Pose};
use super::{
    field_audit::{Applied, Request},
    field_view::{ActorPart, Part, State},
};
use crate::model_asset::Instance;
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
    model: Instance,
    secondary_bones: BTreeSet<usize>,
    from: Vec<Frame>,
    presented: Vec<Frame>,
    clip: Option<ClipKey>,
}

pub(super) fn bind(
    commands: &mut Commands,
    world: &resonance_events::GameWorld,
    part: &ActorPart,
    artwork: &Part,
    model: &Instance,
) {
    let root = model.root;
    let spec = &artwork.spec;
    let mut rig = Rig::new(model.clone());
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
            motion: model.motion(index),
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
    rigs: Query<'w, 's, (&'static mut Rig, &'static mut Locals)>,
    output: Local<'s, Sample>,
    hidden: Local<'s, Vec<usize>>,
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
        let Ok((mut rig, mut locals)) = self.rigs.get_mut(root) else {
            return &[];
        };
        self.hidden.clear();
        let visible = |clip: &SampledClip| {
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
        };
        let key = rig.sample_pose(part, model, (actor, world), echo, &mut self.output, visible);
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
        let request = |slot| Request::Bone(part.actor, part.part, slot);
        if !part.prepared {
            for &slot in actor.appearance.bone_adjustments.keys() {
                self.applied.loading(request(slot));
            }
        }
        let locals = &mut *locals;
        rig.write_pose(
            &self.output,
            camera,
            part.prepared
                .then_some((BoneNames::Scene(&locals.data), actor, world.tick)),
            |slot| {
                self.applied.ack(request(slot));
            },
            |joint, row| locals.rows[joint.slot()] = row,
        );
        if rig.model.count == 0
            && let Some(rotation) = camera
        {
            // Unanimated models can still have billboards.
            for joint in rig.model.facing() {
                let rest = locals.data.nodes[joint.slot()].transform;
                let row = locals.cell(joint);
                *row = Cell::new(rest);
                row.face_camera(rotation);
            }
        }
        &self.hidden
    }
}

/// Live script setters address the first matching scene node. Prediction
/// samples each matching authored channel, including repeated names.
#[derive(Clone, Copy)]
enum BoneNames<'a> {
    Scene(&'a crate::model_asset::Data),
    Channels(&'a [String]),
}

impl BoneNames<'_> {
    fn matches(self, i: usize, name: &str) -> bool {
        match self {
            Self::Channels(names) => names.get(i).is_some_and(|s| s == name),
            Self::Scene(data) => {
                let at = |j: usize| data.nodes[data.bones[j]].name.as_ref().map(Name::as_str);
                at(i) == Some(name) && (0..i).all(|j| at(j).is_some_and(|s| s != name))
            }
        }
    }
}

impl Rig {
    /// Apply camera orientation and scripted edits in the same order for the
    /// committed frame and its prediction. Each joint starts from this sample.
    fn write_pose(
        &self,
        sample: &Sample,
        camera: Option<Quat>,
        edits: Option<(BoneNames<'_>, &resonance_events::Actor, u32)>,
        mut applied: impl FnMut(u8),
        mut write: impl FnMut(Joint, Cell),
    ) {
        let translated =
            edits.is_some_and(|(_, actor, _)| super::field_pose::has_relative_translation(actor));
        for (i, (entity, rest)) in self.model.bones().enumerate() {
            let mut row = Cell::new(sample.poses[i].pose);
            if let Some(rotation) = camera
                && self.model.data.nodes[entity.slot()].camera_facing
            {
                row.face_camera(rotation);
            }
            if translated {
                row.offset = Some(Vec3::ZERO);
            }
            if let Some((names, actor, tick)) = edits {
                for (&slot, adjustment) in &actor.appearance.bone_adjustments {
                    let matches = match &adjustment.bone {
                        resonance_events::BoneTarget::Index(index) => usize::from(*index) == i,
                        resonance_events::BoneTarget::Name(name) => names.matches(i, name),
                    };
                    if matches {
                        super::field_pose::adjust_bone(&mut row, adjustment, rest, tick);
                        applied(slot);
                    }
                }
            }
            write(entity, row);
        }
    }

    pub(super) fn bone_at(&self, index: u16) -> Option<Joint> {
        self.model
            .channels()
            .get(usize::from(index))
            .map(|&i| self.model.node(i))
    }

    pub(super) fn new(model: Instance) -> Self {
        let rest: Vec<_> = model
            .bones()
            .map(|(_, rest)| Frame::sample(rest.into(), 0))
            .collect();
        Self {
            sampled: false,
            model,
            secondary_bones: BTreeSet::new(),
            from: rest.clone(),
            presented: rest,
            clip: None,
        }
    }

    /// Authored channels exclude geometry copies of bone names.
    pub(super) fn joints(&self) -> impl Iterator<Item = Joint> + '_ {
        self.model.channels().iter().map(|&i| self.model.node(i))
    }

    /// Committed and speculative poses share clip selection, omitted-channel
    /// behavior and blend sources. Sampling never changes the source rig.
    fn sample_pose(
        &self,
        part: &ActorPart,
        model: &Part,
        (actor, world): (&resonance_events::Actor, &resonance_events::GameWorld),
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
            self.model
                .bones()
                .map(|(_, rest)| Frame::sample(rest.into(), 0)),
        );
        output.animated = false;
        for clip in clips {
            for track in &clip.motion.tracks {
                let i = usize::from(track.bone);
                let rest = self.model.rest(i);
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
            source.mix(pose, self.model.rest(index), weight)
        } else {
            pose
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexed_binding_keeps_distinct_bones_with_repeated_names() {
        let instance = crate::model_asset::Instance::skeleton(serde_json::json!([
            {"children":[1,2]},
            {"name":"repeated","translation":[1,0,0],"extras":{"resonance_bone":1}},
            {"name":"repeated","extras":{"resonance_bone":0}}
        ]))
        .unwrap();
        let mut bones = instance.bones();
        assert_ne!(bones.next().unwrap().0, bones.next().unwrap().0);
        assert!(
            instance
                .bones()
                .map(|(_, rest)| rest.translation)
                .eq([Vec3::ZERO, Vec3::X])
        );
        let names = ["repeated".to_owned(), "repeated".to_owned()];
        for i in [0, 1] {
            assert_eq!(
                BoneNames::Scene(&instance.data).matches(i, "repeated"),
                i == 0
            );
            assert!(BoneNames::Channels(&names).matches(i, "repeated"));
        }
    }

    #[test]
    fn secondary_bones_return_to_rest_when_the_next_clip_omits_them() {
        let rest = Transform::from_xyz(0., 10., 0.);
        let mut rig = Rig::new(Instance::fixture(Entity::PLACEHOLDER, [rest; 2]));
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
        let mut rig = Rig::new(Instance::fixture(
            Entity::PLACEHOLDER,
            [Transform::IDENTITY],
        ));
        let mut actor = resonance_events::Actor::new(1, [0.; 3]);
        let mut animation = resonance_events::Animation::new(1, 0, 60, 10);
        animation.blend_ticks = 9;
        actor.animation = Some(animation);
        let part = ActorPart::new(0, &actor, 0, 0);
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
        let mut rig = Rig::new(Instance::fixture(
            Entity::PLACEHOLDER,
            [Transform::IDENTITY],
        ));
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
