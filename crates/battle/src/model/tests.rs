use super::*;
use crate::WeaponSlot;
use crate::{
    PreparedBattle, ResourceId, Side,
    tests::{models, prepare_actors},
};
use resonance_content::animation::{Bone, Channel, Interpolation, Track, Transform};
use resonance_content::secondary_motion::{Chain, Joint};

fn secondary_chain(nodes: impl IntoIterator<Item = u16>) -> Chain {
    Chain {
        joints: nodes
            .into_iter()
            .map(|node| Joint {
                node,
                gravity: 1.,
                damping: 0.7,
            })
            .collect(),
        attraction: 0.03,
        preserve_rotation: false,
        rotation_locks: [false; 2],
        collision_plane: None,
    }
}

fn definition() -> Arc<ModelDefinition> {
    let mut definition = crate::tests::model_definition(7, [(0, 10.), (1, 10.)]);
    definition.initial.rate = 0.;
    definition.skeleton.bones.push(Bone {
        name: "hand".into(),
        parent: Some(0),
        parent_transform: None,
        shadow_bounds: true,
        bind: Transform {
            translation: [2., 0., 3.],
            ..Default::default()
        },
    });
    let motion = Motion {
        duration_frames: 10.,
        tracks: vec![Track {
            bone: 1,
            nodes: vec![std::sync::Arc::new(
                resonance_content::animation::NodeTrack {
                    visibility: None,
                    bind: resonance_content::animation::Transform::default(),
                    translation: Some(Channel {
                        times: (vec![0., 10.])
                            .into_iter()
                            .map(|frame| frame / 30.)
                            .collect(),
                        interpolation: Interpolation::Linear,
                        values: vec![[2., 0., 3.], [12., 0., 3.]],
                    }),
                    rotation: None,
                    scale: None,
                },
            )],
        }],
    };
    definition.motions = BTreeMap::from([(0, Arc::new(motion.clone())), (1, Arc::new(motion))]);
    Arc::new(definition)
}

#[test]
fn continued_pose_samples_rate_changes_before_advancing() -> Result<()> {
    // These intervals also exercise the prepare-time authored pose resolver in
    // game/battle/martial/authored.rs against the actual Model playback clock.
    let sample = |start: u16,
                  end: f32,
                  rate: f32,
                  controls: &[(u16, f32)],
                  through: u16|
     -> Result<(Option<u16>, f32)> {
        let actual: Vec<_> = controls
            .iter()
            .map(|(raw, rate)| (raw + 1, *rate))
            .collect();
        let predicted = Playback {
            clip: 1,
            frame: 0.,
            rate,
            repeat: false,
        }
        .completion_tick(start, end, 0, &actual)
        .ok();
        let mut definition = (*definition()).clone();
        Arc::make_mut(definition.motions.get_mut(&1).unwrap()).duration_frames = end;
        let actor = actor();
        let mut model = Model::new(Arc::new(definition), ActorId(0), &actor)?;
        model.play(
            MotionBinding {
                model: ResourceId(7),
                clip: 1,
            },
            0.,
            rate,
            false,
            0,
        )?;
        for at in start..=through {
            for &(_, rate) in controls
                .iter()
                .filter(|(raw, _)| raw.checked_add(1) == Some(at))
            {
                model.set_rate(rate)?;
            }
            model.step(&actor, true)?;
            if model.animation.clock.finished {
                assert_eq!(predicted, Some(at));
                return Ok((Some(at), model.shown.frame));
            }
        }
        assert_eq!(predicted, None);
        Ok((None, model.shown.frame))
    };
    assert_eq!(sample(0, 1., 0.5, &[(1, 0.)], 10)?, (None, 0.5));
    assert_eq!(sample(0, 1., 0.5, &[(1, 0.), (4, 0.5)], 10)?, (Some(6), 1.));
    assert_eq!(sample(0, 1., 0.5, &[(2, 0.)], 10)?, (None, 1.));
    assert_eq!(sample(0, 1., 0.5, &[], 10)?, (Some(3), 1.));
    assert_eq!(sample(90, 20., 0.75, &[], 230)?.0, Some(117));
    assert_eq!(
        sample(90, 20., 0.75, &[(92, 0.05), (165, 0.4)], 230)?.0,
        Some(203)
    );
    assert_eq!(
        sample(90, 20., 0.75, &[(92, 0.), (165, 0.4)], 230)?.0,
        Some(212)
    );
    Ok(())
}

#[test]
fn partial_pose_keeps_advancing_during_body_blend_and_blends_out_from_visible_pose() -> Result<()> {
    let mut definition = (*definition()).clone();
    let motion = Arc::make_mut(definition.motions.get_mut(&1).unwrap());
    let mut root = motion.tracks[0].clone();
    root.bone = 0;
    std::sync::Arc::make_mut(&mut root.nodes[0])
        .translation
        .as_mut()
        .unwrap()
        .values = vec![[0.; 3], [20., 0., 0.]];
    motion.tracks.push(root);
    let actor = actor();
    let mut model = Model::new(Arc::new(definition), ActorId(0), &actor)?;
    let binding = |clip| MotionBinding {
        model: ResourceId(7),
        clip,
    };
    let outgoing = model.composed_local()[1].value();
    let mut blending = model.clone();
    blending.play_part(
        binding(0),
        Pose {
            blend: 4,
            rate: 2.,
            ..Default::default()
        },
        vec![1],
    )?;
    blending.step(&actor, true)?;
    assert_eq!(blending.parts[0].animation.clock.frame, 0.);
    blending.step(&actor, true)?;
    assert_eq!(blending.parts[0].animation.clock.frame, 2.);
    assert!(blending.parts[0].animation.clock.blending());
    model.play_part(
        binding(0),
        Pose {
            frame: 2.,
            blend: 0,
            ..Default::default()
        },
        vec![1],
    )?;
    model.step(&actor, true)?;
    assert_eq!(model.composed_local()[1].value(), outgoing);
    let parts = std::mem::take(&mut model.parts);
    model.play(binding(1), 6., 0.5, false, 4)?;
    model.parts = parts;
    model.step(&actor, true)?;
    model.step(&actor, true)?;
    assert_eq!(model.animation.clock.frame, 6.);
    assert_eq!(model.parts[0].animation.clock.frame, 3.);
    crate::tests::assert_close(model.composed_local()[0].translation()[0], 2.4, 0.000001);
    assert_eq!(model.composed_local()[1].translation()[0], 5.);
    let visible = model.shown.clone();
    model.step(&actor, false)?;
    assert_eq!(model.shown, visible);
    model.play(binding(0), 0., 0.5, true, 4)?;
    assert!(model.parts.is_empty());
    model.step(&actor, true)?;
    assert_eq!(model.shown.bones, visible.bones);
    model.step(&actor, true)?;
    assert_eq!(model.animation.local[1].translation()[0], 4.4);

    // The part supplies the guide's track. Its root comes from the body clip.
    let mut definition = (*model.definition).clone();
    definition.secondary_motion = vec![secondary_chain(0..2)];
    let child_motion = definition.motions[&0].clone();
    definition.motions.insert(2, child_motion);
    Arc::make_mut(definition.motions.get_mut(&0).unwrap())
        .tracks
        .clear();
    for (root_clip, expected_guide_x) in [(0, 2.), (1, 5.)] {
        definition.initial.clip = root_clip;
        let mut model = Model::new(Arc::new(definition.clone()), ActorId(0), &actor)?;
        model.set_bone_scales(vec![(1, [0.; 3])])?;
        model.play_part(
            binding(2),
            Pose {
                frame: 3.,
                blend: 1,
                rate: 0.,
                ..Default::default()
            },
            vec![1],
        )?;
        model.step(&actor, true)?;
        assert_eq!(model.composed_local()[1].translation()[0], 5.);
        assert_eq!(model.shown.bones[1][3][0], expected_guide_x);
        assert_eq!(model.shown.bones[1][..3], [[0.; 4]; 3]);
    }
    Ok(())
}

#[test]
fn model_playback_loops_freezes_or_finishes_at_its_directional_endpoint() -> Result<()> {
    for rate in [-0.5, 0., 0.5, 4.] {
        for repeat in [false, true] {
            let mut definition = (*definition()).clone();
            let motion = Arc::make_mut(definition.motions.get_mut(&0).unwrap());
            motion.duration_frames = 30.;
            motion.tracks.clear();
            definition.initial.frame = 15.;
            definition.initial.rate = rate;
            definition.initial.repeat = repeat;
            let actor = actor();
            let mut model = Model::new(Arc::new(definition), ActorId(0), &actor)?;
            let mut previous = model.shown.frame;
            let mut wrapped = false;
            for _ in 0..100 {
                model.step(&actor, true)?;
                let frame = model.shown.frame;
                assert!((0. ..=30.).contains(&frame));
                wrapped |= (frame - previous) * rate < 0.;
                previous = frame;
            }
            assert_eq!(wrapped, repeat && rate != 0.);
            if rate == 0. {
                assert_eq!(model.shown.frame, 15.);
            } else if !repeat {
                assert_eq!(model.shown.frame, if rate > 0. { 30. } else { 0. });
            }
        }
    }
    let actor = actor();
    let mut model = Model::new(definition(), ActorId(0), &actor)?;
    model.play(
        MotionBinding {
            model: ResourceId(7),
            clip: 0,
        },
        2.4,
        0.8,
        false,
        0,
    )?;
    model.set_end(35.2)?;
    for _ in 0..50 {
        model.step(&actor, true)?;
    }
    assert_eq!(model.shown.frame, 35.2);
    assert!(model.animation.clock.finished);
    assert!(model.set_end(f32::INFINITY).is_err());
    assert!(model.set_end(10_000.).is_err());
    Ok(())
}

fn body_with_component_and_carried_loop() -> Result<ModelDefinition> {
    let mut definition = (*definition()).clone();
    definition.initial.rate = 0.5;
    for (slot, playback) in [
        WeaponPlayback::Body {
            offset: 0,
            initial: definition.initial,
        },
        WeaponPlayback::Local(definition.initial),
    ]
    .into_iter()
    .enumerate()
    {
        definition.weapons.push(Arc::new(WeaponDefinition::new(
            WeaponSlot(slot as u8),
            0,
            vec![WeaponLayerDefinition {
                resource: ResourceId(8 + slot as u32),
                skeleton: definition.skeleton.clone(),
                motions: definition.motions.clone(),
                playback,
                secondary_motion: vec![],
                texture_animation: None,
            }],
            vec![],
        )?));
    }
    Ok(definition)
}

#[test]
fn trimmed_body_animation_keeps_components_in_sync_without_trimming_carried_loops() -> Result<()> {
    let definition = Arc::new(body_with_component_and_carried_loop()?);
    let actor = actor();
    for repeat in [false, true] {
        let mut model = Model::new(Arc::clone(&definition), ActorId(0), &actor)?;
        model.play(
            MotionBinding {
                model: ResourceId(7),
                clip: 0,
            },
            0.,
            0.5,
            repeat,
            0,
        )?;
        model.set_end(3.)?;
        assert!(model.set_end(f32::NAN).is_err());
        let mut carried_passed_end = false;
        for _ in 0..20 {
            model.step(&actor, true)?;
            let frames = model.weapon_frames();
            assert_eq!(model.shown.frame, frames[0].frame);
            assert!(model.shown.frame <= 3.);
            carried_passed_end |= frames[1].frame > 3.;
        }
        assert!(carried_passed_end);
        if !repeat {
            assert_eq!(model.shown.frame, 3.);
        }
    }
    Ok(())
}

#[test]
fn entry_pose_and_attachments_begin_at_final_placement_and_pause_without_drift() -> Result<()> {
    let mut definition = (*definition()).clone();
    definition.initial.rate = 0.5;
    definition.secondary_motion.push(secondary_chain(0..2));
    definition.weapons.push(Arc::new(WeaponDefinition {
        slot: Some(WeaponSlot(0)),
        attachment: Some(1),
        effect_interval: None,
        initially_visible: true,
        layers: vec![crate::WeaponLayerDefinition {
            texture_animation: None,
            resource: ResourceId(8),
            skeleton: definition.skeleton.clone(),
            motions: definition.motions.clone(),
            playback: WeaponPlayback::Owner {
                offset: 0,
                fallback: 0,
                initial: Playback {
                    clip: 0,
                    frame: 2.,
                    rate: 0.5,
                    repeat: true,
                },
            },
            secondary_motion: vec![secondary_chain(0..2)],
        }],
        links: vec![],
    }));
    let mut actor = actor();
    actor.position = [-300., 50., 0.];
    actor.heading = 90.;
    actor.body.scale = 2.;
    let mut enemy = crate::tests::actor(Side::Enemy);
    enemy.position = [200., 0., 100.];
    let prepared = prepare_actors(vec![actor, enemy], 1).with_entry_choices(
        (0..2)
            .map(|index| crate::EntryChoice {
                actor: ActorId(index),
                strategy: crate::TargetPolicy::Nearest,
            })
            .collect(),
    )?;
    let actor = &prepared.actors[0];
    let mut model = Model::new(Arc::new(definition), ActorId(0), actor)?;
    let initial = model.shown.clone();
    let weapon = model.weapon_frames()[0].clone();
    assert_eq!(initial.world, world(actor));
    assert!(
        model.secondary[0]
            .positions()
            .iter()
            .all(|position| position.is_finite())
    );
    model.step(actor, false)?;
    assert_eq!(model.shown, initial);
    assert_eq!(model.weapon_frames()[0], weapon);
    for _ in 0..3 {
        model.step(actor, true)?;
        assert_eq!(model.shown.world, world(actor));
        assert!(
            model
                .shown
                .bones
                .iter()
                .flatten()
                .flatten()
                .all(|value| value.is_finite())
        );
        assert!(
            model.secondary[0]
                .positions()
                .iter()
                .all(|position| position.distance(glam::Vec3::from_array(actor.position)) < 50.)
        );
    }
    // Two poses drawn at the same place give the carried chain the same motion,
    // even if combat has already moved one of the actors.
    let mut moved = actor.clone();
    moved.position[0] += 64.;
    let mut moving = model.clone();
    moving.step_with_phases(&moved, true, true, true, true, [-64., 0., 0.])?;
    model.step(actor, true)?;
    let stationary = &model.weapon_frames()[0];
    let carried = &moving.weapon_frames()[0];
    assert_ne!(stationary.world, carried.world);
    assert!(
        glam::Mat4::from_cols_array_2d(&stationary.bones[0])
            .abs_diff_eq(glam::Mat4::from_cols_array_2d(&carried.bones[0]), 0.001,)
    );
    Ok(())
}

fn secondary_definition() -> ModelDefinition {
    let mut definition = (*definition()).clone();
    definition.skeleton.bones.push(Bone {
        name: "guide".into(),
        parent: Some(1),
        parent_transform: None,
        shadow_bounds: true,
        bind: Transform {
            translation: [8., 0., 0.],
            ..Default::default()
        },
    });
    definition.secondary_motion = vec![secondary_chain(0..3)];
    definition
}

#[test]
fn resolved_unison_draw_keeps_body_and_weapon_contact_anchors() -> Result<()> {
    let mut definition = secondary_definition();
    definition.weapons.push(Arc::new(WeaponDefinition::new(
        WeaponSlot(0),
        1,
        vec![WeaponLayerDefinition {
            resource: ResourceId(8),
            skeleton: definition.skeleton.clone(),
            motions: Default::default(),
            playback: WeaponPlayback::Rigid,
            secondary_motion: definition.secondary_motion.clone(),
            texture_animation: None,
        }],
        vec![],
    )?));
    let mut owner = actor();
    owner.position = [10., 50., 0.];
    let battle = prepare_actors(vec![owner], 1).finish()?;
    let initial = models(battle.actors(), [Some(Arc::new(definition))])?;
    let placement = initial.body_placements()[0];
    let sample = |resolved| -> Result<_> {
        let mut models = initial.clone();
        let mut frame = battle.snapshot();
        frame.combat_active = true;
        let actor = &mut frame.actors[0].state;
        // Spacing adds four units before the action takes its first stride.
        models.set_unison_start(ActorId(0), actor.position, resolved);
        actor.position[0] += 4.;
        models.begin_draw_movement(std::slice::from_ref(actor), frame.update);
        actor.position[0] += 3.;
        models.finish_draw_movement(std::slice::from_ref(actor));
        let clock = crate::BattleClock::Running;
        models.advance_for_contacts(&mut frame, clock, false, UpdatePhase::FinishPose, &[])?;
        let anchor = |resource| {
            let joint = MeleeAnchor {
                resource: ResourceId(resource),
                bone: 1,
                group: None,
            };
            models.anchor_at(ActorId(0), joint, placement)
        };
        let hits = [anchor(7)?, anchor(8)?];
        models.advance(&mut frame, clock, false)?;
        let body = &frame.models[0];
        assert_eq!(body.world[3][0], if resolved { 14. } else { 10. });
        let weapon = &frame.weapons[0];
        assert_eq!(weapon.world, WeaponAttachment::Bone(1).world(body));
        Ok(hits)
    };
    assert_eq!(sample(false)?, sample(true)?);
    Ok(())
}

#[test]
fn secondary_motion_keeps_history_and_leaves_terminal_guides_at_the_sampled_pose() {
    use resonance_content::animation::transform_point;
    let position = |model: &Model, bone: usize| {
        transform_point(
            model.shown.world,
            transform_point(model.shown.bones[bone], [0.; 3]),
        )
    };
    let definition = secondary_definition();
    let mut subject = actor();
    subject.position = [0., 50., 0.];
    let mut animated = Model::new(Arc::new(definition.clone()), ActorId(0), &subject).unwrap();
    let before = animated.shown.clone();
    for _ in 0..8 {
        animated.step(&subject, true).unwrap();
    }
    assert_ne!(before.bones[1], animated.shown.bones[1]);
    let mut fresh = definition.clone();
    fresh.initial.frame = animated.shown.frame;
    let restarted = Model::new(Arc::new(fresh), ActorId(0), &subject).unwrap();
    assert_ne!(animated.shown.bones[1], restarted.shown.bones[1]);
    let mut ordinary = definition;
    ordinary.secondary_motion.clear();
    ordinary.initial.frame = animated.shown.frame;
    let sampled = Model::new(Arc::new(ordinary), ActorId(0), &subject).unwrap();
    assert_eq!(animated.shown.bones[2], sampled.shown.bones[2]);
    assert_ne!(position(&animated, 1), position(&sampled, 1));
    assert_eq!(position(&animated, 2), position(&sampled, 2));

    let mut resumed = animated.clone();
    let positions = animated.secondary[0].positions().to_vec();
    let velocity = animated.secondary[0].velocity().to_vec();
    let anchors = [
        position(&animated, 0),
        position(&animated, 1),
        position(&animated, 2),
    ];
    subject.position[0] += 10.;
    for _ in 0..60 {
        animated.step(&subject, false).unwrap();
        assert_eq!(animated.secondary[0].positions(), positions);
        assert_eq!(animated.secondary[0].velocity(), velocity);
        // Driven joints retain world positions, while the undriven terminal
        // guide follows the recomposed actor transform.
        assert!((position(&animated, 1)[0] - anchors[1][0]).abs() < 0.00001);
        assert_eq!(position(&animated, 2)[0], anchors[2][0] + 10.);
    }
    animated.step(&subject, true).unwrap();
    resumed.step(&subject, true).unwrap();
    assert_eq!(animated.shown, resumed.shown);

    let mut invalid = (*animated.definition).clone();
    invalid.secondary_motion[0].joints[1].node = 255;
    assert!(Model::new(Arc::new(invalid), ActorId(0), &subject).is_err());
}

#[test]
fn secondary_chains_follow_the_sampled_clip_through_pose_changes() -> Result<()> {
    let mut body = secondary_definition();
    body.reactions.blend_from_current_pose = true;
    let chain = body.secondary_motion[0].clone();
    body.secondary_motion.push(chain.clone());
    let mut source = resonance_content::secondary_motion::Definition::from_chains(
        vec![("hair".into(), chain.clone()), ("cape".into(), chain)],
        &["root", "hand", "guide"].map(String::from),
    )?;
    source.chains[0].pose_attraction = 0.8;
    body.pose_attractions = ModelDefinition::prepare_pose_attractions(&source);
    // Shared event clips select chains by name, and the receiving body supplies the gain.
    source.chains[0].pose_attraction = 0.2;
    source.chains[1].name = "event cape".into();
    body.bind_pose_attractions(0, &["event cape".into()], &source)?;
    body.bind_pose_attractions(1, &["hair".into()], &source)?;
    body.motions.insert(
        2,
        Arc::new(Motion {
            duration_frames: 10.,
            tracks: vec![],
        }),
    );
    let selected_clip = MotionBinding {
        model: body.resource,
        clip: 1,
    };
    let omitted_clip = MotionBinding {
        clip: 2,
        ..selected_clip
    };

    let mut actor = actor();
    actor.position[1] = 50.;
    let mut selected = Model::new(Arc::new(body), ActorId(0), &actor)?;
    // Give the springs a displacement on the buffered switch to clip 1.
    actor.position[0] += 10.;
    selected.play(selected_clip, 0., 0., false, 0)?;
    selected.step(&actor, true)?;
    assert_eq!(
        selected.secondary[0].positions(),
        selected.secondary[1].positions()
    );

    let mut control = selected.clone();
    let body = Arc::make_mut(&mut control.definition);
    body.pose_attractions.clear();
    body.secondary_motion[0].attraction = 0.8;
    selected.step(&actor, true)?;
    control.step(&actor, true)?;
    for (chain, expected) in selected.secondary.iter().zip(&control.secondary) {
        assert_eq!(chain.positions(), expected.positions());
    }
    assert_ne!(
        selected.secondary[0].positions(),
        selected.secondary[1].positions()
    );

    // A selected chain takes the authored target on the first positive
    // blend sample. The same joint blends normally without the selection.
    for model in [&mut selected, &mut control] {
        let outgoing = model.animation.local[1].value();
        model.play(selected_clip, 7., 0., false, 4)?;
        model.step(&actor, true)?;
        assert_eq!(model.animation.local[1].value(), outgoing);
        model.step(&actor, true)?;
    }
    assert!(selected.shown.blend_weight > 0. && selected.shown.blend_weight < 1.);
    assert_eq!(selected.shown.blend_weight, control.shown.blend_weight);
    crate::tests::assert_close(selected.animation.local[1].translation()[0], 9., 0.00001);
    assert!(control.animation.local[1].translation()[0] < 9. - 0.00001);

    // Even when the body blends from its current pose, a chain resumes
    // from the last authored translation after a cut to the rest target.
    for _ in 0..5 {
        selected.step(&actor, true)?;
    }
    selected.play(omitted_clip, 0., 0., false, 1)?;
    selected.step(&actor, true)?;
    assert_eq!(selected.animation.local[1].translation()[0], 2.);
    selected.play(selected_clip, 2., 0., false, 4)?;
    selected.step(&actor, true)?;
    assert_eq!(selected.animation.local[1].translation()[0], 2.);
    selected.step(&actor, true)?;
    crate::tests::assert_close(selected.animation.local[1].translation()[0], 8., 0.00001);

    // Both clips supply the same stationary transforms. Clip 1 selects both chains.
    let ordinary_clip = MotionBinding {
        clip: 0,
        ..selected_clip
    };
    let pose = Pose {
        blend: 1,
        rate: 0.,
        ..Default::default()
    };
    let mut body = (*selected.definition).clone();
    body.secondary_motion[1] = secondary_chain(1..3);
    body.pose_attractions[1].clips.insert(selected_clip.clip);
    let mut parts = Model::new(Arc::new(body), ActorId(0), &actor)?;
    parts.play_part(selected_clip, pose, vec![0])?;
    parts.play_part(ordinary_clip, pose, vec![0, 1])?;
    parts.step(&actor, true)?;
    let mut expected = parts.clone();
    let body = Arc::make_mut(&mut expected.definition);
    // The earlier mask supplies the hair root. The other mask supplies the cape root.
    body.secondary_motion[0].attraction = body.pose_attractions[0].gain;
    body.pose_attractions.clear();
    let mut full = parts.clone();
    full.play(ordinary_clip, 0., 0., false, 0)?;
    parts.play_part(ordinary_clip, Pose { blend: 4, ..pose }, vec![0])?;

    // The buffered partial and full-body replacements retain those two gains.
    actor.position[0] += 10.;
    expected.step(&actor, true)?;
    for model in [&mut full, &mut parts] {
        model.step(&actor, true)?;
        for (chain, control) in model.secondary.iter().zip(&expected.secondary) {
            assert_eq!(chain.positions(), control.positions());
        }
    }
    Ok(())
}

fn actor() -> Actor {
    let mut actor = crate::tests::actor(Side::Party);
    actor.body.collider = Some(crate::Collider::sphere(1.));
    actor
}

#[test]
fn sole_contacts_raise_only_the_drawing_and_leave_airborne_poses_alone() -> Result<()> {
    let mut definition = definition();
    Arc::make_mut(&mut definition).sole_points =
        Some(Arc::from([(0, [0., 0., -3.]), (1, [0., 0., -8.])]));
    let mut actor = actor();
    actor.body.scale = 2.;
    for (height, offset, expected) in [(0., 0., 10.), (13., -13., 10.), (25., 0., 25.)] {
        actor.position[1] = height;
        let model = Model::new(definition.clone(), ActorId(0), &actor)?;
        let mut drawn = model.render_frame(&actor);
        drawn.place_for_draw([0., offset, 0.]);
        assert_eq!(drawn.world[3][1], expected);
        assert_eq!(model.shown.world[3][1], height);
        assert_eq!(drawn.bones, model.shown.bones);
    }
    Ok(())
}

#[test]
fn event_sole_contacts_raise_the_drawn_body_and_weapon_even_when_held() -> Result<()> {
    let mut body = (*definition()).clone();
    body.sole_points = Some(Arc::from([(1, [0., 0., -8.])]));
    body.weapons.push(Arc::new(WeaponDefinition::new(
        WeaponSlot(0),
        1,
        vec![WeaponLayerDefinition {
            resource: ResourceId(8),
            skeleton: Skeleton::single("blade"),
            motions: BTreeMap::new(),
            playback: WeaponPlayback::Rigid,
            secondary_motion: vec![],
            texture_animation: None,
        }],
        vec![],
    )?));
    let actor = actor();
    let mut scene = ModelSampler::new(Arc::new(body), ActorId(0), &actor)?;
    let pose = ModelSample {
        clip: 0,
        frame: 2.,
        blend_weight: 1.,
        restart: false,
        rate: 0.,
        repeat: false,
        blend_ticks: 0,
    };
    for advance in [true, false] {
        let (drawn, weapons) = scene.sample(&actor, pose, advance, &|_, _, local| local)?;
        assert_eq!(drawn.world[3][1], 5.);
        assert_eq!(weapons[0].world, WeaponAttachment::Bone(1).world(&drawn));
        assert_eq!(drawn.particle_world, world(&actor));
        assert_eq!(scene.0.shown.world, world(&actor));
    }
    Ok(())
}

fn hosted_link(actor: u8, host: u8, resource: ResourceId) -> crate::HostedParticipant {
    crate::HostedParticipant {
        actor: ActorId(actor),
        host: ActorId(host),
        anchor: MeleeAnchor {
            resource,
            bone: 1,
            group: None,
        },
        release: resonance_content::battle_profile::HostedBody {
            release_on_hurt: true,
            release_below_half_health: false,
            release_on_defeat: false,
            launch_on_release: false,
        },
        released_hurt: [None; 2],
    }
}

#[test]
fn captured_actor_inherits_core_lift_before_the_arm_is_drawn() -> Result<()> {
    let (core, arm) = (ActorId(1), ActorId(2));
    let parents = [Some(arm), None, Some(core)];
    let mut root = definition();
    Arc::make_mut(&mut root).sole_points = Some(Arc::from([(0, [0., 0., -5.])]));
    let actors = vec![actor(), actor(), actor()];
    let mut models = models(
        &actors,
        [Some(definition()), Some(root), Some(definition())],
    )?;
    let mut frame = prepare_actors(actors, 1).finish()?.snapshot();
    for own_soles in [false, true] {
        models.advance(&mut frame, crate::BattleClock::Held, false)?;
        if own_soles {
            frame.models[0].sole_points = Some(Arc::from([(0, [0., 0., -20.])]));
            frame.models[0].ground_soles();
        }
        frame.bind_lifts(&[], |id| parents[id.index()]);
        frame.place_grounded_actors();
        assert_eq!(
            frame.models[0].grounded_host,
            Some(GroundedHost::Lift {
                host: arm,
                source: core,
            })
        );
        for body in &frame.models {
            assert_eq!(body.world[3][1], 5.);
            assert_eq!(body.sole_lift, 5.);
        }
    }
    Ok(())
}

#[test]
fn hosted_captors_share_floor_lift_with_victims_in_both_draw_orders() -> Result<()> {
    for (host, captor, victim) in [
        (ActorId(1), ActorId(2), ActorId(0)),
        (ActorId(0), ActorId(1), ActorId(2)),
    ] {
        let mut actors = vec![crate::tests::actor(Side::Enemy); 3];
        actors[victim.index()] = actor();
        let mut root = definition();
        Arc::make_mut(&mut root).sole_points = Some(Arc::from([(0, [0., 0., -5.])]));
        let link = hosted_link(captor.0, host.0, root.resource);
        let mut definitions = vec![Some(definition()); 3];
        definitions[host.index()] = Some(root);
        definitions[victim.index()] = Some(Arc::new(body_with_component_and_carried_loop()?));
        let models = models(&actors, definitions)?;
        let mut prepared = prepare_actors(actors, 1).with_hosted_participants(vec![link])?;
        let action = prepared.resources.actions.insert(crate::tests::action(30));
        crate::tests::assign_action(&mut prepared, captor.index(), action);
        let mut battle = prepared.finish()?;
        battle.set_models(models);
        let frame = battle.step(crate::BattleInput::from(crate::ActionRequest {
            actor: captor,
            target: victim,
            action,
        }))?;
        battle.set_task(
            victim.index(),
            crate::state::ActorTask::Hurt { remaining: 12 },
        );
        battle.capture_contact(captor, victim, frame.actions[0].0, link.anchor)?;
        let placements = battle.models().unwrap().body_placements();
        battle.follow_capture(victim, &placements)?;

        let mut frame = battle.snapshot();
        battle.advance_models(&mut frame, crate::BattleClock::Held, false)?;
        let grip = &frame.models[captor.index()];
        assert_eq!(grip.grounded_host, Some(GroundedHost::Joint(host, 1)));
        let held = &frame.models[victim.index()];
        assert_eq!(
            held.grounded_host,
            Some(GroundedHost::Lift {
                host: captor,
                source: host,
            })
        );
        assert_eq!(held.sole_lift, 5.);
        assert_eq!(
            held.world[3][1],
            frame.actors[victim.index()].position[1] + 5.
        );
        assert_eq!(frame.weapons[0].world, held.world);
    }
    Ok(())
}

#[test]
fn nested_bodies_inherit_sole_lift_with_reversed_links() -> Result<()> {
    let mut root = definition();
    Arc::make_mut(&mut root).sole_points = Some(Arc::from([(0, [0., 0., -5.])]));
    let middle = definition();
    let links = vec![
        hosted_link(2, 1, middle.resource),
        hosted_link(1, 0, root.resource),
    ];
    let actors = vec![actor(), actor(), actor()];
    let models = models(&actors, [Some(root), Some(middle), Some(definition())])?;
    let mut battle = prepare_actors(actors, 1)
        .with_hosted_participants(links)?
        .finish()?;
    battle.set_models(models);
    let mut frame = battle.snapshot();
    battle.advance_models(&mut frame, crate::BattleClock::Held, false)?;
    assert_eq!(frame.models.len(), 3);
    for pair in frame.models.windows(2) {
        assert_eq!(pair[1].sole_lift, 5.);
        assert_eq!(pair[1].world, WeaponAttachment::Bone(1).world(&pair[0]));
    }
    Ok(())
}

#[test]
fn carried_body_inherits_host_sole_correction_until_release() -> Result<()> {
    for lift in [0., 5.] {
        let mut host = definition();
        if lift != 0. {
            Arc::make_mut(&mut host).sole_points = Some(Arc::from([(0, [0., 0., -lift])]));
        }
        let mut child = crate::tests::model_definition(8, [(0, 10.)]);
        child.sole_points = Some(Arc::from([(0, [0., 0., -20.])]));
        let link = hosted_link(1, 0, host.resource);
        let mut actors = vec![actor(), actor()];
        let mut models = models(&actors, [Some(host), Some(Arc::new(child))])?;
        models.begin_draw_movement(&actors, 0);
        actors[0].position = [10., 25., 0.];
        models.finish_draw_movement(&actors);
        let mut battle = prepare_actors(actors, 1)
            .with_hosted_participants(vec![link])?
            .finish()?;
        battle.set_models(models);
        let mut frame = battle.snapshot();
        frame.combat_active = true;
        battle.advance_models(&mut frame, crate::BattleClock::Held, false)?;
        let host = &frame.models[0];
        let child = &frame.models[1];
        assert_eq!(host.world[3][1], lift);
        assert_eq!(child.world, WeaponAttachment::Bone(1).world(host));
        assert_eq!(child.grounded_host, Some(GroundedHost::Joint(link.host, 1)));
        assert!(child.sole_points.is_none());
        let models = battle.models.as_mut().unwrap();
        assert_eq!(models.body_placements()[1].unwrap()[3][1], 28.);
        models.release_hosted_body(link.actor, link.released_hurt)?;
        battle.prepared.hosted_participants.clear();
        battle.advance_models(&mut frame, crate::BattleClock::Held, false)?;
        assert_eq!(frame.models[1].grounded_host, None);
        assert_eq!(frame.models[1].world[3][1], 20.);
    }
    Ok(())
}

#[test]
fn body_gap_uses_posed_spheres_at_current_placement_without_advancing() -> Result<()> {
    let mut definition = (*definition()).clone();
    definition.body_spheres = vec![
        BodySphere {
            bone: 0,
            radius: 1.,
        },
        BodySphere {
            bone: 1,
            radius: 2.,
        },
    ];
    let mut first = actor();
    first.position = [0.; 3];
    let mut second = first.clone();
    second.position = [100., 40., 0.];
    let mut models = models(
        &[first.clone(), second.clone()],
        vec![Some(Arc::new(definition)); 2],
    )?;
    let gap = |first: &Actor, second: &Actor| {
        models
            .body_gap(ActorId(0), first, ActorId(1), second)
            .unwrap()
    };
    assert_eq!(gap(&first, &second), 95.);
    let shown = models.models[0].as_ref().unwrap().shown.clone();
    first.position[0] = 80.;
    first.heading = 180.;
    crate::tests::assert_close(gap(&first, &second), 18., 0.0001);
    first.heading = 0.;
    first.body.scale = 2.;
    assert_eq!(gap(&first, &second), 13.);
    second.position[0] = 80.;
    assert_eq!(gap(&first, &second), 0.01);
    assert_eq!(models.models[0].as_ref().unwrap().shown, shown);
    first.position = [0.; 3];
    first.body.scale = 1.;
    second.position[0] = 100.;
    models.models[0].as_mut().unwrap().animation.clock.rate = 1.;
    models.prepare_approach_geometry(&[first.clone(), second.clone()])?;
    assert_eq!(
        models.approach_gap(ActorId(0), &first, ActorId(1), &second),
        Some(94.)
    );
    assert_eq!(
        models.body_gap(ActorId(0), &first, ActorId(1), &second),
        Some(95.)
    );
    assert_eq!(models.models[0].as_ref().unwrap().shown, shown);
    assert_eq!(models.models[0].as_ref().unwrap().animation.clock.frame, 0.);
    models.finish_approach_queries();
    assert_eq!(
        models.approach_gap(ActorId(0), &first, ActorId(1), &second),
        Some(95.)
    );
    first.hit_stop = 1;
    models.prepare_approach_geometry(&[first.clone(), second.clone()])?;
    assert_eq!(
        models.approach_gap(ActorId(0), &first, ActorId(1), &second),
        Some(95.)
    );
    models.finish_approach_queries();
    Ok(())
}

#[test]
fn affine_root_policy_preserves_translation_observation_and_shear() -> Result<()> {
    let mut definition = (*definition()).clone();
    let motion = Arc::make_mut(definition.motions.get_mut(&0).unwrap());
    let track = &mut motion.tracks[0];
    track.bone = 0;
    *track = serde_json::from_value(serde_json::json!({
        "bone": 0,
        "nodes": [
            {
                "bind": {
                    "translation": [
                        0.0,
                        0.0,
                        0.0
                    ],
                    "rotation": [
                        0.0,
                        0.0,
                        0.0,
                        1.0
                    ],
                    "scale": [
                        1.0,
                        1.0,
                        1.0
                    ]
                },
                "translation": {
                    "interpolation": "Step",
                    "times": [
                        0.0,
                        0.3333333333333333
                    ],
                    "values": [
                        [
                            10.0,
                            20.0,
                            30.0
                        ],
                        [
                            10.0,
                            20.0,
                            30.0
                        ]
                    ]
                },
                "rotation": {
                    "interpolation": "Step",
                    "times": [
                        0.0,
                        0.3333333333333333
                    ],
                    "values": [
                        [
                            0.6613770059156627,
                            0.25016086033996915,
                            0.25016086033996915,
                            0.6613770059156626
                        ],
                        [
                            0.6613770059156627,
                            0.25016086033996915,
                            0.25016086033996915,
                            0.6613770059156626
                        ]
                    ]
                },
                "scale": {
                    "interpolation": "Step",
                    "times": [
                        0.0,
                        0.3333333333333333
                    ],
                    "values": [
                        [
                            1.1327822185373186,
                            1.0,
                            0.8827822185373188
                        ],
                        [
                            1.1327822185373186,
                            1.0,
                            0.8827822185373188
                        ]
                    ]
                }
            },
            {
                "bind": {
                    "translation": [
                        0.0,
                        0.0,
                        0.0
                    ],
                    "rotation": [
                        0.0,
                        0.0,
                        0.0,
                        1.0
                    ],
                    "scale": [
                        1.0,
                        1.0,
                        1.0
                    ]
                },
                "translation": {
                    "interpolation": "Step",
                    "times": [
                        0.0,
                        0.3333333333333333
                    ],
                    "values": [
                        [
                            0.0,
                            0.0,
                            0.0
                        ],
                        [
                            0.0,
                            0.0,
                            0.0
                        ]
                    ]
                },
                "rotation": {
                    "interpolation": "Step",
                    "times": [
                        0.0,
                        0.3333333333333333
                    ],
                    "values": [
                        [
                            -0.6445546065376735,
                            -0.2907737250699674,
                            -0.2907737250699674,
                            0.6445546065376734
                        ],
                        [
                            -0.6445546065376735,
                            -0.2907737250699674,
                            -0.2907737250699674,
                            0.6445546065376734
                        ]
                    ]
                },
                "scale": {
                    "interpolation": "Step",
                    "times": [
                        0.0,
                        0.3333333333333333
                    ],
                    "values": [
                        [
                            1.0,
                            1.0,
                            1.0
                        ],
                        [
                            1.0,
                            1.0,
                            1.0
                        ]
                    ]
                }
            }
        ]
    }))?;
    definition.suppress_root_translation = [false, true, false];
    let subject = actor();
    let model = Model::new(Arc::new(definition), ActorId(0), &subject)?;
    assert_eq!(model.shown.root_translation, [10., 20., 30.]);
    assert_eq!(model.shown.bones[0][3], [10., 0., 30., 1.]);
    for (actual, expected) in model.shown.bones[0][1].into_iter().zip([0.25, 1., 0., 0.]) {
        crate::tests::assert_close(actual, expected, 0.000001);
    }
    Ok(())
}

#[test]
fn hurt_restarts_the_selected_clip_and_preserves_the_contact_frames_drawing_pose() {
    let mut definition = Arc::try_unwrap(definition()).unwrap();
    definition.reactions.hurt = [Some(1), Some(0)];
    Arc::make_mut(&mut Arc::make_mut(definition.motions.get_mut(&1).unwrap()).tracks[0].nodes[0])
        .translation
        .as_mut()
        .unwrap()
        .values = vec![[12., 0., 3.], [22., 0., 3.]];
    let mut actor = actor();
    let mut model = Model::new(Arc::new(definition), ActorId(0), &actor).unwrap();
    let held = model.shown.clone();
    model.hurt(false).unwrap();
    assert_eq!(model.shown, held);
    model.step(&actor, true).unwrap();
    model.step(&actor, true).unwrap();
    assert_eq!(model.shown.bones[1][3][0], 4.);
    let interrupted = model.shown.clone();
    model.hurt(false).unwrap();
    assert_eq!(model.shown, interrupted);
    model.step(&actor, false).unwrap();
    assert_eq!(model.shown.bones, interrupted.bones);
    for _ in 0..6 {
        model.step(&actor, true).unwrap();
    }
    assert_eq!(model.shown.clip, 1);
    assert!(model.shown.frame > 0.);
    model.hurt(false).unwrap(); // Repeated contacts restart the same clip.
    model.step(&actor, true).unwrap();
    assert_eq!(model.shown.frame, 0.);
    model.hurt(true).unwrap();
    model.step(&actor, true).unwrap();
    assert_eq!(model.shown.clip, 0);
    actor.position = [100., 20., 30.];
    actor.reaction.direction = [0., 0., 1.];
    for (remaining, offset) in (0..=10)
        .rev()
        .zip([0., 36., 0., 28., 0., 20., 0., 12., 0., 4., 0.])
    {
        actor.reaction.hit_shake_ticks = remaining;
        model.step(&actor, false).unwrap();
        assert_eq!(model.shown.world[3], [100., 20., 30. + offset, 1.]);
        assert_eq!(actor.position, [100., 20., 30.]);
    }
    actor.reaction.direction = [0.; 3];
    actor.reaction.hit_shake_ticks = 9;
    model.step(&actor, false).unwrap();
    assert_eq!(model.shown.world[3], [136., 20., 30., 1.]);
}

#[test]
fn absent_reaction_slots_preserve_playback_and_declared_missing_clips_fail() {
    let mut definition = Arc::try_unwrap(definition()).unwrap();
    definition.initial.rate = 0.5;
    definition.reactions.hurt = [None, Some(1)];
    Arc::make_mut(&mut Arc::make_mut(definition.motions.get_mut(&1).unwrap()).tracks[0].nodes[0])
        .translation
        .as_mut()
        .unwrap()
        .values = vec![[20., 0., 3.]; 2];
    definition.reactions.guard = [Some(1), None];
    let actor = actor();
    let mut model = Model::new(Arc::new(definition.clone()), ActorId(0), &actor).unwrap();
    model.hurt(false).unwrap();
    let mut airborne = actor.clone();
    airborne.position[1] = 50.;
    model
        .settle(&airborne, crate::Activity::Guarding, &mut false)
        .unwrap();
    model.step(&actor, true).unwrap();
    assert_eq!((model.shown.clip, model.shown.frame), (0, 1.));
    let mut transformed = model.clone();
    transformed.set_motion_aliases([(0, Some(1))].into());
    transformed.step(&actor, true).unwrap();
    assert_eq!((transformed.shown.clip, transformed.shown.frame), (0, 1.5));
    assert_eq!(transformed.shown.bones[1][3][0], 20.);
    transformed
        .play_part(
            MotionBinding {
                model: ResourceId(7),
                clip: 0,
            },
            Pose {
                blend: 0,
                ..Default::default()
            },
            vec![1],
        )
        .unwrap();
    transformed.set_motion_aliases([(0, None), (1, None)].into());
    transformed
        .play(
            MotionBinding {
                model: ResourceId(7),
                clip: 0,
            },
            0.,
            0.5,
            false,
            0,
        )
        .unwrap();
    transformed.hurt(true).unwrap();
    transformed
        .settle(&actor, crate::Activity::Guarding, &mut false)
        .unwrap();
    transformed.step(&actor, true).unwrap();
    assert_eq!((transformed.shown.clip, transformed.shown.frame), (0, 2.));
    assert_eq!(transformed.shown.bones[1][3][0], 20.);
    model.hurt(true).unwrap();
    model.step(&actor, true).unwrap();
    assert_eq!((model.shown.clip, model.shown.frame), (1, 0.));
    definition.reactions.guard = [Some(99), None];
    assert!(Model::new(Arc::new(definition), ActorId(0), &actor).is_err());
}

#[test]
fn reaction_poses_follow_native_state_and_keep_active_clocks() -> Result<()> {
    use crate::{Activity, RecoilKind};
    let mut definition = (*definition()).clone();
    definition.idle_motions = [Some(0); 2];
    for clip in 41..=47 {
        definition
            .motions
            .insert(clip, definition.motions[&1].clone());
    }
    definition.reactions = crate::ReactionMotions {
        hurt: [Some(41), Some(42)],
        guard: [Some(41), Some(42)],
        stunned: Some(43),
        jump: Some(44),
        backstep: Some(45),
        taunt: Some(46),
        returning: Some(44),
        stopping: Some(47),
        chant: Some(43),
        chant_rate: 1.,
        chant_loop_start: 2.,
        cast: Some(42),
        rising: Some(44),
        rising_blend: 4,
        falling: Some(45),
        falling_blend: 16,
        down: Some(46),
        get_up: Some(47),
        ..Default::default()
    };
    let mut actor = actor();
    let definition = Arc::new(definition);
    let mut model = Model::new(Arc::clone(&definition), ActorId(0), &actor)?;
    model.settle(&actor, Activity::Guarding, &mut false)?;
    model.step(&actor, true)?;
    let frame = model.shown.clone();
    model.settle(&actor, Activity::Guarding, &mut false)?;
    model.step(&actor, false)?;
    assert_eq!(model.shown, frame, "held guard keeps its playback");
    assert_eq!(frame.clip, 41);

    actor.position[1] = 50.;
    model.settle(&actor, Activity::Guarding, &mut false)?;
    assert_eq!(model.clip, 42);
    let hurt_battle = |vertical, falling_blend| -> Result<crate::Battle> {
        let mut owner = actor.clone();
        owner.position[1] = 1000.;
        let mut definition = (*definition).clone();
        definition.reactions.falling_blend = falling_blend;
        let mut battle = prepare_actors(vec![owner], 1).finish()?;
        battle.set_models(crate::Models::new(
            battle.actors(),
            vec![Some(Arc::new(definition))],
            Default::default(),
            Default::default(),
        )?);
        battle.begin_hurt(ActorId(0), 100, &mut Vec::new());
        battle.actors[0].reaction.recoil.kind = RecoilKind::Launched;
        battle.actors[0].movement.vertical = vertical;
        battle.actors[0].movement.gravity = 0.;
        Ok(battle)
    };
    let step = |battle: &mut crate::Battle, paused| -> Result<crate::BattleFrame> {
        let mut frame = battle.step(crate::BattleInput {
            paused,
            ..Default::default()
        })?;
        battle.advance_models(&mut frame, crate::BattleClock::Running, true)?;
        Ok(frame)
    };
    for (kind, vertical, clip, blend) in [
        (RecoilKind::Launched, 3., 44, 4),
        (RecoilKind::Launched, -3., 45, 16),
        (RecoilKind::Launched, -3., 45, 12),
        (RecoilKind::Down, 3., 42, 8),
        (RecoilKind::Down, 0., 42, 8),
    ] {
        let mut battle = hurt_battle(vertical, blend)?;
        battle.actors[0].reaction.recoil.kind = kind;
        for age in 0..=blend {
            let frame = step(&mut battle, false)?;
            let pose = &frame.models[0];
            assert_eq!((pose.clip, pose.frame), (clip, 0.));
            assert_eq!(pose.blend_weight, f32::from(age) / f32::from(blend + 1));
            let held = step(&mut battle, true)?;
            assert_eq!(held.models, frame.models, "paused reaction keeps its blend");
        }
        let frame = step(&mut battle, false)?;
        assert_eq!(
            (frame.models[0].frame, frame.models[0].blend_weight),
            (0.5, 1.)
        );
    }
    let mut battle = hurt_battle(0., 16)?;
    battle.model_requests.push(crate::ModelRequest::Hurt {
        actor: ActorId(0),
        alternate: false,
    });
    let mut contact = battle.publish(Vec::new());
    battle.advance_models(&mut contact, crate::BattleClock::Running, true)?;
    assert_eq!(contact.models[0].clip, 41, "contact owns its hurt pose");
    battle.actors[0].movement.gravity = crate::movement::GRAVITY;
    assert_eq!(
        step(&mut battle, false)?.models[0].clip,
        41,
        "zero velocity keeps hurt"
    );
    assert_eq!(
        step(&mut battle, false)?.models[0].clip,
        45,
        "falling follows negative velocity"
    );
    for (finished, height, expected) in [(false, 0., 42), (true, 0., 46), (true, 10., 42)] {
        let mut battle = hurt_battle(0., 16)?;
        battle.actors[0].position[1] = height;
        battle.actors[0].reaction.recoil.kind = RecoilKind::Down;
        battle.actors[0].reaction.recoil.delay = 2;
        battle.actors[0].reaction.recoil.pending = [6., 0.];
        battle.actors[0].reaction.direction = [1., 0., 0.];
        let start_x = battle.actors[0].position[0];
        let model = battle.models.as_mut().unwrap().models[0].as_mut().unwrap();
        let motion = MotionBinding {
            model: definition.resource,
            clip: 41,
        };
        let start = if finished {
            model.duration(motion)?
        } else {
            0.
        };
        model.play(motion, start, 0.5, false, 0)?;
        model.step(&battle.actors[0], true)?;
        model.step(&battle.actors[0], true)?;
        assert_eq!(step(&mut battle, false)?.models[0].clip, 41);
        let released = step(&mut battle, false)?;
        assert_eq!(
            (released.models[0].clip, released.models[0].frame),
            (expected, 0.),
            "grounded knockdown keeps completed outgoing pose readiness"
        );
        assert_eq!(battle.actors[0].position[0], start_x + 6.);
    }
    model.settle(&actor, Activity::KnockedDown, &mut false)?;
    assert_eq!(model.clip, 42, "airborne knockdown waits for landing");

    actor.position[1] = 0.;
    for (kind, blend) in [(RecoilKind::Down, 12), (RecoilKind::SettledLaunch, 4)] {
        actor.reaction.recoil.kind = kind;
        model.hurt(false)?;
        model.set_end(3.)?;
        for frame in [0., 0., 0., 0., 0., 0.5, 1., 1.5, 2., 2.5, 3.] {
            model.settle(&actor, Activity::KnockedDown, &mut true)?;
            model.step(&actor, true)?;
            assert_eq!((model.clip, model.shown.frame), (41, frame));
        }
        model.settle(&actor, Activity::KnockedDown, &mut false)?;
        assert_eq!(model.clip, 41, "paused final sample retains the hit pose");
        model.settle(&actor, Activity::KnockedDown, &mut true)?;
        assert_eq!(model.clip, 46);
        for _ in 0..=blend {
            model.step(&actor, true)?;
            assert_eq!(model.shown.frame, 0.);
            model.settle(&actor, Activity::KnockedDown, &mut false)?;
        }
        model.step(&actor, true)?;
        assert_eq!(model.shown.frame, 0.5);
        model.settle(&actor, Activity::GettingUp, &mut false)?;
        assert_eq!(model.clip, 47);
        for frame in [0., 0., 0., 0., 0., 0.5] {
            model.step(&actor, true)?;
            assert_eq!(model.shown.frame, frame);
        }
    }
    let mut fallback = (*definition).clone();
    fallback.reactions.down = None;
    fallback.reactions.stagger_down = Some(46);
    actor.reaction.recoil.kind = RecoilKind::LandingLaunch;
    let mut fallback_models = Models::new(
        &[actor.clone()],
        vec![Some(Arc::new(fallback))],
        Default::default(),
        Default::default(),
    )?;
    let fallback_model = fallback_models.models[0].as_mut().unwrap();
    fallback_model.settle(&actor, Activity::KnockedDown, &mut false)?;
    for _ in 0..5 {
        fallback_model.step(&actor, true)?;
    }
    assert_eq!(
        fallback_model.clip, 46,
        "missing down pose uses the visual fallback"
    );
    assert!(
        !fallback_models.down_pose_ready(ActorId(0)),
        "fallback does not admit landing damage"
    );

    for get_up in [None, Some(47)] {
        let mut recovery_definition = (*definition).clone();
        recovery_definition.reactions.get_up = get_up;
        let mut recovery_actor = actor.clone();
        recovery_actor.reaction.recoil.kind = RecoilKind::Normal;
        let mut recovery = prepare_actors(vec![recovery_actor], 1).finish()?;
        recovery.set_models(crate::Models::new(
            recovery.actors(),
            vec![Some(Arc::new(recovery_definition))],
            Default::default(),
            Default::default(),
        )?);
        recovery.actors[0].reaction.recoil.kind = RecoilKind::SettledLaunch;
        recovery.enter_get_up(ActorId(0));
        crate::tests::step_idle(&mut recovery, crate::knockdown::GET_UP_DURATION)?;
        if get_up.is_some() {
            assert_eq!(recovery.activity(ActorId(0)), Activity::GettingUp);
            let before = recovery.snapshot();
            recovery.step(crate::BattleInput {
                paused: true,
                ..Default::default()
            })?;
            assert_eq!(recovery.snapshot().models, before.models);
            assert_eq!(recovery.activity(ActorId(0)), Activity::GettingUp);
            for _ in 0..60 {
                recovery.step(crate::BattleInput::default())?;
                let motion = recovery
                    .models
                    .as_ref()
                    .unwrap()
                    .main_motion_observation(ActorId(0))
                    .unwrap();
                assert_eq!(motion.clip, 47);
                if motion.finished {
                    assert_eq!(motion.frame, motion.end);
                    assert_eq!(recovery.activity(ActorId(0)), Activity::Idle);
                    break;
                }
                assert_eq!(recovery.activity(ActorId(0)), Activity::GettingUp);
            }
            assert_eq!(recovery.activity(ActorId(0)), Activity::Idle);
            recovery.step(crate::BattleInput::default())?;
            let idle = recovery
                .models()
                .unwrap()
                .main_motion_observation(ActorId(0))
                .unwrap();
            assert_eq!((idle.clip, idle.frame, idle.finished), (0, 0., false));
        }
        assert_eq!(recovery.activity(ActorId(0)), Activity::Idle);
    }
    actor.reaction.recoil.kind = RecoilKind::Normal;
    let mut common_definition = (*definition).clone();
    common_definition
        .weapons
        .push(Arc::new(WeaponDefinition::body(
            None,
            vec![WeaponLayerDefinition {
                resource: ResourceId(8),
                skeleton: definition.skeleton.clone(),
                motions: definition
                    .motions
                    .iter()
                    .map(|(&clip, motion)| (clip + 60, motion.clone()))
                    .collect(),
                playback: WeaponPlayback::Body {
                    offset: 60,
                    initial: Playback {
                        clip: 60,
                        ..definition.initial
                    },
                },
                secondary_motion: vec![],
                texture_animation: None,
            }],
        )?));
    let mut models = crate::Models::new(
        std::slice::from_ref(&actor),
        vec![Some(Arc::new(common_definition))],
        Default::default(),
        Default::default(),
    )?;
    let base = prepare_actors(vec![actor], 1).finish()?.snapshot();
    for (pose, clip) in [
        (crate::CommonPose::Jump, 44),
        (crate::CommonPose::Backstep, 45),
        (crate::CommonPose::Taunt, 46),
        (crate::CommonPose::Returning, 44),
        (crate::CommonPose::Stopping, 47),
        (crate::CommonPose::Chant, 43),
        (crate::CommonPose::Cast, 42),
    ] {
        let mut frame = base.clone();
        frame.model_requests.push(crate::ModelRequest::Common {
            actor: ActorId(0),
            pose,
        });
        models.advance(&mut frame, crate::BattleClock::Running, false)?;
        assert_eq!(
            models.main_motion_observation(ActorId(0)).unwrap().clip,
            clip
        );
        if pose == crate::CommonPose::Chant {
            let observed = models.main_motion_observation(ActorId(0)).unwrap();
            assert_eq!((observed.rate, observed.loop_start), (1., 2.));
            let model = models.models[0].as_mut().unwrap();
            for _ in 0..8 {
                model.step(&base.actors[0], true)?;
                assert_eq!(model.shown.frame, 0.);
                assert_eq!(model.weapon_frames()[0].frame, 0.);
            }
            for expected in (1..=10).map(|frame| frame as f32).chain([3.]) {
                model.step(&base.actors[0], true)?;
                assert_eq!(model.shown.frame, expected);
                assert_eq!(model.weapon_frames()[0].frame, expected);
            }
        }
    }
    let mut frame = base.clone();
    frame.actors[0].activity = Activity::Recovering;
    frame.actors[0].movement.vertical = 0.;
    for update in 1..=100 {
        frame.update = update;
        models.advance(&mut frame, crate::BattleClock::Running, true)?;
    }
    let pose = models.main_motion_observation(ActorId(0)).unwrap();
    assert_eq!(pose.clip, 42);
    assert_eq!(pose.frame, pose.end, "sustained cast retains its endpoint");
    frame.actors[0].activity = Activity::Hurt;
    frame.model_requests.push(crate::ModelRequest::Hurt {
        actor: ActorId(0),
        alternate: false,
    });
    models.advance(&mut frame, crate::BattleClock::Running, true)?;
    assert_eq!(models.main_motion_observation(ActorId(0)).unwrap().clip, 41);
    frame.actors[0].activity = Activity::Idle;
    models.advance(&mut frame, crate::BattleClock::Running, true)?;
    assert_eq!(
        models.main_motion_observation(ActorId(0)).unwrap().clip,
        41,
        "idle availability does not cut off the new hurt pose"
    );
    Ok(())
}

#[test]
fn sparse_clips_retain_omitted_channels_and_restore_untracked_secondary_targets() {
    let mut definition = (*definition()).clone();
    // The hand and cloth guide start at the same authored offset.
    let mut guide = definition.skeleton.bones[1].clone();
    guide.name = "cloth guide".into();
    definition.skeleton.bones.push(guide);
    definition.secondary_motion.push(secondary_chain([0, 2]));
    let mut sparse = (*definition.motions[&1]).clone();
    let hand = Arc::make_mut(&mut sparse.tracks[0].nodes[0]);
    hand.translation = None;
    hand.rotation = Some(Channel {
        interpolation: Interpolation::Linear,
        times: vec![0., 10. / 30.],
        values: vec![[0., 0., 0., 1.], [0., 0., 1., 0.]],
    });
    // Start the chain root at the rotated endpoint, with its guide displaced.
    definition.initial.frame = 10.;
    let mut root_track = sparse.tracks[0].clone();
    root_track.bone = 0;
    let initial = Arc::make_mut(definition.motions.get_mut(&0).unwrap());
    let mut guide_track = initial.tracks[0].clone();
    guide_track.bone = 2;
    initial.tracks.extend([root_track, guide_track]);
    definition.motions.insert(2, Arc::new(sparse));
    definition.motions.insert(
        3,
        Motion {
            duration_frames: 10.,
            tracks: vec![],
        }
        .into(),
    );
    let definition = Arc::new(definition);
    let subject = actor();
    let chain_targets = |model: &Model| [0, 2].map(|bone| model.animation.local[bone].matrix());
    let rest = [0, 2].map(|bone| definition.skeleton.bones[bone].bind.matrix());
    for (blend, translations) in [
        (0, [12.; 10]),
        (4, [12., 10., 8., 6., 4., 4., 4., 4., 4., 4.]),
    ] {
        let mut model = Model::new(Arc::clone(&definition), ActorId(0), &subject).unwrap();
        let outgoing = chain_targets(&model);
        assert_ne!(outgoing[0], rest[0]);
        assert_ne!(outgoing[1], rest[1]);
        let rotation = model.animation.local[1].matrix()[0];
        model
            .play(
                MotionBinding {
                    model: ResourceId(7),
                    clip: 2,
                },
                0.,
                0.5,
                false,
                blend,
            )
            .unwrap();
        // Blending approaches the bind translation; subsequent sparse samples
        // retain its last mixed value. Without a blend, it never changes.
        for (step, x) in translations.into_iter().enumerate() {
            model.step(&subject, true).unwrap();
            crate::tests::assert_vector_close::<3>(
                model.animation.local[1].translation(),
                [x, 0., 3.],
                0.00001,
            );
            // After the replacement tick, the solver immediately targets bind.
            assert_eq!(
                chain_targets(&model),
                if step == 0 { outgoing } else { rest }
            );
        }
        assert_ne!(model.animation.local[1].matrix()[0], rotation);
        // A whole omitted hand track retains its pose even during a new blend.
        let retained = model.shown.bones[1];
        model
            .play(
                MotionBinding {
                    model: ResourceId(7),
                    clip: 3,
                },
                0.,
                0.5,
                false,
                blend,
            )
            .unwrap();
        for _ in 0..u16::from(blend) + 2 {
            model.step(&subject, true).unwrap();
            assert_eq!(model.shown.bones[1], retained);
        }
        // A later authored translation replaces the retained channel normally.
        model
            .play(
                MotionBinding {
                    model: ResourceId(7),
                    clip: 1,
                },
                0.,
                0.5,
                false,
                0,
            )
            .unwrap();
        model.step(&subject, true).unwrap();
        assert_eq!(model.shown.bones[1], retained);
        model.step(&subject, true).unwrap();
        assert_eq!(model.shown.bones[1][3][0], 2.5);
    }
}

#[test]
fn selected_clip_holds_its_start_frame_through_blending() -> Result<()> {
    let actor = actor();
    // Replacement starts retain the outgoing sample. Held blend samples then
    // approach the next pose; pausing preserves both clock and visible pose.
    for (blend, weights) in [
        (0, &[1.][..]),
        (1, &[1.][..]),
        (2, &[0., 1. / 3., 2. / 3.][..]),
        (4, &[0., 0.2, 0.4, 0.6, 0.8][..]),
    ] {
        let mut model = Model::new(definition(), ActorId(0), &actor)?;
        let outgoing = model.shown.bones.clone();
        model.play(
            MotionBinding {
                model: ResourceId(7),
                clip: 1,
            },
            3.,
            0.5,
            false,
            blend,
        )?;
        for &weight in weights {
            model.step(&actor, true)?;
            assert_eq!(model.shown.frame, 3.);
            assert_eq!(model.shown.blend_weight, weight);
            if blend == 0 {
                assert_eq!(model.shown.bones, outgoing);
            } else {
                assert!((model.shown.bones[1][3][0] - (2. + 3. * weight)).abs() < 0.00001);
            }
            let held = model.shown.clone();
            model.step(&actor, false)?;
            assert_eq!(model.shown, held);
        }
        model.step(&actor, true)?;
        assert_eq!(model.shown.frame, 3.5);
        assert_eq!(model.shown.blend_weight, 1.);
        assert_eq!(model.shown.bones[1][3][0], 5.5);
    }
    let mut model = Model::new(definition(), ActorId(0), &actor)?;
    model.play(
        MotionBinding {
            model: ResourceId(7),
            clip: 1,
        },
        3.5,
        0.5,
        false,
        0,
    )?;
    model.step(&actor, true)?;
    model.set_rate(0.)?;
    model.step(&actor, true)?;
    assert_eq!(
        (
            model.shown.clip,
            model.shown.frame,
            model.shown.blend_weight
        ),
        (1, 3.5, 1.)
    );
    model.set_rate(0.25)?;
    model.step(&actor, true)?;
    assert_eq!(model.shown.frame, 3.75);
    // Stored finishers retain their authored slow motion, rather than freezing.
    model.set_rate(0.005)?;
    model.step(&actor, true)?;
    assert!((model.shown.frame - 3.755).abs() < 0.000001);
    model.play(
        MotionBinding {
            model: ResourceId(7),
            clip: 1,
        },
        3.755,
        -0.005,
        false,
        0,
    )?;
    model.step(&actor, true)?;
    model.step(&actor, true)?;
    assert!((model.shown.frame - 3.75).abs() < 0.000001);
    assert!(model.set_rate(f32::NAN).is_err());
    Ok(())
}

fn with_linked_body(mut body: ModelDefinition) -> Result<Arc<ModelDefinition>> {
    body.reactions.blend_from_current_pose = true;
    body.weapons.push(Arc::new(WeaponDefinition::body(
        None,
        vec![WeaponLayerDefinition {
            resource: ResourceId(8),
            skeleton: body.skeleton.clone(),
            motions: body.motions.clone(),
            playback: WeaponPlayback::Body {
                offset: 0,
                initial: body.initial,
            },
            secondary_motion: body.secondary_motion.clone(),
            texture_animation: Some(WeaponTextureAnimation::Scroll {
                texture: 0,
                initial: [0; 2],
                step: [1, 0],
            }),
        }],
    )?));
    Ok(Arc::new(body))
}

#[test]
fn held_body_rate_reaches_linked_layers_before_an_outgoing_sample() -> Result<()> {
    let actor = actor();
    for linked in [false, true] {
        let mut definition = body_with_component_and_carried_loop()?;
        definition.reactions.blend_from_current_pose = linked;
        let mut model = Model::new(Arc::new(definition), ActorId(0), &actor)?;
        model.set_rate(0.)?;
        assert_eq!(
            model.weapons[0].body_clocks().next().unwrap().rate,
            if linked { 0. } else { 0.5 }
        );
        model.advance_outgoing(&mut true)?;
        model.play(
            MotionBinding {
                model: ResourceId(7),
                clip: 1,
            },
            8.,
            0.,
            false,
            4,
        )?;
        for expected in [2.5, 4.] {
            model.step(&actor, true)?;
            let layers = model.weapon_frames();
            crate::tests::assert_close(model.shown.bones[1][3][0], expected, 0.00001);
            assert_eq!(layers[0].bones[1], model.shown.bones[1]);
            assert!(layers[1].frame > 0.);
        }
    }
    Ok(())
}

#[test]
fn linked_body_keeps_the_last_authored_chain_target_across_an_omitted_clip() -> Result<()> {
    let actor = actor();
    let mut body = secondary_definition();
    body.initial.frame = 7.;
    Arc::make_mut(body.motions.get_mut(&1).unwrap())
        .tracks
        .clear();
    let binding = |clip| MotionBinding {
        model: ResourceId(7),
        clip,
    };
    let mut model = Model::new(with_linked_body(body)?, ActorId(0), &actor)?;
    model.play(binding(1), 0., 0., false, 4)?;
    for _ in 0..=4 {
        model.step(&actor, true)?;
    }
    // The outgoing visit samples the omitted track at full weight.
    model.advance_outgoing(&mut true)?;
    model.play(binding(0), 2., 0., false, 4)?;
    // The rest pose is visible first, then both targets blend from 9 toward 4.
    for expected in [2., 8.] {
        model.step(&actor, true)?;
        let layer = model.weapons[0].body_poses().next().unwrap();
        crate::tests::assert_close(layer.local[1].translation()[0], expected, 0.00001);
        assert_eq!(layer.local[1].value(), model.animation.local[1].value());
    }
    Ok(())
}

#[test]
fn linked_body_follows_late_replacements_and_extra_action_visits() -> Result<()> {
    use UpdatePhase::*;
    let mut battle = crate::tests::prepared(vec![actor()], 1).finish()?;
    let mut models = models(
        battle.actors(),
        [Some(with_linked_body((*definition()).clone())?)],
    )?;
    let mut frame = battle.publish(Vec::new());
    let play = |frame| ModelRequest::Play {
        actor: ActorId(0),
        motion: MotionBinding {
            model: ResourceId(7),
            clip: 1,
        },
        pose: Pose {
            frame,
            rate: 0.,
            ..Default::default()
        },
    };
    // Each ordinary visit advances texture time once. A request between the
    // two contact passes must use the geometry visit's outgoing sample.
    let initial_tick = models.models[0].as_ref().unwrap().shown.texture_tick;
    for (start, finish, early, late, expected, ticks) in [
        (PoseOnly, FinishPose, Some(8.), None, 2., 1),
        (PoseOnly, FinishPose, None, Some(1.), 3.6, 2),
        (ActionPose, ActionFinish, None, None, 3.48, 2),
        (PoseOnly, FinishPose, None, None, 3.36, 3),
    ] {
        if start == PoseOnly {
            frame.update += 1;
        }
        for (phase, request) in [(start, early), (finish, late)] {
            frame.model_requests.extend(request.map(play));
            models.advance_for_contacts(
                &mut frame,
                crate::BattleClock::Running,
                false,
                phase,
                &[],
            )?;
        }
        let model = models.models[0].as_ref().unwrap();
        let layer = &model.weapon_frames()[0];
        crate::tests::assert_close(model.shown.bones[1][3][0], expected, 0.00001);
        assert_eq!(layer.bones[1], model.shown.bones[1]);
        let texture = layer.texture.unwrap().scroll_position.unwrap()[0];
        assert_eq!(texture, initial_tick as i64 + ticks);
    }
    Ok(())
}

fn body_with_mapped_weapons() -> Result<Arc<ModelDefinition>> {
    let mut body = with_linked_body((*definition()).clone())?;
    // Owner-linked equipment blends on body changes but keeps an independent clock.
    let owner = WeaponLayerDefinition {
        resource: ResourceId(9),
        playback: WeaponPlayback::Owner {
            offset: 0,
            fallback: 0,
            initial: body.initial,
        },
        ..body.weapons[0].layers[0].clone()
    };
    Arc::make_mut(&mut body)
        .weapons
        .push(Arc::new(WeaponDefinition::new(
            WeaponSlot(0),
            0,
            vec![owner],
            vec![],
        )?));
    Ok(body)
}

#[test]
fn unison_restore_keeps_a_linked_body_on_the_outgoing_pose() -> Result<()> {
    let actor = crate::tests::actor(Side::Enemy);
    let binding = MotionBinding {
        model: ResourceId(7),
        clip: 1,
    };
    for (linked, expected) in [(false, 2.2), (true, 3.48)] {
        let mut body = body_with_mapped_weapons()?;
        Arc::make_mut(&mut body).reactions.blend_from_current_pose = linked;
        let mut models = models(std::slice::from_ref(&actor), [Some(body)])?;
        let ordinary = models.models[0].as_ref().unwrap().weapon_frames();
        models.begin_unison_weapons();
        let model = models.models[0].as_mut().unwrap();
        model.play(binding, 8., 0., false, 4)?;
        model.step(&actor, true)?;
        model.step(&actor, true)?;
        crate::tests::assert_close(model.shown.bones[1][3][0], 3.6, 0.00001);
        model.weapon_visible(None, false)?;
        model.weapon_visible(Some(WeaponSlot(0)), false)?;
        models.end_unison_weapons();

        // Interrupt the hit blend. The first step toward 3 starts from the
        // current pose (3.6) on linked bodies or the old baseline (2).
        let model = models.models[0].as_mut().unwrap();
        assert_eq!(model.weapons.len(), 2);
        for (layer, saved) in model.weapon_frames().iter().zip(&ordinary) {
            assert!(layer.visible);
            assert_eq!(layer.texture, saved.texture);
            if linked {
                assert_eq!(layer.bones[1], model.shown.bones[1]);
            }
        }
        model.play(binding, 1., 0., false, 4)?;
        model.step(&actor, false)?;
        model.step(&actor, true)?;
        crate::tests::assert_close(model.shown.bones[1][3][0], expected, 0.00001);
        for layer in model.weapon_frames() {
            assert!(layer.visible);
            assert_eq!(layer.bones[1], model.shown.bones[1]);
        }
    }
    Ok(())
}

#[test]
fn replacement_can_continue_from_an_interrupted_body_blend() -> Result<()> {
    let actor = actor();
    let binding = MotionBinding {
        model: ResourceId(7),
        clip: 1,
    };
    let body = body_with_mapped_weapons()?;
    // Include the last blended sample. The clock stops reporting a blend
    // one update before the body reaches the destination pose.
    for (elapsed, mut advance) in [(1, false), (3, true)] {
        let mut model = Model::new(body.clone(), ActorId(0), &actor)?;
        model.play(binding, 8., 0., false, 4)?;
        for _ in 0..=elapsed {
            model.step(&actor, true)?;
        }
        model.advance_outgoing(&mut advance)?;
        let held = model.animation.local[1].translation()[0];
        assert!(held > 2. && held < 10.);
        model.play(binding, 1., 0., false, 4)?;
        model.step(&actor, false)?;
        assert_eq!(model.shown.bones[1][3][0], held);
        for frame in model.weapon_frames() {
            assert_eq!(frame.bones[1][3][0], held);
        }
        for tick in 1..=5 {
            model.step(&actor, true)?;
            let expected = held + (3. - held) * tick as f32 / 5.;
            assert!((model.shown.bones[1][3][0] - expected).abs() < 0.00001);
            for frame in model.weapon_frames() {
                assert_eq!(frame.bones[1], model.shown.bones[1]);
            }
        }
    }
    Ok(())
}

#[test]
fn replacement_during_blend_retains_its_baseline_and_reaches_each_endpoint() -> Result<()> {
    let actor = actor();
    let binding = MotionBinding {
        model: ResourceId(7),
        clip: 1,
    };
    for elapsed in [1, 4] {
        let mut model = Model::new(definition(), ActorId(0), &actor)?;
        model.play(binding, 8., 0.5, false, 4)?;
        for _ in 0..=elapsed {
            model.step(&actor, true)?;
        }
        assert!(model.shown.bones[1][3][0] > 2.);
        let mut baseline = 2.;
        for frame in [4., 1.] {
            let held = model.shown.clone();
            model.play(binding, frame, 0., false, 4)?;
            assert_eq!(model.shown, held);
            model.step(&actor, false)?;
            assert_eq!(model.shown.bones, held.bones);
            let endpoint = 2. + frame;
            let mut previous = baseline;
            for update in 1..=5 {
                model.step(&actor, true)?;
                let current = model.shown.bones[1][3][0];
                let expected = baseline + (endpoint - baseline) * update as f32 / 5.;
                assert!((current - expected).abs() < 0.00001);
                assert!((current - endpoint).abs() <= (previous - endpoint).abs() + 0.00001);
                previous = current;
            }
            assert!((previous - endpoint).abs() < 0.00001);
            baseline = endpoint;
        }
    }
    // Replacement requests finish the outgoing pose once when its clock runs.
    // Held, hit-stopped, resuming, and already published updates cannot add a tick.
    for (clock, paused, resuming, already_advanced, expected_x) in [
        (crate::BattleClock::Running, false, false, false, 5.5),
        (crate::BattleClock::Held, false, false, false, 5.),
        (crate::BattleClock::Running, true, false, false, 5.),
        (crate::BattleClock::Running, false, true, false, 5.),
        (crate::BattleClock::Running, false, false, true, 5.5),
    ] {
        for blend in [0, 1, 2] {
            let mut battle = crate::tests::prepared(vec![actor.clone()], 1).finish()?;
            let mut definition = (*definition()).clone();
            definition.initial = Playback {
                clip: 1,
                frame: 3.,
                rate: 0.,
                repeat: false,
            };
            definition.weapons.push(Arc::new(WeaponDefinition::new(
                WeaponSlot(0),
                0,
                vec![WeaponLayerDefinition {
                    resource: ResourceId(8),
                    skeleton: definition.skeleton.clone(),
                    motions: definition.motions.clone(),
                    playback: WeaponPlayback::Owner {
                        offset: 0,
                        fallback: 0,
                        initial: Playback {
                            rate: 0.5,
                            ..definition.initial
                        },
                    },
                    secondary_motion: vec![],
                    texture_animation: None,
                }],
                vec![],
            )?));
            let mut models = models(battle.actors(), [Some(Arc::new(definition))])?;
            models.models[0].as_mut().unwrap().set_rate(0.5)?;
            let mut frame = battle.publish(Vec::new());
            if resuming {
                frame.paused_actors.push(ActorId(0));
            }
            models.advance(
                &mut frame,
                if resuming {
                    crate::BattleClock::Running
                } else {
                    crate::BattleClock::Held
                },
                false,
            )?;
            frame.update += 1;
            frame.paused_actors.clear();
            if paused {
                frame.paused_actors.push(ActorId(0));
            }
            if already_advanced {
                models.advance(&mut frame, clock, false)?;
            }
            for start in [8., 4.] {
                frame.model_requests.push(ModelRequest::Play {
                    actor: ActorId(0),
                    motion: MotionBinding {
                        model: ResourceId(7),
                        clip: 0,
                    },
                    pose: Pose {
                        frame: start,
                        blend,
                        ..Default::default()
                    },
                });
            }
            models.advance(&mut frame, clock, false)?;
            assert_eq!(frame.models[0].frame, 4.);
            assert_eq!(
                frame.models[0].blend_weight,
                if blend <= 1 { 1. } else { 0. }
            );
            assert_eq!(
                frame.models[0].bones[1][3][0],
                if blend == 1 { 6. } else { expected_x }
            );
            assert_eq!(
                frame.weapons[0].bones[1][3][0],
                frame.models[0].bones[1][3][0]
            );
            let shown = frame.models[0].clone();
            models.advance(&mut frame, clock, false)?;
            assert_eq!(frame.models[0], shown);
            if blend <= 1 {
                frame.update += 1;
                frame.paused_actors.clear();
                models.advance(&mut frame, crate::BattleClock::Running, false)?;
                if paused {
                    assert_eq!(frame.models[0].frame, 4.);
                    frame.update += 1;
                    models.advance(&mut frame, crate::BattleClock::Running, false)?;
                }
                assert_eq!(frame.models[0].frame, 4.5);
                assert_eq!(frame.models[0].bones[1][3][0], 6.5);
            }
        }
    }
    Ok(())
}

#[test]
fn invalid_playback_is_rejected_before_replacing_a_visible_pose() -> Result<()> {
    let actor = actor();
    let mut model = Model::new(definition(), ActorId(0), &actor)?;
    for (frame, rate, duration) in [
        (f32::NAN, 0.5, 10.),
        (0., 1e-14, 10.),
        (0., f32::INFINITY, 10.),
        (0., 5., 10.),
        (0., -5., 10.),
        (0., 0.5, 4000.),
    ] {
        let mut invalid = (*definition()).clone();
        invalid.initial.frame = frame;
        invalid.initial.rate = rate;
        Arc::make_mut(invalid.motions.get_mut(&0).unwrap()).duration_frames = duration;
        assert!(Model::new(Arc::new(invalid), ActorId(0), &actor).is_err());
        if duration == 10. {
            let before = model.shown.clone();
            assert!(
                model
                    .play(
                        MotionBinding {
                            model: ResourceId(7),
                            clip: 1
                        },
                        frame,
                        rate,
                        false,
                        4
                    )
                    .is_err()
            );
            assert_eq!(model.shown, before);
        }
    }
    Ok(())
}

#[test]
fn resting_pose_uses_health_and_keeps_actions_and_active_idle_clocks() -> Result<()> {
    use crate::Activity;
    let mut definition = (*definition()).clone();
    for clip in [41, 42, 43, 44] {
        definition
            .motions
            .insert(clip, definition.motions[&0].clone());
    }
    definition.initial.clip = 42;
    definition.idle_motions = [Some(41), Some(42)];
    definition.idle_expression = [1, 2, 3, 4];
    definition.reactions.walk = Some(43);
    definition.reactions.run = Some(44);
    let mut subject = actor();
    subject.hp = 24;
    let mut model = Model::new(Arc::new(definition), ActorId(0), &subject)?;
    assert_eq!(model.shown.texture_layers, [1, 2, 3, 4]);
    model.shown.texture_layers = [9; 4];
    model.settle(&subject, Activity::Idle, &mut false)?;
    assert_eq!(model.shown.texture_layers, [1, 2, 3, 4]);
    model.step(&subject, true)?;
    assert_eq!(model.shown.clip, 42);
    let shown = model.shown.clone();
    model.settle(&subject, Activity::Idle, &mut false)?;
    model.step(&subject, false)?;
    assert_eq!(
        model.shown, shown,
        "rest selection does not restart playback"
    );
    subject.hp = 25;
    model.settle(&subject, Activity::Idle, &mut false)?;
    model.step(&subject, false)?;
    assert_eq!(
        model.shown.clip, 42,
        "health changes preserve the current idle cycle"
    );
    model.animation.clock.finished = true;
    model.settle(&subject, Activity::Idle, &mut false)?;
    model.step(&subject, false)?;
    assert_eq!(model.shown.clip, 41);
    let mut injured = model.clone();
    injured.animation.clock.finished = true;
    subject.hp = 24;
    injured.settle(&subject, Activity::Idle, &mut false)?;
    assert_eq!(injured.clip, 42);
    assert_eq!(injured.animation.clock.blend, 12);
    subject.hp = 25;
    model.play(
        MotionBinding {
            model: ResourceId(7),
            clip: 1,
        },
        0.,
        1.,
        false,
        0,
    )?;
    model.settle(&subject, Activity::Action, &mut false)?;
    model.step(&subject, false)?;
    assert_eq!(model.shown.clip, 1);
    model.settle(&subject, Activity::Recovering, &mut false)?;
    assert_eq!(model.clip, 1, "unfinished recovery keeps its pose");
    subject.side = Side::Enemy;
    model.settle(&subject, Activity::Idle, &mut false)?;
    assert_eq!(model.clip, 1, "enemy idle waits for its unfinished pose");
    for _ in 0..40 {
        model.step(&subject, true)?;
    }
    subject.side = Side::Enemy;
    model.settle(&subject, Activity::Recovering, &mut false)?;
    assert_eq!(model.clip, 1, "enemy recovery retains its final pose");
    let mut completed = model.clone();
    completed.settle(&subject, Activity::Idle, &mut false)?;
    assert_eq!(completed.clip, 41, "enemy idle follows the finished pose");
    assert_eq!(completed.animation.clock.blend, 8);
    subject.side = Side::Party;
    model.settle(&subject, Activity::Recovering, &mut false)?;
    model.step(&subject, false)?;
    assert_eq!(model.shown.clip, 41);
    for _ in 0..16 {
        model.step(&subject, true)?;
        assert_eq!(
            model.shown.frame, 0.,
            "idle holds while blending out of recovery"
        );
    }
    model.step(&subject, true)?;
    assert_eq!(model.shown.frame, 0.5);
    model.play(
        MotionBinding {
            model: ResourceId(7),
            clip: 1,
        },
        0.,
        0.5,
        true,
        0,
    )?;
    subject.movement.forward = 5.;
    model.settle(&subject, Activity::Idle, &mut false)?;
    model.step(&subject, false)?;
    assert_eq!(
        model.shown.clip, 1,
        "AI repositioning keeps its movement pose"
    );
    subject.movement.forward = 0.;
    model.settle(&subject, Activity::Recovering, &mut false)?;
    assert_eq!(model.clip, 1, "looping recovery keeps its pose");
    model.settle(&subject, Activity::Idle, &mut false)?;
    assert_eq!(model.clip, 1, "idle waits for an unfinished action pose");
    let end = model.definition.motions[&1].duration_frames;
    for side in [Side::Party, Side::Enemy] {
        subject.side = side;
        for clip in [43, 44] {
            model.play(
                MotionBinding {
                    model: ResourceId(7),
                    clip,
                },
                0.,
                0.5,
                true,
                0,
            )?;
            model.settle(&subject, Activity::Idle, &mut false)?;
            assert_eq!(model.clip, 41, "stopping locomotion permits immediate rest");
        }
        model.play(
            MotionBinding {
                model: ResourceId(7),
                clip: 1,
            },
            end,
            1.,
            true,
            0,
        )?;
        model.settle(&subject, Activity::Idle, &mut false)?;
        assert_eq!(model.clip, 1, "looping poses finish a cycle before rest");
        model.step(&subject, true)?;
        model.step(&subject, true)?;
        model.settle(&subject, Activity::Idle, &mut false)?;
        assert_eq!(model.clip, 41, "a finished loop may return to rest");
    }
    subject.side = Side::Enemy;
    subject.hp = 1;
    model.settle(&subject, Activity::Idle, &mut false)?;
    assert_eq!(model.clip, 41);
    model.play(
        MotionBinding {
            model: ResourceId(7),
            clip: 41,
        },
        3.,
        0.5,
        false,
        0,
    )?;
    model.settle(&subject, Activity::Idle, &mut false)?;
    model.step(&subject, false)?;
    assert_eq!(model.shown.frame, 3.);
    assert!(model.animation.clock.repeat);
    let end = model.definition.motions[&41].duration_frames;
    model.play(
        MotionBinding {
            model: ResourceId(7),
            clip: 41,
        },
        end,
        0.5,
        false,
        0,
    )?;
    model.step(&subject, true)?;
    model.step(&subject, true)?;
    model.settle(&subject, Activity::Idle, &mut false)?;
    model.step(&subject, true)?;
    assert!(
        model.shown.frame < end,
        "an already bound rest clip must loop"
    );
    let mut initial_override = (*model.definition).clone();
    initial_override.initial = Playback {
        clip: 1,
        frame: 0.,
        rate: 0.5,
        repeat: true,
    };
    let mut resting = Model::new(Arc::new(initial_override), ActorId(0), &subject)?;
    for _ in 0..50 {
        resting.settle(&subject, Activity::Idle, &mut false)?;
        resting.step(&subject, true)?;
        assert_eq!(resting.clip, 1, "a looping entry override remains bound");
    }
    let mut models = Models::new(
        std::slice::from_ref(&subject),
        vec![Some(Arc::clone(&model.definition))],
        Default::default(),
        Default::default(),
    )?;
    models.models[0] = Some(model);
    let mut frame = prepare_actors(vec![subject], 1).finish()?.snapshot();
    for repeat in [true, false] {
        models.models[0].as_mut().unwrap().play(
            MotionBinding {
                model: ResourceId(7),
                clip: 41,
            },
            3.,
            0.5,
            repeat,
            0,
        )?;
        frame.update += 1;
        frame.model_requests.push(ModelRequest::Common {
            actor: ActorId(0),
            pose: CommonPose::Idle,
        });
        models.advance(&mut frame, crate::BattleClock::Running, false)?;
        let pose = models.main_motion_observation(ActorId(0)).unwrap();
        assert!(pose.repeat);
        assert_eq!(
            pose.frame, 3.,
            "rest selection preserves the current idle phase"
        );
    }
    Ok(())
}

#[test]
fn blink_overlay_preserves_expressions_and_pauses_with_the_model() -> Result<()> {
    use crate::ActorAvailability;
    use resonance_content::battle_profile::Blink;

    let baseline = [7, 3, 9, 11];
    let mut body = (*definition()).clone();
    body.blinks = vec![
        Blink {
            channel: 1,
            frames: [4, 5],
            excluded_expressions: vec![8],
        },
        Blink {
            channel: 3,
            frames: [12, 13],
            excluded_expressions: vec![11],
        },
    ];
    let mut actor = actor();
    let mut model = Model::new(Arc::new(body), ActorId(0), &actor)?;
    model.shown.texture_layers = baseline;
    for _ in 0..BLINK_PERIOD_TICKS {
        model.step(&actor, true)?;
        let frame = model.render_frame(&actor);
        if frame.texture_layers != baseline {
            break;
        }
    }
    assert_eq!(model.render_frame(&actor).texture_layers, [7, 4, 9, 11]);
    model.shown.texture_layers[3] = 9;
    assert_eq!(model.render_frame(&actor).texture_layers, [7, 4, 9, 12]);
    model.shown.texture_layers[3] = 11;
    model.step(&actor, false)?;
    assert_eq!(model.render_frame(&actor).texture_layers, [7, 4, 9, 11]);

    model.shown.texture_layers[1] = 8;
    assert_eq!(model.render_frame(&actor).texture_layers, [7, 8, 9, 11]);
    model.shown.texture_layers[1] = 6;
    actor.availability = ActorAvailability::Petrified;
    model.step(&actor, false)?;
    assert_eq!(model.render_frame(&actor).texture_layers, [7, 6, 9, 11]);
    actor.availability = ActorAvailability::Active;
    assert_eq!(model.render_frame(&actor).texture_layers, [7, 4, 9, 11]);
    for expression in [4, 5, 5, 4, 4, 6] {
        model.step(&actor, true)?;
        assert_eq!(
            model.render_frame(&actor).texture_layers,
            [7, expression, 9, 11]
        );
    }
    assert_eq!(model.shown.texture_layers, [7, 6, 9, 11]);
    Ok(())
}

#[test]
fn forced_eyes_yield_to_an_in_battle_knockout() -> Result<()> {
    let mut body = (*definition()).clone();
    body.forced_eye_frame = Some(15);
    body.idle_motions[0] = Some(body.initial.clip);
    body.active_expression = [4, 6, 0, 0];
    body.blinks = vec![resonance_content::battle_profile::Blink {
        channel: 0,
        frames: [1, 2],
        excluded_expressions: vec![],
    }];
    let mut subject = actor();
    subject.hp = 0;
    let layers = [10, 4, 0, 0];
    let mut prepared = prepare_actors(vec![subject], 1);
    prepared.resources.actor_setup[0].knockout_expression = Some(layers);
    let mut battle = prepared.finish()?;
    let mut models = models(battle.actors(), [Some(Arc::new(body))])?;
    // Sample the active face while its blink would otherwise cover the eyes.
    models.models[0].as_mut().unwrap().blink_ticks = BLINK_PERIOD_TICKS - 1;
    battle.set_models(models);
    let actor = ActorId(0);
    let face = |battle: &mut crate::Battle| -> Result<_> {
        let mut frame = battle.publish(Vec::new());
        battle.advance_models(&mut frame, crate::BattleClock::Held, false)?;
        Ok(frame.models[0].texture_layers)
    };
    assert_eq!(face(&mut battle)?, [15, 0, 0, 0]);
    crate::tests::revive(&mut battle, actor, 50, &mut Vec::new())?;
    battle
        .model_requests
        .push(ModelRequest::ActiveExpression { actor });
    assert_eq!(face(&mut battle)?, [15, 6, 0, 0]);

    battle.actors[0].hp = 0;
    battle.enter_death(actor, &mut Vec::new());
    assert_eq!(face(&mut battle)?, layers);
    crate::tests::revive(&mut battle, actor, 50, &mut Vec::new())?;
    assert_eq!(battle.activity(actor), crate::Activity::GettingUp);
    assert_eq!(face(&mut battle)?, layers);

    crate::tests::step_idle(&mut battle, crate::knockdown::GET_UP_DURATION + 1)?;
    assert_eq!(battle.activity(actor), crate::Activity::Idle);
    assert_eq!(face(&mut battle)?, [15, 0, 0, 0]);
    Ok(())
}

#[test]
fn shadow_appearance_does_not_depend_on_the_combat_capsule() -> Result<()> {
    let mut body = (*definition()).clone();
    body.shadow = Some(ShadowDefinition {
        scale: 6.,
        color: [16, 16, 16, 176],
    });
    let mut actor = actor();
    actor.body.collider = Some(crate::Collider::standing(30., 150.));
    let mut model = Model::new(Arc::new(body), ActorId(0), &actor)?;
    let initial = model.shown.shadow.unwrap();
    actor.body.collider = Some(crate::Collider::standing(60., 180.));
    model.sample_shadow(&actor);
    assert_eq!(model.shown.shadow, Some(initial));
    actor.position = [100., 400., 0.];
    model.sample_shadow(&actor);
    let shadow = model.shown.shadow.unwrap();
    assert_eq!(shadow.position[0], actor.position[0]);
    assert!(shadow.scale < initial.scale);
    Ok(())
}

#[test]
fn melee_groups_select_each_carried_weapon_without_combining_their_blades() -> Result<()> {
    use resonance_content::battle_action::ContactAttachments;
    let mut model = (*definition()).clone();
    model.skeleton.bones[1].name = "at03_hand".into();
    for slot in 0..2 {
        let mut skeleton = model.skeleton.clone();
        for bone in &mut skeleton.bones {
            bone.name = "at00_blade".into();
        }
        if slot == 1 {
            let mut tip = skeleton.bones[1].clone();
            tip.name = "at20_tip".into();
            skeleton.bones.push(tip);
        }
        model.weapons.push(Arc::new(WeaponDefinition::new(
            WeaponSlot(slot),
            1,
            vec![WeaponLayerDefinition {
                texture_animation: None,
                resource: ResourceId(u32::from(slot) + 8),
                skeleton,
                motions: BTreeMap::new(),
                playback: WeaponPlayback::Rigid,
                secondary_motion: vec![],
            }],
            vec![],
        )?));
    }
    for (group, expected) in [
        (0, vec![(8, 0), (8, 1)]),
        (1, vec![(9, 0), (9, 1)]),
        (2, vec![(9, 2)]),
        (3, vec![(7, 1)]),
    ] {
        let anchors = model.contact_anchors(&ContactAttachments::Groups(vec![group]))?;
        assert_eq!(
            anchors
                .iter()
                .map(|a| (a.resource.0, a.bone))
                .collect::<Vec<_>>(),
            expected
        );
    }
    model
        .weapons
        .retain(|weapon| weapon.slot == Some(WeaponSlot(0)));
    let mut opening_groups = vec![0, 1];
    opening_groups.retain(|group| !model.contact_group_anchors(*group).is_empty());
    assert_eq!(opening_groups, [0]);
    assert_eq!(
        model
            .contact_anchors(&ContactAttachments::Groups(opening_groups))?
            .len(),
        2
    );
    assert!(
        model
            .contact_anchors(&ContactAttachments::Groups(vec![0, 1]))
            .is_err()
    );
    Ok(())
}

#[test]
fn melee_uses_this_updates_pose_and_drawing_does_not_advance_it_twice() -> Result<()> {
    use crate::{
        ActionDefinition, ActionExecution, ActionKey, ActionRequest, AttackEvent, AttackPose,
        BattleInput, HitRule, MeleeDefinition, MeleeVolume, PreparedAttack,
    };
    let mut definition = (*definition()).clone();
    definition.skeleton.bones[1].name = "at00_hand".into();
    use resonance_content::battle_action::ContactAttachments;
    let anchors = definition.contact_anchors(&ContactAttachments::Groups(vec![0, 0]))?;
    let direct = definition.contact_anchors(&ContactAttachments::BodyBone(1))?;
    assert_eq!(direct.len(), 1);
    assert_eq!(direct[0].group, None);
    assert!(anchors.iter().all(|anchor| anchor.group == Some(0)));
    assert_eq!(
        (direct[0].resource, direct[0].bone),
        (anchors[0].resource, anchors[0].bone)
    );
    assert!(
        definition
            .contact_anchors(&ContactAttachments::BodyBone(u16::MAX))
            .is_err()
    );
    let definition = Arc::new(definition);
    let mut owner = crate::tests::actor(Side::Party);
    owner.body.collider = None;
    let mut target = crate::tests::actor(Side::Enemy);
    target.position = [3., 3., 0.];
    target.body.collider = Some(crate::Collider::sphere(0.01));
    let hp = target.hp;
    let action = ActionDefinition {
        normal: None,
        tp_cost: 0,
        execution: ActionExecution::Attack(PreparedAttack {
            recovery: 1,
            opening: Some(AttackPose {
                motion: MotionBinding {
                    model: ResourceId(7),
                    clip: 1,
                },
                start: 0.,
                end: Some(5.),
                rate: 1.,
                blend: 0,
                repeat: false,
            }),
            events: vec![(
                1,
                AttackEvent::Contact {
                    duration: 3,
                    definition: Arc::new(MeleeDefinition {
                        hit: HitRule {
                            power: crate::Power::Fixed(1),
                            ..crate::tests::hit()
                        },
                        volume: MeleeVolume::Attached {
                            anchors,
                            radius: 0.1,
                            half_height: 0.1,
                            shape: crate::HitShape::Sphere,
                        },
                        trail: None,
                    }),
                },
            )],
            ..PreparedAttack::new(4)
        }),
    };
    let mut prepared = PreparedBattle::new(
        vec![(owner, Default::default()), (target, Default::default())],
        vec![action].into(),
        1,
    )?;
    crate::tests::assign_action(&mut prepared, 0, ActionKey(0));
    let mut battle = prepared.finish()?;
    battle.set_models(models(battle.actors(), [Some(definition), None])?);
    battle.step(BattleInput::from(ActionRequest {
        actor: ActorId(0),
        target: ActorId(1),
        action: ActionKey(0),
    }))?;
    assert_eq!(battle.actors()[1].hp, hp);
    let mut frame = battle.step(BattleInput::default())?;
    // The old pose's hand is at X=2; this update moves it to X=3 before contact.
    assert_eq!(
        battle.actors()[1].hp,
        hp - 1,
        "overlapping anchors must produce one hit"
    );
    let observe = |battle: &crate::Battle| {
        battle
            .models()
            .unwrap()
            .main_motion_observation(ActorId(0))
            .unwrap()
    };
    assert_eq!(observe(&battle).frame, 1.);
    battle.advance_models(&mut frame, crate::BattleClock::Running, false)?;
    assert_eq!(observe(&battle).frame, 1.);
    assert_eq!(frame.models[0].frame, 1.);
    battle.advance_models(&mut frame, crate::BattleClock::Running, false)?;
    assert_eq!(observe(&battle).frame, 1.);
    battle.actors[0].hit_stop = 1;
    let mut stopped = battle.step(BattleInput::default())?;
    assert_eq!(stopped.actors[0].hit_stop, 0);
    assert!(stopped.paused_actors.contains(&ActorId(0)));
    battle.advance_models(&mut stopped, crate::BattleClock::Running, false)?;
    assert_eq!(observe(&battle).frame, 1.);
    let mut held = battle.step(BattleInput {
        paused: true,
        ..Default::default()
    })?;
    battle.advance_models(&mut held, crate::BattleClock::Held, false)?;
    assert_eq!(observe(&battle).frame, 1.);
    assert_eq!(observe(&battle).end, 5.);
    Ok(())
}

#[test]
fn bone_projectile_uses_current_pose_and_moves_on_its_authored_update() -> Result<()> {
    use crate::{
        ActionKey, ActionRequest, AttackEvent, AttackPose, BattleInput, Cue, EffectAppearance,
        ProjectileBoneDirection, ProjectileDefinition, ProjectileMotion, ProjectileOrigin,
    };
    let projectile = Arc::new(ProjectileDefinition {
        lifetime: Some(10),
        birth: Some(EffectAppearance {
            resource: ResourceId(1),
            member: 0,
        }),
        motion: ProjectileMotion {
            origin: ProjectileOrigin::Bone(1),
            bone_direction: Some(ProjectileBoneDirection { from: 0, to: 1 }),
            speed: Some(2.),
            ..Default::default()
        },
        ..Default::default()
    });
    let mut owner = crate::tests::actor(Side::Party);
    owner.body.collider = None;
    let mut target = crate::tests::actor(Side::Enemy);
    target.position = [1000., 0., 0.];
    let mut prepared = crate::tests::prepared(vec![owner, target], 4);
    let action =
        crate::tests::attack_mut(Arc::make_mut(&mut prepared.resources.actions.entries[0]));
    action.opening = Some(AttackPose {
        motion: MotionBinding {
            model: ResourceId(7),
            clip: 1,
        },
        start: 0.,
        end: None,
        rate: 0.5,
        blend: 0,
        repeat: false,
    });
    action.events = vec![(1, AttackEvent::Projectile(projectile))];
    let mut battle = prepared.finish()?;
    battle.set_models(models(battle.actors(), [Some(definition()), None])?);
    let first = battle.step(BattleInput::from(ActionRequest {
        actor: ActorId(0),
        target: ActorId(1),
        action: ActionKey(0),
    }))?;
    assert!(first.projectiles.is_empty());
    let mut frame = battle.step(BattleInput::default())?;
    let models = battle.models().unwrap();
    assert_eq!(
        models.main_motion_observation(ActorId(0)).unwrap().frame,
        0.5
    );
    let anchor = |bone| {
        models.anchor(
            ActorId(0),
            crate::MeleeAnchor {
                group: None,
                resource: ResourceId(7),
                bone,
            },
        )
    };
    let origin = anchor(1)?;
    let root = anchor(0)?;
    let direction =
        crate::distance::normalize(std::array::from_fn(|axis| origin[axis] - root[axis]));
    assert_eq!(frame.projectiles.len(), 1);
    let shot = &frame.projectiles[0];
    assert_eq!(shot.age, 0);
    for axis in 0..3 {
        assert!((shot.velocity[axis] - direction[axis]).abs() < 0.00001);
        assert!((shot.position[axis] - origin[axis] - 2. * direction[axis]).abs() < 0.00001);
    }
    assert!(
        frame
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::InitializedEffect(effect)
        if effect.appearance.resource == ResourceId(1) && effect.origin == origin))
    );
    let position = shot.position;
    battle.advance_models(&mut frame, crate::BattleClock::Running, false)?;
    assert_eq!(
        frame.models[0].frame, 0.5,
        "drawing must not advance the launch pose twice"
    );
    let next = battle.step(BattleInput::default())?;
    assert_eq!(next.projectiles[0].age, 1);
    for axis in 0..3 {
        assert!(
            (next.projectiles[0].position[axis] - position[axis] - 2. * direction[axis]).abs()
                < 0.00001
        );
    }
    Ok(())
}

#[test]
fn external_model_samples_hold_and_blend_without_advancing_a_combat_clock() -> Result<()> {
    let actor = actor();
    let mut sampled = ModelSampler::new(definition(), ActorId(0), &actor)?;
    let sample = ModelSample {
        clip: 1,
        frame: 8.,
        blend_weight: 0.25,
        restart: true,
        rate: 0.,
        repeat: false,
        blend_ticks: 4,
    };
    let (shown, _) = sampled.sample(&actor, sample, true, &|_, _, local| local)?;
    assert_eq!(shown.frame, 8.);
    assert_eq!(shown.bones[1][3][0], 4.);
    let held = ModelSample {
        restart: false,
        ..sample
    };
    assert_eq!(
        sampled.sample(&actor, held, false, &|_, _, local| local)?.0,
        shown
    );
    // Rate changes resume the same blend. A replacement at the same frame
    // starts from the visible pose instead.
    let mut body = definition();
    Arc::make_mut(&mut body).reactions.blend_from_current_pose = true;
    for (restart, expected) in [(false, 6.), (true, 7.)] {
        let mut scene = ModelSampler::new(body.clone(), ActorId(0), &actor)?;
        scene.sample(&actor, sample, true, &|_, _, local| local)?;
        let next = ModelSample {
            blend_weight: 0.5,
            rate: 0.5,
            restart,
            ..sample
        };
        if !restart {
            scene.seek(next)?;
        }
        let (pose, _) = scene.sample(&actor, next, true, &|_, _, local| local)?;
        assert_eq!(pose.bones[1][3][0], expected);
        assert_eq!(scene.0.animation.clock.rate, 0.5);
    }
    let complete = ModelSample {
        blend_weight: 1.,
        ..held
    };
    assert_eq!(
        sampled
            .sample(&actor, complete, true, &|_, _, local| local)?
            .0
            .bones[1][3][0],
        10.
    );
    let rotate = |index, _: &Bone, local: pose::LocalPose| {
        if index == 0 {
            local.rotate(resonance_content::animation::euler_rotation([0., 0., 90.]))
        } else {
            local
        }
    };
    let adjusted = sampled.sample(&actor, complete, false, &rotate)?.0;
    assert!(adjusted.bones[1][3][0].abs() < 0.00001);
    assert!((adjusted.bones[1][3][1] - 10.).abs() < 0.00001);
    assert_eq!(
        sampled.sample(&actor, complete, false, &rotate)?.0,
        adjusted
    );
    assert_eq!(
        sampled
            .sample(&actor, complete, false, &|_, _, local| local)?
            .0
            .bones[1][3][0],
        10.
    );
    assert_eq!(sampled.0.animation.clock.rate, 0.);

    // A scene controller scales the displayed rest target, including on held samples.
    let mut body = (*definition()).clone();
    body.secondary_motion.push(secondary_chain(0..2));
    let mut scene = ModelSampler::new(Arc::new(body), ActorId(0), &actor)?;
    for scale in [0., 2.] {
        let adjust = |index, _: &Bone, local: pose::LocalPose| {
            if index == 1 {
                local.with_scale([scale; 3])
            } else {
                local
            }
        };
        let (model, _) = scene.sample(&actor, complete, false, &adjust)?;
        let guide = model.bones[1];
        assert_eq!(guide[3][0], 2.);
        assert_eq!([guide[0][0], guide[1][1], guide[2][2]], [scale; 3]);
    }
    Ok(())
}

#[test]
fn reception_markers_follow_current_placement_for_both_sides() -> Result<()> {
    use glam::{Mat4, Vec3};

    let id = ActorId(0);
    let mut subject = actor();
    subject.position = [100., 20., -30.];
    subject.body.scale = 2.;
    let mut battle = crate::tests::prepared(vec![subject], 1).finish()?;
    let fallback = battle.hurt_points(id, 0., None).next().unwrap();
    assert_eq!(fallback.center, [100., 20., -30.]);
    assert_eq!(fallback.radius, 1.);

    let mut definition = (*definition()).clone();
    definition.skeleton.bones.push(Bone {
        name: "dm8_upper".into(),
        parent: Some(0),
        parent_transform: None,
        shadow_bounds: true,
        bind: Transform::default(),
    });
    definition.reception_spheres = Some(vec![
        BodySphere {
            bone: 1,
            radius: 20.,
        },
        BodySphere {
            bone: 2,
            radius: 160.,
        },
    ]);
    battle.set_models(models(battle.actors(), [Some(Arc::new(definition))])?);
    let translation = |point| Mat4::from_translation(Vec3::from_array(point)).to_cols_array_2d();
    let model = battle.models.as_mut().unwrap().models[0].as_mut().unwrap();
    model.shown.bones = Arc::new(resonance_content::animation::pose::Palette::independent(
        vec![
            translation([-1000.; 3]),
            translation([-10., 10., -4.]),
            translation([30., 110., 8.]),
        ],
    ));
    for side in [Side::Party, Side::Enemy] {
        battle.actors[0].side = side;
        // Actor-profile capsule dimensions do not replace authored reception markers.
        battle.actors[0].body.collider = Some(crate::Collider::standing(42., 180.));
        let points: Vec<_> = battle.hurt_points(id, 0., None).collect();
        assert_eq!(points.len(), 2);
        assert_eq!(
            (points[0].center, points[0].radius),
            ([80., 12., -50.], 10.)
        );
        assert_eq!(
            (points[1].center, points[1].radius),
            ([160., 36., -250.], 80.)
        );
    }
    let placement = battle.models.as_ref().unwrap().body_placements()[0];
    battle.actors[0].position[0] += 7.;
    assert_eq!(
        battle.hurt_points(id, 0., None).next().unwrap().center,
        [87., 12., -50.]
    );
    // Ordinary contacts retain placement while using the completed pose.
    let model = battle.models.as_mut().unwrap().models[0].as_mut().unwrap();
    Arc::make_mut(&mut model.shown.bones).global[1][3][0] += 4.;
    for side in [Side::Party, Side::Enemy] {
        battle.actors[0].side = side;
        assert_eq!(
            battle.hurt_points(id, 0., placement).next().unwrap().center,
            [88., 12., -50.]
        );
    }

    let model = battle.models.as_mut().unwrap().models[0].as_mut().unwrap();
    Arc::make_mut(&mut model.definition).reception_spheres = Some(vec![]);
    assert_eq!(battle.hurt_points(id, 0., None).count(), 0);
    battle.models = None;
    assert_eq!(battle.hurt_points(id, 0., None).next().unwrap().radius, 42.);
    battle.actors[0].body.collider = None;
    assert_eq!(battle.hurt_points(id, 0., None).count(), 0);
    Ok(())
}
