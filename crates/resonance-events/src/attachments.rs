//! Attached models use the bone's rigid frame without changing script origins.
use crate::{GameWorld, ResourceLibrary, world::Attachment};
use anyhow::{Context, Result, ensure};
use resonance_content::animation::{Matrix, Transform, matrix_rotation, multiply, transform_point};
use std::collections::BTreeMap;

#[derive(Debug)]
struct MissingOwner(i32);

impl std::fmt::Display for MissingOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "attachment owner {} is missing", self.0)
    }
}
impl std::error::Error for MissingOwner {}

struct Frames<'a> {
    world: &'a GameWorld,
    resources: &'a ResourceLibrary,
    roots: BTreeMap<i32, Matrix>,
}

impl Frames<'_> {
    fn root(&mut self, id: i32, depth: usize) -> Result<Matrix> {
        if let Some(matrix) = self.roots.get(&id) {
            return Ok(*matrix);
        }
        let actor = self.world.actors.get(&id).ok_or(MissingOwner(id))?;
        ensure!(depth < self.world.actors.len(), "cyclic model attachment");
        let local = actor.local_matrix();
        let root = match &actor.attachment {
            Some(attachment) => multiply(self.parent(attachment, depth + 1)?, local),
            None => local,
        };
        self.roots.insert(id, root);
        Ok(root)
    }

    fn parent(&mut self, attachment: &Attachment, depth: usize) -> Result<Matrix> {
        let root = self.root(attachment.actor, depth)?;
        let actor = &self.world.actors[&attachment.actor];
        let bone = multiply(
            root,
            self.resources
                .bone_matrix(actor, &attachment.bone, self.world.tick)?,
        );
        Ok(Transform {
            translation: bone[3][..3].try_into().unwrap(),
            rotation: matrix_rotation(bone)?,
            ..Default::default()
        }
        .matrix())
    }
}

impl GameWorld {
    /// Node position in the field, including the actor's attachment chain.
    pub(crate) fn attachment_point(
        &self,
        resources: &ResourceLibrary,
        id: i32,
        node: usize,
    ) -> Result<[f32; 3], String> {
        let actor = self.actors.get(&id).ok_or("attachment actor is missing")?;
        let point = resources.attachment_point(actor, node, self.tick)?;
        let Some(attachment) = &actor.attachment else {
            return Ok(point);
        };
        match self.attachment_parent(resources, attachment) {
            Ok(parent) => Ok(transform_point(parent, point)),
            // Scripts can replace an owner before replacing its children.
            Err(error) if error.is::<MissingOwner>() => Ok(point),
            Err(error) => Err(format!("{error:#}")),
        }
    }

    /// An attached position is unknown while its motion owner is being replaced.
    pub(crate) fn try_attached_position(
        &self,
        resources: &ResourceLibrary,
        id: i32,
    ) -> Result<Option<[f32; 3]>> {
        match self.attached_position(resources, id) {
            Ok(position) => Ok(Some(position)),
            Err(error) if error.is::<MissingOwner>() => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn attached_position(
        &self,
        resources: &ResourceLibrary,
        id: i32,
    ) -> Result<[f32; 3]> {
        let actor = &self.actors[&id];
        let root = Frames {
            world: self,
            resources,
            roots: BTreeMap::new(),
        }
        .root(id, 0)?;
        let frame = match resources
            .actor_model(actor)
            .and_then(|model| model.names.first())
        {
            Some(name) => multiply(root, resources.bone_matrix(actor, name, self.tick)?),
            None => root,
        };
        Ok(frame[3][..3].try_into().unwrap())
    }

    pub(crate) fn attachment_parent(
        &self,
        resources: &ResourceLibrary,
        attachment: &Attachment,
    ) -> Result<Matrix> {
        Frames {
            world: self,
            resources,
            roots: BTreeMap::new(),
        }
        .parent(attachment, 0)
    }

    pub(crate) fn update_collision_attachments(
        &mut self,
        resources: &ResourceLibrary,
    ) -> Result<()> {
        let mut frames = Frames {
            world: self,
            resources,
            roots: BTreeMap::new(),
        };
        let updates: Result<Vec<_>> = self
            .actors
            .iter()
            .filter(|(_, actor)| {
                actor.model_collision.is_some() && actor.attachment.is_some()
                    || actor.collision_parent.is_some()
            })
            .map(|(&id, actor)| {
                let frame = actor
                    .attachment
                    .as_ref()
                    .filter(|_| actor.model_collision.is_some())
                    .map(|attachment| frames.parent(attachment, 0))
                    .transpose()
                    .with_context(|| format!("actor {id} collision attachment"))?;
                Ok((id, frame))
            })
            .collect();
        for (id, frame) in updates? {
            self.actors.get_mut(&id).unwrap().collision_parent = frame;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Timeline, checkpoints, scene};
    use crate::{Actor, Animation, EventRuntime, model_fixture::skeletal_model};
    use resonance_content::{animation::Motion, field::CollisionQuery};
    use std::sync::Arc;

    fn model(translation: [f32; 3], motion: Option<Motion>) -> ResourceLibrary {
        let mut model = skeletal_model(&[("socket", None, translation)]);
        if let Some(motion) = motion {
            model.clips.insert(12, 4);
            let joints = model.attachments.as_mut().unwrap();
            joints.bind(None, 12, Arc::new(motion)).unwrap();
        }
        ResourceLibrary {
            models: [(1, model)].into(),
            ..Default::default()
        }
    }

    fn socket(actor: i32) -> Attachment {
        Attachment {
            actor,
            bone: "socket".into(),
        }
    }

    fn runtime(world: GameWorld, resources: ResourceLibrary) -> EventRuntime {
        scene! { from world; using resources; registry: &[]; }
    }

    fn chain(owner: Actor, mut child: Actor, mut tip: Actor) -> GameWorld {
        child.attachment = Some(socket(10));
        tip.attachment = Some(socket(20));
        let mut world = GameWorld::default();
        for (id, actor) in [(10, owner), (20, child), (30, tip)] {
            world.insert_actor(id, actor);
        }
        world
    }

    fn culling_scene() -> EventRuntime {
        let actor = || {
            let mut actor = Actor::new(1, [0.; 3]);
            actor.grounded = false;
            actor
        };
        let mut world = chain(actor(), actor(), actor());
        let owner = world.actors.get_mut(&10).unwrap();
        owner.position = [0., -1000., 0.];
        owner.appearance.model_hidden = true;
        world.field_camera = Some(crate::camera::CameraRig {
            position: [0.; 3],
            target: [0., 1000., 0.],
            position_settled: true,
            target_settled: true,
            ..Default::default()
        });
        runtime(world, model([0.; 3], None))
    }

    #[test]
    fn culling_keeps_nested_children_when_a_motion_owner_is_temporarily_missing() {
        let mut events = culling_scene();
        assert!(events.after(1).actor(30).animation_culled);
        let mut owner = events.world.actors.remove(&10).unwrap();
        checkpoints! { events;
            after(1): !events.actor(20).animation_culled, !events.actor(30).animation_culled,
                events.world.attachment_point(events.resources(), 30, 0).unwrap() => [0.; 3],
                // Collision/camera callers still require a resolvable position.
                events.world.attached_position(events.resources(), 30).is_err();
        }
        owner.position = [0., 1000., 0.];
        events.world.insert_actor(10, owner);
        assert!(!events.after(1).actor(30).animation_culled);
        events.actor_mut(10).position = [0., -1000., 0.];
        assert!(events.after(1).actor(30).animation_culled);
    }

    #[test]
    fn culling_still_rejects_invalid_bones_and_attachment_cycles() {
        let mut events = culling_scene();
        let locate = |e: &EventRuntime| e.world.try_attached_position(e.resources(), 30);
        events.actor_mut(20).attachment = Some(Attachment {
            actor: 10,
            bone: "missing".into(),
        });
        assert!(locate(&events).is_err());
        events.actor_mut(20).attachment = Some(socket(30));
        assert!(locate(&events).unwrap_err().to_string().contains("cyclic"));
    }

    #[test]
    fn locked_model_heading_keeps_nested_attachments_aligned_during_backwards_motion() {
        let resources = model([10., 0., 0.], None);
        let mut owner = Actor::new(1, [100., 200., 0.]);
        owner.appearance.fixed_heading = Some(0.);
        owner.turn_speed = 90.;
        owner.motion = Some(crate::ActorMotion {
            target: [100., 210., 0.],
            speed: 10.,
        });
        owner.step_motion(false);
        owner.step_heading(false, true);
        resonance_content::observe!(owner.position => [100., 210., 0.], owner.heading => 180.);

        let mut child = Actor::new(1, [2., 0., 0.]);
        child.face(270.);
        child.appearance.fixed_heading = Some(90.);
        let mut world = chain(owner, child, Actor::empty([3., 0., 0.]));
        let assert_point = |actual: [f32; 3], expected: [f32; 3]| {
            for (actual, expected) in actual.into_iter().zip(expected) {
                assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
            }
        };
        for (locked, bone, child_bone, nested) in [
            (true, [110., 210., 0.], [112., 220., 0.], [112., 223., 0.]),
            (false, [90., 210., 0.], [88., 200., 0.], [88., 197., 0.]),
        ] {
            world.actors.get_mut(&10).unwrap().appearance.fixed_heading = locked.then_some(0.);
            let owner = &world.actors[&10];
            assert_point(resources.attachment_point(owner, 0, 0).unwrap(), bone);
            assert_point(world.attachment_point(&resources, 10, 0).unwrap(), bone);
            assert_point(
                world.attachment_point(&resources, 20, 0).unwrap(),
                child_bone,
            );
            assert_point(world.attached_position(&resources, 30).unwrap(), nested);
            // Script coordinates follow travel heading; model collision follows
            // the same locked pose as its visible geometry and attachments.
            assert_point(owner.world_point([10., 0., 0.]), [90., 210., 0.]);
            assert_point(owner.collision_point([10., 0., 0.]), bone);
            assert_eq!(owner.heading, 180.);
        }
    }

    #[test]
    fn nested_collision_follows_animated_bones_and_detaches_without_moving_script_coordinates() {
        use resonance_content::animation::{Channel, Interpolation, NodeTrack, Track};
        fn keys<const N: usize>(interpolation: Interpolation, values: [[f32; N]; 2]) -> Channel<N> {
            Channel {
                interpolation,
                times: vec![0., 0.066_666_67],
                values: values.into(),
            }
        }
        let socket_track = NodeTrack {
            visibility: None,
            bind: Default::default(),
            translation: Some(keys(Interpolation::Linear, [[10., 0., 5.], [30., 0., 5.]])),
            rotation: Some(keys(
                Interpolation::Step,
                [[0., 0., 0.70710677, 0.70710677]; 2],
            )),
            scale: Some(keys(Interpolation::Linear, [[2.; 3]; 2])),
        };
        let motion = Motion {
            duration_frames: 2.,
            tracks: vec![Track {
                bone: 0,
                nodes: vec![Arc::new(socket_track)],
            }],
        };
        let animated = |position, scale| {
            let mut actor = Actor::new(1, position);
            actor.face(90.);
            actor.grounded = false;
            actor.scripted_animation = true;
            actor.animation = Some(Animation::new(1, 12, 4, 0));
            actor.scale_percent[0] = scale;
            actor
        };
        let mut world = chain(
            animated([100., 200., 0.], 100),
            animated([10., 0., 0.], 400),
            animated([0.; 3], 400),
        );
        world.actors.get_mut(&30).unwrap().model_collision = Some(
            resonance_content::test_support::solid_box([-1.; 3], [1.; 3]),
        );
        let mut events = runtime(world, model([0., 5., 2.], Some(motion)));

        let solid =
            |e: &EventRuntime, point| e.actor(30).contains_solid(point, CollisionQuery::All);
        checkpoints! { events;
            now: solid(&events, [90., 173., 10.]), !solid(&events, [91.5, 170., 10.]),
                !solid(&events, [0.; 3]);
            after(2): solid(&events, [90., 143., 10.]), !solid(&events, [90., 173., 10.]),
                events.actor(30).position => [0.; 3];
        }
        for id in [10, 20] {
            events.actor_mut(id).animation = None;
        }
        checkpoints! { events; after(1): solid(&events, [95., 205., 4.]); }
        // Scripted joint rotations move nested collision exactly like the
        // visible parent, even when no animation clip is playing.
        let mut turn =
            crate::BoneAdjustment::new(crate::BoneTarget::Name("socket".into()), events.tick());
        turn.angles = [0., 0., 90.];
        checkpoints! { events;
            run: events.actor_mut(10).appearance.bone_adjustments.insert(0, turn);
            after(1): solid(&events, [90., 200., 4.]), !solid(&events, [95., 205., 4.]);
            run: events.actor_mut(30).attachment = None;
            after(1): solid(&events, [0.; 3]), !solid(&events, [90., 143., 10.]);
        }
    }
}
