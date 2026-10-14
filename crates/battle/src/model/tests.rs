use super::*;
use crate::{
    Activity,
    Activity::{GettingUp, Guarding, Idle, KnockedDown, Recovering},
    AttackEvent, AttackPose, Battle, BattleClock, BattleFrame, ResourceId, Side,
    tests::{
        assert_cue, assert_vector_close, attack_pose, check_steps, models, prepare_actors,
        scenario::Step::{self, Pause, Start, Tick},
    },
};
use resonance_content::animation::{
    Bone, Channel, FRAME_HZ, Interpolation, NodeTrack, Track, Transform,
};
use resonance_content::secondary_motion::{Chain, Joint};

pub(super) fn playback(clip: u16, frame: f32, rate: f32, repeat: bool) -> Playback {
    Playback {
        clip,
        frame,
        rate,
        repeat,
    }
}

pub(super) fn pose(frame: f32, rate: f32, blend: u8) -> Pose {
    Pose {
        frame,
        rate,
        blend,
        ..Default::default()
    }
}

pub(crate) fn translated(translation: [f32; 3]) -> Matrix {
    Transform {
        translation,
        ..Default::default()
    }
    .matrix()
}

pub(super) fn bone(name: &str, parent: u16, translation: [f32; 3]) -> Bone {
    Bone {
        name: name.into(),
        parent: Some(parent),
        parent_transform: None,
        shadow_bounds: true,
        bind: Transform {
            translation,
            ..Default::default()
        },
    }
}

fn sphere(bone: u16, radius: f32) -> BodySphere {
    BodySphere { bone, radius }
}

pub(crate) fn anchor(resource: ResourceId, bone: u16) -> MeleeAnchor {
    MeleeAnchor {
        resource,
        bone,
        group: None,
    }
}

impl ModelDefinition {
    pub(crate) fn bind_actor(self, actor: &Actor) -> Result<Model> {
        Model::new(Arc::new(self), ActorId(0), actor)
    }

    pub(crate) fn add_bone(&mut self, name: &str, parent: u16, translation: [f32; 3]) {
        self.skeleton.bones.push(bone(name, parent, translation));
    }

    pub(crate) fn clip_mut(&mut self, clip: u16) -> &mut Motion {
        Arc::make_mut(self.motions.get_mut(&clip).unwrap())
    }

    fn untracked_clip(&mut self, clip: u16) {
        self.extend_clips(1, [clip]);
        self.clip_mut(clip).tracks.clear();
    }

    pub(super) fn rigid_layer(&self, slot: u8) -> WeaponLayerDefinition {
        let mut layer = weapon_layer(self, slot, WeaponPlayback::Rigid);
        layer.motions.clear();
        layer
    }

    fn attach_body(&mut self, offset: u16, scroll: bool) -> Result<()> {
        let initial = Playback {
            clip: self.initial.clip + offset,
            ..self.initial
        };
        let mut layer = weapon_layer(self, 0, WeaponPlayback::Body { offset, initial });
        if offset != 0 {
            layer.motions = layer
                .motions
                .into_iter()
                .map(|(clip, motion)| (clip + offset, motion))
                .collect();
        }
        if scroll {
            layer.texture_animation = Some(WeaponTextureAnimation::Scroll {
                texture: 0,
                initial: [0; 2],
                step: [1, 0],
            });
        }
        self.weapons
            .push(Arc::new(WeaponDefinition::body(None, vec![layer])?));
        Ok(())
    }

    fn extend_clips(&mut self, from: u16, clips: impl IntoIterator<Item = u16>) {
        for clip in clips {
            self.motions.insert(clip, self.motions[&from].clone());
        }
    }

    pub(super) fn attach_layer(
        &mut self,
        slot: u8,
        bone: u16,
        layer: WeaponLayerDefinition,
    ) -> Result<()> {
        self.weapons.push(Arc::new(WeaponDefinition::new(
            WeaponSlot(slot),
            bone,
            vec![layer],
            vec![],
        )?));
        Ok(())
    }

    fn attach_owner(&mut self, bone: u16, initial: Playback) -> Result<()> {
        let linked = WeaponPlayback::Owner {
            offset: 0,
            fallback: 0,
            initial,
        };
        self.attach_layer(0, bone, weapon_layer(self, 0, linked))
    }
}

// Give each actor an independent model of the same body, then publish its
// starting frame. Tests drive the model clock separately from combat.
pub(super) fn model_scene(
    actors: Vec<Actor>,
    body: impl Into<Arc<ModelDefinition>>,
) -> Result<(Models, BattleFrame)> {
    let count = actors.len();
    let mut battle = crate::tests::prepared(actors, 1).finish()?;
    let models = models(battle.actors(), vec![Some(body.into()); count])?;
    Ok((models, battle.publish(Vec::new())))
}

pub(super) fn play_request(clip: u16, pose: Pose) -> ModelRequest {
    ModelRequest::Play {
        actor: ActorId(0),
        motion: binding(clip),
        pose,
    }
}

impl Models {
    pub(super) fn subject(&self) -> &Model {
        self.models[0].as_ref().unwrap()
    }
    pub(super) fn subject_mut(&mut self) -> &mut Model {
        self.models[0].as_mut().unwrap()
    }
    pub(super) fn primary_motion(&self) -> MainMotionObservation {
        self.main_motion_observation(ActorId(0)).unwrap()
    }
    pub(super) fn tick(&mut self, frame: &mut BattleFrame, settle: bool) -> Result<()> {
        frame.update += 1;
        self.advance(frame, BattleClock::Running, settle)
    }
}

impl Battle {
    fn motion(&self) -> MainMotionObservation {
        self.models().unwrap().primary_motion()
    }

    pub(crate) fn show_owner(&mut self, body: ModelDefinition) -> Result<()> {
        let mut definitions = vec![None; self.actors().len()];
        definitions[0] = Some(Arc::new(body));
        self.set_models(models(self.actors(), definitions)?);
        Ok(())
    }

    pub(crate) fn model_step(&mut self, step: Step, settle: bool) -> Result<BattleFrame> {
        let mut frame = self.play(step)?;
        self.advance_models(&mut frame, BattleClock::Running, settle)?;
        Ok(frame)
    }
}

impl ModelFrame {
    pub(crate) fn fixture(
        actor: ActorId,
        resource: ResourceId,
        position: [f32; 3],
        root: [f32; 3],
    ) -> Self {
        let world = translated(position);
        Self {
            actor,
            visible: true,
            depth_write: true,
            tint: [255; 4],
            material: Default::default(),
            texture_layers: [0; 4],
            texture_tick: 0,
            light: None,
            shadow: None,
            resource,
            clip: 0,
            frame: 0.,
            blend_weight: 1.,
            root_translation: [0.; 3],
            world,
            particle_world: world,
            sole_points: None,
            sole_lift: 0.,
            grounded_host: None,
            bones: Arc::new(pose::Palette::independent(vec![translated(root)])),
        }
    }
}

impl WeaponFrame {
    pub(crate) fn fixture(resource: ResourceId, visible: bool) -> Self {
        Self {
            normal_draw_override: None,
            attachment: None,
            owner: ActorId(0),
            slot: Some(WeaponSlot(0)),
            visible,
            tint: [255; 4],
            material: Default::default(),
            resource,
            clip: None,
            frame: 0.,
            world: glam::Mat4::IDENTITY.to_cols_array_2d(),
            bones: Arc::new(pose::Palette::independent(vec![])),
            links: vec![],
            texture: None,
        }
    }
}

impl Model {
    pub(super) fn draw(&mut self, actor: &Actor, advance: bool) -> Result<&ModelFrame> {
        self.step(actor, advance)?;
        Ok(&self.shown)
    }

    fn expect_frames(
        &mut self,
        actor: &Actor,
        expected: impl IntoIterator<Item = f32>,
    ) -> Result<()> {
        check_steps(self, expected.into_iter().enumerate(), |model, _| {
            Ok(model.draw(actor, true)?.frame)
        })
    }

    fn settle_clip(&mut self, actor: &Actor, activity: Activity) -> Result<u16> {
        self.settle(actor, activity, &mut false)?;
        Ok(self.clip)
    }

    fn settle_and_step(&mut self, actor: &Actor, activity: Activity, advance: bool) -> Result<()> {
        self.settle_clip(actor, activity)?;
        self.step(actor, advance)
    }

    pub(super) fn step_ticks(&mut self, actor: &Actor, ticks: u32) -> Result<()> {
        for _ in 0..ticks {
            self.step(actor, true)?;
        }
        Ok(())
    }
}

pub(crate) fn secondary_chain(
    nodes: impl IntoIterator<Item = u16>,
    gravity: f32,
    damping: f32,
) -> Chain {
    Chain {
        joints: nodes
            .into_iter()
            .map(|node| Joint {
                node,
                gravity,
                damping,
            })
            .collect(),
        attraction: 0.03,
        preserve_rotation: false,
        rotation_locks: [false; 2],
        collision_plane: None,
    }
}

pub(super) fn binding(clip: u16) -> MotionBinding {
    MotionBinding {
        model: ResourceId(7),
        clip,
    }
}

pub(super) fn weapon_layer(
    body: &ModelDefinition,
    slot: u8,
    playback: WeaponPlayback,
) -> WeaponLayerDefinition {
    WeaponLayerDefinition {
        resource: ResourceId(8 + u32::from(slot)),
        skeleton: body.skeleton.clone(),
        motions: body.motions.clone(),
        playback,
        secondary_motion: body.secondary_motion.clone(),
        texture_animation: None,
    }
}

fn single_model(actor: &Actor, definition: Arc<ModelDefinition>) -> Result<Models> {
    Models::new(
        std::slice::from_ref(actor),
        vec![Some(definition)],
        Default::default(),
        Default::default(),
    )
}

pub(crate) fn linear_track(bone: u16, duration: f32, values: [[f32; 3]; 2]) -> Track {
    let mut node = NodeTrack::new(Transform::default());
    node.translation = Some(Channel {
        times: vec![0., duration / FRAME_HZ],
        interpolation: Interpolation::Linear,
        values: values.into(),
    });
    Track {
        bone,
        nodes: vec![Arc::new(node)],
    }
}

fn definition() -> ModelDefinition {
    let mut definition = crate::tests::model_definition(7, [(0, 10.), (1, 10.)]);
    definition.initial.rate = 0.;
    definition.add_bone("hand", 0, [2., 0., 3.]);
    let track = linear_track(1, 10., [[2., 0., 3.], [12., 0., 3.]]);
    for motion in definition.motions.values_mut() {
        Arc::make_mut(motion).tracks.push(track.clone());
    }
    definition
}

#[test]
fn continued_pose_samples_rate_changes_before_advancing() -> Result<()> {
    // The authored resolver sees controls one tick after the script. Check both
    // its prediction and the real playback clock, including held endpoints.
    for (start, end, rate, through, controls, expected) in [
        (0u16, 1., 0.5, 10, vec![(1u16, 0.)], (None, 0.5)),
        (0, 1., 0.5, 10, vec![(1, 0.), (4, 0.5)], (Some(6), 1.)),
        (0, 1., 0.5, 10, vec![(2, 0.)], (None, 1.)),
        (0, 1., 0.5, 10, vec![], (Some(3), 1.)),
        (90, 20., 0.75, 230, vec![], (Some(117), 20.)),
        (
            90,
            20.,
            0.75,
            230,
            vec![(92, 0.05), (165, 0.4)],
            (Some(203), 20.),
        ),
        (
            90,
            20.,
            0.75,
            230,
            vec![(92, 0.), (165, 0.4)],
            (Some(212), 20.),
        ),
    ] {
        let changes: Vec<_> = controls
            .iter()
            .map(|(raw, rate)| (raw + 1, *rate))
            .collect();
        let predicted = playback(1, 0., rate, false)
            .completion_tick(start, end, 0, &changes)
            .ok();
        assert_eq!(predicted, expected.0, "controls {controls:?}");
        let mut body = definition();
        body.clip_mut(1).duration_frames = end;
        let actor = actor();
        let mut model = body.bind_actor(&actor)?;
        model.play(binding(1), 0., rate, false, 0)?;
        let mut finished = None;
        for at in start..=through {
            for &(tick, rate) in &changes {
                if at == tick {
                    model.set_rate(rate)?;
                }
            }
            model.step(&actor, true)?;
            if model.animation.clock.finished {
                finished = Some(at);
                break;
            }
        }
        assert_eq!(
            (finished, model.shown.frame),
            expected,
            "controls {controls:?}"
        );
    }
    Ok(())
}

#[test]
fn partial_pose_keeps_advancing_during_body_blend_and_blends_out_from_visible_pose() -> Result<()> {
    let mut definition = definition();
    definition
        .clip_mut(1)
        .tracks
        .push(linear_track(0, 10., [[0.; 3], [20., 0., 0.]]));
    let actor = actor();
    let mut model = definition.bind_actor(&actor)?;
    let outgoing = model.composed_local()[1].value();
    let mut blending = model.clone();
    blending.play_part(binding(0), pose(0., 2., 4), vec![1])?;
    blending.step(&actor, true)?;
    assert_eq!(blending.parts[0].animation.clock.frame, 0.);
    blending.step(&actor, true)?;
    assert_eq!(blending.parts[0].animation.clock.frame, 2.);
    assert!(blending.parts[0].animation.clock.blending());
    model.play_part(binding(0), pose(2., 0.5, 0), vec![1])?;
    model.step(&actor, true)?;
    assert_eq!(model.composed_local()[1].value(), outgoing);
    let parts = std::mem::take(&mut model.parts);
    model.play(binding(1), 6., 0.5, false, 4)?;
    model.parts = parts;
    model.step_ticks(&actor, 2)?;
    assert_eq!(model.animation.clock.frame, 6.);
    assert_eq!(model.parts[0].animation.clock.frame, 3.);
    crate::tests::assert_close(model.composed_local()[0].translation()[0], 2.4, 0.000001);
    assert_eq!(model.composed_local()[1].translation()[0], 5.);
    let visible = model.shown.clone();
    assert_eq!(model.draw(&actor, false)?, &visible);
    model.play(binding(0), 0., 0.5, true, 4)?;
    assert!(model.parts.is_empty());
    assert_eq!(model.draw(&actor, true)?.bones, visible.bones);
    model.step(&actor, true)?;
    assert_eq!(model.animation.local[1].translation()[0], 4.4);

    // The part supplies the guide's track. Its root comes from the body clip.
    let mut definition = (*model.definition).clone();
    definition.secondary_motion = vec![secondary_chain(0..2, 1., 0.7)];
    definition.extend_clips(0, [2]);
    definition.clip_mut(0).tracks.clear();
    for (root_clip, expected_guide_x) in [(0, 2.), (1, 5.)] {
        definition.initial.clip = root_clip;
        let mut model = definition.clone().bind_actor(&actor)?;
        model.set_bone_scales(vec![(1, [0.; 3])])?;
        model.play_part(binding(2), pose(3., 0., 1), vec![1])?;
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
            let mut definition = definition();
            let motion = definition.clip_mut(0);
            motion.duration_frames = 30.;
            motion.tracks.clear();
            definition.initial = playback(0, 15., rate, repeat);
            let actor = actor();
            let mut model = definition.bind_actor(&actor)?;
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
    let mut model = definition().bind_actor(&actor)?;
    model.play(binding(0), 2.4, 0.8, false, 0)?;
    model.set_end(35.2)?;
    model.step_ticks(&actor, 50)?;
    assert_eq!(model.shown.frame, 35.2);
    assert!(model.animation.clock.finished);
    assert!(model.set_end(f32::INFINITY).is_err());
    assert!(model.set_end(10_000.).is_err());
    Ok(())
}

fn body_with_component_and_carried_loop() -> Result<ModelDefinition> {
    let mut definition = definition();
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
        let slot = slot as u8;
        definition.attach_layer(slot, 0, weapon_layer(&definition, slot, playback))?;
    }
    Ok(definition)
}

#[test]
fn trimmed_body_animation_keeps_components_in_sync_without_trimming_carried_loops() -> Result<()> {
    let definition = Arc::new(body_with_component_and_carried_loop()?);
    let actor = actor();
    for repeat in [false, true] {
        let mut model = Model::new(Arc::clone(&definition), ActorId(0), &actor)?;
        model.play(binding(0), 0., 0.5, repeat, 0)?;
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
    let mut definition = definition();
    definition.initial.rate = 0.5;
    definition.secondary_motion = vec![secondary_chain(0..2, 1., 0.7)];
    let carried = Playback {
        frame: 2.,
        ..definition.initial
    };
    definition.attach_owner(1, carried)?;
    let mut actor = actor();
    actor.position = [-300., 50., 0.];
    actor.heading = 90.;
    actor.body.scale = 2.;
    let mut enemy = crate::tests::actor(Side::Enemy);
    enemy.position = [200., 0., 100.];
    let choices = [0, 1].map(|index| crate::EntryChoice {
        actor: ActorId(index),
        strategy: crate::TargetPolicy::Nearest,
    });
    let prepared = prepare_actors(vec![actor, enemy], 1).with_entry_choices(choices.into())?;
    let actor = &prepared.actors[0];
    let mut model = definition.bind_actor(actor)?;
    let initial = model.shown.clone();
    let weapon = model.weapon_frames()[0].clone();
    assert_eq!(initial.world, world(actor));
    let chain = &model.secondary[0];
    assert!(chain.positions().iter().all(|p| p.is_finite()));
    assert_eq!(model.draw(actor, false)?, &initial);
    assert_eq!(model.weapon_frames()[0], weapon);
    for _ in 0..3 {
        assert_eq!(model.draw(actor, true)?.world, world(actor));
        let mut coordinates = model.shown.bones.iter().flatten().flatten();
        assert!(coordinates.all(|value| value.is_finite()));
        let origin = glam::Vec3::from_array(actor.position);
        let joints = model.secondary[0].positions();
        assert!(joints.iter().all(|joint| joint.distance(origin) < 50.));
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
    let mut definition = definition();
    definition.add_bone("guide", 1, [8., 0., 0.]);
    definition.secondary_motion = vec![secondary_chain(0..3, 1., 0.7)];
    definition
}

#[test]
fn resolved_unison_draw_keeps_body_and_weapon_contact_anchors() -> Result<()> {
    let mut definition = secondary_definition();
    definition.attach_layer(0, 1, definition.rigid_layer(0))?;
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
        let clock = BattleClock::Running;
        models.advance_for_contacts(&mut frame, clock, false, UpdatePhase::FinishPose, &[])?;
        let anchor =
            |resource| models.anchor_at(ActorId(0), anchor(ResourceId(resource), 1), placement);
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
fn secondary_motion_keeps_history_and_leaves_terminal_guides_at_the_sampled_pose() -> Result<()> {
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
    let mut animated = definition.clone().bind_actor(&subject)?;
    let before = animated.shown.clone();
    animated.step_ticks(&subject, 8)?;
    assert_ne!(before.bones[1], animated.shown.bones[1]);
    let mut fresh = definition;
    fresh.initial.frame = animated.shown.frame;
    let restarted = fresh.clone().bind_actor(&subject)?;
    assert_ne!(animated.shown.bones[1], restarted.shown.bones[1]);
    fresh.secondary_motion.clear();
    let sampled = fresh.bind_actor(&subject)?;
    assert_eq!(animated.shown.bones[2], sampled.shown.bones[2]);
    assert_ne!(position(&animated, 1), position(&sampled, 1));
    assert_eq!(position(&animated, 2), position(&sampled, 2));

    let mut resumed = animated.clone();
    let positions = animated.secondary[0].positions().to_vec();
    let velocity = animated.secondary[0].velocity().to_vec();
    let anchors = [0, 1, 2].map(|bone| position(&animated, bone));
    subject.position[0] += 10.;
    for _ in 0..60 {
        animated.step(&subject, false)?;
        assert_eq!(animated.secondary[0].positions(), positions);
        assert_eq!(animated.secondary[0].velocity(), velocity);
        // Driven joints retain world positions, while the undriven terminal
        // guide follows the recomposed actor transform.
        assert!((position(&animated, 1)[0] - anchors[1][0]).abs() < 0.00001);
        assert_eq!(position(&animated, 2)[0], anchors[2][0] + 10.);
    }
    animated.step(&subject, true)?;
    resumed.step(&subject, true)?;
    assert_eq!(animated.shown, resumed.shown);

    let mut invalid = (*animated.definition).clone();
    invalid.secondary_motion[0].joints[1].node = 255;
    assert!(invalid.bind_actor(&subject).is_err());
    Ok(())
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
    body.untracked_clip(2);
    let selected_clip = binding(1);
    let omitted_clip = binding(2);

    let mut actor = actor();
    actor.position[1] = 50.;
    let mut selected = body.bind_actor(&actor)?;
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
    selected.step_ticks(&actor, 5)?;
    selected.play(omitted_clip, 0., 0., false, 1)?;
    selected.step(&actor, true)?;
    assert_eq!(selected.animation.local[1].translation()[0], 2.);
    selected.play(selected_clip, 2., 0., false, 4)?;
    selected.step(&actor, true)?;
    assert_eq!(selected.animation.local[1].translation()[0], 2.);
    selected.step(&actor, true)?;
    crate::tests::assert_close(selected.animation.local[1].translation()[0], 8., 0.00001);

    // Both clips supply the same stationary transforms. Clip 1 selects both chains.
    let ordinary_clip = binding(0);
    let pose = pose(0., 0., 1);
    let mut body = (*selected.definition).clone();
    body.secondary_motion[1] = secondary_chain(1..3, 1., 0.7);
    body.pose_attractions[1].clips.insert(selected_clip.clip);
    let mut parts = body.bind_actor(&actor)?;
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
    crate::tests::actor_with_collider(Side::Party, 1.)
}

#[test]
fn sole_contacts_raise_only_the_drawing_and_leave_airborne_poses_alone() -> Result<()> {
    let mut definition = definition();
    definition.sole_points = Some(Arc::from([(0, [0., 0., -3.]), (1, [0., 0., -8.])]));
    let definition = Arc::new(definition);
    let mut actor = actor();
    actor.body.scale = 2.;
    for (height, offset, expected) in [(0., 0., 10.), (13., -13., 10.), (25., 0., 25.)] {
        actor.position[1] = height;
        let mut bank = models(std::slice::from_ref(&actor), [Some(definition.clone())])?;
        actor.position[1] += offset;
        bank.begin_draw_movement(std::slice::from_ref(&actor), 0);
        actor.position[1] = height;
        bank.finish_draw_movement(std::slice::from_ref(&actor));
        let model = bank.subject();
        let mut drawn = model.render_frame(&actor);
        drawn.place_for_draw([0., offset, 0.]);
        let hand = anchor(definition.resource, 1);
        assert_eq!(bank.anchor(ActorId(0), hand)?[1], height + 6.);
        assert_eq!(bank.draw_anchor(ActorId(0), hand)?[1], expected + 6.);
        assert_eq!(drawn.world[3][1], expected);
        assert_eq!(model.shown.world[3][1], height);
        assert_eq!(drawn.bones, model.shown.bones);
    }
    Ok(())
}

#[test]
fn detached_flash_uses_the_pose_sampled_on_its_emission_tick() -> Result<()> {
    use crate::Cue;
    let mut model = secondary_definition();
    model.initial.rate = 1.;
    // Give the animated foot its own track while the hand follows secondary motion.
    model.skeleton.bones.push(Bone {
        name: "foot".into(),
        ..model.skeleton.bones[1].clone()
    });
    model.sole_points = Some(Arc::from([(3, [0., 0., -8.])]));
    model.clip_mut(0).tracks[0] = linear_track(3, 10., [[2., 0., 3.], [12., 0., 13.]]);
    let carried = body_with_component_and_carried_loop()?
        .weapons
        .pop()
        .unwrap();
    let bone = |resource| crate::AttackOrigin::Bone(anchor(resource, 1));
    let tip = bone(carried.primary_resource());
    model.weapons.push(carried);
    let mut prepared = crate::tests::prepared(vec![actor(), crate::tests::actor(Side::Enemy)], 10);
    let attack = prepared.attack_mut(0);
    let appearance = crate::EffectAppearance {
        resource: ResourceId(12),
        member: 0,
    };
    let flash = AttackEvent::EffectAt {
        appearance,
        origin: bone(model.resource),
        heading: None,
        scale: None,
        follow: false,
    };
    let immediate = AttackEvent::InitializedEffect {
        appearance,
        origin: tip,
    };
    attack.events = vec![(2, AttackEvent::Turn(180.)), (2, flash), (2, immediate)];
    let mut battle = prepared.finish()?;
    battle.show_owner(model)?;
    for input in [Start(0, 0, 1), Tick, Tick, Tick, Tick] {
        let frame = battle.model_step(input, false)?;
        for pair in frame.cues.windows(2) {
            if let [Cue::Effect(first), Cue::InitializedEffect(second)] = pair {
                let pose = &frame.models[0];
                assert!(pose.sole_lift > 0. && pose.sole_lift < 5.);
                let hand = WeaponAttachment::Bone(1).world(pose);
                assert_eq!(first.origin, hand[3][..3]);
                let weapon = &frame.weapons[0];
                assert!(weapon.frame > 0.);
                let tip = resonance_content::animation::multiply(weapon.world, weapon.bones[1]);
                assert_eq!(second.origin, tip[3][..3]);
                return Ok(());
            }
        }
    }
    anyhow::bail!("missing attack effects")
}

#[test]
fn carried_body_inherits_host_sole_correction_until_release() -> Result<()> {
    for (lift, child_lift) in [(0., 0.), (0., 20.), (5., 20.)] {
        let lifted = |height: f32| {
            let mut body = definition();
            if height != 0. {
                body.sole_points = Some(Arc::from([(0, [0., 0., -height])]));
            }
            Arc::new(body)
        };
        let host = lifted(lift);
        let child = lifted(child_lift);
        let link = |actor, host| crate::HostedParticipant {
            actor: ActorId(actor),
            host: ActorId(host),
            anchor: anchor(child.resource, 1),
            release: resonance_content::battle_profile::HostedBody {
                release_on_hurt: true,
                release_below_half_health: false,
                release_on_defeat: false,
                launch_on_release: false,
            },
            released_hurt: [None; 2],
        };
        let parent = link(1, 0);
        let nested = link(2, 1);
        let mut actors = vec![actor(); 3];
        let mut models = models(&actors, [Some(host), Some(child.clone()), Some(child)])?;
        models.begin_draw_movement(&actors, 0);
        actors[0].position = [10., 25., 0.];
        models.finish_draw_movement(&actors);
        let mut battle = prepare_actors(actors, 1)
            .with_hosted_participants(vec![nested, parent])?
            .finish()?;
        battle.set_models(models);
        let mut frame = battle.snapshot();
        frame.combat_active = true;
        battle.advance_models(&mut frame, BattleClock::Held, false)?;
        assert_eq!(frame.models[0].world[3][1], lift);
        for pair in frame.models.windows(2) {
            assert_eq!(
                pair[1].grounded_host,
                Some(GroundedHost::Joint(pair[0].actor, 1))
            );
            assert_eq!(pair[1].world, WeaponAttachment::Bone(1).world(&pair[0]));
            assert!(pair[1].sole_points.is_none());
        }
        let models = battle.models.as_mut().unwrap();
        assert_eq!(models.body_placements()[1].unwrap()[3][1], 28.);
        models.release_hosted_body(nested.actor, nested.released_hurt)?;
        battle.prepared.hosted_participants.remove(0);
        battle.advance_models(&mut frame, BattleClock::Held, false)?;
        assert_eq!(frame.models[2].grounded_host, None);
        assert_eq!(frame.models[2].world[3][1], child_lift);
    }
    Ok(())
}

#[test]
fn body_gap_uses_posed_spheres_at_current_placement_without_advancing() -> Result<()> {
    let mut definition = definition();
    definition.body_spheres = vec![sphere(0, 1.), sphere(1, 2.)];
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
    let shown = models.subject().shown.clone();
    first.position[0] = 80.;
    first.heading = 180.;
    crate::tests::assert_close(gap(&first, &second), 18., 0.0001);
    first.heading = 0.;
    first.body.scale = 2.;
    assert_eq!(gap(&first, &second), 13.);
    second.position[0] = 80.;
    assert_eq!(gap(&first, &second), 0.01);
    assert_eq!(models.subject().shown, shown);
    first.position = [0.; 3];
    first.body.scale = 1.;
    second.position[0] = 100.;
    models.subject_mut().animation.clock.rate = 1.;
    let approach = |models: &Models, first: &Actor| {
        models.approach_gap(ActorId(0), first, ActorId(1), &second)
    };
    for (hit_stop, expected) in [(0, 94.), (1, 95.)] {
        first.hit_stop = hit_stop;
        models.prepare_approach_geometry(&[first.clone(), second.clone()])?;
        assert_eq!(approach(&models, &first), Some(expected));
        assert_eq!(
            models.body_gap(ActorId(0), &first, ActorId(1), &second),
            Some(95.)
        );
        assert_eq!(models.subject().shown, shown);
        assert_eq!(models.subject().animation.clock.frame, 0.);
        models.finish_approach_queries();
        assert_eq!(approach(&models, &first), Some(95.));
    }
    Ok(())
}

#[test]
fn affine_root_policy_preserves_translation_observation_and_shear() -> Result<()> {
    fn held<const N: usize>(value: [f32; N]) -> Option<Channel<N>> {
        Some(Channel {
            interpolation: Interpolation::Step,
            times: vec![0., 10. / FRAME_HZ],
            values: vec![value; 2],
        })
    }
    let node = |translation, rotation, scale| {
        let mut node = NodeTrack::new(Transform::default());
        node.translation = held(translation);
        node.rotation = held(rotation);
        node.scale = held(scale);
        Arc::new(node)
    };
    let mut definition = definition();
    // Two individually rigid rotations around a nonuniform scale compose to a shear.
    let first = [
        0.6613770059156627,
        0.25016086033996915,
        0.25016086033996915,
        0.6613770059156626,
    ];
    let last = [
        -0.6445546065376735,
        -0.2907737250699674,
        -0.2907737250699674,
        0.6445546065376734,
    ];
    let scale = [1.1327822185373186, 1., 0.8827822185373188];
    let nodes = vec![
        node([10., 20., 30.], first, scale),
        node([0.; 3], last, [1.; 3]),
    ];
    definition.clip_mut(0).tracks[0] = Track { bone: 0, nodes };
    definition.suppress_root_translation = [false, true, false];
    let subject = actor();
    let model = definition.bind_actor(&subject)?;
    assert_eq!(model.shown.root_translation, [10., 20., 30.]);
    assert_eq!(model.shown.bones[0][3], [10., 0., 30., 1.]);
    assert_vector_close(model.shown.bones[0][1], [0.25, 1., 0., 0.], 0.000001);
    Ok(())
}

#[test]
fn hurt_restarts_the_selected_clip_and_preserves_the_contact_frames_drawing_pose() -> Result<()> {
    let mut definition = definition();
    definition.reactions.hurt = [Some(1), Some(0)];
    definition.clip_mut(1).tracks[0] = linear_track(1, 10., [[12., 0., 3.], [22., 0., 3.]]);
    let mut actor = actor();
    let mut model = definition.bind_actor(&actor)?;
    let held = model.shown.clone();
    model.hurt(false)?;
    assert_eq!(model.shown, held);
    model.step_ticks(&actor, 2)?;
    assert_eq!(model.shown.bones[1][3][0], 4.);
    let interrupted = model.shown.clone();
    model.hurt(false)?;
    assert_eq!(model.shown, interrupted);
    assert_eq!(model.draw(&actor, false)?.bones, interrupted.bones);
    model.step_ticks(&actor, 6)?;
    assert_eq!(model.shown.clip, 1);
    assert!(model.shown.frame > 0.);
    model.hurt(false)?; // Repeated contacts restart the same clip.
    assert_eq!(model.draw(&actor, true)?.frame, 0.);
    model.hurt(true)?;
    assert_eq!(model.draw(&actor, true)?.clip, 0);
    actor.position = [100., 20., 30.];
    actor.reaction.direction = [0., 0., 1.];
    for (remaining, offset) in (0..=10)
        .rev()
        .zip([0., 36., 0., 28., 0., 20., 0., 12., 0., 4., 0.])
    {
        actor.reaction.hit_shake_ticks = remaining;
        assert_eq!(
            model.draw(&actor, false)?.world[3],
            [100., 20., 30. + offset, 1.]
        );
        assert_eq!(actor.position, [100., 20., 30.]);
    }
    actor.reaction.direction = [0.; 3];
    actor.reaction.hit_shake_ticks = 9;
    assert_eq!(model.draw(&actor, false)?.world[3], [136., 20., 30., 1.]);
    Ok(())
}

#[test]
fn absent_reaction_slots_preserve_playback_and_declared_missing_clips_fail() -> Result<()> {
    let mut definition = definition();
    definition.initial.rate = 0.5;
    definition.reactions.hurt = [None, Some(1)];
    definition.clip_mut(1).tracks[0] = linear_track(1, 10., [[20., 0., 3.]; 2]);
    definition.reactions.guard = [Some(1), None];
    let actor = actor();
    let mut model = definition.clone().bind_actor(&actor)?;
    model.hurt(false)?;
    let mut airborne = actor.clone();
    airborne.position[1] = 50.;
    model.settle(&airborne, Guarding, &mut false)?;
    model.step(&actor, true)?;
    assert_eq!((model.shown.clip, model.shown.frame), (0, 1.));
    let mut transformed = model.clone();
    transformed.set_motion_aliases([(0, Some(1))].into());
    transformed.step(&actor, true)?;
    assert_eq!((transformed.shown.clip, transformed.shown.frame), (0, 1.5));
    assert_eq!(transformed.shown.bones[1][3][0], 20.);
    transformed.play_part(binding(0), pose(0., 0.5, 0), vec![1])?;
    transformed.set_motion_aliases([(0, None), (1, None)].into());
    transformed.play(binding(0), 0., 0.5, false, 0)?;
    transformed.hurt(true)?;
    transformed.settle(&actor, Guarding, &mut false)?;
    transformed.step(&actor, true)?;
    assert_eq!((transformed.shown.clip, transformed.shown.frame), (0, 2.));
    assert_eq!(transformed.shown.bones[1][3][0], 20.);
    model.hurt(true)?;
    model.step(&actor, true)?;
    assert_eq!((model.shown.clip, model.shown.frame), (1, 0.));
    definition.reactions.guard = [Some(99), None];
    assert!(definition.bind_actor(&actor).is_err());
    Ok(())
}

fn reactions() -> ModelDefinition {
    let mut definition = definition();
    definition.idle_motions = [Some(0); 2];
    definition.extend_clips(1, 41..=47);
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
    definition
}

fn check_airborne_reactions(actor: &Actor, definition: &ModelDefinition) -> Result<()> {
    use crate::RecoilKind::{Down, Launched};
    let hurt_battle = |kind, vertical, falling_blend| -> Result<Battle> {
        let mut owner = actor.clone();
        owner.position[1] = 1000.;
        let mut definition = definition.clone();
        definition.reactions.falling_blend = falling_blend;
        let mut battle = prepare_actors(vec![owner], 1).finish()?;
        battle.show_owner(definition)?;
        battle.begin_hurt(ActorId(0), 100, &mut Vec::new());
        battle.actors[0].reaction.recoil.kind = kind;
        battle.actors[0].movement.vertical = vertical;
        battle.actors[0].movement.gravity = 0.;
        Ok(battle)
    };
    for (kind, vertical, clip, blend) in [
        (Launched, 3., 44, 4),
        (Launched, -3., 45, 16),
        (Launched, -3., 45, 12),
        (Down, 3., 42, 8),
        (Down, 0., 42, 8),
    ] {
        let mut battle = hurt_battle(kind, vertical, blend)?;
        let weights =
            (0..=blend).map(|age| (age, (clip, 0., f32::from(age) / f32::from(blend + 1))));
        battle.check_steps(weights, |battle, _| {
            let frame = battle.model_step(Tick, true)?;
            let held = battle.model_step(Pause, true)?;
            assert_eq!(held.models, frame.models, "paused reaction keeps its blend");
            let pose = &frame.models[0];
            Ok((pose.clip, pose.frame, pose.blend_weight))
        })?;
        let shown = &battle.model_step(Tick, true)?.models[0];
        assert_eq!((shown.frame, shown.blend_weight), (0.5, 1.));
    }
    let mut battle = hurt_battle(Launched, 0., 16)?;
    battle.model_requests.push(ModelRequest::Hurt {
        actor: ActorId(0),
        alternate: false,
    });
    let mut contact = battle.publish(Vec::new());
    battle.advance_models(&mut contact, BattleClock::Running, true)?;
    assert_eq!(contact.models[0].clip, 41, "contact owns its hurt pose");
    battle.actors[0].movement.gravity = crate::movement::GRAVITY;
    // Zero velocity retains hurt. A negative vertical speed starts falling.
    battle.check_steps([(Tick, 41), (Tick, 45)], |battle, input| {
        Ok(battle.model_step(input.clone(), true)?.models[0].clip)
    })?;
    for (finished, height, expected) in [(false, 0., 42), (true, 0., 46), (true, 10., 42)] {
        let mut battle = hurt_battle(Down, 0., 16)?;
        battle.actors[0].position[1] = height;
        battle.actors[0].reaction.recoil.delay = 2;
        battle.actors[0].reaction.recoil.pending = [6., 0.];
        battle.actors[0].reaction.direction = [1., 0., 0.];
        let start_x = battle.actors[0].position[0];
        let model = battle.models.as_mut().unwrap().subject_mut();
        let motion = binding(41);
        let start = if finished {
            model.duration(motion)?
        } else {
            0.
        };
        model.play(motion, start, 0.5, false, 0)?;
        model.step_ticks(&battle.actors[0], 2)?;
        assert_eq!(battle.model_step(Tick, true)?.models[0].clip, 41);
        let released = &battle.model_step(Tick, true)?.models[0];
        assert_eq!(
            (released.clip, released.frame),
            (expected, 0.),
            "finished={finished}, height={height}"
        );
        assert_eq!(battle.actors[0].position[0], start_x + 6.);
    }
    Ok(())
}

#[test]
fn reaction_poses_follow_native_state_and_keep_active_clocks() -> Result<()> {
    use crate::RecoilKind::{Down, LandingLaunch, Normal, SettledLaunch};
    let definition = reactions();
    let mut actor = actor();
    let mut model = definition.clone().bind_actor(&actor)?;
    model.settle_and_step(&actor, Guarding, true)?;
    let frame = model.shown.clone();
    model.settle_and_step(&actor, Guarding, false)?;
    assert_eq!(model.shown, frame, "held guard keeps its playback");
    assert_eq!(frame.clip, 41);

    actor.position[1] = 50.;
    assert_eq!(model.settle_clip(&actor, Guarding)?, 42);
    check_airborne_reactions(&actor, &definition)?;
    assert_eq!(model.settle_clip(&actor, KnockedDown)?, 42); // Airborne knockdown waits for landing.

    actor.position[1] = 0.;
    for (kind, blend) in [(Down, 12), (SettledLaunch, 4)] {
        actor.reaction.recoil.kind = kind;
        model.hurt(false)?;
        model.set_end(3.)?;
        for frame in [0., 0., 0., 0., 0., 0.5, 1., 1.5, 2., 2.5, 3.] {
            model.settle(&actor, KnockedDown, &mut true)?;
            model.step(&actor, true)?;
            assert_eq!((model.clip, model.shown.frame), (41, frame));
        }
        assert_eq!(model.settle_clip(&actor, KnockedDown)?, 41); // Paused final sample retains the hit pose.
        model.settle(&actor, KnockedDown, &mut true)?;
        assert_eq!(model.clip, 46);
        for _ in 0..=blend {
            assert_eq!(model.draw(&actor, true)?.frame, 0.);
            model.settle(&actor, KnockedDown, &mut false)?;
        }
        assert_eq!(model.draw(&actor, true)?.frame, 0.5);
        assert_eq!(model.settle_clip(&actor, GettingUp)?, 47);
        model.expect_frames(&actor, [0., 0., 0., 0., 0., 0.5])?;
    }
    let mut fallback = definition.clone();
    fallback.reactions.down = None;
    fallback.reactions.stagger_down = Some(46);
    actor.reaction.recoil.kind = LandingLaunch;
    let mut fallback_models = single_model(&actor, Arc::new(fallback))?;
    let fallback_model = fallback_models.subject_mut();
    fallback_model.settle(&actor, KnockedDown, &mut false)?;
    fallback_model.step_ticks(&actor, 5)?;
    // A missing down slot permits the fallback drawing, but cannot admit landing damage.
    assert_eq!(fallback_model.clip, 46);
    assert!(!fallback_models.down_pose_ready(ActorId(0)));

    actor.reaction.recoil.kind = Normal;
    for get_up in [None, Some(47)] {
        let mut body = definition.clone();
        body.reactions.get_up = get_up;
        let mut battle = prepare_actors(vec![actor.clone()], 1).finish()?;
        battle.show_owner(body)?;
        let owner = ActorId(0);
        battle.actors[0].reaction.recoil.kind = SettledLaunch;
        battle.enter_get_up(owner);
        crate::tests::step_idle(&mut battle, crate::knockdown::GET_UP_DURATION)?;
        if get_up.is_some() {
            assert_eq!(battle.activity(owner), GettingUp);
            let held = battle.snapshot().models;
            battle.step_paused()?;
            assert_eq!(battle.snapshot().models, held);
            assert_eq!(battle.activity(owner), GettingUp);
            battle.idle_until(60, |battle, _| {
                let motion = battle.motion();
                assert_eq!(motion.clip, 47);
                assert_eq!(
                    battle.activity(owner),
                    if motion.finished { Idle } else { GettingUp }
                );
                motion.finished
            })?;
            let end = battle.motion();
            assert_eq!(end.frame, end.end);
            battle.idle()?;
            let idle = battle.motion();
            assert_eq!((idle.clip, idle.frame, idle.finished), (0, 0., false));
        }
        assert_eq!(battle.activity(owner), Idle);
    }
    check_common_poses(definition, actor)
}

fn check_common_poses(mut common: ModelDefinition, actor: Actor) -> Result<()> {
    common.attach_body(60, false)?;
    let mut models = single_model(&actor, Arc::new(common))?;
    let base = prepare_actors(vec![actor], 1).finish()?.snapshot();
    for (pose, clip) in [
        (CommonPose::Jump, 44),
        (CommonPose::Backstep, 45),
        (CommonPose::Taunt, 46),
        (CommonPose::Returning, 44),
        (CommonPose::Stopping, 47),
        (CommonPose::Chant, 43),
        (CommonPose::Cast, 42),
    ] {
        let mut frame = base.clone();
        frame.model_requests.push(ModelRequest::Common {
            actor: ActorId(0),
            pose,
        });
        models.advance(&mut frame, BattleClock::Running, false)?;
        let observed = models.primary_motion();
        assert_eq!(observed.clip, clip, "{pose:?}");
        if pose == CommonPose::Chant {
            assert_eq!((observed.rate, observed.loop_start), (1., 2.));
            let model = models.subject_mut();
            let frames = [0.; 8]
                .into_iter()
                .chain((1..=10).map(|frame| frame as f32))
                .chain([3.]);
            let rows = frames.enumerate().map(|(i, f)| (i, (f, f)));
            check_steps(model, rows, |model, _| {
                let body = model.draw(&base.actors[0], true)?.frame;
                Ok((body, model.weapon_frames()[0].frame))
            })?;
        }
    }
    let mut frame = base;
    frame.actors[0].activity = Recovering;
    frame.actors[0].movement.vertical = 0.;
    for _ in 0..100 {
        models.tick(&mut frame, true)?;
    }
    let pose = models.primary_motion();
    assert_eq!(pose.clip, 42);
    assert_eq!(pose.frame, pose.end, "sustained cast retains its endpoint");
    frame.actors[0].activity = Activity::Hurt;
    frame.model_requests.push(ModelRequest::Hurt {
        actor: ActorId(0),
        alternate: false,
    });
    models.advance(&mut frame, BattleClock::Running, true)?;
    assert_eq!(models.primary_motion().clip, 41);
    frame.actors[0].activity = Idle;
    models.advance(&mut frame, BattleClock::Running, true)?;
    assert_eq!(
        models.primary_motion().clip,
        41,
        "idle availability does not cut off the new hurt pose"
    );
    Ok(())
}

#[test]
fn sparse_clips_retain_omitted_channels_and_restore_untracked_secondary_targets() -> Result<()> {
    let mut definition = definition();
    // The hand and cloth guide start at the same authored offset.
    let mut guide = definition.skeleton.bones[1].clone();
    guide.name = "cloth guide".into();
    definition.skeleton.bones.push(guide);
    definition
        .secondary_motion
        .push(secondary_chain([0, 2], 1., 0.7));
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
    let initial = definition.clip_mut(0);
    let mut guide_track = initial.tracks[0].clone();
    guide_track.bone = 2;
    initial.tracks.extend([root_track, guide_track]);
    definition.motions.insert(2, Arc::new(sparse));
    definition.untracked_clip(3);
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
        model.play(binding(2), 0., 0.5, false, blend)?;
        // Blending approaches the bind translation; subsequent sparse samples
        // retain its last mixed value. Without a blend, it never changes.
        for (step, x) in translations.into_iter().enumerate() {
            model.step(&subject, true)?;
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
        model.play(binding(3), 0., 0.5, false, blend)?;
        for _ in 0..u16::from(blend) + 2 {
            assert_eq!(model.draw(&subject, true)?.bones[1], retained);
        }
        // A later authored translation replaces the retained channel normally.
        model.play(binding(1), 0., 0.5, false, 0)?;
        assert_eq!(model.draw(&subject, true)?.bones[1], retained);
        assert_eq!(model.draw(&subject, true)?.bones[1][3][0], 2.5);
    }
    Ok(())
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
        let mut model = definition().bind_actor(&actor)?;
        let outgoing = model.shown.bones.clone();
        model.play(binding(1), 3., 0.5, false, blend)?;
        for &weight in weights {
            assert_eq!(model.draw(&actor, true)?.frame, 3.);
            assert_eq!(model.shown.blend_weight, weight);
            if blend == 0 {
                assert_eq!(model.shown.bones, outgoing);
            } else {
                assert!((model.shown.bones[1][3][0] - (2. + 3. * weight)).abs() < 0.00001);
            }
            let held = model.shown.clone();
            assert_eq!(model.draw(&actor, false)?, &held);
        }
        assert_eq!(model.draw(&actor, true)?.frame, 3.5);
        assert_eq!(model.shown.blend_weight, 1.);
        assert_eq!(model.shown.bones[1][3][0], 5.5);
    }
    let mut model = definition().bind_actor(&actor)?;
    model.play(binding(1), 3.5, 0.5, false, 0)?;
    model.step(&actor, true)?;
    // Stored finishers retain their authored slow motion.
    check_steps(&mut model, [(0., 3.5), (0.25, 3.75)], |model, &rate| {
        model.set_rate(rate)?;
        model.step(&actor, true)?;
        assert_eq!((model.shown.clip, model.shown.blend_weight), (1, 1.));
        Ok(model.shown.frame)
    })?;
    model.set_rate(0.005)?;
    model.step(&actor, true)?;
    assert!((model.shown.frame - 3.755).abs() < 0.000001);
    model.play(binding(1), 3.755, -0.005, false, 0)?;
    model.step_ticks(&actor, 2)?;
    assert!((model.shown.frame - 3.75).abs() < 0.000001);
    assert!(model.set_rate(f32::NAN).is_err());
    Ok(())
}

fn with_linked_body(mut body: ModelDefinition) -> Result<Arc<ModelDefinition>> {
    body.attach_body(0, true)?;
    Ok(Arc::new(body))
}

#[test]
fn only_body_layers_follow_rate_changes() -> Result<()> {
    let actor = actor();
    for (definition, independent_rate) in [
        (Arc::new(body_with_component_and_carried_loop()?), 0.5),
        (body_with_mapped_weapons()?, 0.),
    ] {
        let mut model = Model::new(definition, ActorId(0), &actor)?;
        let before = model.weapon_frames();
        model.set_rate(1.)?;
        model.step(&actor, true)?;
        let after = model.weapon_frames();
        assert_eq!(after[0].frame, before[0].frame + 1.);
        assert_eq!(after[0].frame, model.shown.frame);
        assert_eq!(after[1].frame, before[1].frame + independent_rate);
    }
    Ok(())
}

#[test]
fn linked_body_keeps_the_last_authored_chain_target_across_an_omitted_clip() -> Result<()> {
    let actor = actor();
    let mut body = secondary_definition();
    body.initial.frame = 7.;
    body.clip_mut(1).tracks.clear();
    let mut model = Model::new(with_linked_body(body)?, ActorId(0), &actor)?;
    model.play(binding(1), 0., 0., false, 4)?;
    model.step_ticks(&actor, 5)?;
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
    for (from_current, action_pose, next_pose) in [(false, 2.2, 2.4), (true, 3.48, 3.36)] {
        let mut body = definition();
        body.reactions.blend_from_current_pose = from_current;
        let (mut models, mut frame) = model_scene(vec![actor()], with_linked_body(body)?)?;
        let play = |frame| play_request(1, pose(frame, 0., 4));
        // Each ordinary visit advances texture time once. A request between the
        // two contact passes must use the geometry visit's outgoing sample.
        let initial_tick = models.subject().shown.texture_tick;
        for (start, finish, early, late, expected, ticks) in [
            (PoseOnly, FinishPose, Some(8.), None, 2., 1),
            (PoseOnly, FinishPose, None, Some(1.), 3.6, 2),
            (ActionPose, ActionFinish, None, None, action_pose, 2),
            (PoseOnly, FinishPose, None, None, next_pose, 3),
        ] {
            if start == PoseOnly {
                frame.update += 1;
            }
            for (phase, request) in [(start, early), (finish, late)] {
                frame.model_requests.extend(request.map(play));
                models.advance_for_contacts(&mut frame, BattleClock::Running, false, phase, &[])?;
            }
            let model = models.subject();
            let layer = &model.weapon_frames()[0];
            crate::tests::assert_close(model.shown.bones[1][3][0], expected, 0.00001);
            assert_eq!(layer.bones[1], model.shown.bones[1]);
            let texture = layer.texture.unwrap().scroll_position.unwrap()[0];
            assert_eq!(texture, initial_tick as i64 + ticks);
        }
    }
    Ok(())
}

fn body_with_mapped_weapons() -> Result<Arc<ModelDefinition>> {
    let mut body = with_linked_body(definition())?;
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
    Arc::make_mut(&mut body).attach_layer(0, 0, owner)?;
    Ok(body)
}

#[test]
fn unison_restore_keeps_a_linked_body_on_the_outgoing_pose() -> Result<()> {
    let actor = crate::tests::actor(Side::Enemy);
    let attack_clip = binding(1);
    for (from_current, expected) in [(false, 2.2), (true, 3.48)] {
        let mut body = body_with_mapped_weapons()?;
        Arc::make_mut(&mut body).reactions.blend_from_current_pose = from_current;
        let mut models = models(std::slice::from_ref(&actor), [Some(body)])?;
        let ordinary = models.subject().weapon_frames();
        models.begin_unison_weapons();
        let model = models.subject_mut();
        model.play(attack_clip, 8., 0., false, 4)?;
        model.step_ticks(&actor, 2)?;
        crate::tests::assert_close(model.shown.bones[1][3][0], 3.6, 0.00001);
        model.weapon_visible(None, false)?;
        model.weapon_visible(Some(WeaponSlot(0)), false)?;
        models.end_unison_weapons();

        // Interrupt the hit blend. The first step toward 3 starts from the
        // current pose (3.6) when requested or the old baseline (2).
        let model = models.subject_mut();
        assert_eq!(model.weapons.len(), 2);
        for (layer, saved) in model.weapon_frames().iter().zip(&ordinary) {
            assert!(layer.visible);
            assert_eq!(layer.texture, saved.texture);
            assert_eq!(layer.bones[1], model.shown.bones[1]);
        }
        model.play(attack_clip, 1., 0., false, 4)?;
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
fn unison_restore_discards_the_pose_of_a_temporary_weapon_in_the_same_slot() -> Result<()> {
    let actor = actor();
    let attack_clip = binding(1);
    let body = body_with_mapped_weapons()?;
    let mut temporary = (*body.weapons[1]).clone();
    temporary.layers[0].resource = ResourceId(10);
    let mut models = models(std::slice::from_ref(&actor), [Some(body)])?;
    let ordinary = models.subject().weapon_frames();
    models.begin_unison_weapons();
    models.override_weapons(ActorId(0), &[Arc::new(temporary)])?;
    let model = models.subject_mut();
    model.play(attack_clip, 8., 0., false, 1)?;
    model.step(&actor, true)?;
    assert_eq!(model.weapon_frames()[0].frame, 8.);
    models.end_unison_weapons();
    let model = models.subject();
    let restored = model.weapon_frames();
    assert_eq!(restored[0].frame, model.shown.frame);
    assert_eq!(restored[1], ordinary[1]);
    Ok(())
}

#[test]
fn replacement_during_blend_retains_its_baseline_and_reaches_each_endpoint() -> Result<()> {
    let actor = actor();
    let attack_clip = binding(1);
    for elapsed in [1, 4] {
        let mut model = definition().bind_actor(&actor)?;
        model.play(attack_clip, 8., 0.5, false, 4)?;
        model.step_ticks(&actor, elapsed + 1)?;
        assert!(model.shown.bones[1][3][0] > 2.);
        let mut baseline = 2.;
        for frame in [4., 1.] {
            let held = model.shown.clone();
            model.play(attack_clip, frame, 0., false, 4)?;
            assert_eq!(model.shown, held);
            assert_eq!(model.draw(&actor, false)?.bones, held.bones);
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
        (BattleClock::Running, false, false, false, 5.5),
        (BattleClock::Held, false, false, false, 5.),
        (BattleClock::Running, true, false, false, 5.),
        (BattleClock::Running, false, true, false, 5.),
        (BattleClock::Running, false, false, true, 5.5),
    ] {
        for blend in [0, 1, 2] {
            let mut definition = definition();
            definition.initial = playback(1, 3., 0., false);
            definition.attach_owner(0, playback(1, 3., 0.5, false))?;
            let (mut models, mut frame) = model_scene(vec![actor.clone()], definition)?;
            models.subject_mut().set_rate(0.5)?;
            if resuming {
                frame.paused_actors.push(ActorId(0));
                models.advance(&mut frame, BattleClock::Running, false)?;
                frame.paused_actors.clear();
            } else {
                models.hold(&mut frame)?;
            }
            frame.update += 1;
            if paused {
                frame.paused_actors.push(ActorId(0));
            }
            if already_advanced {
                models.advance(&mut frame, clock, false)?;
            }
            for start in [8., 4.] {
                frame
                    .model_requests
                    .push(play_request(0, pose(start, 0.5, blend)));
            }
            models.advance(&mut frame, clock, false)?;
            let shown = frame.models[0].clone();
            let x = if blend == 1 { 6. } else { expected_x };
            let weight = if blend <= 1 { 1. } else { 0. };
            assert_eq!((shown.frame, shown.blend_weight), (4., weight));
            assert_eq!(shown.bones[1][3][0], x);
            assert_eq!(frame.weapons[0].bones[1][3][0], x);
            models.advance(&mut frame, clock, false)?;
            assert_eq!(frame.models[0], shown);
            if blend <= 1 {
                frame.paused_actors.clear();
                models.tick(&mut frame, false)?;
                if paused {
                    assert_eq!(frame.models[0].frame, 4.);
                    models.tick(&mut frame, false)?;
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
    let mut model = definition().bind_actor(&actor)?;
    for (frame, rate, duration) in [
        (f32::NAN, 0.5, 10.),
        (0., 1e-14, 10.),
        (0., f32::INFINITY, 10.),
        (0., 5., 10.),
        (0., -5., 10.),
        (0., 0.5, 4000.),
    ] {
        let mut invalid = definition();
        invalid.initial.frame = frame;
        invalid.initial.rate = rate;
        invalid.clip_mut(0).duration_frames = duration;
        assert!(invalid.bind_actor(&actor).is_err());
        if duration == 10. {
            let before = model.shown.clone();
            assert!(model.play(binding(1), frame, rate, false, 4).is_err());
            assert_eq!(model.shown, before);
        }
    }
    Ok(())
}

#[test]
fn resting_pose_uses_health_and_keeps_actions_and_active_idle_clocks() -> Result<()> {
    let mut definition = definition();
    definition.extend_clips(0, [41, 42, 43, 44]);
    definition.initial.clip = 42;
    definition.idle_motions = [Some(41), Some(42)];
    definition.idle_expression = [1, 2, 3, 4];
    definition.reactions.walk = Some(43);
    definition.reactions.run = Some(44);
    let mut subject = actor();
    subject.hp = 24;
    let mut model = definition.bind_actor(&subject)?;
    assert_eq!(model.shown.texture_layers, [1, 2, 3, 4]);
    model.shown.texture_layers = [9; 4];
    model.settle(&subject, Idle, &mut false)?;
    assert_eq!(model.shown.texture_layers, [1, 2, 3, 4]);
    assert_eq!(model.draw(&subject, true)?.clip, 42);
    let shown = model.shown.clone();
    model.settle_and_step(&subject, Idle, false)?;
    assert_eq!(
        model.shown, shown,
        "rest selection does not restart playback"
    );
    subject.hp = 25;
    // Changing health only takes effect when the idle cycle finishes.
    for (finished, clip) in [(false, 42), (true, 41)] {
        if finished {
            model.animation.clock.finished = true;
        }
        model.settle_and_step(&subject, Idle, false)?;
        assert_eq!(model.shown.clip, clip);
    }
    let mut injured = model.clone();
    injured.animation.clock.finished = true;
    subject.hp = 24;
    assert_eq!(injured.settle_clip(&subject, Idle)?, 42);
    assert_eq!(injured.animation.clock.blend, 12);
    subject.hp = 25;
    model.play(binding(1), 0., 1., false, 0)?;
    model.settle_and_step(&subject, Activity::Action, false)?;
    assert_eq!(model.shown.clip, 1);
    assert_eq!(model.settle_clip(&subject, Recovering)?, 1); // Unfinished recovery keeps its pose.
    subject.side = Side::Enemy;
    assert_eq!(model.settle_clip(&subject, Idle)?, 1); // Enemy idle waits for its unfinished pose.
    model.step_ticks(&subject, 40)?;
    assert_eq!(model.settle_clip(&subject, Recovering)?, 1); // Enemy recovery retains its final pose.
    let mut completed = model.clone();
    assert_eq!(completed.settle_clip(&subject, Idle)?, 41); // Enemy idle follows the finished pose.
    assert_eq!(completed.animation.clock.blend, 8);
    subject.side = Side::Party;
    model.settle_and_step(&subject, Recovering, false)?;
    assert_eq!(model.shown.clip, 41);
    // Idle holds for sixteen visits while blending out of recovery.
    model.expect_frames(&subject, [0.; 16].into_iter().chain([0.5]))?;
    model.play(binding(1), 0., 0.5, true, 0)?;
    subject.movement.forward = 5.;
    model.settle_and_step(&subject, Idle, false)?;
    assert_eq!(
        model.shown.clip, 1,
        "AI repositioning keeps its movement pose"
    );
    subject.movement.forward = 0.;
    assert_eq!(model.settle_clip(&subject, Recovering)?, 1); // Looping recovery keeps its pose.
    assert_eq!(model.settle_clip(&subject, Idle)?, 1); // Idle waits for an unfinished action pose.
    let end = model.definition.motions[&1].duration_frames;
    for side in [Side::Party, Side::Enemy] {
        subject.side = side;
        for clip in [43, 44] {
            model.play(binding(clip), 0., 0.5, true, 0)?;
            assert_eq!(model.settle_clip(&subject, Idle)?, 41); // Stopping locomotion permits immediate rest.
        }
        model.play(binding(1), end, 1., true, 0)?;
        assert_eq!(model.settle_clip(&subject, Idle)?, 1); // Looping poses finish a cycle before rest.
        model.step_ticks(&subject, 2)?;
        assert_eq!(model.settle_clip(&subject, Idle)?, 41); // A finished loop may return to rest.
    }
    subject.side = Side::Enemy;
    subject.hp = 1;
    assert_eq!(model.settle_clip(&subject, Idle)?, 41);
    model.play(binding(41), 3., 0.5, false, 0)?;
    model.settle_and_step(&subject, Idle, false)?;
    assert_eq!(model.shown.frame, 3.);
    assert!(model.animation.clock.repeat);
    let end = model.definition.motions[&41].duration_frames;
    model.play(binding(41), end, 0.5, false, 0)?;
    model.step_ticks(&subject, 2)?;
    model.settle_and_step(&subject, Idle, true)?;
    assert!(
        model.shown.frame < end,
        "an already bound rest clip must loop"
    );
    let mut initial_override = (*model.definition).clone();
    initial_override.initial = playback(1, 0., 0.5, true);
    let mut resting = initial_override.bind_actor(&subject)?;
    for _ in 0..50 {
        resting.settle_and_step(&subject, Idle, true)?;
        assert_eq!(resting.clip, 1, "a looping entry override remains bound");
    }
    let mut models = single_model(&subject, Arc::clone(&model.definition))?;
    models.models[0] = Some(model);
    let mut frame = prepare_actors(vec![subject], 1).finish()?.snapshot();
    for repeat in [true, false] {
        models.subject_mut().play(binding(41), 3., 0.5, repeat, 0)?;
        frame.update += 1;
        frame.model_requests.push(ModelRequest::Common {
            actor: ActorId(0),
            pose: CommonPose::Idle,
        });
        models.advance(&mut frame, BattleClock::Running, false)?;
        let pose = models.primary_motion();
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
    let mut body = definition();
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
    let mut model = body.bind_actor(&actor)?;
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
    let mut body = definition();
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
    models.subject_mut().blink_ticks = BLINK_PERIOD_TICKS - 1;
    battle.set_models(models);
    let actor = ActorId(0);
    let face = |battle: &mut crate::Battle| -> Result<_> {
        let mut frame = battle.publish(Vec::new());
        battle.advance_models(&mut frame, BattleClock::Held, false)?;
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
    assert_eq!(battle.activity(actor), GettingUp);
    assert_eq!(face(&mut battle)?, layers);

    crate::tests::step_idle(&mut battle, crate::knockdown::GET_UP_DURATION + 1)?;
    assert_eq!(battle.activity(actor), Idle);
    assert_eq!(face(&mut battle)?, [15, 0, 0, 0]);
    Ok(())
}

#[test]
fn shadow_appearance_does_not_depend_on_the_combat_capsule() -> Result<()> {
    let mut body = definition();
    body.shadow = Some(ShadowDefinition {
        scale: 6.,
        color: [16, 16, 16, 176],
    });
    let mut actor = actor();
    actor.body.collider = Some(crate::Collider::standing(30., 150.));
    let mut model = body.bind_actor(&actor)?;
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
    use resonance_content::battle_action::ContactAttachments::Groups;
    let mut model = definition();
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
        let mut layer = model.rigid_layer(slot);
        layer.skeleton = skeleton;
        model.attach_layer(slot, 1, layer)?;
    }
    for (group, expected) in [
        (0, vec![(8, 0), (8, 1)]),
        (1, vec![(9, 0), (9, 1)]),
        (2, vec![(9, 2)]),
        (3, vec![(7, 1)]),
    ] {
        let anchors = model.contact_anchors(&Groups(vec![group]))?;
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
    assert_eq!(model.contact_anchors(&Groups(opening_groups))?.len(), 2);
    assert!(model.contact_anchors(&Groups(vec![0, 1])).is_err());
    Ok(())
}

pub(super) fn swing(
    anchors: Vec<MeleeAnchor>,
    duration: u16,
    radius: f32,
    half_height: f32,
    hit: crate::HitRule,
) -> AttackEvent {
    let volume = crate::MeleeVolume::Attached {
        anchors,
        radius,
        half_height,
        shape: crate::HitShape::Sphere,
    };
    AttackEvent::Contact {
        duration,
        definition: Arc::new(crate::MeleeDefinition {
            hit,
            volume,
            trail: None,
        }),
    }
}

// Melee and projectiles must sample the new pose before drawing. Both cases
// use the same four-tick action and trigger contact on its first live update.
fn opening(
    body: ModelDefinition,
    target: Actor,
    pose: AttackPose,
    recovery: u16,
    event: AttackEvent,
) -> Result<(Battle, BattleFrame)> {
    let mut owner = crate::tests::actor(Side::Party);
    owner.body.collider = None;
    let mut prepared = crate::tests::prepared(vec![owner, target], 4);
    let attack = prepared.attack_mut(0);
    attack.opening = Some(pose);
    attack.recovery = recovery;
    attack.events = vec![(1, event)];
    let mut battle = prepared.finish()?;
    battle.show_owner(body)?;
    let first = battle.play(Start(0, 0, 1))?;
    Ok((battle, first))
}

#[test]
fn melee_uses_this_updates_pose_and_drawing_does_not_advance_it_twice() -> Result<()> {
    let mut definition = definition();
    definition.skeleton.bones[1].name = "at00_hand".into();
    use resonance_content::battle_action::ContactAttachments::{BodyBone, Groups};
    let anchors = definition.contact_anchors(&Groups(vec![0, 0]))?;
    let direct = definition.contact_anchors(&BodyBone(1))?;
    assert_eq!(direct.len(), 1);
    assert_eq!(direct[0].group, None);
    assert!(anchors.iter().all(|anchor| anchor.group == Some(0)));
    let source = |a: &MeleeAnchor| (a.resource, a.bone);
    assert_eq!(source(&direct[0]), source(&anchors[0]));
    assert!(definition.contact_anchors(&BodyBone(u16::MAX)).is_err());
    let mut target = crate::tests::actor_with_collider(Side::Enemy, 0.01);
    target.position = [3., 3., 0.];
    let hp = target.hp;
    let mut pose = attack_pose(7, 1, 1., 0);
    pose.end = Some(5.);
    let mut hit = crate::tests::hit();
    hit.power = crate::Power::Fixed(1);
    let event = swing(anchors, 3, 0.1, 0.1, hit);
    let (mut battle, _) = opening(definition, target, pose, 1, event)?;
    assert_eq!(battle.actors()[1].hp, hp);
    let mut frame = battle.idle()?;
    // The hand moves from X=2 to X=3 before contact. Overlapping anchors hit once.
    assert_eq!(battle.actors()[1].hp, hp - 1);
    assert_eq!(battle.motion().frame, 1.);
    for _ in 0..2 {
        battle.advance_models(&mut frame, BattleClock::Running, false)?;
        assert_eq!(battle.motion().frame, 1.);
        assert_eq!(frame.models[0].frame, 1.);
    }
    battle.actors[0].hit_stop = 1;
    let mut stopped = battle.idle()?;
    assert_eq!(stopped.actors[0].hit_stop, 0);
    assert!(stopped.paused_actors.contains(&ActorId(0)));
    battle.advance_models(&mut stopped, BattleClock::Running, false)?;
    assert_eq!(battle.motion().frame, 1.);
    let mut held = battle.step_paused()?;
    battle.advance_models(&mut held, BattleClock::Held, false)?;
    assert_eq!(battle.motion().frame, 1.);
    assert_eq!(battle.motion().end, 5.);
    Ok(())
}

#[test]
fn bone_projectile_uses_current_pose_and_moves_on_its_authored_update() -> Result<()> {
    use crate::{
        Cue, EffectAppearance, ProjectileBoneDirection, ProjectileDefinition, ProjectileMotion,
        ProjectileOrigin,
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
    let mut target = crate::tests::actor(Side::Enemy);
    target.position = [1000., 0., 0.];
    let event = AttackEvent::Projectile(projectile);
    let (mut battle, first) = opening(definition(), target, attack_pose(7, 1, 0.5, 0), 0, event)?;
    assert!(first.projectiles.is_empty());
    let mut frame = battle.idle()?;
    let models = battle.models().unwrap();
    assert_eq!(models.primary_motion().frame, 0.5);
    let anchor = |bone| models.anchor(ActorId(0), anchor(ResourceId(7), bone));
    let origin = anchor(1)?;
    let root = anchor(0)?;
    let direction =
        crate::distance::normalize(std::array::from_fn(|axis| origin[axis] - root[axis]));
    assert_eq!(frame.projectiles.len(), 1);
    let shot = &frame.projectiles[0];
    assert_eq!(shot.age, 0);
    let traveled = |from: [f32; 3], to: [f32; 3]| {
        for axis in 0..3 {
            assert!((to[axis] - from[axis] - 2. * direction[axis]).abs() < 0.00001);
        }
    };
    for axis in 0..3 {
        assert!((shot.velocity[axis] - direction[axis]).abs() < 0.00001);
    }
    traveled(origin, shot.position);
    assert_cue!(frame.cues,Cue::InitializedEffect(effect) if effect.appearance.resource==ResourceId(1) && effect.origin==origin);
    let position = shot.position;
    battle.advance_models(&mut frame, BattleClock::Running, false)?;
    assert_eq!(frame.models[0].frame, 0.5, "launch pose advanced twice");
    let next = &battle.idle()?.projectiles[0];
    assert_eq!(next.age, 1);
    traveled(position, next.position);
    Ok(())
}

#[test]
fn external_model_samples_hold_and_blend_without_advancing_a_combat_clock() -> Result<()> {
    let actor = actor();
    let mut sampled = ModelSampler::new(Arc::new(definition()), ActorId(0), &actor)?;
    let sample = ModelSample {
        clip: 1,
        frame: 8.,
        blend_weight: 0.25,
        restart: true,
        rate: 0.,
        repeat: false,
        blend_ticks: 4,
    };
    let draw = |scene: &mut ModelSampler, sample, advance| {
        scene.sample(&actor, sample, advance, &|_, _, local| local)
    };
    let shown = draw(&mut sampled, sample, true)?.0;
    assert_eq!(shown.frame, 8.);
    assert_eq!(shown.bones[1][3][0], 4.);
    let mut held = sample;
    held.restart = false;
    assert_eq!(draw(&mut sampled, held, false)?.0, shown);
    // A seek resumes the same blend. Only a restart with current-pose
    // blending starts from the visible pose.
    let mut body = body_with_mapped_weapons()?;
    Arc::make_mut(&mut body).sole_points = Some(Arc::from([(1, [0., 0., -8.])]));
    for (from_current, restart, expected) in [
        (false, false, 6.),
        (false, true, 6.),
        (true, false, 6.),
        (true, true, 7.),
    ] {
        Arc::make_mut(&mut body).reactions.blend_from_current_pose = from_current;
        let mut scene = ModelSampler::new(body.clone(), ActorId(0), &actor)?;
        draw(&mut scene, sample, true)?;
        let mut next = sample;
        next.blend_weight = 0.5;
        next.rate = 0.5;
        next.restart = restart;
        let (pose, weapons) = draw(&mut scene, next, true)?;
        assert_eq!(pose.bones[1][3][0], expected);
        assert_eq!(pose.world[3][1], 5.);
        assert_eq!(weapons[0].world, pose.world);
        assert_eq!(weapons[0].bones[1], pose.bones[1]);
        assert_eq!(weapons[1].bones[1], pose.bones[1]);
        assert_eq!(scene.0.shown.world, world(&actor));
        next.restart = false;
        next.frame = 9.;
        next.blend_weight = 1.;
        for advance in [true, false] {
            let (body, layers) = draw(&mut scene, next, advance)?;
            for layer in layers {
                assert_eq!(layer.frame, next.frame);
                assert_eq!(layer.bones[1], body.bones[1]);
            }
        }
    }
    let mut complete = held;
    complete.blend_weight = 1.;
    assert_eq!(draw(&mut sampled, complete, true)?.0.bones[1][3][0], 10.);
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
    let replay = sampled.sample(&actor, complete, false, &rotate)?.0;
    assert_eq!(replay, adjusted);
    assert_eq!(draw(&mut sampled, complete, false)?.0.bones[1][3][0], 10.);
    assert_eq!(sampled.0.animation.clock.rate, 0.);

    // A scene controller scales the displayed rest target, including on held samples.
    let mut body = definition();
    body.secondary_motion.push(secondary_chain(0..2, 1., 0.7));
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
    let id = ActorId(0);
    let mut subject = actor();
    subject.position = [100., 20., -30.];
    subject.body.scale = 2.;
    let mut battle = crate::tests::prepared(vec![subject], 1).finish()?;
    let fallback = battle.hurt_points(id, 0., None).next().unwrap();
    assert_eq!(fallback.center, [100., 20., -30.]);
    assert_eq!(fallback.radius, 1.);

    let mut definition = definition();
    definition.add_bone("dm8_upper", 0, [0.; 3]);
    definition.reception_spheres = Some(vec![sphere(1, 20.), sphere(2, 160.)]);
    battle.show_owner(definition)?;
    let model = battle.models.as_mut().unwrap().subject_mut();
    let markers = [[-1000.; 3], [-10., 10., -4.], [30., 110., 8.]];
    model.shown.bones = Arc::new(pose::Palette::independent(markers.map(translated).to_vec()));
    for side in [Side::Party, Side::Enemy] {
        battle.actors[0].side = side;
        // Actor-profile capsule dimensions do not replace authored reception markers.
        battle.actors[0].body.collider = Some(crate::Collider::standing(42., 180.));
        let points: Vec<_> = battle
            .hurt_points(id, 0., None)
            .map(|p| (p.center, p.radius))
            .collect();
        assert_eq!(points, [([80., 12., -50.], 10.), ([160., 36., -250.], 80.)]);
    }
    let placement = battle.models.as_ref().unwrap().body_placements()[0];
    battle.actors[0].position[0] += 7.;
    assert_eq!(
        battle.hurt_points(id, 0., None).next().unwrap().center,
        [87., 12., -50.]
    );
    // Ordinary contacts retain placement while using the completed pose.
    let model = battle.models.as_mut().unwrap().subject_mut();
    Arc::make_mut(&mut model.shown.bones).global[1][3][0] += 4.;
    for side in [Side::Party, Side::Enemy] {
        battle.actors[0].side = side;
        assert_eq!(
            battle.hurt_points(id, 0., placement).next().unwrap().center,
            [88., 12., -50.]
        );
    }

    let model = battle.models.as_mut().unwrap().subject_mut();
    Arc::make_mut(&mut model.definition).reception_spheres = Some(vec![]);
    assert_eq!(battle.hurt_points(id, 0., None).count(), 0);
    battle.models = None;
    assert_eq!(battle.hurt_points(id, 0., None).next().unwrap().radius, 42.);
    battle.actors[0].body.collider = None;
    assert_eq!(battle.hurt_points(id, 0., None).count(), 0);
    Ok(())
}
