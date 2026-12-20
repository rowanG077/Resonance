//! Predict authored skeletons and one secondary-physics update in scratch memory.
//! Committed blend sources and solver velocities never receive rendered poses.
use super::*;
use crate::{
    field_view::Art,
    sparse_animation::affine::{ActorFrame, Poses},
};

impl Rig {
    fn next_pose(
        &self,
        (part, model): (&ActorPart, &Part),
        (actor, world): (&resonance_events::Actor, &resonance_events::GameWorld),
        echo: Option<&resonance_events::WingEcho>,
        camera: Option<Quat>,
        sample: &mut Sample,
        frame: &mut ActorFrame,
    ) {
        self.sample_pose(part, model, (actor, world), echo, sample, |_| {});
        self.write_pose(
            sample,
            camera,
            Some((
                BoneNames::Channels(&model.spec.bone_names),
                actor,
                world.tick,
            )),
            |_| {},
            |joint, row| {
                frame.rows.insert(joint, row);
            },
        );
    }
}

#[allow(clippy::type_complexity)]
pub(crate) fn prepare(
    state: State,
    art: Res<Art>,
    mut prediction: ResMut<crate::field_view::Prediction>,
    rigs: Query<(
        Entity,
        &ActorPart,
        Option<&Rig>,
        Option<&crate::secondary_motion::Rig>,
    )>,
    helper: Helper,
    attachments: crate::field_pose::AttachedActors,
) {
    let _timer = crate::performance::smoothing_profile::Timer::start(1);
    if prediction.field().is_none() || prediction.poses().is_some() {
        return;
    }
    let camera = state.events.world.field_camera.as_ref().map(|current| {
        crate::field_view::camera_transform(prediction.camera(current).unwrap_or(current)).rotation
    });
    let result = prediction.scratch(|next, _| {
        let world = &next.events.world;
        let current = &state.events.world;
        let mut frame = ActorFrame::prediction();
        let mut sample = Sample::default();
        let mut sampled = Vec::new();
        let mut order = Vec::new();
        let mut needs_carrier = false;
        for (root, part, rig, secondary) in &rigs {
            let Some(actor) = world.field_model_actor(part.actor) else {
                continue;
            };
            needs_carrier |= secondary.is_some() && actor.attachment.is_some();
            let Some(from) = current.field_model_actor(part.actor) else {
                continue;
            };
            if !part.prepared || !crate::field_view::prediction::continuous_pose(from, actor) {
                continue;
            }
            // Keep the committed echo and attachment through a slot handoff.
            let echo = from
                .wings
                .as_ref()
                .and_then(|w| w.layer(part.pass, current.effect_tick).echo);
            frame.write(
                root,
                crate::field_view::actor_transform(actor, part.actor, part.pass, world, echo),
            );
            order.push(Joint::from(root));
            let Some(rig) = rig.filter(|_| !from.animation_culled) else {
                continue;
            };
            let model = &art.models[&part.resource][part.part];
            // Part zero supplies carrier sockets even when a mod gives it
            // an outline. finish_models copies the final pose to every outline.
            let outline = model.spec.outline_color.is_some();
            if !outline || part.part == 0 {
                rig.next_pose(
                    (part, model),
                    (actor, world),
                    echo,
                    camera,
                    &mut sample,
                    &mut frame,
                );
            }
            if outline {
                continue;
            }
            order.extend(rig.joints());
            if let Some(secondary) = secondary {
                sampled.push((
                    root,
                    secondary,
                    actor,
                    model.pose_chains(part.primary_clip(actor, model)),
                ));
            }
        }
        let carriers = needs_carrier.then(|| attachments.carriers(current, &helper, &frame.rows));
        for (root, rig, actor, chains) in sampled {
            let carrier = carriers.as_ref().and_then(|m| m.get(&root)).copied();
            if let Some(solved) = frame.predict(
                &helper,
                rig,
                world.tick,
                Some((actor, world)),
                carrier,
                chains,
            ) {
                frame.bind(rig, &solved);
            }
        }
        helper
            .pose_endpoints(order.into_iter(), &frame)
            .filter_map(Result::ok)
            .collect::<Vec<_>>()
    });
    let Some(output) = result else {
        return;
    };
    if let Err(error) = prediction.retain_poses(&output) {
        prediction.report_error(&error);
    }
}

pub(crate) fn present(prediction: Res<crate::field_view::Prediction>, mut poses: Poses) {
    if let Some(endpoints) = prediction.poses() {
        let _timer = crate::performance::smoothing_profile::Timer::start(1);
        poses.apply(endpoints, prediction.alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires locally cooked Steam Tower of Salvation; no devices"]
    fn tower_scenery_slots_preserve_earlier_motion_until_cleared() -> anyhow::Result<()> {
        use resonance_content::field::SCENERY_RESOURCE_BASE;
        let (spec, skeleton) = crate::field_test::scenery(180, |part| part.resource == 0)?;
        let joint = usize::from(skeleton.bone("_15").unwrap());
        let mut rig = continuity_tests::rig(&skeleton);
        let model = Part::fixture(spec.clone());
        assert!(model.spec.has_motions());
        let mut actor = resonance_events::Actor::new(SCENERY_RESOURCE_BASE, [0.; 3]);
        let part = ActorPart::new(0, &actor, 0, 0);
        let mut world = resonance_events::GameWorld::default();
        world.tick = 1000;
        let mut output = Sample::default();
        // Slot zero removes the first section. Each later slot removes another.
        for slot in 0..=4 {
            let expected = if slot == 4 {
                actor.scenery_animations.remove(&0);
                rig.model.rest(joint).translation.z
            } else {
                let mut animation = Animation::new(0xffee_0003 + slot, 12, 100, 0);
                animation.source = resonance_events::animation::AnimationSource::Resource;
                animation.repeat = false;
                actor.scenery_animations.insert(slot as i8, animation);
                -3500.
            };
            let mut predicted = ActorFrame::prediction();
            rig.next_pose(
                (&part, &model),
                (&actor, &world),
                None,
                None,
                &mut output,
                &mut predicted,
            );
            rig.sample_pose(&part, &model, (&actor, &world), None, &mut output, |_| {});
            rig.presented.clone_from(&output.poses);
            let pose = rig.presented[joint].pose;
            assert_eq!(
                pose,
                predicted.rows[&rig.bone_at(joint as u16).unwrap()].pose
            );
            assert!((pose.global().translation().z - expected).abs() < 0.001);
        }
        Ok(())
    }

    #[test]
    fn expiring_wing_echo_keeps_its_snapshot_when_the_slots_shift() {
        let mut events = crate::test_support::empty_events();
        let mut actor = resonance_events::Actor::new(10, [0.; 3]);
        actor.set_wings(resonance_events::WingStyle::Echo);
        events.world.insert_actor(90026, actor);
        for tick in 1..=23 {
            events.world.actors.get_mut(&90026).unwrap().position[0] = tick as f32 * 2.;
            events.step().unwrap();
        }
        let echo = events.world.actors[&90026]
            .wings
            .as_ref()
            .unwrap()
            .layer(0, events.world.effect_tick)
            .echo
            .unwrap()
            .clone();
        assert_eq!(echo.position[0], 16.);
        events.step().unwrap();
        let actor = &events.world.actors[&90026];
        let replacement = actor
            .wings
            .as_ref()
            .unwrap()
            .layer(0, events.world.effect_tick)
            .echo
            .unwrap();
        assert_eq!(replacement.position[0], 32.);
        let pose = crate::field_view::actor_transform(actor, 90026, 0, &events.world, Some(&echo));
        assert_eq!(pose.translation.x, 16.);
        assert!(pose.scale.abs_diff_eq(Vec3::new(1.32, 1.32, 1.8), 0.00001));
        assert_eq!(echo.rgba(events.world.tick)[3], 0);
    }
}
