use super::*;
use crate::tests::prelude::*;
use crate::{
    Activity::{GettingUp, Guarding, Idle, KnockedDown, Recovering},
    AttackEvent, AttackPose, BattleClock, BattleFrame, ResourceId,
    tests::{attack_pose, check_steps, models, scenario::Step},
};
use resonance_content::animation::{
    Bone, Channel, FRAME_HZ, Interpolation, NodeTrack, Track, Transform, fixture::keys,
};
use resonance_content::diagnostics::Diagnostics;
use resonance_content::secondary_motion::Chain;

pub(super) fn pose(frame: f32, rate: f32, blend: u8) -> Pose {
    Pose::new(frame, rate, false, blend)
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

fn scroll_animation() -> WeaponTextureAnimation {
    WeaponTextureAnimation::scroll(0, [0; 2], [1, 0])
}

impl ModelDefinition {
    pub(crate) fn bind_actor(self, actor: &Actor) -> Result<Model> {
        Model::new(Arc::new(self), ActorId(0), actor)
    }

    pub(crate) fn add_bone(&mut self, name: &str, parent: u16, translation: [f32; 3]) {
        self.skeleton
            .bones_mut()
            .push(bone(name, parent, translation));
    }

    pub(crate) fn clip_mut(&mut self, clip: u16) -> &mut Motion {
        Arc::make_mut(self.motions.get_mut(&clip).unwrap())
    }

    fn untracked_clip(&mut self, clip: u16) {
        self.extend_clips(1, [clip]);
        self.clip_mut(clip).tracks.clear();
    }

    pub(crate) fn rigid_layer(&self, slot: u8) -> WeaponLayerDefinition {
        let mut layer = weapon_layer(self, slot, WeaponPlayback::Rigid);
        layer.motions.clear();
        layer
    }

    pub(super) fn attach_playbacks(
        &mut self,
        playbacks: impl IntoIterator<Item = WeaponPlayback>,
        scroll: bool,
    ) -> Result<()> {
        for (slot, playback) in playbacks.into_iter().enumerate() {
            let slot = slot as u8;
            let mut layer = weapon_layer(self, slot, playback);
            layer.texture_animation = scroll.then(scroll_animation);
            self.attach_layer(slot, 0, layer)?;
        }
        Ok(())
    }

    pub(crate) fn attach_body(
        &mut self,
        resource_slot: u8,
        offset: u16,
        scroll: bool,
    ) -> Result<()> {
        let initial = Playback {
            clip: self.initial.clip + offset,
            ..self.initial
        };
        let mut layer = weapon_layer(
            self,
            resource_slot,
            WeaponPlayback::Body { offset, initial },
        );
        if offset != 0 {
            layer.motions = layer
                .motions
                .into_iter()
                .map(|(clip, motion)| (clip + offset, motion))
                .collect();
        }
        layer.texture_animation = scroll.then(scroll_animation);
        let profile = resonance_content::test_support::enemy_profile_body();
        self.weapons.push(Arc::new(WeaponDefinition::body(
            None,
            vec![layer],
            &profile,
        )?));
        Ok(())
    }

    fn extend_clips(&mut self, from: u16, clips: impl IntoIterator<Item = u16>) {
        for clip in clips {
            self.motions.insert(clip, self.motions[&from].clone());
        }
    }

    pub(crate) fn attach_layer(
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
    actors: impl IntoIterator<Item = impl Into<Actor>>,
    body: impl Into<Arc<ModelDefinition>>,
) -> Result<(Models, BattleFrame)> {
    let mut battle = crate::tests::prepared(actors, 1).finish()?;
    let count = battle.actors().len();
    let models = models(battle.actors(), vec![Some(body.into()); count])?;
    Ok((models, battle.publish(Vec::new())))
}

fn common(pose: CommonPose) -> ModelRequest {
    ModelRequest::Common {
        actor: ActorId(0),
        pose,
    }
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
    pub(super) fn primary_motion(&self) -> MotionClock {
        self.main_motion_observation(ActorId(0)).unwrap()
    }
    pub(super) fn tick(&mut self, frame: &mut BattleFrame, settle: bool) -> Result<()> {
        frame.update += 1;
        self.advance(frame, BattleClock::Running, settle)
    }
}

impl Battle {
    fn with_body(actor: Actor, body: ModelDefinition) -> Result<Self> {
        let mut prepared = prepare_actors([actor], 1);
        prepared.resources.actor_setup[0].model = Some(body.into());
        prepared.finish()
    }

    #[track_caller]
    pub(crate) fn motion(&self, actor: ActorId) -> MotionClock {
        self.models
            .main_motion_observation(actor)
            .unwrap_or_else(|| panic!("no motion for actor {actor:?}"))
    }

    pub(crate) fn show_owner(&mut self, body: ModelDefinition) -> Result<()> {
        self.show_models([(ActorId(0), body)])
    }

    pub(crate) fn show_models(
        &mut self,
        bodies: impl IntoIterator<Item = (ActorId, impl Into<Arc<ModelDefinition>>)>,
    ) -> Result<()> {
        self.show_models_with(bodies, Diagnostics::new(true))
    }

    /// Supply the host's diagnostics for scenarios that exercise fallback behavior.
    pub(crate) fn show_models_with(
        &mut self,
        bodies: impl IntoIterator<Item = (ActorId, impl Into<Arc<ModelDefinition>>)>,
        diagnostics: Diagnostics,
    ) -> Result<()> {
        let mut definitions = vec![None; self.actors().len()];
        for (actor, body) in bodies {
            definitions[actor.index()] = Some(body.into());
        }
        self.set_models(Models::new(self.actors(), definitions, diagnostics)?);
        Ok(())
    }

    pub(crate) fn model_step(
        &mut self,
        step: impl Into<Step>,
        settle: bool,
    ) -> Result<BattleFrame> {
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
        let body = crate::tests::model_definition(resource.0, [(0, 1.)]);
        Self {
            tint: [255; 4],
            bones: Arc::new(pose::Palette::independent(vec![translated(root)])),
            ..Self::initial(actor, &body, translated(position))
        }
    }
}

impl WeaponFrame {
    pub(crate) fn fixture(resource: ResourceId, visible: bool) -> Self {
        Self {
            visible,
            tint: [255; 4],
            world: glam::Mat4::IDENTITY.to_cols_array_2d(),
            ..Self::pending(ActorId(0), Some(WeaponSlot(0)), resource)
        }
    }
}

impl Model {
    fn hand(&self) -> pose::BonePose {
        self.animation.local[1].pose
    }

    fn assert_chains(&self, control: &Model) {
        assert_eq!(self.secondary.len(), control.secondary.len());
        for (chain, expected) in self.secondary.iter().zip(&control.secondary) {
            assert_eq!(chain.positions, expected.positions);
        }
    }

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
        Ok(self.clip())
    }

    /// Draw after selecting an activity, without separately ticking a predecessor.
    fn show(&mut self, actor: &Actor, activity: Activity, advance: bool) -> Result<&ModelFrame> {
        self.settle_clip(actor, activity)?;
        self.draw(actor, advance)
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
        attraction: 0.03,
        ..Chain::uniform(nodes, gravity, damping)
    }
}

pub(super) fn binding(clip: u16) -> MotionBinding {
    MotionBinding {
        model: ResourceId(7),
        clip,
    }
}

pub(crate) fn weapon_layer(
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
    )
}

pub(crate) fn linear_track(bone: u16, duration: f32, values: [[f32; 3]; 2]) -> Track {
    let mut node = NodeTrack::new(Transform::default());
    node.translation = Some(keys(
        Interpolation::Linear,
        [0., duration / FRAME_HZ],
        values,
    ));
    Track::single(bone, node)
}

fn definition() -> ModelDefinition {
    let mut definition = crate::tests::model_definition(7, [(0, 10.)]);
    definition.initial.rate = 0.;
    definition.add_bone("hand", 0, [2., 0., 3.]);
    definition
        .clip_mut(0)
        .tracks
        .push(linear_track(1, 10., [[2., 0., 3.], [12., 0., 3.]]));
    definition.extend_clips(0, [1]);
    definition
}

scenarios! {
    // The authored resolver sees controls one tick after the script. Check both
    // its prediction and the real playback clock, including held endpoints.
    continued_pose_samples_rate_changes_before_advancing(
        actor = actor(); (start, end, rate, through, controls, expected) in [
            (0u16, 1., 0.5, 10, vec![(1u16, 0.)], (None, 0.5)),
            (0, 1., 0.5, 10, vec![(1, 0.), (4, 0.5)], (Some(6), 1.)),
            (0, 1., 0.5, 10, vec![(2, 0.)], (None, 1.)),
            (0, 1., 0.5, 10, vec![], (Some(3), 1.)),
            (90, 20., 0.75, 230, vec![], (Some(117), 20.)),
            (90, 20., 0.75, 230, vec![(92, 0.05), (165, 0.4)], (Some(203), 20.)),
            (90, 20., 0.75, 230, vec![(92, 0.), (165, 0.4)], (Some(212), 20.)),
        ]
    ) {
        {
            let changes: Vec<_> = controls.into_iter().map(|(raw, rate)| (raw + 1, rate)).collect();
            let play = Playback::new(1, 0., rate, false);
        } => [play.completion_tick(start, end, 0, &changes).ok() => expected.0];
        {
            let mut body = definition();
            body.clip_mut(1).duration_frames = end;
            let mut model = body.bind_actor(actor)?;
            model.play(binding(1), pose(0., rate, 0))?;
            let mut finished = None;
            for at in start..=through {
                for &(tick, rate) in &changes {
                    if at == tick {
                        model.set_rate(rate)?;
                    }
                }
                model.step(actor, true)?;
                if model.animation.clock.finished {
                    finished = Some(at);
                    break;
                }
            }
        } => [(finished, model.shown.frame) => expected];
    }
}

#[test]
fn partial_pose_keeps_advancing_during_body_blend_and_blends_out_from_visible_pose() -> Result<()> {
    let mut definition = definition();
    definition
        .clip_mut(1)
        .tracks
        .push(linear_track(0, 10., [[0.; 3], [20., 0., 0.]]));
    let (actor, mut model) = subject(definition)?;
    let outgoing = model.composed_local()[1].pose.value();
    let mut blending = model.clone();
    blending.play_part(binding(0), pose(0., 2., 4), vec![1])?;
    blending.step(&actor, true)?;
    assert_eq!(blending.parts[0].animation.clock.frame, 0.);
    blending.step(&actor, true)?;
    assert_eq!(blending.parts[0].animation.clock.frame, 2.);
    assert!(blending.parts[0].animation.clock.blending());
    model.play_part(binding(0), pose(2., 0.5, 0), vec![1])?;
    model.step(&actor, true)?;
    assert_eq!(model.composed_local()[1].pose.value(), outgoing);
    model.start_pose(binding(1), pose(6., 0.5, 4), true, None)?;
    model.step_ticks(&actor, 2)?;
    observe!(model.animation.clock.frame => 6., model.parts[0].animation.clock.frame => 3.);
    assert_close(
        model.composed_local()[0].pose.translation()[0],
        2.4,
        0.000001,
    );
    assert_eq!(model.composed_local()[1].pose.translation()[0], 5.);
    let visible = model.shown.clone();
    assert_eq!(model.draw(&actor, false)?, &visible);
    model.play(binding(0), Pose::new(0., 0.5, true, 4))?;
    observe!(model.parts.is_empty(), model.draw(&actor, true)?.bones => visible.bones);
    model.step(&actor, true)?;
    assert_eq!(model.hand().translation()[0], 4.4);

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
        assert_eq!(model.composed_local()[1].pose.translation()[0], 5.);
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
            definition.initial = Playback::new(0, 15., rate, repeat);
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
    let (actor, mut model) = subject(definition())?;
    let played = |end| Pose {
        end: Some(end),
        ..pose(2.4, 0.8, 0)
    };
    model.play(binding(0), played(35.2))?;
    model.step_ticks(&actor, 50)?;
    observe!(model.shown.frame => 35.2, model.animation.clock.finished);
    for invalid in [f32::INFINITY, 10_000.] {
        let clock = model.animation.clock;
        observe!(model.play(binding(0), played(invalid)).is_err(), model.animation.clock => clock);
    }
    Ok(())
}

fn body_with_component_and_carried_loop() -> Result<ModelDefinition> {
    let mut body = definition();
    body.initial.rate = 0.5;
    let initial = body.initial;
    body.attach_playbacks(
        [
            WeaponPlayback::Body { offset: 0, initial },
            WeaponPlayback::Local(initial),
        ],
        false,
    )?;
    Ok(body)
}

#[test]
fn trimmed_body_animation_keeps_components_in_sync_without_trimming_carried_loops() -> Result<()> {
    let definition = Arc::new(body_with_component_and_carried_loop()?);
    let actor = actor();
    for repeat in [false, true] {
        let mut model = Model::new(Arc::clone(&definition), ActorId(0), &actor)?;
        let trimmed = |end| Pose {
            end: Some(end),
            ..Pose::new(0., 0.5, repeat, 0)
        };
        model.play(binding(0), trimmed(3.))?;
        assert!(model.play(binding(0), trimmed(f32::NAN)).is_err());
        let mut carried_passed_end = false;
        for _ in 0..20 {
            model.step(&actor, true)?;
            let frames = model.weapon_frames();
            observe!(model.shown.frame => frames[0].frame, model.shown.frame <= 3.);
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
    let mut actor = actor().at([-300., 50., 0.]);
    actor.heading = 90.;
    actor.body.scale = 2.;
    let enemy = crate::tests::actor(Side::Enemy).at([200., 0., 100.]);
    let prepared = prepare_actors([actor, enemy], 1).with_entry_choices()?;
    let actor = &prepared.actors[0];
    let mut model = definition.bind_actor(actor)?;
    let initial = model.shown.clone();
    let weapon = model.weapon_frames()[0].clone();
    assert_eq!(initial.world, world(actor));
    let chain = &model.secondary[0];
    assert!(chain.positions.iter().all(|p| p.is_finite()));
    assert_eq!(model.draw(actor, false)?, &initial);
    assert_eq!(model.weapon_frames()[0], weapon);
    for _ in 0..3 {
        assert_eq!(model.draw(actor, true)?.world, world(actor));
        let mut coordinates = model.shown.bones.iter().flatten().flatten();
        assert!(coordinates.all(|value| value.is_finite()));
        let origin = glam::Vec3::from_array(actor.position);
        let joints = &model.secondary[0].positions;
        assert!(joints.iter().all(|joint| joint.distance(origin) < 50.));
    }
    // Two poses drawn at the same place give the carried chain the same motion,
    // even if combat has already moved one of the actors.
    let mut moved = actor.clone();
    moved.position[0] += 64.;
    let mut moving = model.clone();
    moving.present(&moved, DrawClocks::together(true), [-64., 0., 0.])?;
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
    let owner = actor().at([10., 50., 0.]);
    let (initial, frame) = model_scene([owner], definition)?;
    let placement = initial.body_placements()[0];
    let sample = |resolved| -> Result<_> {
        let mut models = initial.clone();
        let mut frame = frame.clone();
        frame.combat_active = true;
        let actor = &mut frame.actors[0].state;
        // Spacing adds four units before the action takes its first stride.
        models.set_unison_start(ActorId(0), actor.position, resolved);
        actor.position[0] += 4.;
        models.begin_draw_movement(std::slice::from_ref(actor), frame.update);
        actor.position[0] += 3.;
        models.finish_draw_movement(std::slice::from_ref(actor));
        let clock = BattleClock::Running;
        models.advance_phase(&mut frame, clock, false, UpdatePhase::FinishPose, &[], None)?;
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
    let mut subject = actor().at([0., 50., 0.]);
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
    let positions = animated.secondary[0].positions.clone();
    let velocity = animated.secondary[0].velocity.clone();
    let anchors = [0, 1, 2].map(|bone| position(&animated, bone));
    subject.position[0] += 10.;
    for _ in 0..60 {
        animated.step(&subject, false)?;
        assert_eq!(animated.secondary[0].positions, positions);
        assert_eq!(animated.secondary[0].velocity, velocity);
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
    let [hair, cape] = ["hair", "cape"].map(|name| Chain {
        name: name.into(),
        ..body.secondary_motion[0].clone()
    });
    body.secondary_motion = vec![hair, cape];
    body.secondary_motion[0].pose_attraction = 0.8;
    let mut source = resonance_content::secondary_motion::Definition::from_chains(
        body.secondary_motion.clone(),
        &["root", "hand", "guide"].map(String::from),
    )?;
    // Shared event clips select chains by name, and the receiving body supplies the gain.
    source.chains[0].pose_attraction = 0.2;
    source.chains[1].name = "event cape".into();
    body.bind_pose_attractions(0, &["event cape".into()], &source)?;
    body.bind_pose_attractions(1, &["hair".into()], &source)?;
    body.untracked_clip(2);
    let selected_clip = binding(1);
    let omitted_clip = binding(2);

    let mut actor = actor().at([0., 50., 0.]);
    let mut selected = body.bind_actor(&actor)?;
    // Give the springs a displacement on the buffered switch to clip 1.
    actor.position[0] += 10.;
    selected.play(selected_clip, pose(0., 0., 0))?;
    selected.step(&actor, true)?;
    assert_eq!(
        selected.secondary[0].positions,
        selected.secondary[1].positions
    );

    let mut control = selected.clone();
    let body = Arc::make_mut(&mut control.definition);
    body.pose_attractions.clear();
    body.secondary_motion[0].attraction = 0.8;
    selected.step(&actor, true)?;
    control.step(&actor, true)?;
    selected.assert_chains(&control);
    assert_ne!(
        selected.secondary[0].positions,
        selected.secondary[1].positions
    );

    // A selected chain takes the authored target on the first positive
    // blend sample. The same joint blends normally without the selection.
    for model in [&mut selected, &mut control] {
        let outgoing = model.hand().value();
        model.play(selected_clip, pose(7., 0., 4))?;
        model.step(&actor, true)?;
        assert_eq!(model.hand().value(), outgoing);
        model.step(&actor, true)?;
    }
    assert!(selected.shown.blend_weight > 0. && selected.shown.blend_weight < 1.);
    assert_eq!(selected.shown.blend_weight, control.shown.blend_weight);
    assert_close(selected.hand().translation()[0], 9., 0.00001);
    assert!(control.hand().translation()[0] < 9. - 0.00001);

    // Even when the body blends from its current pose, a chain resumes
    // from the last authored translation after a cut to the rest target.
    selected.step_ticks(&actor, 5)?;
    for (clip, start, blend) in [(omitted_clip, 0., 1), (selected_clip, 2., 4)] {
        selected.play(clip, pose(start, 0., blend))?;
        selected.step(&actor, true)?;
        assert_eq!(selected.hand().translation()[0], 2.);
    }
    selected.step(&actor, true)?;
    assert_close(selected.hand().translation()[0], 8., 0.00001);

    // Both clips supply the same stationary transforms. Clip 1 selects both chains.
    let ordinary_clip = binding(0);
    let pose = pose(0., 0., 1);
    let mut body = (*selected.definition).clone();
    body.secondary_motion[1] = secondary_chain(1..3, 1., 0.7);
    body.pose_attractions
        .get_mut(&selected_clip.clip)
        .unwrap()
        .push(1);
    let mut parts = body.bind_actor(&actor)?;
    parts.play_part(selected_clip, pose, vec![0])?;
    parts.play_part(ordinary_clip, pose, vec![0, 1])?;
    parts.step(&actor, true)?;
    let mut expected = parts.clone();
    let body = Arc::make_mut(&mut expected.definition);
    // The earlier mask supplies the hair root. The other mask supplies the cape root.
    body.secondary_motion[0].attraction = body.secondary_motion[0].pose_attraction;
    body.pose_attractions.clear();
    let mut full = parts.clone();
    full.play(ordinary_clip, Pose { blend: 0, ..pose })?;
    parts.play_part(ordinary_clip, Pose { blend: 4, ..pose }, vec![0])?;

    // The buffered partial and full-body replacements retain those two gains.
    actor.position[0] += 10.;
    expected.step(&actor, true)?;
    for model in [&mut full, &mut parts] {
        model.step(&actor, true)?;
        model.assert_chains(&expected);
    }
    Ok(())
}

fn subject(body: impl Into<Arc<ModelDefinition>>) -> Result<(Actor, Model)> {
    let actor = actor();
    let model = Model::new(body.into(), ActorId(0), &actor)?;
    Ok((actor, model))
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
    let hand = model.skeleton.bones[1].clone();
    model.initial.rate = 1.;
    // Give the animated foot its own track while the hand follows secondary motion.
    model.skeleton.bones_mut().push(Bone {
        name: "foot".into(),
        ..hand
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
    let mut prepared = crate::tests::prepared([actor(), crate::tests::actor(Side::Enemy)], 10);
    let attack = prepared.attack_mut(0);
    let appearance = crate::EffectAppearance::fixture(12, 0);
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
    attack.events = vec![
        (
            2,
            resonance_content::battle_action::Command::Turn(180.).into(),
        ),
        (2, flash),
        (2, immediate),
    ];
    prepared.resources.actor_setup[0].model = Some(model.into());
    let mut battle = prepared.finish()?;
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
            observe!("hosted placement";
                pair[1].grounded_host => Some(GroundedHost::Joint(pair[0].actor, 1));
                pair[1].world => WeaponAttachment::Bone(1).world(&pair[0]);
                pair[1].sole_points.is_none();
            );
        }
        let models = &mut battle.models;
        assert_eq!(models.body_placements()[1].unwrap()[3][1], 28.);
        models.release_hosted_body(nested.actor, nested.released_hurt)?;
        battle.hosted_participants.remove(0);
        battle.advance_models(&mut frame, BattleClock::Held, false)?;
        observe!(frame.models[2].grounded_host => None, frame.models[2].world[3][1] => child_lift);
    }
    Ok(())
}

#[test]
fn body_gap_uses_posed_spheres_at_current_placement_without_advancing() -> Result<()> {
    let mut definition = definition();
    definition.body_spheres = vec![sphere(0, 1.), sphere(1, 2.)];
    let mut first = actor().at([0.; 3]);
    let second = actor().at([100., 40., 0.]);
    let mut models = models(
        &[first.clone(), second.clone()],
        vec![Some(Arc::new(definition)); 2],
    )?;
    let shown = models.subject().shown.clone();
    for (x, heading, scale, other, expected) in [
        (0., 0., 1., 100., 95.),
        (80., 180., 1., 100., 18.),
        (80., 0., 2., 100., 13.),
        (80., 0., 2., 80., 0.01),
    ] {
        let mut left = first.clone().at([x, 0., 0.]);
        left.heading = heading;
        left.body.scale = scale;
        let right = second.clone().at([other, 40., 0.]);
        let gap = models
            .body_gap(ActorId(0), &left, ActorId(1), &right)
            .unwrap();
        let tolerance = if heading == 180. { 0.0001 } else { 0. };
        assert_close(gap, expected, tolerance);
        assert_eq!(models.subject().shown, shown);
    }
    models.subject_mut().animation.clock.rate = 1.;
    let approach = |models: &Models, first: &Actor| {
        models.gap((ActorId(0), first), (ActorId(1), &second), true)
    };
    for (hit_stop, expected) in [(0, 94.), (1, 95.)] {
        first.hit_stop = hit_stop;
        models.prepare_approach_geometry(&[first.clone(), second.clone()])?;
        observe!(format_args!("projection with hit stop {hit_stop}");
            approach(&models, &first) => Some(expected);
            models.body_gap(ActorId(0), &first, ActorId(1), &second) => Some(95.);
            models.subject().shown => shown;
            models.subject().animation.clock.frame => 0.;
        );
        models.finish_approach_queries();
        assert_eq!(approach(&models, &first), Some(95.));
    }
    Ok(())
}

#[test]
fn affine_root_policy_preserves_translation_observation_and_shear() -> Result<()> {
    fn held<const N: usize>(value: [f32; N]) -> Option<Channel<N>> {
        Some(keys(Interpolation::Step, [0., 10. / FRAME_HZ], [value; 2]))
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
    definition.clip_mut(0).tracks[0] = Track {
        bone: 0,
        nodes: nodes.into(),
    };
    definition.suppress_root_translation = [false, true, false];
    let subject = actor();
    let model = definition.bind_actor(&subject)?;
    assert_eq!(model.shown.root_translation, [10., 20., 30.]);
    assert_eq!(model.shown.bones[0][3], [10., 0., 30., 1.]);
    assert_vector_close(model.shown.bones[0][1], [0.25, 1., 0., 0.], 0.000001);
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut definition = definition(); }
    hurt_restarts_the_selected_clip_and_preserves_the_contact_frames_drawing_pose {
        definition.reactions.hurt = [Some(1), Some(0)];
        definition.clip_mut(1).tracks[0] = linear_track(1, 10., [[12., 0., 3.], [22., 0., 3.]]);
        let (mut actor, mut model) = subject(definition)?;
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
            observe!(format_args!("shake with {remaining} ticks left");
                model.draw(&actor, false)?.world[3] => [100., 20., 30. + offset, 1.];
                actor.position => [100., 20., 30.];
            );
        }
        actor.reaction.direction = [0.; 3];
        actor.reaction.hit_shake_ticks = 9;
        assert_eq!(model.draw(&actor, false)?.world[3], [136., 20., 30., 1.]);
    }

    absent_reaction_slots_preserve_playback_and_declared_missing_clips_fail {
        definition.initial.rate = 0.5;
        definition.reactions.hurt = [None, Some(1)];
        definition.clip_mut(1).tracks[0] = linear_track(1, 10., [[20., 0., 3.]; 2]);
        definition.reactions.guard = [Some(1), None];
        let (actor, mut model) = subject(definition.clone())?;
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
        transformed.play(binding(0), pose(0., 0.5, 0))?;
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
    }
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
        let mut battle = Battle::with_body(owner, definition)?;
        battle.begin_hurt(ActorId(0), 100);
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
        let model = battle.models.subject_mut();
        let motion = binding(41);
        let start = if finished { 10. } else { 0. };
        model.play(motion, pose(start, 0.5, 0))?;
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
    let (mut actor, mut model) = subject(definition.clone())?;
    let frame = model.show(&actor, Guarding, true)?.clone();
    observe!(model.show(&actor, Guarding, false)? => &frame, frame.clip => 41);

    actor.position[1] = 50.;
    assert_eq!(model.settle_clip(&actor, Guarding)?, 42);
    check_airborne_reactions(&actor, &definition)?;
    // Airborne knockdown waits for landing.
    assert_eq!(model.settle_clip(&actor, KnockedDown)?, 42);

    actor.position[1] = 0.;
    for (kind, blend) in [(Down, 12), (SettledLaunch, 4)] {
        actor.reaction.recoil.kind = kind;
        model.hurt(false)?;
        model.animation.clock.end_at(3.)?;
        for frame in [0., 0., 0., 0., 0., 0.5, 1., 1.5, 2., 2.5, 3.] {
            model.settle(&actor, KnockedDown, &mut true)?;
            model.step(&actor, true)?;
            assert_eq!((model.clip(), model.shown.frame), (41, frame));
        }
        // Paused final sample retains the hit pose.
        assert_eq!(model.settle_clip(&actor, KnockedDown)?, 41);
        model.settle(&actor, KnockedDown, &mut true)?;
        assert_eq!(model.clip(), 46);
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
    observe!(fallback_model.clip() => 46, !fallback_models.down_pose_ready(ActorId(0)));

    actor.reaction.recoil.kind = Normal;
    for get_up in [None, Some(47)] {
        let mut body = definition.clone();
        body.reactions.get_up = get_up;
        let mut battle = Battle::with_body(actor.clone(), body)?;
        let owner = ActorId(0);
        battle.actors[0].reaction.recoil.kind = SettledLaunch;
        battle.enter_get_up(owner);
        battle.play(Wait(crate::knockdown::GET_UP_DURATION))?;
        if get_up.is_some() {
            assert_eq!(battle.activity(owner), GettingUp);
            let held = battle.snapshot().models;
            battle.play(Pause)?;
            observe!(battle.snapshot().models => held, battle.activity(owner) => GettingUp);
            battle.idle_until(60, |battle, _| {
                let motion = battle.motion(ActorId(0));
                observe!(format_args!("get-up frame {}", motion.frame);
                    motion.clip => 47;
                    battle.activity(owner) => if motion.finished { Idle } else { GettingUp };
                );
                motion.finished
            })?;
            let end = battle.motion(ActorId(0));
            assert_eq!(end.frame, end.end);
            battle.idle()?;
            let idle = battle.motion(ActorId(0));
            assert_eq!((idle.clip, idle.frame, idle.finished), (0, 0., false));
        }
        assert_eq!(battle.activity(owner), Idle);
    }
    check_common_poses(definition, actor)
}

fn check_common_poses(mut body: ModelDefinition, actor: Actor) -> Result<()> {
    body.attach_body(0, 60, false)?;
    let (mut models, base) = model_scene([actor], body)?;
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
        frame.model_requests.push(common(pose));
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
    frame.model_requests.push(ModelRequest::Hurt {
        actor: ActorId(0),
        alternate: false,
    });
    // Idle availability does not cut off the new hurt pose.
    for activity in [Activity::Hurt, Idle] {
        frame.actors[0].activity = activity;
        models.advance(&mut frame, BattleClock::Running, true)?;
        assert_eq!(models.primary_motion().clip, 41, "{activity:?}");
    }
    Ok(())
}

#[test]
fn sparse_clips_retain_omitted_channels_and_restore_untracked_secondary_targets() -> Result<()> {
    let mut definition = definition();
    // The hand and cloth guide start at the same authored offset.
    let mut guide = definition.skeleton.bones[1].clone();
    guide.name = "cloth guide".into();
    definition.skeleton.bones_mut().push(guide);
    definition
        .secondary_motion
        .push(secondary_chain([0, 2], 1., 0.7));
    let mut sparse = (*definition.motions[&1]).clone();
    let hand = Arc::make_mut(&mut sparse.tracks[0].nodes[0]);
    hand.translation = None;
    hand.rotation = Some(keys(
        Interpolation::Linear,
        [0., 10. / 30.],
        [[0., 0., 0., 1.], [0., 0., 1., 0.]],
    ));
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
    let chain_targets =
        |model: &Model| [0, 2].map(|bone| model.animation.local[bone].pose.matrix());
    let rest = [0, 2].map(|bone| definition.skeleton.bones[bone].bind.matrix());
    for (blend, translations) in [
        (0, [12.; 10]),
        (4, [12., 10., 8., 6., 4., 4., 4., 4., 4., 4.]),
    ] {
        let mut model = Model::new(Arc::clone(&definition), ActorId(0), &subject)?;
        let outgoing = chain_targets(&model);
        assert_ne!(outgoing[0], rest[0]);
        assert_ne!(outgoing[1], rest[1]);
        let rotation = model.hand().matrix()[0];
        model.play(binding(2), pose(0., 0.5, blend))?;
        // Blending approaches the bind translation; subsequent sparse samples
        // retain its last mixed value. Without a blend, it never changes.
        for (step, x) in translations.into_iter().enumerate() {
            model.step(&subject, true)?;
            assert_vector_close(model.hand().translation(), [x, 0., 3.], 0.00001);
            // After the replacement tick, the solver immediately targets bind.
            assert_eq!(
                chain_targets(&model),
                if step == 0 { outgoing } else { rest }
            );
        }
        assert_ne!(model.hand().matrix()[0], rotation);
        // A whole omitted hand track retains its pose even during a new blend.
        let retained = model.shown.bones[1];
        model.play(binding(3), pose(0., 0.5, blend))?;
        for _ in 0..u16::from(blend) + 2 {
            assert_eq!(model.draw(&subject, true)?.bones[1], retained);
        }
        // A later authored translation replaces the retained channel normally.
        model.play(binding(1), pose(0., 0.5, 0))?;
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
        model.play(binding(1), pose(3., 0.5, blend))?;
        for &weight in weights {
            observe!(model.draw(&actor, true)?.frame => 3., model.shown.blend_weight => weight);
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
    model.play(binding(1), pose(3.5, 0.5, 0))?;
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
    model.play(binding(1), pose(3.755, -0.005, 0))?;
    model.step_ticks(&actor, 2)?;
    assert!((model.shown.frame - 3.75).abs() < 0.000001);
    assert!(model.set_rate(f32::NAN).is_err());
    Ok(())
}

fn with_linked_body(mut body: ModelDefinition) -> Result<Arc<ModelDefinition>> {
    body.attach_body(0, 0, true)?;
    Ok(Arc::new(body))
}

resonance_content::scenarios! {
    setup { let actor = actor(); }
    only_body_layers_follow_rate_changes {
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
    }

    linked_body_keeps_the_last_authored_chain_target_across_an_omitted_clip {
        let mut body = secondary_definition();
        body.initial.frame = 7.;
        body.clip_mut(1).tracks.clear();
        let mut model = Model::new(with_linked_body(body)?, ActorId(0), &actor)?;
        model.play(binding(1), pose(0., 0., 4))?;
        model.step_ticks(&actor, 5)?;
        // The outgoing visit samples the omitted track at full weight.
        model.advance_outgoing(&mut true)?;
        model.play(binding(0), pose(2., 0., 4))?;
        // The rest pose is visible first, then both targets blend from 9 toward 4.
        for expected in [2., 8.] {
            model.step(&actor, true)?;
            let layer = model.weapons[0].body_poses().next().unwrap();
            assert_close(layer.local[1].pose.translation()[0], expected, 0.00001);
            assert_eq!(layer.local[1].pose.value(), model.hand().value());
        }
    }
}

#[test]
fn linked_body_follows_late_replacements_and_extra_action_visits() -> Result<()> {
    use UpdatePhase::*;
    for (from_current, action_pose, next_pose) in [(false, 2.2, 2.4), (true, 3.48, 3.36)] {
        let mut body = definition();
        body.reactions.blend_from_current_pose = from_current;
        let (mut models, mut frame) = model_scene([actor()], with_linked_body(body)?)?;
        let play = |frame| play_request(1, pose(frame, 0., 4));
        // Each ordinary visit advances texture time once. A request between the
        // two contact passes must use the geometry visit's outgoing sample.
        let initial_tick = models.subject().shown.texture_tick;
        for (extra, early, late, expected, ticks) in [
            (false, Some(8.), None, 2., 1),
            (false, None, Some(1.), 3.6, 2),
            (true, None, None, action_pose, 2),
            (false, None, None, next_pose, 3),
        ] {
            if !extra {
                frame.update += 1;
            }
            for (phase, request) in [(PoseOnly, early), (FinishPose, late)] {
                frame.model_requests.extend(request.map(play));
                models.advance_phase(&mut frame, BattleClock::Running, false, phase, &[], None)?;
            }
            let model = models.subject();
            let layer = &model.weapon_frames()[0];
            assert_close(model.shown.bones[1][3][0], expected, 0.00001);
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
        let mut models = single_model(&actor, body)?;
        let ordinary = models.subject().weapon_frames();
        models.begin_unison_weapons();
        let model = models.subject_mut();
        model.play(attack_clip, pose(8., 0., 4))?;
        model.step_ticks(&actor, 2)?;
        assert_close(model.shown.bones[1][3][0], 3.6, 0.00001);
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
        model.play(attack_clip, pose(1., 0., 4))?;
        model.step(&actor, false)?;
        model.step(&actor, true)?;
        assert_close(model.shown.bones[1][3][0], expected, 0.00001);
        for layer in model.weapon_frames() {
            observe!(layer.visible, layer.bones[1] => model.shown.bones[1]);
        }
    }
    Ok(())
}

resonance_content::scenarios! {
    setup {
        let actor = actor();
        let attack_clip = binding(1);
    }
    unison_restore_discards_the_pose_of_a_temporary_weapon_in_the_same_slot {
        let body = body_with_mapped_weapons()?;
        let mut temporary = (*body.weapons[1]).clone();
        temporary.layers[0].resource = ResourceId(10);
        let mut models = single_model(&actor, body)?;
        let ordinary = models.subject().weapon_frames();
        models.begin_unison_weapons();
        models.override_action_weapons(ActorId(0), crate::ActionId(2), &[Arc::new(temporary)])?;
        let model = models.subject_mut();
        model.play(attack_clip, pose(8., 0., 1))?;
        model.step(&actor, true)?;
        assert_eq!(model.weapon_frames()[0].frame, 8.);
        models.end_unison_weapons();
        let model = models.subject();
        let restored = model.weapon_frames();
        assert_eq!(restored[0].frame, model.shown.frame);
        assert_eq!(restored[1], ordinary[1]);
    }

    replacement_during_blend_retains_its_baseline_and_reaches_each_endpoint {
        for elapsed in [1, 4] {
            let mut model = definition().bind_actor(&actor)?;
            model.play(attack_clip, pose(8., 0.5, 4))?;
            model.step_ticks(&actor, elapsed + 1)?;
            assert!(model.shown.bones[1][3][0] > 2.);
            let mut baseline = 2.;
            for frame in [4., 1.] {
                let held = model.shown.clone();
                model.play(attack_clip, pose(frame, 0., 4))?;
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
                definition.initial = Playback::new(1, 3., 0., false);
                definition.attach_owner(0, Playback::new(1, 3., 0.5, false))?;
                let (mut models, mut frame) = model_scene([actor.clone()], definition)?;
                models.subject_mut().set_rate(0.5)?;
                if resuming {
                    frame.paused_actors.insert(ActorId(0));
                    models.advance(&mut frame, BattleClock::Running, false)?;
                    frame.paused_actors.clear();
                } else {
                    models.hold(&mut frame)?;
                }
                frame.update += 1;
                if paused {
                    frame.paused_actors.insert(ActorId(0));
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
    }
}

#[test]
fn invalid_playback_is_rejected_before_replacing_a_visible_pose() -> Result<()> {
    let (actor, mut model) = subject(definition())?;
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
            observe!(model.play(binding(1), pose(frame, rate, 4)).is_err(), model.shown => before);
        }
    }
    Ok(())
}

#[test]
fn resting_pose_uses_health_and_keeps_actions_and_active_idle_clocks() -> Result<()> {
    let mut definition = definition();
    definition.extend_clips(0, 41..=44);
    definition.initial.clip = 42;
    definition.idle_motions = [Some(41), Some(42)];
    definition.idle_expression = [1, 2, 3, 4];
    definition.reactions.walk = Some(43);
    definition.reactions.run = Some(44);
    let mut actor = actor();
    actor.hp = 24;
    let mut model = definition.bind_actor(&actor)?;
    assert_eq!(model.shown.texture_layers, [1, 2, 3, 4]);
    model.shown.texture_layers = [9; 4];
    model.settle(&actor, Idle, &mut false)?;
    assert_eq!(model.shown.texture_layers, [1, 2, 3, 4]);
    let first = model.draw(&actor, true)?.clone();
    observe!(first.clip => 42, model.show(&actor, Idle, false)? => &first);

    // Low health changes the rest clip only at the end of a cycle.
    actor.hp = 25;
    assert_eq!(model.show(&actor, Idle, false)?.clip, 42);
    model.animation.clock.finished = true;
    assert_eq!(model.show(&actor, Idle, false)?.clip, 41);
    let mut injured = model.clone();
    injured.animation.clock.finished = true;
    actor.hp = 24;
    observe!(injured.settle_clip(&actor, Idle)? => 42, injured.animation.clock.blend => 12);

    actor.hp = 25;
    model.play(binding(1), pose(0., 1., 0))?;
    assert_eq!(model.show(&actor, Activity::Action, false)?.clip, 1);
    // Enemy recovery keeps even the final sample until idle takes over.
    for (side, activity, elapsed) in [
        (Side::Party, Recovering, 0),
        (Side::Enemy, Idle, 0),
        (Side::Enemy, Recovering, 40),
    ] {
        actor.side = side;
        model.step_ticks(&actor, elapsed)?;
        assert_eq!(
            model.settle_clip(&actor, activity)?,
            1,
            "{side:?} {activity:?}"
        );
    }
    let mut completed = model.clone();
    observe!(completed.settle_clip(&actor, Idle)? => 41, completed.animation.clock.blend => 8);
    actor.side = Side::Party;
    assert_eq!(model.show(&actor, Recovering, false)?.clip, 41);
    model.expect_frames(&actor, [0.; 16].into_iter().chain([0.5]))?;

    let looping = Pose::new(0., 0.5, true, 0);
    model.play(binding(1), looping)?;
    actor.movement.forward = 5.;
    assert_eq!(model.show(&actor, Idle, false)?.clip, 1);
    actor.movement.forward = 0.;
    for activity in [Recovering, Idle] {
        assert_eq!(model.settle_clip(&actor, activity)?, 1);
    }
    // Locomotion stops immediately. An action loop first finishes a cycle.
    let end = model.duration(binding(1))?;
    for side in [Side::Party, Side::Enemy] {
        actor.side = side;
        for clip in [43, 44] {
            model.play(binding(clip), looping)?;
            assert_eq!(model.settle_clip(&actor, Idle)?, 41);
        }
        model.play(binding(1), Pose::new(end, 1., true, 0))?;
        assert_eq!(model.settle_clip(&actor, Idle)?, 1);
        model.step_ticks(&actor, 2)?;
        assert_eq!(model.settle_clip(&actor, Idle)?, 41);
    }
    actor.hp = 1;
    assert_eq!(model.settle_clip(&actor, Idle)?, 41);
    model.play(binding(41), pose(3., 0.5, 0))?;
    observe!(model.show(&actor, Idle, false)?.frame => 3., model.animation.clock.repeat);
    let end = model.duration(binding(41))?;
    model.play(binding(41), pose(end, 0.5, 0))?;
    model.step_ticks(&actor, 2)?;
    assert!(model.show(&actor, Idle, true)?.frame < end);
    let mut initial_override = (*model.definition).clone();
    initial_override.initial = Playback::new(1, 0., 0.5, true);
    let mut resting = initial_override.bind_actor(&actor)?;
    for _ in 0..50 {
        assert_eq!(resting.show(&actor, Idle, true)?.clip, 1, "entry override");
    }
    let (mut models, mut frame) = model_scene([actor], model.definition.clone())?;
    models.models[0] = Some(model);
    for repeat in [true, false] {
        let resume = Pose::new(3., 0.5, repeat, 0);
        models.subject_mut().play(binding(41), resume)?;
        frame.model_requests.push(common(CommonPose::Idle));
        models.tick(&mut frame, false)?;
        let pose = models.primary_motion();
        observe!("idle resumption";
            pose.repeat;
            pose.frame => 3., "rest selection preserves the current idle phase";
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
    let blink = |channel, frames, excluded| Blink {
        channel,
        frames,
        excluded_expressions: vec![excluded],
    };
    body.blinks = vec![blink(1, [4, 5], 8), blink(3, [12, 13], 11)];
    let (mut actor, mut model) = subject(body)?;
    model.shown.texture_layers = baseline;
    for _ in 0..BLINK_PERIOD_TICKS {
        model.step(&actor, true)?;
        if model.render_frame(&actor).texture_layers != baseline {
            break;
        }
    }
    use ActorAvailability::{Active, Petrified};
    // A held pose still renders the overlay. Neither exclusions nor a temporary
    // petrification should disturb the clock or write through to the expression.
    for (expression, status, hold, rendered) in [
        (None, Active, false, [4, 11]),
        (Some((3, 9)), Active, false, [4, 12]),
        (Some((3, 11)), Active, true, [4, 11]),
        (Some((1, 8)), Active, false, [8, 11]),
        (Some((1, 6)), Petrified, true, [6, 11]),
        (None, Active, false, [4, 11]),
    ] {
        if let Some((channel, value)) = expression {
            model.shown.texture_layers[channel] = value;
        }
        actor.availability = status;
        if hold {
            model.step(&actor, false)?;
        }
        let [eyes, mouth] = rendered;
        assert_eq!(
            model.render_frame(&actor).texture_layers,
            [7, eyes, 9, mouth]
        );
    }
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

resonance_content::scenarios! {
    setup { let mut body = definition(); }
    forced_eyes_yield_to_an_in_battle_knockout {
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
        let mut prepared = prepare_actors([subject], 1);
        prepared.resources.actor_setup[0].knockout_expression = Some(layers);
        prepared.resources.actor_setup[0].model = Some(body.into());
        let mut battle = prepared.finish()?;
        // Sample the active face while its blink would otherwise cover the eyes.
        battle.models.subject_mut().blink_ticks = BLINK_PERIOD_TICKS - 1;
        let actor = ActorId(0);
        let face = |battle: &mut crate::Battle| -> Result<_> {
            let mut frame = battle.publish(Vec::new());
            battle.advance_models(&mut frame, BattleClock::Held, false)?;
            Ok(frame.models[0].texture_layers)
        };
        assert_eq!(face(&mut battle)?, [15, 0, 0, 0]);
        crate::tests::revive(&mut battle, actor, 50)?;
        battle
            .model_requests
            .push(ModelRequest::ActiveExpression { actor });
        assert_eq!(face(&mut battle)?, [15, 6, 0, 0]);

        battle.actors[0].hp = 0;
        battle.enter_death(actor);
        assert_eq!(face(&mut battle)?, layers);
        crate::tests::revive(&mut battle, actor, 50)?;
        assert_eq!(battle.activity(actor), GettingUp);
        assert_eq!(face(&mut battle)?, layers);

        battle.play(Wait(crate::knockdown::GET_UP_DURATION + 1))?;
        assert_eq!(battle.activity(actor), Idle);
        assert_eq!(face(&mut battle)?, [15, 0, 0, 0]);
    }

    shadow_appearance_does_not_depend_on_the_combat_capsule {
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
    }
}

#[test]
fn melee_groups_select_each_carried_weapon_without_combining_their_blades() -> Result<()> {
    use resonance_content::battle_action::ContactAttachments::Groups;
    let mut model = definition();
    model.skeleton.bones_mut()[1].name = "at03_hand".into();
    for slot in 0..2 {
        let mut skeleton = model.skeleton.clone();
        for bone in skeleton.bones_mut() {
            bone.name = "at00_blade".into();
        }
        if slot == 1 {
            let mut tip = skeleton.bones[1].clone();
            tip.name = "at20_tip".into();
            skeleton.bones_mut().push(tip);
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
        let markers = anchors.iter().map(|a| (a.resource.0, a.bone));
        assert_eq!(markers.collect::<Vec<_>>(), expected, "group {group}");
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

pub(crate) fn swing(
    anchors: Vec<MeleeAnchor>,
    duration: u16,
    radius: f32,
    half_height: f32,
    hit: crate::HitRule,
) -> AttackEvent {
    AttackEvent::Contact(Arc::new(crate::MeleeDefinition {
        duration,
        hit,
        attachments: crate::MeleeVolume::Attached(anchors),
        radius,
        height: half_height,
        shape: crate::HitShape::Sphere,
        trail: None,
    }))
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
    let mut prepared = crate::tests::prepared([crate::tests::actor(Side::Party), target], 4);
    let attack = prepared.attack_mut(0);
    attack.opening = Some(pose);
    attack.recovery = recovery;
    attack.events = vec![(1, event)];
    prepared.resources.actor_setup[0].model = Some(body.into());
    let mut battle = prepared.finish()?;
    let first = battle.play(Start(0, 0, 1))?;
    Ok((battle, first))
}

#[test]
fn melee_uses_this_updates_pose_and_drawing_does_not_advance_it_twice() -> Result<()> {
    let mut definition = definition();
    definition.skeleton.bones_mut()[1].name = "at00_hand".into();
    use resonance_content::battle_action::ContactAttachments::{BodyBone, Groups};
    let anchors = definition.contact_anchors(&Groups(vec![0, 0]))?;
    let direct = definition.contact_anchors(&BodyBone(1))?;
    assert_eq!(direct.len(), 1);
    assert_eq!(direct[0].group, None);
    assert!(anchors.iter().all(|anchor| anchor.group == Some(0)));
    let source = |a: &MeleeAnchor| (a.resource, a.bone);
    assert_eq!(source(&direct[0]), source(&anchors[0]));
    assert!(definition.contact_anchors(&BodyBone(u16::MAX)).is_err());
    let target = crate::tests::actor_with_collider(Side::Enemy, 0.01).at([3., 3., 0.]);
    let hp = target.hp;
    let mut pose = attack_pose(7, 1, 1., 0);
    pose.end = Some(5.);
    let hit = crate::tests::fixed_hit(1);
    let event = swing(anchors, 3, 0.1, 0.1, hit);
    let (mut battle, _) = opening(definition, target, pose, 1, event)?;
    assert_eq!(battle.actors()[1].hp, hp);
    let mut frame = battle.idle()?;
    // The hand moves from X=2 to X=3 before contact. Overlapping anchors hit once.
    observe!(battle.actors()[1].hp => hp - 1, battle.motion(ActorId(0)).frame => 1.);
    for _ in 0..2 {
        battle.advance_models(&mut frame, BattleClock::Running, false)?;
        observe!(battle.motion(ActorId(0)).frame => 1., frame.models[0].frame => 1.);
    }
    battle.actors[0].hit_stop = 1;
    let mut stopped = battle.idle()?;
    observe!(stopped.actors[0].hit_stop => 0, stopped.paused_actors.contains(ActorId(0)));
    battle.advance_models(&mut stopped, BattleClock::Running, false)?;
    assert_eq!(battle.motion(ActorId(0)).frame, 1.);
    let mut held = battle.play(Pause)?;
    battle.advance_models(&mut held, BattleClock::Held, false)?;
    observe!(battle.motion(ActorId(0)).frame => 1., battle.motion(ActorId(0)).end => 5.);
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
        birth: Some(EffectAppearance::fixture(1, 0)),
        motion: ProjectileMotion {
            origin: ProjectileOrigin::Bone(1),
            bone_direction: Some(ProjectileBoneDirection { from: 0, to: 1 }),
            speed: Some(2.),
            ..Default::default()
        },
        ..Default::default()
    });
    let target = crate::tests::actor(Side::Enemy).at([1000., 0., 0.]);
    let event = AttackEvent::projectile(projectile);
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
    assert_cue!(frame.cues, Cue::InitializedEffect(effect)
        if effect.appearance.resource == ResourceId(1) && effect.origin == origin);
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
    observe!(shown.frame => 8., shown.bones[1][3][0] => 4.);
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
        observe!(format_args!("restart {restart}, current pose {from_current}");
            pose.bones[1][3][0] => expected;
            pose.world[3][1] => 5.;
            weapons[0].world => pose.world;
            weapons[0].bones[1] => pose.bones[1];
            weapons[1].bones[1] => pose.bones[1];
            scene.0.shown.world => world(&actor);
        );
        next.restart = false;
        next.frame = 9.;
        next.blend_weight = 1.;
        for advance in [true, false] {
            let (body, layers) = draw(&mut scene, next, advance)?;
            for layer in layers {
                observe!(layer.frame => next.frame, layer.bones[1] => body.bones[1]);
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
        observe!(guide[3][0] => 2., [guide[0][0], guide[1][1], guide[2][2]] => [scale; 3]);
    }
    Ok(())
}

#[test]
fn reception_markers_follow_current_placement_for_both_sides() -> Result<()> {
    let id = ActorId(0);
    let mut subject = actor().at([100., 20., -30.]);
    subject.body.scale = 2.;
    let mut battle = crate::tests::prepared([subject], 1).finish()?;
    let fallback = battle.hurt_points(id, 0., None).next().unwrap();
    observe!(fallback.center => [100., 20., -30.], fallback.radius => 1.);

    let mut definition = definition();
    definition.add_bone("dm8_upper", 0, [0.; 3]);
    definition.reception_spheres = Some(vec![sphere(1, 20.), sphere(2, 160.)]);
    battle.show_owner(definition)?;
    let model = battle.models.subject_mut();
    let markers = [[-1000.; 3], [-10., 10., -4.], [30., 110., 8.]];
    model.shown.bones = Arc::new(pose::Palette::independent(markers.map(translated).to_vec()));
    let points = |b: &Battle, placement| {
        b.hurt_points(id, 0., placement)
            .map(|p| (p.center, p.radius))
            .collect::<Vec<_>>()
    };
    // Actor-profile capsule dimensions do not replace authored reception markers.
    battle.actors[0].body.collider = Some(crate::Collider::standing(42., 180.));
    for side in [Side::Party, Side::Enemy] {
        battle.actors[0].side = side;
        assert_eq!(
            points(&battle, None),
            [([80., 12., -50.], 10.), ([160., 36., -250.], 80.)]
        );
    }
    let placement = battle.models.body_placements()[0];
    battle.actors[0].position[0] += 7.;
    assert_eq!(points(&battle, None)[0].0, [87., 12., -50.]);
    // Ordinary contacts retain placement while using the completed pose.
    let model = battle.models.subject_mut();
    Arc::make_mut(&mut model.shown.bones).global[1][3][0] += 4.;
    for side in [Side::Party, Side::Enemy] {
        battle.actors[0].side = side;
        assert_eq!(points(&battle, placement)[0].0, [88., 12., -50.]);
    }

    let model = battle.models.subject_mut();
    Arc::make_mut(&mut model.definition).reception_spheres = Some(vec![]);
    assert!(points(&battle, None).is_empty());
    battle.models = Models::default();
    assert_eq!(points(&battle, None)[0].1, 42.);
    battle.actors[0].body.collider = None;
    assert!(points(&battle, None).is_empty());
    Ok(())
}
