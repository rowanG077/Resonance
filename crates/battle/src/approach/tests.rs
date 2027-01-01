use super::*;
use crate::tests::prelude::*;
use crate::tests::scenario::commands;
use crate::{
    Locomotion, ResourceId,
    tests::{
        action_request,
        scenario::{approach, formation},
    },
};
use std::iter::repeat_n;

const OWNER: ActorId = ActorId(0);
const OPPONENT: ActorId = ActorId(1);

fn path(b: &Battle) -> Approach {
    b.approach_for(OWNER).expect("expected an active approach")
}

fn starts(frame: &crate::BattleFrame) -> usize {
    count_cues!(frame.cues, Cue::Started { .. })
}

fn arrival(b: &mut Battle) -> Result<crate::BattleFrame> {
    b.idle_until(UPDATE_BUDGET, |_, f| {
        f.started_actions(OWNER).next().is_some()
    })
}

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
    battle.advance_companion_ai(owner)?;
    let target = battle.target(owner).unwrap();
    for (dagger, height, expected) in [
        (true, 0., [0., 30.]),
        (false, 120., [50., 70.]),
        (true, 0., [0., 30.]),
        (true, 120., [10., 30.]),
    ] {
        battle.actors[2].equipment.dagger_reach = dagger;
        battle.actors[target].position[1] = height;
        battle.advance_ai_approach(owner)?;
        let parameters = battle.runtime[2].task().approach().unwrap().parameters;
        assert_eq!([parameters.minimum, parameters.maximum], expected);
    }
    Ok(())
}

scenarios! {
    companion_approach_expires_after_the_maximum_configured_timeout(
        @owned mut p = crate::companion::tests::prepared()?
    ) {
        {
            p.resources.companion_mut(2).positioning.approach_timeout_ticks = u16::MAX;
            let mut b = p.finish()?;
            let owner = ActorId(2);
            b.advance_companion_ai(owner)?;
            let mut approach = b.approach_for(owner).unwrap();
            approach.elapsed = u16::MAX - 1;
            b.set_task(crate::ActorId(2), ActorTask::Approach(approach));
        } => [
            b.update_approach(owner)?, !b.update_approach(owner)?,
            b.approach_for(owner).is_none(),
        ];
    }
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
            .request_approach(command(), OPPONENT, parameters)
            .unwrap()
    );
    battle
}

scenarios! {
    approach_enters_range_and_commits_payment_and_learning_once(b = fixture(100., 0., 200.)) {
        {
            for mode in [Auto, Enemy] {
                let mut b = controlled_fixture(400., 0., 100., mode);
                let tp = b.actors[OWNER].tp;
                b.actors[OWNER].hit_stop = 4;
                let first = arrival(&mut b)?;
                observe!(format_args!("{mode:?} arrival");
                    first.started_actions(OWNER).count() => 1;
                    b.actors[OWNER].position[0] > 200.;
                    b.approach_for(crate::ActorId(0)).is_none();
                );
                let cues = b.record([Wait(100)])?;
                assert_cue!(not cues, Cue::Started { .. });
                observe!(format_args!("{mode:?} completion");
                    count_cues!(cues, Cue::Completed { .. }) => 1;
                    b.actors[OWNER].tp => tp - 7;
                    b.activity(OWNER) => Activity::Idle;
                );
                if mode == Auto {
                    assert_eq!(b.technique_uses(OWNER, crate::TechniqueId(1)), Some(50));
                }
            }
            b.actors[OWNER].heading = 90.;
            b.actors[OPPONENT].position = [100., 0., 100.];
            let tp = b.actors[OWNER].tp;
            let mut turned = false;
            let frame = b.idle_until(UPDATE_BUDGET, |b, frame| {
                if !frame.actions.is_empty() { return true; }
                turned = true;
                assert_eq!(b.actors[OWNER].tp, tp);
                false
            })?;
        } => [
            turned, frame.actions.len() => 1, (b.actors[OWNER].heading - 45.).abs() < 0.001,
            b.actors[OWNER].tp => tp - 7,
        ];
        {
            b.idle()?;
            let mut enemy = controlled_fixture(400., 0., 100., Enemy);
            let positions = [0., 0., 0.5, 1.5].map(|x| (Tick, x));
            enemy.trace_actor(OWNER, positions, |a| a.position[0])?;
        } => [b.actors[OWNER].tp => tp - 7];
    }

    grounded_party_approach_still_stops_before_an_arte(
        b = controlled_fixture(100., 0., 200., control); control in [Manual, SemiAuto, Auto]
    ) {
        {
            b.actors[OWNER].movement.forward = 7.;
            let stopped = repeat_n((Tick, (0., 0.)), 4);
            b.trace_actor(OWNER, stopped, |a| (a.movement.forward, a.position[0]))?;
        } => [b.activity(OWNER) => Activity::Action];
    }

    minimum_range_retreats_and_then_attacks(party = fixture(50., 100., 150.)) {
        {
            for (mode, minimum, maximum) in [
                (Auto, 100., 150.), (Auto, 200., 220.), (Enemy, 300., 280.),
                (Enemy, 500., 500.), (Enemy, 200., 200.),
            ] {
                let mut b = controlled_fixture(50., minimum, maximum, mode);
                let enemy = mode == Enemy;
                let turning_body = enemy || minimum == 200.;
                if turning_body {
                    let mut owner = crate::tests::model_definition(7, [(99, 10.)]);
                    owner.body_spheres = vec![crate::BodySphere { bone: 0, radius: 10. }];
                    let target = owner.clone();
                    // The marker moves toward the target when the actor turns.
                    owner.skeleton.bones_mut()[0].bind.translation = [0., -10., 0.];
                    b.show_models([(OWNER, owner), (OPPONENT, target)])?;
                }
                let tp = b.actors[OWNER].tp;
                let mut started = false;
                let mut reached = false;
                let mut aligned = None;
                let mut coasted = false;
                for _ in 0..UPDATE_BUDGET {
                    reached |= b.body_gap(OWNER, OPPONENT) >= minimum;
                    let a = &b.actors[OWNER];
                    let coasting = enemy && a.movement.locomotion == Locomotion::Action
                        && a.movement.forward > 0.;
                    let x = a.position[0];
                    let frame = b.idle()?;
                    let a = &b.actors[OWNER];
                    if coasting {
                        assert!(a.position[0] < x);
                        coasted = true;
                    }
                    if let Some(position) = aligned {
                        assert_eq!(a.position, position);
                    } else if a.movement.locomotion == Locomotion::Action
                        && (!enemy || a.movement.forward == 0.)
                    {
                        aligned = Some(a.position);
                    }
                    started = frame.started_actions(OWNER).next().is_some();
                    if started { break; }
                }
                let a = &b.actors[OWNER];
                observe!(format_args!("{mode:?} thresholds {minimum}/{maximum}");
                    started; reached; a.position[0] < 0.;
                    if enemy { coasted && a.movement.forward == 0. } else {
                        (b.body_gap(OWNER, OPPONENT) < minimum) == turning_body
                    };
                    a.tp => tp - 7; b.approach_for(crate::ActorId(0)).is_none();
                );
            }
            let mut parameters = path(party).parameters;
            parameters.maximum = parameters.minimum;
        } => [party.request_approach(command(), OPPONENT, parameters).is_err()];
    }
}

commands! {
    enemy_retreat_checks_stopping_distance_after_acceleration(
        b[OWNER] = controlled_fixture(118.75, 100., 150., Enemy)
    ) {
        { b.idle()?; b.actors[OWNER].movement.forward = 1.; } => [b.body_gap(OWNER, OPPONENT) => 98.75];
        // 98.75 is outside 100 - 1, but inside the accelerated threshold of 100 - 1.5.
        Tick [a] => [
            a.position => [-1., 0., 0.], a.movement.forward => 1.5, path(b).retreating,
            !path(b).range_required, a.movement.locomotion => Locomotion::Action,
        ];
    }
    enemy_retreat_becomes_forward_admission_when_target_enters_range(
        b[OWNER] = controlled_fixture(119., 100., 200., Enemy)
    ) {
        { let tp = b.actors[OWNER].tp; }
        Tick [a] => [a.position => [0.; 3], path(b).retreating];
        // Finish the walking visit, then face and admit on the following update.
        { b.actors[OPPONENT].position[0] = 121.; } Tick [a] -> f => [
            starts(&f) => 0, a.position => [0.; 3], a.movement.direction => [1., 0., 0.],
            !path(b).retreating, !path(b).range_required,
        ];
        Tick [a] -> f => [starts(&f) => 1, a.tp => tp - 7, a.heading => 90.];
    }
    enemy_retreat_near_arena_edge_finishes_braking_before_admission(
        b[OWNER] = controlled_fixture(110., 100., 100., Enemy); start_x in [0., 800.]
    ) {
        {
            let tp = b.actors[OWNER].tp;
            b.idle()?;
            b.actors[OWNER].position[0] = start_x;
            b.actors[OPPONENT].position[0] += start_x;
            b.actors[OWNER].movement.forward = 2.;
        } Tick [a] -> f => [starts(&f) => 0, path(b).retreating, path(b).range_required => start_x == 0.];
        {
            if start_x == 0. { continue; }
            let mut coasted = false;
            let mut previous = a.position[0];
            b.idle_until(UPDATE_BUDGET, |b, f| {
                let x = b.actors[OWNER].position[0];
                coasted |= x < previous;
                previous = x;
                starts(f) > 0
            })?;
        } [a] => [coasted, a.movement.forward => 0., a.tp => tp - 7];
    }
    enemy_approach_rechecks_retreat_when_target_crosses_a_zero_width_range(
        b[OWNER] = controlled_fixture(550., 500., 500., Enemy)
    ) {
        { let tp = b.actors[OWNER].tp; }
        Tick => [b.body_gap(OWNER, OPPONENT) > 500., !path(b).retreating];
        // Crossing the entire range does not authorize admission.
        { b.actors[OPPONENT].position[0] -= 60.; }
        Tick [a] -> f => [path(b).retreating, path(b).range_required, starts(&f) => 0, a.tp => tp];
    }
    opposite_initial_direction_recovers_and_reaches_a_moving_target(
        b[OWNER] = fixture(300., 0., 100.)
    ) {
        {
            let parameters = path(b).parameters;
            b.actors[OWNER].movement.direction = [-1., 0., 0.];
        } => [b.request_approach(command(), OPPONENT, parameters)?];
        Tick [a] => [a.position[0] > 0., a.heading => 90.];
        // Steering consumes the target's sampled center on the following visit.
        { b.actors[OPPONENT].position[2] = 150.; } Wait(2) [a] => [a.movement.direction[2] > 0.];
        {} => [arrival(b)?.started_actions(OWNER).next().is_some()];
    }
    interruption_drops_approach_without_moving_twice(b[OWNER] = fixture(400., 0., 100.)) {
        {
            b.begin_hurt(OWNER, 10);
            let before = b.actors[OWNER].position;
        } => [
            !b.update_approach(OWNER)?, b.approach_for(crate::ActorId(0)).is_none(),
            b.actors[OWNER].position => before,
        ];
    }
}

#[test]
fn only_a_live_affordable_arrival_commits_the_request() -> Result<()> {
    let count = |b: &Battle| b.technique_uses(OWNER, crate::TechniqueId(1));
    let mut walking = fixture(400., 0., 120.);
    let mut stopped = walking.clone();
    stopped.actors[OWNER].input.motion = GroundMotion::Stop;
    assert_eq!(walking.idle()?.started_actions(OWNER).count(), 0);
    let mut cancelled = walking.clone();
    cancelled.cancel_approach(OWNER);
    walking.actors[OPPONENT].position[0] = 100.;

    let mut turning = fixture(100., 0., 120.);
    turning.actors[OWNER].heading = -90.;
    let mut defeated = turning.clone();
    defeated.actors[OWNER].mark_dead();
    turning.actors[OWNER].tp = 0;

    for (change, mut b, visits, starts, tp, uses) in [
        ("closed gap", walking, 16, 1, 33, 50),
        ("cancelled", cancelled, 16, 0, 40, 49),
        ("stop input", stopped, 1, 0, 40, 49),
        ("defeated", defeated, 1, 0, 40, 49),
        ("drained", turning, 16, 0, 0, 49),
    ] {
        assert_eq!(count(&b), Some(49));
        let started = b.starts_during(OWNER, [Wait(visits)])?;
        observe!(change;
            started.len() => starts;
            b.sequences().count() => starts;
            count(&b) => Some(uses);
            b.actors[OWNER].tp => tp;
        );
        if b.actors[OWNER].available() {
            assert!(b.approach_for(OWNER).is_none());
            assert_eq!(
                b.activity(OWNER),
                if starts == 0 {
                    Activity::Idle
                } else {
                    Activity::Action
                }
            );
        }
    }
    Ok(())
}
