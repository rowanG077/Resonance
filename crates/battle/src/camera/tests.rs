use super::*;
use crate::tests::{actor, prepare_actors, step_idle};

fn actors() -> Vec<Actor> {
    let mut leader = actor(crate::Side::Party);
    leader.control = Control::Manual;
    let mut target = actor(crate::Side::Enemy);
    target.position = [400., 0., 0.];
    let mut other = target.clone();
    other.position = [-4000., 0., 0.];
    for actor in [&mut leader, &mut target, &mut other] {
        actor.body.collider = None;
        actor.body.center_offset = [0., 60., 0.];
    }
    vec![leader, target, other]
}

fn definition(auto_zoom: bool) -> CameraDefinition {
    CameraDefinition {
        leader: ActorId(0),
        stage_pitch: 0.,
        auto_zoom,
        yaw_limits: None,
    }
}

fn camera(actors: &[Actor], auto_zoom: bool) -> Camera {
    Camera::new(definition(auto_zoom), actors, ActorId(1)).unwrap()
}

#[test]
fn arena_yaw_limits_keep_entry_tracking_and_selection_in_front_of_wall() -> Result<()> {
    let mut actors = actors();
    actors.truncate(2);
    actors[0].position = [-300., 0., 0.];
    actors[1].position = [850., 0., 0.];
    let mut camera = Camera::new(
        CameraDefinition {
            yaw_limits: Some([102., 256.]),
            ..definition(true)
        },
        &actors,
        ActorId(1),
    )?;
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
                Update::Selecting(ActorId(1))
            } else {
                Update::Tracking
            };
            camera.step(&actors, ActorId(1), false, update)?;
            assert!((102. ..=256.).contains(&camera.pose.yaw));
            assert!(camera.frame().eye[0] < actors[1].position[0]);
        }
    }
    Ok(())
}

#[test]
fn controlled_camera_initializes_before_first_tracking_update() -> Result<()> {
    let mut actors = actors();
    actors.truncate(2);
    actors[0].position = [-300., 0., 0.];
    actors[1].position = [350., 0., 0.];
    let mut camera = camera(&actors, true);
    let observed_heights = [
        575.791_8, 611.791_8, 640.5918, 663.6318, 682.0638, 695.791_8,
    ];
    for (update, expected) in observed_heights.into_iter().enumerate() {
        if update != 0 {
            camera.step(&actors, ActorId(1), false, Update::Tracking)?;
        }
        assert!((camera.frame().eye[1] - expected).abs() < 0.003);
        assert_eq!(camera.frame().focus, [25., 120., 0.]);
    }
    Ok(())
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
        let mut camera = Camera::new(
            CameraDefinition {
                stage_pitch: recording.stage_pitch,
                ..definition(recording.auto_zoom)
            },
            &actors,
            ActorId(1),
        )?;
        camera.pose.radius = recording.radius;
        camera.pose.yaw = recording.yaw;
        camera.pose.eye = controlled_eye(camera.pose);
        for (tick, sample) in recording.samples.iter().enumerate() {
            for (actor, &position) in actors.iter_mut().zip(&sample.positions) {
                actor.position = position;
            }
            camera.step(&actors, ActorId(1), false, Update::Tracking)?;
            for (actual, expected) in camera
                .pose
                .eye
                .into_iter()
                .chain(camera.pose.focus)
                .zip(sample.eye.into_iter().chain(sample.focus))
            {
                assert!(
                    (actual - expected).abs() < 0.003,
                    "{} sample {tick}: {actual} != {expected}",
                    recording.name
                );
            }
        }
    }
    Ok(())
}

#[test]
fn selection_uses_explicit_target_while_gameplay_is_held() -> Result<()> {
    let actors = actors();
    let mut camera = camera(&actors, false);
    let before = camera.pose;
    let mut aerial = before.focus;
    aerial[1] += 150.;
    camera.request_distance(2200., 1, Some(ActionId(0)), Some(aerial));
    camera.step(&actors, ActorId(1), false, Update::Held)?;
    assert_eq!(camera.pose, before);
    camera.step(&actors, ActorId(1), false, Update::Selecting(ActorId(2)))?;
    assert!(camera.pose.focus[0] < before.focus[0]);
    assert_eq!(camera.pose.focus[1], before.focus[1]);
    // Selection suspends the shot. Spend its one tick on resuming combat,
    // then ease back to ordinary leader and target tracking.
    camera.step(&actors, ActorId(1), false, Update::Tracking)?;
    let raised = camera.pose.focus[1];
    assert!(raised > before.focus[1]);
    camera.step(&actors, ActorId(1), false, Update::Tracking)?;
    assert!(camera.pose.focus[1] < raised);
    Ok(())
}

const ONE_TICK_SCENE: SpellCamera = SpellCamera {
    bounds: resonance_content::battle_scene::CameraBounds {
        minimum_distance: 2450.,
        minimum_elevation: 12.,
    },
    duration: 1,
};

fn prepare_attack_shots() -> Result<crate::PreparedBattle> {
    use crate::AttackEvent;
    use resonance_content::battle_normal::{CameraKey, CameraShot};
    use std::sync::Arc;

    let mut prepared = prepare_actors(actors(), 100);
    for (actor, fov) in [(0, 40.), (1, 25.)] {
        let mut action = crate::tests::action(12);
        let events = &mut crate::tests::attack_mut(&mut action).events;
        if actor == 1 {
            events.push((
                0,
                AttackEvent::ActionScene {
                    party_protection: 10,
                },
            ));
            events.push((0, AttackEvent::SceneCamera(ONE_TICK_SCENE)));
        }
        let keys = [0, 10]
            .into_iter()
            .map(|tick| CameraKey {
                tick,
                focus_offset: [0.; 3],
                distance: 500.,
                yaw: 0.,
                pitch: 0.,
            })
            .collect();
        events.push((
            0,
            AttackEvent::CameraShot(Arc::new(CameraShot {
                vertical_fov_degrees: fov,
                keys,
            })),
        ));
        let key = prepared.resources.actions.insert(action);
        crate::tests::assign_action(&mut prepared, actor, key);
    }
    prepared.with_camera(definition(true))
}

fn battle_with_attack_shots() -> Result<crate::Battle> {
    prepare_attack_shots()?.finish()
}

fn start_shot(actor: u8) -> crate::ActionRequest {
    crate::ActionRequest {
        actor: ActorId(actor),
        target: ActorId(1 - actor),
        action: crate::ActionKey(usize::from(actor)),
    }
}

#[test]
fn attack_shot_follows_the_drawn_root_during_traversal() -> Result<()> {
    use crate::tests::{attack_mut, model_definition, models};
    use std::sync::Arc;

    let mut prepared = prepare_attack_shots()?;
    let action = Arc::make_mut(&mut prepared.resources.actions.entries[0]);
    attack_mut(action).events.push((
        0,
        crate::AttackEvent::TraverseTarget {
            duration: 1,
            clearance: 70.,
            max_distance: 170.,
        },
    ));
    let mut battle = prepared.finish()?;
    let body = Arc::new(model_definition(1, [(0, 30.)]));
    battle.set_models(models(battle.actors(), [Some(body), None, None])?);
    let mut frame = battle.step(start_shot(0).into())?;
    battle.advance_models(&mut frame, crate::BattleClock::Running, false)?;
    let focus = frame.camera.unwrap().focus;
    assert_eq!(focus, frame.models[0].world[3][..3]);
    assert_ne!(focus, frame.actors[0].position);

    battle.actors[0].position[0] += 60.;
    assert_eq!(
        battle.snapshot().camera.unwrap().focus,
        battle.actors[0].position
    );
    Ok(())
}

#[test]
fn command_strip_reframes_the_leader_without_spending_attack_shot_ticks() -> Result<()> {
    let mut battle = battle_with_attack_shots()?;
    let start = battle.step(start_shot(0).into())?;
    let action = start.actions[0].0;
    let age = battle.action_age(action);
    let pause = || crate::BattleInput {
        paused: true,
        ..Default::default()
    };
    // Pausing alone holds the shot until the strip requests leader tracking.
    assert_eq!(battle.step(pause())?.camera_fov_degrees, Some(40.));
    battle.frame_command_menu()?;
    let menu = battle.step(pause())?;
    assert_eq!(menu.camera_fov_degrees, None);
    assert_eq!(menu.camera, Some(battle.camera.as_ref().unwrap().frame()));
    assert_eq!(battle.action_age(action), age);
    let resumed = battle.step(Default::default())?;
    assert_eq!(resumed.camera_fov_degrees, Some(40.));

    battle.request_timed_hold(3, None);
    let held = battle.camera.as_ref().unwrap().frame();
    battle.frame_command_menu()?;
    let menu = battle.step(pause())?;
    assert_eq!(menu.camera_fov_degrees, None);
    assert_eq!(menu.camera, Some(held));
    assert_eq!(battle.timed_hold_remaining(), Some(3));
    assert_eq!(battle.step(Default::default())?.camera, resumed.camera);
    Ok(())
}

#[test]
fn unusable_attack_shot_falls_back_to_tracking() -> Result<()> {
    // Finite keys can overflow during interpolation or produce a degenerate view.
    for (distance, yaw) in [(500., f32::MAX), (1e20, 0.), (1e-30, 0.)] {
        let mut prepared = prepare_attack_shots()?;
        let action = std::sync::Arc::make_mut(&mut prepared.resources.actions.entries[0]);
        let crate::AttackEvent::CameraShot(shot) =
            &mut crate::tests::attack_mut(action).events[0].1
        else {
            unreachable!()
        };
        let keys = &mut std::sync::Arc::make_mut(shot).keys;
        keys[0].yaw = yaw;
        keys[1].yaw = -yaw;
        keys[0].distance = distance;
        let mut battle = prepared.finish()?;
        let frame = battle.step(start_shot(0).into())?;
        assert_eq!(frame.camera_fov_degrees, None);
        assert_eq!(frame.camera, Some(battle.camera.as_ref().unwrap().frame()));
    }
    Ok(())
}

#[test]
fn fixed_focus_from_another_action_suspends_an_ordinary_shot() -> Result<()> {
    let mut prepared = prepare_attack_shots()?;
    let action = std::sync::Arc::make_mut(&mut prepared.resources.actions.entries[1]);
    crate::tests::attack_mut(action).events = vec![(
        0,
        crate::AttackEvent::CameraDistance {
            distance: 2200.,
            duration: 1,
            focus_offset: Some([0., 270., 0.]),
        },
    )];
    let mut battle = prepared.finish()?;
    let start = battle.step(start_shot(0).into())?;
    assert_eq!(start.camera_fov_degrees, Some(40.));
    // The request runs after tracking. Only the next pose uses its raised focus.
    let requested = battle.step(start_shot(1).into())?;
    assert_eq!(requested.camera_fov_degrees, Some(40.));
    let fixed = battle.step(Default::default())?;
    assert_eq!(fixed.camera_fov_degrees, None);
    assert!(fixed.camera.unwrap().focus[1] > FOCUS_HEIGHT);
    assert!(battle.camera.as_ref().unwrap().distance_override.is_none());
    let resumed = battle.step(Default::default())?;
    assert_eq!(resumed.camera_fov_degrees, Some(40.));
    Ok(())
}

#[test]
fn enemy_scene_has_priority_over_an_ordinary_attack_shot() -> Result<()> {
    let mut battle = battle_with_attack_shots()?;
    let start = battle.step(start_shot(0).into())?;
    assert_eq!(start.camera_fov_degrees, Some(40.));
    for owner in [None, Some(start.actions[0].0)] {
        battle
            .camera
            .as_mut()
            .unwrap()
            .request_distance(2200., 10, owner, None);
        battle.step_camera(Update::Tracking)?;
        assert_eq!(battle.snapshot().camera_fov_degrees, Some(40.));
    }
    let scene = battle.step(start_shot(1).into())?;
    assert_eq!(scene.camera_fov_degrees, Some(25.));
    // The action still owns the scene after its framing bounds expire.
    let scene = battle.step(Default::default())?;
    assert_eq!(scene.camera_fov_degrees, Some(25.));
    battle.interrupt_actor(ActorId(1), &mut vec![]);
    let resumed = battle.step(Default::default())?;
    assert_eq!(resumed.camera_fov_degrees, Some(40.));
    Ok(())
}

#[test]
fn spell_and_summon_framing_suspend_ordinary_and_scene_owned_shots() -> Result<()> {
    assert_spell_priority(0, 40.)?;
    assert_spell_priority(1, 25.)
}

fn assert_spell_priority(actor: u8, fov: f32) -> Result<()> {
    use resonance_content::battle_scene::SpellReservation;

    let mut battle = battle_with_attack_shots()?;
    let start = battle.step(start_shot(actor).into())?;
    assert_eq!(start.camera_fov_degrees, Some(fov));
    let mut spell = crate::tests::volley();
    spell.projectiles.remove(0);
    spell.transition_ticks = 1;
    spell.reservation = Some(SpellReservation {
        party_protection: 1,
        release_at: 1,
    });
    spell.validate()?;
    battle.release_volley(
        std::sync::Arc::new(spell),
        ActorId(1 - actor),
        ActorId(actor),
        crate::SpellSlot::Primary,
        None,
        &mut vec![],
    )?;
    // Advance only the volley to keep the caster close-up out of this check.
    for _ in 0..3 {
        battle.advance_volleys(&mut vec![], crate::state::VolleyPass::All)?;
    }
    assert_eq!(battle.snapshot().camera_fov_degrees, None);
    for _ in 0..2 {
        battle.advance_volleys(&mut vec![], crate::state::VolleyPass::All)?;
    }
    assert_eq!(battle.snapshot().camera_fov_degrees, Some(fov));

    battle
        .camera
        .as_mut()
        .unwrap()
        .request_scene(ONE_TICK_SCENE);
    assert_eq!(battle.snapshot().camera_fov_degrees, None);
    battle.step_camera(Update::Tracking)?;
    assert_eq!(battle.snapshot().camera_fov_degrees, None);
    battle.step_camera(Update::Tracking)?;
    assert_eq!(battle.snapshot().camera_fov_degrees, Some(fov));
    battle
        .camera
        .as_mut()
        .unwrap()
        .request_summon_focus([0.; 3], 2450., 1);
    assert_eq!(battle.snapshot().camera_fov_degrees, None);
    battle.step_camera(Update::Tracking)?;
    assert_eq!(battle.snapshot().camera_fov_degrees, None);
    battle.step_camera(Update::Tracking)?;
    assert_eq!(battle.snapshot().camera_fov_degrees, Some(fov));
    Ok(())
}

#[test]
fn attack_shot_follows_the_actor_until_the_last_key_or_interruption() -> Result<()> {
    use resonance_content::battle_normal::{CameraKey, CameraShot};
    use std::sync::Arc;

    let first = CameraKey {
        tick: 0,
        focus_offset: [0., 105., 30.],
        distance: 700.,
        yaw: -20.,
        pitch: 5.,
    };
    let last = CameraKey {
        tick: 2,
        distance: 500.,
        yaw: 20.,
        ..first
    };
    let mut prepared = crate::tests::prepared(actors(), 100);
    let action = Arc::make_mut(&mut prepared.resources.actions.entries[0]);
    crate::tests::attack_mut(action).events.push((
        0,
        crate::AttackEvent::CameraShot(Arc::new(CameraShot {
            vertical_fov_degrees: 25.,
            keys: vec![first, last],
        })),
    ));
    let mut battle = prepared.with_camera(definition(true))?.finish()?;
    let start = battle.step(
        crate::ActionRequest {
            actor: ActorId(0),
            target: ActorId(1),
            action: crate::ActionKey(0),
        }
        .into(),
    )?;
    assert_eq!(start.camera_fov_degrees, Some(25.));
    assert_eq!(start.camera.unwrap().radius, first.distance);
    let mut interrupted = battle.clone();
    let end = interrupted.step(crate::BattleInput {
        interrupt: vec![start.actions[0].0],
        ..Default::default()
    })?;
    assert_eq!(end.camera_fov_degrees, None);
    battle.actors[0].position[0] += 60.;
    let middle = battle.step(Default::default())?.camera.unwrap();
    assert_eq!(
        middle.focus,
        battle.actors[0].local_point(first.focus_offset)
    );
    assert_eq!(middle.radius, 600.);
    assert_ne!(middle, battle.camera.as_ref().unwrap().frame());
    let end = battle.step(Default::default())?;
    assert_eq!(end.camera_fov_degrees, None);
    assert_eq!(end.camera, Some(battle.camera.as_ref().unwrap().frame()));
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
        let action = std::sync::Arc::make_mut(&mut prepared.resources.actions.entries[0]);
        crate::tests::attack_mut(action).events.push((
            0,
            crate::AttackEvent::CameraDistance {
                distance: 2200.,
                duration: 100,
                focus_offset,
            },
        ));
        let mut battle = prepared.with_camera(definition(false))?.finish()?;
        let start = battle.step(
            crate::ActionRequest {
                actor: ActorId(0),
                target: ActorId(1),
                action: crate::ActionKey(0),
            }
            .into(),
        )?;
        // The camera samples the attack before this update's interruption.
        let interrupted = battle.step(crate::BattleInput {
            interrupt: vec![start.actions[0].0],
            ..Default::default()
        })?;
        assert_eq!(battle.camera.as_ref().unwrap().pending_radius, 2200.);
        let next = battle.step(Default::default())?;
        assert_eq!(
            battle.camera.as_ref().unwrap().pending_radius,
            expected_radius
        );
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
    camera.step(&actors, ActorId(1), false, Update::Tracking)?;
    assert_eq!(
        camera.pose.yaw, initial_yaw,
        "crossing must not orbit the camera"
    );

    actors[1].position = [400., 0., 400.];
    camera.step(&actors, ActorId(1), false, Update::Tracking)?;
    assert!((camera.pose.yaw - initial_yaw) > 1.);
    assert!((camera.pose.yaw - initial_yaw) < 5.);
    for _ in 0..90 {
        camera.step(&actors, ActorId(1), false, Update::Tracking)?;
    }
    assert!((camera.pose.yaw - (VIEW_ANGLE + 45.)).abs() < 15.);
    Ok(())
}

#[test]
fn retargeting_pans_without_a_selection_or_tracking_jump() -> Result<()> {
    let actors = actors();
    for auto_zoom in [false, true] {
        let mut camera = camera(&actors, auto_zoom);
        // Retarget an already settled view; entry easing is checked separately.
        camera.pose.eye = controlled_eye(camera.pose);
        let before = camera.pose;
        camera.step(&actors, ActorId(2), true, Update::Tracking)?;
        assert!(distance::length(sub(camera.pose.focus, before.focus)) <= MAXIMUM_FOCUS_SPEED);
        assert!(distance::length(sub(camera.pose.eye, before.eye)) <= MAXIMUM_FOCUS_SPEED);

        // A held target selector and its release use the same eye geometry as
        // ordinary tracking; changing mode must not introduce a vertical cut.
        for update in [Update::Selecting(ActorId(1)), Update::Tracking] {
            let before = camera.pose;
            camera.step(&actors, ActorId(1), false, update)?;
            assert!(distance::length(sub(camera.pose.focus, before.focus)) <= MAXIMUM_FOCUS_SPEED);
            assert!((camera.pose.eye[1] - before.eye[1]).abs() < 40.);
        }
    }
    Ok(())
}

#[test]
fn leader_death_and_revival_ease_between_controlled_and_group_views() -> Result<()> {
    for auto_zoom in [false, true] {
        let mut subjects = actors();
        let mut companion = subjects[0].clone();
        companion.control = Control::Auto;
        companion.position = [-2000., 0., 0.];
        subjects.push(companion);
        let mut battle = prepare_actors(subjects, 1)
            .with_camera(definition(auto_zoom))?
            .finish()?;
        battle.set_decision_target(ActorId(0), ActorId(1))?;
        step_idle(&mut battle, 120)?;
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
            let held = battle.step(crate::BattleInput {
                paused: true,
                ..Default::default()
            })?;
            assert_eq!(held.camera, Some(previous));
            for update in 0..120 {
                let frame = battle.step(Default::default())?;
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
    Ok(())
}

#[test]
fn party_defeat_finishes_the_current_camera_update_then_holds() -> Result<()> {
    // The first recording has settled zoom. In the second the party is running toward an enemy.
    for (first_x, near_x, far, focus_x, radius, final_focus, final_eye) in [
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
    ] {
        let mut subjects = actors();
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
                ..definition(true)
            })?
            .finish()?;
        let camera = battle.camera.as_mut().unwrap();
        camera.pose.focus = [focus_x, 120., 0.];
        camera.pose.yaw = 85.;
        camera.pose.radius = radius;
        camera.pose.eye = controlled_eye(camera.pose);
        camera.pending_radius = 2450.;
        battle.actors[leader.index()].hp = 0;
        battle.enter_death(leader, &mut vec![]);

        let frame = battle.step(Default::default())?;
        assert_eq!(frame.recognized_result, Some(crate::BattleResult::Defeat));
        let after = frame.camera.unwrap();
        crate::tests::assert_vector_close(after.focus, final_focus, 0.01);
        crate::tests::assert_vector_close(after.eye, final_eye, 0.01);
        assert_eq!(battle.step(Default::default())?.camera, Some(after));
    }
    Ok(())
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
        let mut battle =
            prepare_actors(vec![actor(crate::Side::Party); positions.len()], 1).finish()?;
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
            let frame = shot.frame();
            for (actual, expected) in frame.eye.into_iter().chain(frame.focus).zip(sample.view) {
                assert!(
                    (actual - expected).abs() < 0.003,
                    "{} at {age}: {actual} != {expected}",
                    recording.name
                );
            }
        }
    }
    Ok(())
}

#[test]
fn active_scene_framing_respects_holds_expiry_and_party_defeat() -> Result<()> {
    use resonance_content::battle_scene::CameraBounds;
    let mut actors = actors();
    actors.truncate(2);
    actors[1].position = [100., 0., 0.];
    let mut battle = prepare_actors(actors.clone(), 1)
        .with_camera(definition(true))?
        .finish()?;
    let framing = SpellCamera {
        bounds: CameraBounds {
            minimum_distance: 2450.,
            minimum_elevation: 12.,
        },
        duration: 170,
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
    camera.step(&actors, ActorId(1), false, Update::Held)?;
    assert_eq!(camera.frame(), held);
    for _ in 0..60 {
        camera.step(&actors, ActorId(1), false, Update::CloseUp(ActorId(1)))?;
    }
    camera.step(&actors, ActorId(1), false, Update::PausedTracking)?;
    assert_eq!(camera.scene, Some(framing));
    for _ in 0..60 {
        camera.step(&actors, ActorId(1), false, Update::Tracking)?;
    }
    assert_eq!((camera.pose.radius, camera.pose.pitch), (2450., 12.));
    assert_eq!(camera.scene.unwrap().duration, 110);
    camera.step(&actors, ActorId(1), false, Update::Selecting(ActorId(1)))?;
    assert_eq!(camera.scene.unwrap().duration, 110);
    camera.request_scene(SpellCamera {
        bounds: CameraBounds {
            minimum_distance: 2600.,
            minimum_elevation: 13.,
        },
        duration: 20,
    });
    for _ in 0..110 {
        camera.step(&actors, ActorId(1), false, Update::Tracking)?;
    }
    assert_eq!((camera.pose.radius, camera.pose.pitch), (2600., 13.));
    assert_eq!(camera.scene.unwrap().duration, 0);
    for _ in 0..120 {
        camera.step(&actors, ActorId(1), false, Update::Tracking)?;
    }
    assert!(camera.scene.is_none());
    assert_eq!((camera.pose.radius, camera.pose.pitch), (2050., 8.));
    camera.request_scene(framing);
    assert_eq!(camera.scene, Some(framing));
    // A summon can still own the focus and elevation when the last party member falls.
    camera.request_summon_focus([800., 0., 0.], 2450., 20);
    let before = battle.step(Default::default())?.camera.unwrap();
    battle.actors[0].hp = 0;
    battle.enter_death(ActorId(0), &mut vec![]);
    let after = battle.step(Default::default())?.camera.unwrap();
    assert!(after.focus[0] > before.focus[0]);
    assert_eq!(after.pitch, before.pitch + SCENE_PITCH_SPEED);
    assert_eq!(battle.step(Default::default())?.camera, Some(after));
    Ok(())
}

#[test]
fn leader_switch_redirects_the_return_from_a_spell_close_up() -> Result<()> {
    let mut actors = actors();
    actors.truncate(2);
    actors[0].position[0] = 100.;
    actors[1].position[0] = -600.;
    let mut companion = actors[0].clone();
    companion.position[0] = -1000.;
    actors.push(companion);
    for update in [Update::PausedTracking, Update::Tracking] {
        let mut camera = camera(&actors, true);
        for _ in 0..60 {
            camera.step(&actors, ActorId(1), false, Update::CloseUp(ActorId(0)))?;
        }
        let close_up = camera.frame();
        camera.definition.leader = ActorId(2);
        camera.step(&actors, ActorId(1), false, update)?;
        // The 900-unit horizontal gap to the new midpoint gives a 96-unit step.
        let first = sub(camera.frame().focus, close_up.focus);
        assert!(first[0] < 0. && (distance::length(first) - 96.).abs() < 0.001);
        for _ in 0..60 {
            if camera.spell.is_none() {
                break;
            }
            camera.step(&actors, ActorId(1), false, update)?;
        }
        assert!(camera.spell.is_none());
        let handoff = camera.frame();
        camera.step(&actors, ActorId(1), false, update)?;
        let next = camera.frame();
        assert!(handoff.focus[0] > -800. && next.focus[0] < handoff.focus[0]);
        assert!(
            ((handoff.eye[1] - handoff.focus[1]) - (next.eye[1] - next.focus[1])).abs() < 0.001
        );
    }
    Ok(())
}

#[test]
fn target_settling_waits_for_actor_updates_and_then_resumes_normal_tracking() -> Result<()> {
    let mut subjects = actors();
    subjects[1].position = [100., 0., 0.];
    subjects[2].position = [200., 0., 0.];
    let mut battle = prepare_actors(subjects, 1)
        .with_camera(definition(true))?
        .finish()?;
    battle.set_decision_target(ActorId(0), ActorId(2))?;
    battle.camera.as_mut().unwrap().pose.focus = [75., FOCUS_HEIGHT, 0.];
    for _ in 0..150 {
        battle.step(crate::BattleInput {
            paused: true,
            ..Default::default()
        })?;
    }
    assert_eq!(battle.camera.as_ref().unwrap().pose.focus[0], 75.);
    battle.step(Default::default())?;
    assert_eq!(battle.camera.as_ref().unwrap().pose.focus[0], 81.25);
    for _ in 1..crate::state::TARGET_SETTLE_UPDATES {
        battle.step(Default::default())?;
    }
    battle.camera.as_mut().unwrap().pose.focus = [75., FOCUS_HEIGHT, 0.];
    battle.step(Default::default())?;
    assert_eq!(battle.camera.as_ref().unwrap().pose.focus[0], 85.375);
    Ok(())
}
