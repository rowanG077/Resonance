//! Predict authored skeletons and one secondary-physics update in scratch memory.
//! Committed blend sources and solver velocities never receive rendered poses.
use super::*;
use crate::sparse_animation::affine::{Helper, PoseEndpoint, PosePair, PoseSpace, apply_poses};
use std::collections::BTreeMap;

impl Rig {
    fn next_pose(
        &self,
        part: &ActorPart,
        model: &crate::field_view::Part,
        actor: &resonance_events::Actor,
        world: &resonance_events::GameWorld,
        echo: Option<&resonance_events::WingEcho>,
        camera: Option<Quat>,
    ) -> (BTreeMap<Entity, Pose>, Locals, Vec<String>) {
        let mut sample = Sample::default();
        let mut roots = Vec::new();
        self.sample_pose(part, model, actor, world, echo, &mut sample, |clip| {
            if actor
                .field_model_animation()
                .is_some_and(|a| std::ptr::eq(a, clip.animation))
            {
                roots.extend_from_slice(clip.roots);
            }
        });
        let mut locals = BTreeMap::new();
        let mut adjustments = Locals::default();
        let translated = crate::field_pose::has_relative_translation(actor);
        for (i, &(entity, rest)) in self.bones.iter().enumerate() {
            let mut transform = rest;
            adjustments.set(entity, &mut transform, sample.poses[i].pose);
            if self.camera_facing.contains(&entity)
                && let Some(rotation) = camera
            {
                adjustments.face_camera(entity, &mut transform, rotation);
            }
            if translated {
                adjustments.translation_boundary(entity);
            }
            for adjustment in actor.appearance.bone_adjustments.values() {
                let matches = match &adjustment.bone {
                    resonance_events::BoneTarget::Index(index) => usize::from(*index) == i,
                    resonance_events::BoneTarget::Name(name) => {
                        model.spec.bone_names.get(i) == Some(name)
                    }
                };
                if matches {
                    crate::field_pose::adjust_bone(
                        entity,
                        &mut transform,
                        &mut adjustments,
                        adjustment,
                        rest.scale,
                        world.tick,
                    );
                }
            }
            locals.insert(entity, adjustments.get(entity, transform));
        }
        (locals, adjustments, roots)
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
    let camera = state
        .get()
        .events
        .world
        .field_camera
        .as_ref()
        .map(|current| {
            crate::field_view::camera_transform(prediction.camera(current).unwrap_or(current))
                .rotation
        });
    let result = prediction.scratch(|next, _| {
        let mut output = Vec::new();
        let world = &next.events.world;
        let current_world = &state.get().events.world;
        let endpoints = |part: &ActorPart| {
            let current = current_world.field_model_actor(part.actor)?;
            let actor = world.field_model_actor(part.actor)?;
            if !part.prepared || !crate::field_view::prediction::continuous_pose(current, actor) {
                return None;
            }
            // Echo slots can shift when the oldest expires. Keep this draw's snapshot.
            let echo = current
                .wings
                .as_ref()
                .and_then(|w| w.layer(part.pass, current_world.effect_tick).echo);
            let root =
                crate::field_view::actor_transform(actor, part.actor, part.pass, world, echo);
            Some((current, actor, echo, root))
        };
        let mut samples = BTreeMap::new();
        let frames = if rigs.iter().any(|(_, part, _, secondary)| {
            secondary.is_some()
                && world
                    .field_model_actor(part.actor)
                    .is_some_and(|a| a.attachment.is_some())
        }) {
            // The draw keeps its current attachment through a discontinuous handoff.
            attachments.carrier_frames(
                current_world,
                |root, part| {
                    endpoints(part)
                        .map(|(_, _, _, t)| t.into())
                        .or_else(|| helper.local(root).ok())
                },
                |owner, bone, parents| {
                    let (_, part, rig, _) = rigs.get(owner).ok()?;
                    let Some((current, actor, echo, root)) = endpoints(part) else {
                        return helper.global_with(bone, parents, None).ok();
                    };
                    let placed = parents.get(&owner).copied().unwrap_or_else(|| root.into());
                    if let Some(rig) = rig.filter(|_| !current.animation_culled) {
                        let (locals, adjustments, _) = samples.entry(owner).or_insert_with(|| {
                            rig.next_pose(
                                part,
                                &art.models[&part.resource][part.part],
                                actor,
                                world,
                                echo,
                                camera,
                            )
                        });
                        locals.insert(owner, placed);
                        helper
                            .predicted_global(bone, locals, adjustments, &BTreeMap::new(), None)
                            .ok()
                    } else {
                        helper
                            .global_with(bone, &BTreeMap::from([(owner, placed)]), None)
                            .ok()
                    }
                },
            )
        } else {
            BTreeMap::new()
        };
        for (root, part, rig, secondary) in &rigs {
            let Some((current, actor, echo, target_root)) = endpoints(part) else {
                continue;
            };
            if let Ok(current_root) = helper.local(root) {
                output.push(PoseEndpoint {
                    entity: root,
                    poses: PosePair::new(current_root, target_root.into()),
                    space: PoseSpace::Local,
                });
            }
            let Some(rig) = rig.filter(|_| !current.animation_culled) else {
                continue;
            };
            let model = &art.models[&part.resource][part.part];
            // Outline skeletons receive the final primary pose in finish_models().
            if model.spec.outline_color.is_some() {
                continue;
            }
            let (mut locals, adjustments, animated_roots) = samples
                .remove(&root)
                .unwrap_or_else(|| rig.next_pose(part, model, actor, world, echo, camera));
            locals.insert(root, target_root.into());
            let empty = BTreeMap::new();
            let mut future_cache = bevy::ecs::entity::EntityHashMap::default();
            let mut dynamics = BTreeMap::new();
            let mut driven = BTreeMap::new();
            if let Some(secondary) = secondary
                && let Some(pose) = secondary.predict(
                    actor,
                    world,
                    target_root.scale,
                    frames.get(&root).copied(),
                    &animated_roots,
                    |entity| {
                        Some((
                            helper
                                .predicted_global(
                                    entity,
                                    &locals,
                                    &adjustments,
                                    &empty,
                                    Some(&mut future_cache),
                                )
                                .ok()?,
                            helper.predicted_has_affine(entity, &locals),
                        ))
                    },
                )
            {
                pose.bind(secondary, &mut dynamics, &mut driven);
            }
            output.extend(
                helper
                    .pose_endpoints(
                        rig.bones.iter().map(|&(entity, _)| entity),
                        &locals,
                        &adjustments,
                        &dynamics,
                        &driven,
                    )
                    .filter_map(Result::ok),
            );
        }
        output
    });
    let Some(output) = result else {
        return;
    };
    if let Err(error) = prediction.retain_poses(&output) {
        prediction.report_error(&error);
    }
}

#[allow(clippy::type_complexity)]
pub(crate) fn present<const FUTURE: bool>(
    prediction: Res<crate::field_view::Prediction>,
    mut workspace: Local<crate::sparse_animation::affine::PoseWorkspace>,
    mut transforms: ParamSet<(Helper, (Query<&mut Transform>, ResMut<Locals>))>,
) {
    if let Some(poses) = prediction.poses() {
        let _timer = crate::performance::smoothing_profile::Timer::start(1);
        apply_poses(
            poses,
            if FUTURE { 1. } else { prediction.alpha },
            &mut transforms,
            &mut workspace,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires locally cooked Steam Tower of Salvation; no devices"]
    fn tower_scenery_slots_preserve_earlier_motion_until_cleared() -> anyhow::Result<()> {
        use resonance_content::{
            animation::Skeleton,
            field::{SCENERY_RESOURCE_BASE, document},
            library::Library,
        };
        let root = std::path::PathBuf::from(std::env::var_os("RESONANCE_TEST_ASSETS").unwrap());
        let library = Library::open(&root, &[])?;
        let key = library.native_key::<document::Definition>(180)?;
        let (_, assets) = document::capture_scene(&mut library.snapshot(), &key, || false)?;
        let spec = assets.parts.iter().find(|p| p.resource == 0).unwrap();
        let skeleton = Skeleton::from_glb(&std::fs::read(root.join(&spec.mesh))?)?;
        let joint = usize::from(skeleton.bone("_15").unwrap());
        let mut rig = continuity_tests::rig(&skeleton);
        let model = Part {
            spec: spec.clone(),
            motions: spec.prepared_motion_snapshot().unwrap(),
            has_eye_material: false,
            gltf: default(),
            scene: default(),
            layout: None,
            clips: vec![],
            materials: vec![],
        };
        let mut actor = resonance_events::Actor::new(SCENERY_RESOURCE_BASE, [0.; 3]);
        let part = ActorPart::new(0, &actor, 0, 0, vec![]);
        let mut world = resonance_events::GameWorld::default();
        world.tick = 1000;
        let mut output = Sample::default();
        // Slot zero removes the first section. Each later slot removes another.
        for slot in 0..=4 {
            let expected = if slot == 4 {
                actor.scenery_animations.remove(&0);
                rig.bones[joint].1.translation.z
            } else {
                let mut animation = Animation::new(0xffee_0003 + slot, 12, 100, 0);
                animation.source = resonance_events::animation::AnimationSource::Resource;
                animation.repeat = false;
                actor.scenery_animations.insert(slot as i8, animation);
                -3500.
            };
            let (predicted, _, _) = rig.next_pose(&part, &model, &actor, &world, None, None);
            rig.sample_pose(&part, &model, &actor, &world, None, &mut output, |_| {});
            rig.presented.clone_from(&output.poses);
            let pose = rig.presented[joint].pose;
            assert_eq!(pose, predicted[&rig.bones[joint].0]);
            assert!((pose.global().translation().z - expected).abs() < 0.001);
        }
        Ok(())
    }

    #[test]
    fn expiring_wing_echo_keeps_its_snapshot_when_the_slots_shift() {
        let bytes: Vec<_> = [4u16, 0, 0, 0, 0x20ff]
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect();
        let mut events = resonance_events::EventRuntime::new(
            std::sync::Arc::new(symphonia_script::Program::decode(&bytes).unwrap()),
            Default::default(),
        )
        .unwrap();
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
