use super::*;
use crate::tests::{
    actor, camera_shot, check_steps, prepare_actors,
    scenario::Step::{Interrupt, Pause, Start, Tick, Wait},
};
use crate::{
    AttackEvent, Battle,
    Side::{Enemy, Party},
};
use Update::*;
use resonance_content::battle_action::Command as Op;
use resonance_content::observe;

fn pair(leader_x: f32, target_x: f32) -> Vec<Actor> {
    let mut leader = actor(Party);
    leader.control = Control::Manual;
    leader.position = [leader_x, 0., 0.];
    let mut target = actor(Enemy);
    target.position = [target_x, 0., 0.];
    for actor in [&mut leader, &mut target] {
        actor.body.collider = None;
        actor.body.center_offset = [0., 60., 0.];
    }
    vec![leader, target]
}

fn actors() -> Vec<Actor> {
    let mut actors = pair(0., 400.);
    let mut other = actors[1].clone();
    other.position[0] = -4000.;
    actors.push(other);
    actors
}

impl CameraDefinition {
    pub(crate) fn fixture(auto_zoom: bool) -> Self {
        Self {
            leader: ActorId(0),
            stage_pitch: 0.,
            auto_zoom,
            yaw_limits: None,
        }
    }
}

fn tracking_battle(subjects: Vec<Actor>, auto_zoom: bool) -> Result<Battle> {
    prepare_actors(subjects, 1)
        .with_camera(CameraDefinition::fixture(auto_zoom))?
        .finish()
}

fn camera(actors: &[Actor], auto_zoom: bool) -> Camera {
    Camera::new(CameraDefinition::fixture(auto_zoom), actors, ActorId(1)).unwrap()
}

impl Camera {
    fn step_for(&mut self, actors: &[Actor], update: Update, ticks: u32) -> Result<CameraPose> {
        for _ in 0..ticks {
            self.step(actors, ActorId(1), false, update)?;
        }
        Ok(self.frame())
    }
}

#[test]
fn arena_yaw_limits_keep_entry_tracking_and_selection_in_front_of_wall() -> Result<()> {
    let mut actors = pair(-300., 850.);
    let mut settings = CameraDefinition::fixture(true);
    settings.yaw_limits = Some([102., 256.]);
    let mut camera = Camera::new(settings, &actors, ActorId(1))?;
    assert_eq!(camera.pose.yaw, 102.);
    for entry in 0..=crate::prepare::ENTRY_PAN_UPDATES {
        camera.frame_entry(entry);
        assert!(camera.frame().eye[0] < camera.frame().focus[0]);
    }
    for control in [Control::Manual, Control::Auto] {
        actors[0].control = control;
        for step in 0..720 {
            let angle = (step as f32).to_radians();
            actors[0].position = [500. * angle.cos(), 0., 500. * angle.sin()];
            let update = if step % 60 < 10 {
                Selecting(ActorId(1))
            } else {
                Tracking
            };
            camera.step_for(&actors, update, 1)?;
            assert!((102. ..=256.).contains(&camera.pose.yaw));
            assert!(camera.frame().eye[0] < actors[1].position[0]);
        }
    }
    Ok(())
}

#[test]
fn controlled_camera_initializes_before_first_tracking_update() -> Result<()> {
    let actors = pair(-300., 350.);
    let mut camera = camera(&actors, true);
    for (tick, expected) in [
        575.791_8, 611.791_8, 640.5918, 663.6318, 682.0638, 695.791_8,
    ]
    .into_iter()
    .enumerate()
    {
        let view = camera.step_for(&actors, Tracking, u32::from(tick > 0))?;
        assert!((view.eye[1] - expected).abs() < 0.003, "tick {tick}");
        assert_eq!(view.focus, [25., 120., 0.]);
    }
    Ok(())
}

fn assert_view(pose: CameraPose, expected: impl IntoIterator<Item = f32>, name: &str, tick: usize) {
    for (actual, expected) in pose.eye.into_iter().chain(pose.focus).zip(expected) {
        assert!(
            (actual - expected).abs() < 0.003,
            "{name} sample {tick}: {actual} != {expected}"
        );
    }
}

#[test]
fn controlled_camera_matches_recorded_combat_updates() -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Sample {
        positions: [[f32; 3]; 2],
        eye: [f32; 3],
        focus: [f32; 3],
    }
    #[derive(serde::Deserialize)]
    struct Recording {
        name: String,
        enemy_count: usize,
        auto_zoom: bool,
        stage_pitch: f32,
        previous_positions: [[f32; 3]; 2],
        radius: f32,
        yaw: f32,
        samples: Vec<Sample>,
    }
    let recordings: Vec<Recording> = serde_json::from_str(include_str!("recorded-combat.json"))?;
    for recording in recordings {
        let mut actors = actors();
        actors.resize(recording.enemy_count + 1, actors[1].clone());
        for (actor, position) in actors.iter_mut().zip(recording.previous_positions) {
            actor.position = position;
        }
        let mut settings = CameraDefinition::fixture(recording.auto_zoom);
        settings.stage_pitch = recording.stage_pitch;
        let mut camera = Camera::new(settings, &actors, ActorId(1))?;
        camera.pose.radius = recording.radius;
        camera.pose.yaw = recording.yaw;
        camera.pose.eye = controlled_eye(camera.pose);
        for (tick, sample) in recording.samples.iter().enumerate() {
            for (actor, &position) in actors.iter_mut().zip(&sample.positions) {
                actor.position = position;
            }
            camera.step_for(&actors, Tracking, 1)?;
            assert_view(
                camera.pose,
                sample.eye.into_iter().chain(sample.focus),
                &recording.name,
                tick,
            );
        }
    }
    Ok(())
}

resonance_content::scenarios! {
    setup { let actors = actors(); }

    selection_uses_explicit_target_while_gameplay_is_held {
        let mut camera = camera(&actors, false);
        let before = camera.pose;
        let mut aerial = before.focus;
        aerial[1] += 150.;
        camera.request_distance(2200., 1, Some(ActionId(0)), Some(aerial));
        camera.step_for(&actors, Held, 1)?;
        assert_eq!(camera.pose, before);
        camera.step_for(&actors, Selecting(ActorId(2)), 1)?;
        observe!(camera.pose.focus[0] < before.focus[0], camera.pose.focus[1] => before.focus[1]);
        // Selection suspends the one-tick shot, which plays on return to combat.
        camera.step_for(&actors, Tracking, 1)?;
        let raised = camera.pose.focus[1];
        assert!(raised > before.focus[1]);
        camera.step_for(&actors, Tracking, 1)?;
    } => [camera.pose.focus[1] < raised];

    retargeting_pans_without_a_selection_or_tracking_jump {
        for auto_zoom in [false, true] {
            let mut camera = camera(&actors, auto_zoom);
            // Retarget an already settled view; entry easing is checked separately.
            camera.pose.eye = controlled_eye(camera.pose);
            let before = camera.pose;
            camera.step(&actors, ActorId(2), true, Tracking)?;
            assert!(distance::length(sub(camera.pose.focus, before.focus)) <= MAXIMUM_FOCUS_SPEED);
            assert!(distance::length(sub(camera.pose.eye, before.eye)) <= MAXIMUM_FOCUS_SPEED);

            // A held target selector and its release use the same eye geometry as
            // ordinary tracking; changing mode must not introduce a vertical cut.
            for update in [Selecting(ActorId(1)), Tracking] {
                let before = camera.pose;
                camera.step_for(&actors, update, 1)?;
                assert!(distance::length(sub(camera.pose.focus, before.focus)) <= MAXIMUM_FOCUS_SPEED);
                assert!((camera.pose.eye[1] - before.eye[1]).abs() < 40.);
            }
        }
    }
}

const ONE_TICK_SCENE: SpellCamera = SpellCamera {
    bounds: resonance_content::battle_scene::CameraBounds {
        minimum_distance: 2450.,
        minimum_elevation: 12.,
    },
    duration: 1,
};

// Only the extra events vary. Slot zero opens a 40° shot, slot one can
// compete for focus or take ownership of the view.
fn shot_battle(ticks: u16, party: Vec<AttackEvent>, enemy: Vec<AttackEvent>) -> Result<Battle> {
    let mut prepared = prepare_actors(actors(), 100);
    let mut owner = vec![camera_shot(ticks, 40.)];
    owner.extend(party);
    for (actor, events) in [owner, enemy].into_iter().enumerate() {
        let events: Vec<_> = events.into_iter().map(|event| (0, event)).collect();
        let action = crate::ActionDefinition::timeline(12, 0, events);
        prepared.bind_action(ActorId(actor as u8), action);
    }
    prepared
        .with_camera(CameraDefinition::fixture(true))?
        .finish()
}

fn distance_shot(duration: u16, focus_offset: Option<[f32; 3]>) -> AttackEvent {
    AttackEvent::Command(Op::CameraDistance {
        distance: 2200.,
        duration,
        focus_offset,
    })
}

#[test]
fn attack_shot_tracks_the_drawn_root_until_the_last_key() -> Result<()> {
    use crate::tests::model_definition;
    let traverse = AttackEvent::Command(Op::TraverseTarget {
        duration: 1,
        clearance: 70.,
        max_distance: 170.,
    });
    let mut battle = shot_battle(2, vec![traverse], vec![])?;
    battle.show_owner(model_definition(1, [(0, 30.)]))?;
    let frame = battle.model_step(Start(0, 0, 1), false)?;
    let pose = frame.camera.unwrap();
    observe!(pose.radius => 700., pose.focus => frame.models[0].world[3][..3]);
    assert_ne!(pose.focus, frame.actors[0].position);

    battle.actors[0].position[0] += 60.;
    observe!(battle.snapshot().camera.unwrap().focus => battle.actors[0].position);
    let middle = battle.idle()?;
    observe!(middle.camera.unwrap().radius => 600., middle.camera_fov_degrees => Some(40.));
    let end = battle.idle()?;
    assert_eq!(end.camera_fov_degrees, None);
    assert_eq!(end.camera, Some(battle.camera.as_ref().unwrap().frame()));
    Ok(())
}

#[test]
fn attack_turn_stays_on_the_same_side_of_the_arena_wall() -> Result<()> {
    let mut battle = shot_battle(2, vec![], vec![])?;
    let camera = battle.camera.as_mut().unwrap();
    camera.definition.yaw_limits = Some([102., 256.]);
    camera.pose.yaw = 102.;
    battle.actors[0].heading = 90.;
    let start = battle.play(Start(0, 0, 1))?;
    observe!(start.camera_fov_degrees => Some(40.), start.camera.unwrap().yaw => 102.);
    for heading in [172., -175., -130.] {
        battle.actors[0].heading = heading;
        assert_eq!(battle.snapshot().camera.unwrap().yaw, 102.);
    }
    // The shot turns back off the wall while normal tracking remains at the limit.
    let turn = battle.idle()?;
    observe!(turn.camera.unwrap().yaw => 122., turn.camera_fov_degrees => Some(40.));
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut battle = shot_battle(10, vec![], vec![])?; }

    command_strip_reframes_the_leader_without_spending_attack_shot_ticks {
        let start = battle.play(Start(0, 0, 1))?;
        let action = start.actions[0].0;
        assert_eq!(battle.play(Pause)?.camera, start.camera);
        for held in [false, true] {
            let age = battle.action_age(action);
            if held {
                battle.request_timed_hold(3, None);
            }
            let before = battle.camera.as_ref().unwrap().frame();
            battle.frame_command_menu()?;
            let menu = battle.play(Pause)?;
            observe!(menu.camera_fov_degrees => None, battle.action_age(action) => age);
            if held {
                observe!(menu.camera => Some(before), battle.timed_hold_remaining() => Some(3));
            }
            assert_eq!(battle.idle()?.camera_fov_degrees, Some(40.));
        }
    }

    spell_and_summon_framing_reserve_the_view_through_the_last_tick {
        battle.play(Start(0, 0, 1))?;
        for summon in [false, true] {
            let camera = battle.camera.as_mut().unwrap();
            if summon {
                camera.request_summon_focus([0.; 3], 2450., 1);
            } else {
                camera.request_scene(ONE_TICK_SCENE);
            }
            assert_eq!(battle.snapshot().camera_fov_degrees, None);
            battle.step_camera(Tracking)?;
            assert_eq!(battle.snapshot().camera_fov_degrees, None);
            battle.step_camera(Tracking)?;
            assert_eq!(battle.snapshot().camera_fov_degrees, Some(40.));
        }
    }
}

fn competing_shot(enemy: Vec<AttackEvent>, expected: [Option<f32>; 3]) -> Result<Battle> {
    // Tracking runs before the request. The next update can use its raised focus.
    let mut battle = shot_battle(10, vec![], enemy)?;
    let inputs = [Start(0, 0, 1), Start(1, 1, 0), Tick, Tick];
    let fovs = [Some(40.)].into_iter().chain(expected);
    battle.trace(inputs.into_iter().zip(fovs), |_, frame| {
        if frame.camera_fov_degrees.is_none() {
            assert!(frame.camera.unwrap().focus[1] > FOCUS_HEIGHT);
        }
        frame.camera_fov_degrees
    })?;
    Ok(battle)
}

#[test]
fn fixed_focus_suspends_the_shot_only_while_displayed() -> Result<()> {
    let fixed = distance_shot(1, Some([0., 270., 0.]));
    competing_shot(vec![fixed], [Some(40.), None, Some(40.)])?;
    Ok(())
}

#[test]
fn scene_shot_has_priority_until_interrupted() -> Result<()> {
    let scene = vec![
        AttackEvent::Command(Op::ActionScene {
            party_protection: 10,
        }),
        AttackEvent::SceneCamera(ONE_TICK_SCENE),
        camera_shot(10, 25.),
    ];
    // The one-tick bounds expire, but the action scene still owns the view.
    let mut battle = competing_shot(scene, [Some(25.); 3])?;
    battle.interrupt_actor(ActorId(1), &mut vec![]);
    assert_eq!(battle.idle()?.camera_fov_degrees, Some(40.));
    Ok(())
}

#[test]
fn interrupted_attack_releases_form_and_fixed_focus_shots() -> Result<()> {
    let raised_focus = Some([0., 270., 0.]);
    for (battle_form, focus_offset, expected_radius) in [
        (false, None, 2200.), // Native distance cues can span a combo link.
        (true, None, FIXED_ZOOM_RADIUS),
        (false, raised_focus, FIXED_ZOOM_RADIUS),
        (true, raised_focus, FIXED_ZOOM_RADIUS),
    ] {
        let mut prepared = crate::tests::prepared(actors(), 100);
        prepared.resources.actor_setup[0].battle_form = battle_form;
        prepared
            .attack_mut(0)
            .events
            .push((0, distance_shot(100, focus_offset)));
        let mut battle = prepared
            .with_camera(CameraDefinition::fixture(false))?
            .finish()?;
        let start = battle.play(Start(0, 0, 1))?;
        // The camera samples the attack before this update's interruption.
        let interrupted = battle.play(Interrupt(start.actions[0].0))?;
        assert_eq!(battle.camera.as_ref().unwrap().pending_radius, 2200.);
        let next = battle.idle()?;
        observe!(battle.camera.as_ref().unwrap().pending_radius => expected_radius);
        if focus_offset.is_some() {
            let raised = interrupted.camera.unwrap().focus[1];
            assert!(raised > FOCUS_HEIGHT);
            assert!(next.camera.unwrap().focus[1] < raised);
        }
    }
    Ok(())
}

#[test]
fn controlled_camera_keeps_its_viewing_side_and_catches_up_to_the_combat_line() -> Result<()> {
    let mut actors = actors();
    let mut camera = camera(&actors, true);
    let initial_yaw = camera.pose.yaw;
    actors[1].position = [-400., 0., 0.];
    camera.step_for(&actors, Tracking, 1)?;
    assert_eq!(
        camera.pose.yaw, initial_yaw,
        "crossing must not orbit the camera"
    );

    actors[1].position = [400., 0., 400.];
    camera.step_for(&actors, Tracking, 1)?;
    assert!((camera.pose.yaw - initial_yaw) > 1.);
    assert!((camera.pose.yaw - initial_yaw) < 5.);
    camera.step_for(&actors, Tracking, 90)?;
    assert!((camera.pose.yaw - (VIEW_ANGLE + 45.)).abs() < 15.);
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut subjects = actors(); }

    leader_death_and_revival_ease_between_controlled_and_group_views(
        auto_zoom in [false, true]
    ) {
        let mut companion = subjects[0].clone();
        companion.control = Control::Auto;
        companion.position = [-2000., 0., 0.];
        subjects.push(companion);
        let mut battle = tracking_battle(subjects, auto_zoom)?;
        battle.set_decision_target(ActorId(0), ActorId(1))?;
        battle.play(Wait(120))?;
        let controlled = battle.frame(vec![], None).camera.unwrap();
        battle.actors[0].hp = 0;
        battle.enter_death(ActorId(0), &mut vec![]);
        let group = camera(battle.actors(), auto_zoom).frame();
        let maximum_eye_step = distance::length(sub(group.eye, controlled.eye)) * 0.1;
        for reviving in [false, true] {
            if reviving {
                crate::tests::revive(&mut battle, ActorId(0), 100, &mut vec![])?;
            }
            let mut previous = battle.frame(vec![], None).camera.unwrap();
            let held = battle.play(Pause)?;
            assert_eq!(held.camera, Some(previous));
            for update in 0..120 {
                let frame = battle.idle()?;
                let current = frame.camera.unwrap();
                let eye_step = distance::length(sub(current.eye, previous.eye));
                assert!(
                    eye_step < maximum_eye_step,
                    "auto_zoom={auto_zoom}, reviving={reviving}, update={update}: eye jumped {eye_step}"
                );
                assert!(
                    distance::length(sub(current.focus, previous.focus))
                        <= MAXIMUM_FOCUS_SPEED + 0.001
                );
                previous = current;
            }
            let destination = if reviving { controlled } else { group };
            assert!(distance::length(sub(previous.eye, destination.eye)) < 1.);
            assert_eq!(battle.phase(), crate::BattlePhase::Combat);
        }
    }

    // The first recording has settled zoom. In the second the party is running toward an enemy.
    party_defeat_finishes_the_current_camera_update_then_holds(
        (first_x, near_x, far, focus_x, radius, final_focus, final_eye) in [
            (
                -500.,
                -385.425,
                [232.9575, 0., -251.81845],
                -441.74377,
                2450.,
                [-436.49863, 120., -2.14264],
                [-222.9672, 580.974, 2438.5344],
            ),
            (
                -84.26226,
                24.177275,
                [400., 0., -250.],
                -30.596817,
                2507.1401,
                [-26.053076, 120., -3.013639],
                [191.73633, 587.7733, 2486.3323],
            ),
        ]
    ) {
        // Slot one anchors the pan even when the player controls slot two.
        subjects.insert(1, subjects[0].clone());
        subjects[0].position[0] = first_x;
        subjects[0].control = Control::Auto;
        subjects[0].hp = 0;
        subjects[1].control_slot = crate::ControllerPort::Two;
        subjects[1].position = [-700., 0., 150.];
        subjects[2].position[0] = near_x;
        subjects[3].position = far;
        let leader = ActorId(1);
        let mut battle = prepare_actors(subjects, 1)
            .with_camera(CameraDefinition {
                leader,
                ..CameraDefinition::fixture(true)
            })?
            .finish()?;
        let camera = battle.camera.as_mut().unwrap();
        camera.pose.focus = [focus_x, 120., 0.];
        camera.pose.yaw = 85.;
        camera.pose.radius = radius;
        camera.pose.eye = controlled_eye(camera.pose);
        camera.pending_radius = 2450.;
        battle.actors[leader].hp = 0;
        battle.enter_death(leader, &mut vec![]);

        let frame = battle.idle()?;
        assert_eq!(frame.recognized_result, Some(crate::BattleResult::Defeat));
        let after = frame.camera.unwrap();
        crate::tests::assert_vector_close(after.focus, final_focus, 0.01);
        crate::tests::assert_vector_close(after.eye, final_eye, 0.01);
    } => [battle.idle()?.camera => Some(after)];

    target_settling_waits_for_actor_updates_and_then_resumes_normal_tracking {
        subjects[1].position = [100., 0., 0.];
        subjects[2].position = [200., 0., 0.];
        let mut battle = tracking_battle(subjects, true)?;
        battle.set_decision_target(ActorId(0), ActorId(2))?;
        battle.camera.as_mut().unwrap().pose.focus = [75., FOCUS_HEIGHT, 0.];
        let focus =
            |battle: &Battle, _: &crate::BattleFrame| battle.camera.as_ref().unwrap().pose.focus[0];
        let held = std::iter::repeat_n((Pause, 75.), 150);
        battle.trace(held.chain([(Tick, 81.25)]), focus)?;
        battle.play(Wait(crate::state::TARGET_SETTLE_UPDATES as u32 - 1))?;
        battle.camera.as_mut().unwrap().pose.focus = [75., FOCUS_HEIGHT, 0.];
        battle.trace([(Tick, 85.375)], focus)?;
    }
}

#[test]
fn results_camera_matches_recorded_victory_transition() {
    // Eye positions sampled at result-scene ages in the opening Iselia battle.
    let samples = [
        (0, [2165.064, 308.6477, -1249.9991]),
        (20, [2165.064, 308.6477, -1249.9991]),
        (21, [2121.228, 304.72473, -1225.9247]),
        (29, [1801.0105, 276.03772, -1049.265]),
        (49, [1203.481, 222.34271, -715.2856]),
        (110, [1184.0175, 222.34271, -747.0627]),
        (230, [1143.2941, 222.34271, -808.009]),
        (409, [1076.7684, 222.34271, -894.74567]),
    ];
    // Four active level-ups at Kilia and Sword Dancer. Age zero is the first staged frame.
    let party_samples = [
        (0, [-130.8399, 308.6477, 2496.5737]),
        (20, [-130.8399, 308.6477, 2496.5737]),
        (21, [-127.1555, 304.7247, 2446.698]),
        (29, [-100.9125, 276.0377, 2081.925]),
        (49, [-60.3375, 231.7578, 1518.8019]),
        (88, [-34.4847, 231.7578, 1519.6088]),
        (118, [-14.5907, 231.7578, 1519.9299]),
        (163, [15.254, 231.7578, 1519.9235]),
    ];
    for (shot, samples) in [
        (result::ResultShot::new(1, 120., false), samples),
        (result::ResultShot::new(4, -3., false), party_samples),
    ] {
        let mut camera = camera(&actors(), false);
        camera.result = Some(shot);
        let mut next_tick = 0;
        for (tick, eye) in samples {
            while next_tick <= tick {
                camera.frame_results();
                next_tick += 1;
            }
            assert_eq!(camera.pose.focus, [0., 112.5, 0.]);
            for (actual, expected) in camera.pose.eye.into_iter().zip(eye) {
                assert!(
                    (actual - expected).abs() < 0.012,
                    "result tick {tick}: {actual} != {expected}"
                );
            }
        }
    }
}

#[test]
fn result_party_matches_recorded_three_and_four_member_victories() -> Result<()> {
    for (celebrant, positions) in [
        (2, vec![[200., 0., 0.], [-196.96156, 0., -34.7295], [0.; 3]]),
        (1, vec![[200., 0., 0.], [0.; 3], [-196.96156, 0., -34.7295]]),
        (
            1,
            vec![
                [200., 0., 0.],
                [0.; 3],
                [-128.55745, 0., 153.20895],
                [-34.72981, 0., -196.96152],
            ],
        ),
    ] {
        let mut battle = prepare_actors(vec![actor(Party); positions.len()], 1).finish()?;
        battle.terminal.result = Some(crate::BattleResult::Victory);
        battle.retire_combat()?;
        battle.arrange_result_actors(&[ActorId(celebrant)], None, 1, false)?;
        for (actor, position) in battle.actors().iter().zip(positions) {
            crate::tests::assert_vector_close(actor.position, position, 0.001);
        }
    }
    Ok(())
}

#[test]
fn stored_spell_framing_matches_recorded_casts_and_returns() -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Sample {
        age: u32,
        view: [f32; 6],
    }
    #[derive(serde::Deserialize)]
    struct Recording {
        name: String,
        initial: [f32; 6],
        stage_pitch: f32,
        caster: [f32; 3],
        samples: Vec<Sample>,
    }
    let recordings: Vec<Recording> =
        serde_json::from_str(include_str!("recorded-stored-spells.json"))?;
    for recording in recordings {
        let ordinary = CameraPose {
            eye: recording.initial[..3].try_into().unwrap(),
            focus: recording.initial[3..].try_into().unwrap(),
            pitch: 0.,
            yaw: 0.,
            radius: 0.,
        };
        let mut shot = spell::Shot::new(ordinary);
        let mut age = 0;
        for sample in recording.samples {
            while age < sample.age {
                age += 1;
                if age <= 60 {
                    shot.focus_on(recording.caster, recording.stage_pitch);
                } else {
                    shot.return_to(ordinary);
                }
            }
            assert_view(shot.frame(), sample.view, &recording.name, age as usize);
        }
    }
    Ok(())
}

#[test]
fn active_scene_framing_respects_holds_expiry_and_party_defeat() -> Result<()> {
    use resonance_content::battle_scene::CameraBounds;
    let actors = pair(0., 100.);
    let mut battle = tracking_battle(actors.clone(), true)?;
    let framing = SpellCamera {
        duration: 170,
        ..ONE_TICK_SCENE
    };
    let mut definition = crate::tests::volley();
    definition.transition_ticks = 1;
    definition.camera = Some(framing);
    definition.duration = 220;
    definition.projectiles.truncate(1);
    definition.projectiles[0].at = 200;
    definition.validate()?;
    let id = battle
        .release_volley(
            std::sync::Arc::new(definition),
            ActorId(0),
            ActorId(1),
            crate::SpellSlot::Primary,
            None,
            &mut vec![],
        )?
        .unwrap();
    let mut volley = battle.volleys.remove(&id).unwrap();
    for _ in 0..2 {
        volley.step(&mut battle, id, &mut vec![])?;
        assert!(battle.camera.as_ref().unwrap().scene.is_none());
    }
    volley.step(&mut battle, id, &mut vec![])?;
    let camera = battle.camera.as_mut().unwrap();
    assert_eq!(camera.scene, Some(framing));
    let held = camera.frame();
    assert_eq!(camera.step_for(&actors, Held, 1)?, held);
    camera.step_for(&actors, CloseUp(ActorId(1)), 60)?;
    camera.step_for(&actors, PausedTracking, 1)?;
    assert_eq!(camera.scene, Some(framing));
    camera.step_for(&actors, Tracking, 60)?;
    assert_eq!((camera.pose.radius, camera.pose.pitch), (2450., 12.));
    assert_eq!(camera.scene.unwrap().duration, 110);
    camera.step_for(&actors, Selecting(ActorId(1)), 1)?;
    assert_eq!(camera.scene.unwrap().duration, 110);
    camera.request_scene(SpellCamera {
        bounds: CameraBounds {
            minimum_distance: 2600.,
            minimum_elevation: 13.,
        },
        duration: 20,
    });
    let expiry = [(110, (2600., 13., Some(0))), (120, (2050., 8., None))];
    check_steps(camera, expiry, |camera, &ticks| {
        camera.step_for(&actors, Tracking, ticks)?;
        let pose = camera.pose;
        Ok((pose.radius, pose.pitch, camera.scene.map(|s| s.duration)))
    })?;
    camera.request_scene(framing);
    assert_eq!(camera.scene, Some(framing));
    // A summon can still own the focus and elevation when the last party member falls.
    camera.request_summon_focus([800., 0., 0.], 2450., 20);
    let before = battle.idle()?.camera.unwrap();
    battle.actors[0].hp = 0;
    battle.enter_death(ActorId(0), &mut vec![]);
    let after = battle.idle()?.camera.unwrap();
    assert!(after.focus[0] > before.focus[0]);
    assert_eq!(after.pitch, before.pitch + SCENE_PITCH_SPEED);
    assert_eq!(battle.idle()?.camera, Some(after));
    Ok(())
}

#[test]
fn leader_switch_redirects_the_return_from_a_spell_close_up() -> Result<()> {
    let mut actors = pair(100., -600.);
    let mut companion = actors[0].clone();
    companion.position[0] = -1000.;
    actors.push(companion);
    for update in [PausedTracking, Tracking] {
        let mut camera = camera(&actors, true);
        let close_up = camera.step_for(&actors, CloseUp(ActorId(0)), 60)?;
        camera.definition.leader = ActorId(2);
        camera.step_for(&actors, update, 1)?;
        // The 900-unit horizontal gap to the new midpoint gives a 96-unit step.
        let first = sub(camera.frame().focus, close_up.focus);
        assert!(first[0] < 0. && (distance::length(first) - 96.).abs() < 0.001);
        for _ in 0..60 {
            if camera.spell.is_none() {
                break;
            }
            camera.step_for(&actors, update, 1)?;
        }
        assert!(camera.spell.is_none());
        let handoff = camera.frame();
        let next = camera.step_for(&actors, update, 1)?;
        assert!(handoff.focus[0] > -800. && next.focus[0] < handoff.focus[0]);
        assert!(
            ((handoff.eye[1] - handoff.focus[1]) - (next.eye[1] - next.focus[1])).abs() < 0.001
        );
    }
    Ok(())
}
