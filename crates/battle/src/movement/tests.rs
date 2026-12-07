use super::*;
use crate::conditions::{Condition, ConditionSet};
use crate::{
    ActorId, AttackEvent, Battle, Cue, PreparedAttack, Side,
    tests::{
        actor, assert_close, prepared_action,
        scenario::Step::{self, Pause, Start, Tick, Wait},
    },
};
use resonance_content::battle_action::Command::{Braking, FaceTarget, Gravity, Move};

#[test]
fn movement_bonuses_and_heavy_condition_scale_walk_run_and_animation() {
    let mut movement = actor(Side::Party);
    movement.equipment.speed_multiplier = 1.1;
    let heavy_boost = ConditionSet::of(&[Condition::MovementBoost, Condition::Heavy]);
    for (conditions, haste, [walk, run, motion]) in [
        (ConditionSet::EMPTY, false, [6.875, 11., 0.55]),
        (heavy_boost, false, [3.75, 6.5, 0.3]),
        (ConditionSet::EMPTY, true, [8.25, 13.2, 0.66]),
    ] {
        if haste {
            movement.haste = crate::ActionRate::new(20, 10);
        }
        assert_close(movement.walk_speed(5., 1.25, conditions), walk, 0.0001);
        assert_close(movement.run_limit(10., conditions), run, 0.0001);
        assert_close(movement.motion_rate(0.5, conditions), motion, 0.0001);
    }
    assert_eq!(actor(Side::Party).equipment.speed_multiplier, 1.);
}

fn stride(speed: f32) -> AttackEvent {
    Move {
        forward: Some(speed),
        vertical: None,
    }
    .into()
}

fn battle(attack: PreparedAttack) -> Battle {
    let mut owner = actor(Side::Party);
    owner.movement.direction = [1., 0., 0.];
    let action = crate::ActionDefinition::attack(attack, 0);
    let mut prepared = prepared_action(vec![owner, actor(Side::Enemy)], action);
    prepared.actors[0].equipment.combo_traits.aerial_arte = true;
    prepared.resources.actor_setup[0].techniques[0]
        .capabilities
        .aerial = true;
    prepared.finish().unwrap()
}

const LAUNCH: Step = Start(0, 0, 1);

#[test]
fn braking_stops_without_reversing_and_preserves_airborne_hurt() {
    for (height, speed, braking, expected) in [
        (0., 0.55, 0., 0.),
        (0., 0.56, 0., 0.56),
        (0., 1.04, 0.5, 0.),
        (0., 1.06, 0.5, 0.56),
        (0., 2.49, 1.5, 0.99),
        (20., 0.1, 3., 0.),
        (20., 0.55, 3., 0.),
        (20., 0.56, 3., 0.56),
    ] {
        for direction in [-1., 1.] {
            let mut movement = Movement {
                forward: direction * speed,
                braking,
                ..Default::default()
            };
            movement.integrate_along(&mut [0.; 3], [1., 0., 0.]);
            movement.brake(height, Activity::Idle);
            assert_eq!(movement.forward_step, direction * speed);
            assert_close(movement.forward, direction * expected, 0.00001);
        }
    }
    for speed in [-10., -1., 0., 1., 10.] {
        let mut movement = Movement {
            forward: speed,
            braking: 3.,
            ..Default::default()
        };
        for _ in 0..4 {
            let previous = movement.forward;
            movement.brake(0., Activity::Idle);
            assert!(movement.forward.abs() <= previous.abs());
            assert!(movement.forward == 0. || movement.forward.signum() == speed.signum());
        }
        assert_eq!(movement.forward, 0.);
    }
    let mut movement = Movement {
        flying: true,
        forward: 0.5,
        braking: 3.,
        ..Default::default()
    };
    assert!(!movement.brake(1., Activity::Hurt));
    assert_eq!(movement.forward, 0.5);
    assert!(movement.brake(1., Activity::Idle));
    assert_eq!(movement.forward, 0.);
}

#[test]
fn ground_clamp_uses_strict_negative_height() {
    let mut owner = actor(Side::Party);
    owner.movement.vertical = -1.;
    floor(&mut owner);
    assert_eq!(owner.movement.vertical, -1.);
    owner.position[1] = -f32::MIN_POSITIVE;
    floor(&mut owner);
    assert_eq!((owner.position[1], owner.movement.vertical), (0., 0.));
}

#[test]
fn local_hit_stop_holds_actor_commands_and_motion_but_ticks_common_timers() {
    for target_direction in [-1., 1.] {
        let mut battle = battle(PreparedAttack {
            events: vec![
                (0, Braking(0.).into()),
                (0, stride(3.)),
                (1, Braking(0.5).into()),
                (1, stride(6.)),
                (1, FaceTarget.into()),
            ],
            ..crate::tests::attack(1)
        });
        battle.actors[0].heading = 90.;
        battle.actors[0].hit_stop = 2;
        battle.actors[1].position[0] = target_direction * 100.;
        battle
            .trace([(LAUNCH, 1), (Tick, 0)], |_, frame| {
                let owner = &frame.actors[0];
                assert_eq!(owner.position, [0.; 3]);
                assert_eq!(owner.heading, 90.);
                assert_eq!(frame.actions[0].2, 0);
                owner.hit_stop
            })
            .unwrap();
        let steps = [(1, (3., 3.)), (2, (3. + 6. * target_direction, 5.5))];
        battle
            .check_steps(steps, |battle, &visit| {
                let center = battle.actors[0].effect_origin();
                let frame = battle.idle()?;
                assert_eq!(
                    crate::EffectFollow::Center(ActorId(0)).position(&frame),
                    Some(center)
                );
                if visit == 2 {
                    assert_eq!(frame.actors[0].activity, Activity::Recovering);
                    assert_eq!(frame.actors[0].heading, 90. * target_direction);
                } else {
                    assert_eq!(frame.actions[0].2, 1);
                }
                Ok((
                    frame.actors[0].position[0],
                    battle.actors[0].movement.forward,
                ))
            })
            .unwrap();
        for direction in [
            battle.actors[0].facing_direction,
            battle.actors[0].movement.direction,
        ] {
            for (actual, expected) in direction.into_iter().zip([target_direction, 0., 0.]) {
                assert_close(actual, expected, 1e-6);
            }
        }
    }
}

crate::tests::scenario::commands! {
    recovery_pauses_under_hit_stop_and_completes_once(
        b[ActorId(0)] = battle(PreparedAttack {
            events: vec![(0, Braking(0.).into()), (0, stride(3.))],
            recovery: 2,
            ..crate::tests::attack(2)
        })
    ) {
        { let id = b.play(LAUNCH)?.actions[0].0; } Wait(2) => [
            b.activity(ActorId(0)) => Activity::Recovering,
        ];
        {
            let remaining = b.action_recovery_remaining(id);
            b.actors[0].hit_stop = 4;
            b.trace(std::iter::repeat_n((Tick, remaining), 4), |b, _| {
                b.action_recovery_remaining(id)
            })?;
            let mut completions = 0;
            for _ in 0..32 {
                let position = b.actors[0].position;
                let frame = b.idle()?;
                let count = frame.count_cues(|c| matches!(c, Cue::Completed { .. }));
                if count != 0 {
                    assert_eq!(frame.actors[0].position, position);
                }
                completions += count;
            }
        } [owner] => [
            completions => 1, b.sequences().next().is_none(),
            b.activity(ActorId(0)) => Activity::Idle, owner.movement.forward => 0.,
        ];
    }

    airborne_recovery_waits_for_the_floor_and_menu_pause_preserves_the_countdown(
        b[ActorId(0)] = battle(PreparedAttack {
            events: vec![(0, Gravity(-0.25).into())],
            recovery: 2,
            ..crate::tests::attack(0)
        })
    ) {
        {
            b.actors[0].position[1] = 2.;
            b.actors[0].movement.vertical = 2.;
        } LAUNCH -> start[owner] => [owner.position[1] => 4.];
        {
            let action = start.actions[0].0;
            let before = b.actors[0].clone();
            let remaining = b.action_recovery_remaining(action);
        } => [remaining => Some(2)];
        Pause -> _held[owner] => [
            owner.state => before, b.action_recovery_remaining(action) => remaining,
        ];
        // Gravity already affected the velocity on the entry update.
        Tick -> _resumed[owner] => [owner.position[1] => 5.];
        {
            let mut completions = 0;
            b.idle_until(12, |battle, frame| {
                if frame.cues.contains(&Cue::Completed { action }) {
                    assert_eq!(frame.actors[0].position[1], 0.);
                    completions += 1;
                }
                let ready = battle.actor_command_ready(ActorId(0));
                if !ready {
                    assert_eq!(frame.actors[0].activity, Activity::Recovering);
                }
                ready
            })?;
        } => [completions => 1];
    }

    floating_actors_finish_recovery_without_landing(
        b = battle(crate::tests::attack(0));
        (flying, hover_height, fixed_height, completes) in [
            (true, 0., false, true),
            (false, 20., false, false),
            (false, 0., true, true),
        ]
    ) {
        {
            b.actors[0].position[1] = 20.;
            let motion = &mut b.actors[0].movement;
            motion.flying = flying;
            motion.hover_height = hover_height;
            motion.fixed_height = fixed_height;
            b.play(LAUNCH)?;
        } Tick -> next => [next.actions.is_empty() => completes];
    }
}
