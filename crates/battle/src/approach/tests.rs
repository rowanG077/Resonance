use super::*;
use crate::{
    ActionKey, Locomotion, ResourceId,
    tests::{
        action_request,
        scenario::{
            Step::{Tick, Wait},
            approach, formation,
        },
    },
};
use crate::{Activity, Control, Side};

const UPDATE_BUDGET: usize = 300;

#[test]
fn auto_normal_keeps_a_usable_range_after_reselection_and_weapon_swaps() -> Result<()> {
    let owner = ActorId(2);
    let mut prepared = crate::companion::tests::prepared()?;
    prepared.actors[2].equipment.dagger_reach = true;
    let control = prepared.resources.control_mut(2);
    for normal in &mut control.normals {
        normal.minimum_reach = 40.;
        normal.reach = 70.;
    }
    control.normals[crate::NormalAttack::Rising as usize].minimum_reach = 50.;
    let mut battle = prepared.finish()?;
    battle.advance_companion_ai(owner, &mut vec![])?;
    let target = battle.target(owner).unwrap();
    for (dagger, height, expected) in [
        (true, 0., [0., 30.]),
        (false, 120., [50., 70.]),
        (true, 0., [0., 30.]),
        (true, 120., [10., 30.]),
    ] {
        battle.actors[2].equipment.dagger_reach = dagger;
        battle.actors[target.index()].position[1] = height;
        battle.advance_ai_approach(owner)?;
        let parameters = battle.runtime[2].task().approach().unwrap().parameters;
        assert_eq!([parameters.minimum, parameters.maximum], expected);
    }
    Ok(())
}

#[test]
fn companion_approach_expires_after_the_maximum_configured_timeout() -> Result<()> {
    let mut prepared = crate::companion::tests::prepared()?;
    prepared
        .resources
        .companion_mut(2)
        .positioning
        .approach_timeout_ticks = u16::MAX;
    let mut battle = prepared.finish()?;
    let owner = ActorId(2);
    battle.advance_companion_ai(owner, &mut Vec::new())?;
    let mut approach = battle.runtime[2].task().approach().unwrap();
    approach.elapsed = u16::MAX - 1;
    battle.set_task(2, ActorTask::Approach(approach));
    assert!(battle.update_approach(owner, &mut Vec::new())?);
    assert!(!battle.update_approach(owner, &mut Vec::new())?);
    assert!(battle.runtime[2].task().approach().is_none());
    Ok(())
}

fn command() -> ActionRequest {
    action_request(0, ActionKey(0), 1)
}

fn fixture(distance: f32, minimum: f32, maximum: f32) -> Battle {
    controlled_fixture(distance, minimum, maximum, Control::Auto)
}

fn controlled_fixture(distance: f32, minimum: f32, maximum: f32, control: Control) -> Battle {
    let enemy = control == Control::Enemy;
    let (a, b) = if enemy {
        (Side::Enemy, Side::Party)
    } else {
        (Side::Party, Side::Enemy)
    };
    let mut prepared = formation(
        0,
        Some(10.),
        [(a, control, [0.; 2]), (b, Control::Manual, [distance, 0.])],
    );
    let owner = &mut prepared.actors[0];
    owner.heading = 90.;
    owner.movement.direction = [1., 0., 0.];
    owner.movement.braking = 1.;
    prepared
        .resources
        .actions
        .insert(crate::ActionDefinition::attack(crate::tests::attack(60), 7));
    if !enemy {
        prepared.resources.actor_setup[0].techniques =
            vec![crate::tests::technique(ActionKey(0), 1)];
        prepared = prepared.trained(ActorId(0), &[1], &[(1, 49)]).unwrap();
    }
    let mut battle = prepared.finish().unwrap();
    let mut parameters = approach([minimum, maximum]);
    parameters.motion = Some(MotionBinding {
        model: ResourceId(7),
        clip: 99,
    });
    assert!(
        battle
            .request_approach(command(), ActorId(1), parameters)
            .unwrap()
    );
    battle
}

#[test]
fn approach_enters_range_and_commits_payment_and_learning_once() -> Result<()> {
    for control in [Control::Auto, Control::Enemy] {
        let mut battle = controlled_fixture(400., 0., 100., control);
        let tp = battle.actors[0].tp;
        battle.actors[0].hit_stop = 4;
        let first = battle.idle_until(UPDATE_BUDGET, |_, frame| {
            frame.started_actions(ActorId(0)).next().is_some()
        })?;
        assert_eq!(first.started_actions(ActorId(0)).count(), 1);
        assert!(battle.actors[0].position[0] > 200.);
        assert!(battle.runtime[0].task().approach().is_none());
        let mut completions = 0;
        for _ in 0..100 {
            for cue in battle.idle()?.cues {
                match cue {
                    Cue::Started { .. } => panic!("approach restarted its action"),
                    Cue::Completed { .. } => completions += 1,
                    _ => {}
                }
            }
        }
        assert_eq!(completions, 1);
        assert_eq!(battle.actors[0].tp, tp - 7);
        assert_eq!(battle.activity(ActorId(0)), Activity::Idle);
        if control == Control::Auto {
            assert_eq!(
                battle.technique_uses(ActorId(0), crate::TechniqueId(1)),
                Some(50)
            );
        }
    }
    let mut battle = fixture(100., 0., 200.);
    battle.actors[0].heading = 90.;
    battle.actors[1].position = [100., 0., 100.];
    let tp = battle.actors[0].tp;
    let mut turned = false;
    let frame = battle.idle_until(UPDATE_BUDGET, |battle, frame| {
        if !frame.actions.is_empty() {
            return true;
        }
        turned = true;
        assert_eq!(battle.actors[0].tp, tp);
        false
    })?;
    assert!(turned);
    assert_eq!(frame.actions.len(), 1);
    assert!((battle.actors[0].heading - 45.).abs() < 0.001);
    assert_eq!(battle.actors[0].tp, tp - 7);
    battle.idle()?;
    assert_eq!(battle.actors[0].tp, tp - 7);

    let mut enemy = controlled_fixture(400., 0., 100., Control::Enemy);
    let positions = [0., 0., 0.5, 1.5].map(|x| (Tick, x));
    enemy.trace_actor(ActorId(0), positions, |a| a.position[0])?;
    Ok(())
}

#[test]
fn grounded_party_approach_still_stops_before_an_arte() -> Result<()> {
    for control in [Control::Manual, Control::SemiAuto, Control::Auto] {
        let mut battle = controlled_fixture(100., 0., 200., control);
        battle.actors[0].movement.forward = 7.;
        let stopped = std::iter::repeat_n((Tick, (0., 0.)), 4);
        battle.trace_actor(ActorId(0), stopped, |a| (a.movement.forward, a.position[0]))?;
        assert_eq!(battle.activity(ActorId(0)), Activity::Action);
    }
    Ok(())
}

#[test]
fn minimum_range_retreats_and_then_attacks() -> Result<()> {
    for (control, minimum, maximum) in [
        (Control::Auto, 100., 150.),
        (Control::Auto, 200., 220.),
        (Control::Enemy, 300., 280.),
        (Control::Enemy, 500., 500.),
        (Control::Enemy, 200., 200.),
    ] {
        let mut battle = controlled_fixture(50., minimum, maximum, control);
        let turning_body = control == Control::Enemy || minimum == 200.;
        if turning_body {
            let mut owner = crate::tests::model_definition(7, [(99, 10.)]);
            owner.body_spheres = vec![crate::BodySphere {
                bone: 0,
                radius: 10.,
            }];
            let target = owner.clone();
            // The forward body marker moves toward the victim when the retreating actor turns.
            owner.skeleton.bones[0].bind.translation = [0., -10., 0.];
            battle.set_models(crate::tests::models(
                &battle.actors,
                [Some(owner.into()), Some(target.into())],
            )?);
        }
        let tp = battle.actors[0].tp;
        let mut started = false;
        let mut reached_range = false;
        let mut alignment_position = None;
        let mut coasted = false;
        for _ in 0..UPDATE_BUDGET {
            reached_range |= battle.body_gap(ActorId(0), ActorId(1)) >= minimum;
            let coasting = control == Control::Enemy
                && battle.actors[0].movement.locomotion == Locomotion::Action
                && battle.actors[0].movement.forward > 0.;
            let previous_position = battle.actors[0].position;
            started = battle.idle()?.started_actions(ActorId(0)).next().is_some();
            if coasting {
                assert!(battle.actors[0].position[0] < previous_position[0]);
                coasted = true;
            }
            if let Some(position) = alignment_position {
                assert_eq!(battle.actors[0].position, position);
            } else if battle.actors[0].movement.locomotion == Locomotion::Action
                && (control != Control::Enemy || battle.actors[0].movement.forward == 0.)
            {
                alignment_position = Some(battle.actors[0].position);
            }
            if started {
                break;
            }
        }
        assert!(started, "{control:?} thresholds {minimum}/{maximum}");
        assert!(reached_range);
        assert!(battle.actors[0].position[0] < 0.);
        if control == Control::Enemy {
            assert!(coasted);
            assert_eq!(battle.actors[0].movement.forward, 0.);
        } else if turning_body {
            assert!(battle.body_gap(ActorId(0), ActorId(1)) < minimum);
        } else {
            assert!(battle.body_gap(ActorId(0), ActorId(1)) >= minimum);
        }
        assert_eq!(battle.actors[0].tp, tp - 7);
        assert!(battle.runtime[0].task().approach().is_none());
    }
    let mut party = fixture(50., 100., 150.);
    let mut parameters = party.runtime[0].task().approach().unwrap().parameters;
    parameters.maximum = parameters.minimum;
    assert!(
        party
            .request_approach(command(), ActorId(1), parameters)
            .is_err()
    );
    Ok(())
}

#[test]
fn enemy_retreat_checks_stopping_distance_after_acceleration() -> Result<()> {
    let mut battle = controlled_fixture(118.75, 100., 150., Control::Enemy);
    battle.idle()?;
    battle.actors[0].movement.forward = 1.;
    assert_eq!(battle.body_gap(ActorId(0), ActorId(1)), 98.75);

    battle.idle()?;
    assert_eq!(battle.actors[0].position, [-1., 0., 0.]);
    assert_eq!(battle.actors[0].movement.forward, 1.5);
    let approach = battle.runtime[0].task().approach().unwrap();
    // 98.75 is outside the old 100 - 1 threshold, but inside 100 - 1.5.
    assert!(approach.retreating);
    assert!(!approach.range_required);
    assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Action);
    Ok(())
}

#[test]
fn enemy_retreat_becomes_forward_admission_when_target_enters_range() -> Result<()> {
    let mut battle = controlled_fixture(119., 100., 200., Control::Enemy);
    let tp = battle.actors[0].tp;
    battle.idle()?;
    assert_eq!(battle.actors[0].position, [0.; 3]);
    assert!(battle.runtime[0].task().approach().unwrap().retreating);

    // The next sampled gap is above the retreat threshold before movement.
    // Finish that walking visit, then face and admit on the following update.
    battle.actors[1].position[0] = 121.;
    let frame = battle.idle()?;
    crate::tests::assert_cue!(not frame.cues, Cue::Started { .. });
    assert_eq!(battle.actors[0].position, [0.; 3]);
    assert_eq!(battle.actors[0].movement.direction, [1., 0., 0.]);
    let approach = battle.runtime[0].task().approach().unwrap();
    assert!(!approach.retreating);
    assert!(!approach.range_required);

    let frame = battle.idle()?;
    assert_eq!(
        frame.count_cues(|cue| matches!(cue, Cue::Started { .. })),
        1
    );
    assert_eq!(battle.actors[0].tp, tp - 7);
    assert_eq!(battle.actors[0].heading, 90.);
    Ok(())
}

#[test]
fn enemy_retreat_near_arena_edge_finishes_braking_before_admission() -> Result<()> {
    for start_x in [0., 800.] {
        let mut battle = controlled_fixture(110., 100., 100., Control::Enemy);
        let tp = battle.actors[0].tp;
        battle.idle()?;
        battle.actors[0].position[0] = start_x;
        battle.actors[1].position[0] += start_x;
        battle.actors[0].movement.forward = 2.;
        let frame = battle.idle()?;
        crate::tests::assert_cue!(not frame.cues, Cue::Started { .. });
        let approach = battle.runtime[0].task().approach().unwrap();
        assert!(approach.retreating);
        assert_eq!(approach.range_required, start_x == 0.);
        if start_x == 0. {
            continue;
        }
        let mut coasted = false;
        let mut previous = battle.actors[0].position[0];
        battle.idle_until(UPDATE_BUDGET, |battle, frame| {
            let x = battle.actors[0].position[0];
            coasted |= x < previous;
            previous = x;
            frame.has_cue(|cue| matches!(cue, Cue::Started { .. }))
        })?;
        assert!(coasted);
        assert_eq!(battle.actors[0].movement.forward, 0.);
        assert_eq!(battle.actors[0].tp, tp - 7);
    }
    Ok(())
}

#[test]
fn enemy_approach_rechecks_retreat_when_target_crosses_a_zero_width_range() -> Result<()> {
    let mut battle = controlled_fixture(550., 500., 500., Control::Enemy);
    let tp = battle.actors[0].tp;
    battle.idle()?;
    assert!(battle.body_gap(ActorId(0), ActorId(1)) > 500.);
    assert!(!battle.runtime[0].task().approach().unwrap().retreating);
    // Crossing the entire range does not authorize admission. The current
    // gap still needs ordinary retreat, even if the previous gap was above it.
    battle.actors[1].position[0] -= 60.;
    let frame = battle.idle()?;
    let approach = battle.runtime[0].task().approach().unwrap();
    assert!(approach.retreating && approach.range_required);
    crate::tests::assert_cue!(not frame.cues, Cue::Started { .. });
    assert_eq!(battle.actors[0].tp, tp);
    Ok(())
}

#[test]
fn opposite_initial_direction_recovers_and_reaches_a_moving_target() -> Result<()> {
    let mut battle = fixture(300., 0., 100.);
    let parameters = battle.runtime[0].task().approach().unwrap().parameters;
    battle.actors[0].movement.direction = [-1., 0., 0.];
    assert!(battle.request_approach(command(), ActorId(1), parameters)?);
    battle.idle()?;
    assert!(battle.actors[0].position[0] > 0.);
    assert_eq!(battle.actors[0].heading, 90.);

    battle.actors[1].position[2] = 150.;
    // Steering consumes the target's sampled center on the following visit.
    battle.play(Wait(2))?;
    assert!(battle.actors[0].movement.direction[2] > 0.);
    battle.idle_until(UPDATE_BUDGET, |_, frame| {
        frame.started_actions(ActorId(0)).next().is_some()
    })?;
    Ok(())
}

#[test]
fn cancellation_releases_the_operation_without_starting_or_spending_tp() -> Result<()> {
    let mut battle = fixture(400., 0., 100.);
    let tp = battle.actors[0].tp;
    battle.actors[0].input.motion = GroundMotion::Stop;
    assert!(
        !battle
            .idle()?
            .has_cue(|cue| matches!(cue, Cue::Started { .. }))
    );
    assert!(battle.runtime[0].task().approach().is_none());
    assert_eq!(battle.activity(ActorId(0)), Activity::Idle);
    assert_eq!(battle.actors[0].tp, tp);
    Ok(())
}

#[test]
fn interruption_drops_approach_without_moving_twice() -> Result<()> {
    let mut battle = fixture(400., 0., 100.);
    battle.begin_hurt(ActorId(0), 10, &mut vec![]);
    let before = battle.actors[0].position;
    assert!(!battle.update_approach(ActorId(0), &mut vec![])?);
    assert!(battle.runtime[0].task().approach().is_none());
    assert_eq!(battle.actors[0].position, before);
    Ok(())
}
