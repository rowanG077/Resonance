use super::*;
use crate::Activity;
use crate::conditions::{Condition, ConditionSet};
use crate::tests::scenario::{
    Step::{Hold, Input, Pause, Tick, Wait},
    formation,
};
use crate::{ActionDefinition, BattleInput, ButtonInput, PreparedBattle, Side, tests::actor};
use crate::{
    ActionKey,
    Control::{Auto, Manual, SemiAuto},
    tests::{assert_close, assert_cue, step_idle},
};
use std::sync::Arc;

#[path = "backstep_guard_tests.rs"]
mod backstep_guard_tests;

const PLAYER: ActorId = ActorId(0);

fn heavy(battle: &mut Battle) {
    use crate::conditions::{Conditions, Layers};
    battle.actors[0].conditions = Conditions::new(Layers {
        intrinsic: ConditionSet::of(&[Condition::Heavy]),
        ..Default::default()
    });
}

pub(crate) fn battle() -> Battle {
    prepared().finish().unwrap()
}

pub(crate) fn prepared() -> PreparedBattle {
    let mut prepared = formation(
        0x13572468,
        None,
        [
            (Side::Party, SemiAuto, [0.; 2]),
            (Side::Enemy, Manual, [1000., 0.]),
        ],
    );
    let owner = &mut prepared.actors[0];
    owner.movement.direction = [1., 0., 0.];
    owner.movement.target_direction = owner.movement.direction;
    owner.facing_direction = owner.movement.direction;
    prepared.resources.actor_setup[0].control =
        Some(prepared.controls(5., crate::tests::attack(90)));
    crate::companion::tests::inert_decision(&mut prepared, PLAYER);
    prepared
}

fn input(stick: [i8; 2], guard: bool, edge: i8) -> BattleInput {
    BattleInput::from(ControlInput {
        stick,
        horizontal_pressed: edge,
        guard: ButtonInput {
            held: guard,
            ..Default::default()
        },
        ..ControlInput::neutral(PLAYER)
    })
}

fn incoming_hit(
    battle: &mut Battle,
    action: crate::ActionId,
    rule: crate::HitRule,
) -> crate::HitResult {
    battle.actors[1].position = battle.actors[0].position;
    let mut contacts = crate::contact::Contacts::default();
    contacts
        .melee(
            ActorId(1),
            action,
            &crate::tests::fixed_melee(rule, 20., 20.),
            &[],
        )
        .unwrap();
    let mut cues = vec![];
    contacts.resolve(battle, &mut cues, &[]).unwrap();
    cues.into_iter()
        .find_map(|cue| match cue {
            Cue::Hit {
                actor: PLAYER,
                result,
                ..
            } => Some(result),
            _ => None,
        })
        .expect("contact must reach the player")
}

fn set_model(battle: &mut Battle, model: crate::ModelDefinition) {
    battle.set_models(
        crate::Models::new(
            battle.actors(),
            vec![Some(Arc::new(model)), None],
            Default::default(),
            Default::default(),
        )
        .unwrap(),
    );
}

fn step_until(battle: &mut Battle, activity: Activity, limit: usize) -> usize {
    for visits in 1..=limit {
        battle.idle().unwrap();
        if battle.activity(PLAYER) == activity {
            return visits;
        }
    }
    panic!("actor did not reach {activity:?} within {limit} updates");
}

#[test]
fn jump_and_landing_recover_without_artwork() -> Result<()> {
    use Activity::{Jumping, Recovering};
    let mut prepared = prepared();
    prepared.actors[0].control = Manual;
    let mut battle = prepared.finish()?;
    battle.set_diagnostics(Default::default());
    let up = Hold(input([0, 80], false, 0), JUMP_CHARGE_UPDATES.into());
    let airborne = [0., JUMP_SPEED, 0.];
    // Jump age 42 touches the floor with the fall still active.
    let rows = [
        (up, (Jumping, [0.; 3])),
        (Tick, (Jumping, airborne)),
        (Pause, (Jumping, airborne)),
        (Wait(41), (Jumping, [0.; 3])),
        (Tick, (Recovering, [0.; 3])),
    ];
    battle.trace_actor(PLAYER, rows, |a| (a.activity, a.position))?;
    assert_eq!(step_until(&mut battle, Activity::Idle, 100), 19);
    assert_eq!(battle.actors[0].position[1], 0.);
    assert!(!battle.is_diagnostic());
    Ok(())
}

#[test]
fn double_jump_at_floor_contact_keeps_the_lift_and_landing_recovery() -> anyhow::Result<()> {
    let owner = PLAYER;
    let mut battle = battle();
    battle.actors[0].control = Manual;
    battle.actors[0].equipment.control_ex.double_jump = true;
    let tap_up = ControlInput {
        vertical_pressed: 1,
        stick: [0, 80],
        ..ControlInput::neutral(owner)
    };
    battle.play(Hold(input([0, 80], false, 0), 8))?;
    step_idle(&mut battle, 39)?;
    assert_eq!(battle.actors[0].position[1], 20.5);

    // A one-frame change moves the second jump from flight, through
    // floor contact (lift during recovery), to a rejected late input.
    for (delay, activity, height) in [
        (0, Activity::Jumping, 41.),
        (1, Activity::Recovering, JUMP_SPEED),
        (2, Activity::Recovering, 0.),
    ] {
        let mut trial = battle.clone();
        if delay >= 1 {
            trial.idle()?;
            assert_eq!(trial.actors[0].position[1], 0.);
        }
        if delay == 2 {
            trial.idle()?;
        }
        trial.step(tap_up.into())?;
        assert_eq!(
            (trial.activity(owner), trial.actors[0].position[1]),
            (activity, height),
            "delay {delay}"
        );
        if delay == 2 {
            assert!(!trial.actors[0].control_ex_state.double_jump_used);
        }
        if delay != 1 {
            continue;
        }
        let battle = &mut trial;
        assert_eq!(battle.actors[0].movement.vertical, JUMP_SPEED - 1.);
        step_idle(battle, 41)?;
        assert_eq!(battle.actors[0].position[1], 0.);
        assert!(matches!(
            battle.runtime[0].task().mobility(),
            Some(Mobility::Landing { .. })
        ));
        assert!(battle.actors[0].control_ex_state.double_jump_used);
        battle.trace_actor(
            owner,
            [(Tick, Activity::Recovering), (Tick, Activity::Idle)],
            |a| {
                if a.activity == Activity::Recovering {
                    assert!(!a.control_ex_state.double_jump_used);
                }
                a.activity
            },
        )?;
    }
    Ok(())
}

#[test]
fn jump_charge_requires_six_qualifying_visits_and_preserves_unguarded_up() {
    let mut charge = JumpCharge::default();
    let rows = [
        (SemiAuto, 48, true, 12, false),
        (SemiAuto, 49, true, 5, false),
        (SemiAuto, 70, false, 9, false),
        (SemiAuto, 49, true, 1, true),
        (Manual, 70, false, 6, true),
    ]
    .into_iter()
    .flat_map(|(mode, up, guard, n, jump)| {
        (1..=n).map(move |tick| ((mode, up, guard), jump && tick == n))
    });
    crate::tests::check_steps(&mut charge, rows, |charge, &(mode, up, guard)| {
        Ok(charge.sample(mode, up, guard, false))
    })
    .unwrap();
    charge.sample(SemiAuto, 70, true, false);
    charge.sample(SemiAuto, 70, true, true);
    assert_eq!(charge, JumpCharge(0));
    for _ in 0..9 {
        assert!(!charge.sample(Auto, 70, true, false));
    }
}

#[test]
fn aerial_normals_preserve_jump_momentum_until_landing() -> anyhow::Result<()> {
    for mode in [Manual, SemiAuto] {
        for (stick, normal) in [
            ([0, 0], crate::NormalAttack::AerialSlash),
            ([0, -70], crate::NormalAttack::AerialThrust),
        ] {
            let mut battle = battle();
            battle.actors[0].control = mode;
            battle.play(Hold(input([0, 70], mode == SemiAuto, 0), 7))?;
            assert_eq!(battle.activity(PLAYER), Activity::Jumping);
            let direction = [0.6, 0., 0.8];
            let owner = &mut battle.actors[0];
            owner.position[1] = 100.;
            owner.movement.direction = direction;
            owner.facing_direction = direction;
            owner.movement.forward = 7.;
            owner.movement.vertical = 4.;

            let mut attack = input(stick, false, 0);
            attack.controllers[0].attack.pressed = true;
            battle.step(attack)?;
            assert_eq!(
                battle.actors[0].movement.forward, 7.,
                "{mode:?}, {normal:?}"
            );
            let selected = battle.actors[0].position;
            assert_eq!(selected, [direction[0] * 7., 104., direction[2] * 7.]);
            // GC keeps the selection visit's flight, holds the next visit,
            // then resumes integration on the attack's admission visit.
            battle.idle()?;
            assert_eq!(battle.actors[0].position, selected);
            battle.idle()?;
            assert_eq!(battle.activity(PLAYER), Activity::Action);
            assert!(battle.actors[0].movement.airborne_action);
            assert_eq!(
                battle.actors[0].position,
                [selected[0] * 2., 107., selected[2] * 2.]
            );
            let (_, sequence) = battle.runtime[0].task().action().unwrap();
            assert_eq!(sequence.definition.normal, Some(normal));
            let mut moving_updates = 0;
            while battle.actors[0].airborne() {
                assert_eq!(
                    battle.actors[0].movement.forward, 7.,
                    "{mode:?}, {normal:?}"
                );
                assert_eq!(battle.actors[0].movement.direction, direction);
                let position = battle.actors[0].position;
                battle.idle()?;
                let next = battle.actors[0].position;
                assert!((next[0] - position[0] - 4.2).abs() < 0.001);
                assert!((next[2] - position[2] - 5.6).abs() < 0.001);
                moving_updates += 1;
                assert!(moving_updates < 60, "aerial normal never landed");
            }
            assert!(moving_updates > 10);
            step_until(&mut battle, Activity::Idle, 40);
            assert_eq!(battle.actors[0].movement.forward, 0.);
        }
    }
    Ok(())
}

#[test]
fn last_airborne_normal_shows_one_attack_update_before_landing() -> Result<()> {
    let mut battle = battle();
    let actor = PLAYER;
    battle.set_task(0, ActorTask::Mobility(Mobility::Jump { launched: true }));
    battle.actors[0].position[1] = JUMP_SPEED;
    battle.actors[0].movement.vertical = -JUMP_SPEED;
    let mut attack = ControlInput::neutral(actor);
    attack.attack.pressed = true;
    battle.trace_actor(
        actor,
        [
            (Input(attack.into()), Activity::Approaching),
            (Tick, Activity::Action),
            (Tick, Activity::Recovering),
        ],
        |actor| {
            if actor.activity == Activity::Approaching {
                assert_eq!(actor.position[1], 0.);
            }
            actor.activity
        },
    )?;
    Ok(())
}

#[test]
fn heavy_condition_blocks_jump_and_backstep() {
    let mut battle = battle();
    heavy(&mut battle);
    battle.step(input([0, 0], true, 0)).unwrap();
    battle.step(input([-70, 0], true, -1)).unwrap();
    assert_eq!(battle.activity(PLAYER), Activity::Guarding);
    battle.play(Hold(input([0, 70], true, 0), 6)).unwrap();
    assert_eq!(battle.activity(PLAYER), Activity::Guarding);
    assert_eq!(
        battle.runtime[0].control.as_ref().unwrap().jump_charge,
        JumpCharge(0)
    );
}

#[test]
fn changing_control_mode_preserves_active_jump_movement() -> Result<()> {
    let mut prepared = prepared();
    prepared.resources.actor_setup[0].companion = Some(crate::tests::companion_profile(
        [1, 5, 2],
        [crate::PolicyLimits::default(); 8],
    ));
    let mut reference = prepared.finish()?;
    reference.play(Hold(input([0, 70], true, 0), 7))?;
    let mut changed = reference.clone();
    assert_eq!(changed.activity(PLAYER), Activity::Jumping);
    changed.set_control_mode(PLAYER, Auto)?;
    let mut landed = false;
    for _ in 0..80 {
        changed.idle()?;
        reference.idle()?;
        let vertical = |battle: &Battle| {
            let owner = &battle.actors[0];
            (owner.position[1], owner.movement.vertical)
        };
        assert_eq!(vertical(&changed), vertical(&reference));
        if changed.activity(PLAYER) == Activity::Idle {
            landed = true;
            break;
        }
    }
    assert!(landed);
    Ok(())
}

#[path = "contact_recovery_tests.rs"]
mod contact_recovery_tests;

#[path = "aerial_command_tests.rs"]
mod aerial_command_tests;

#[test]
fn landing_trait_shortens_recovery_and_menu_pause_holds_it() {
    let recover = |quick| {
        let mut battle = battle();
        battle.actors[0].equipment.combo_traits.landing = quick;
        battle.actors[1].position[0] = -1000.;
        battle
            .play(Hold(input([0, 70], true, 0), JUMP_CHARGE_UPDATES.into()))
            .unwrap();
        assert_eq!(battle.activity(PLAYER), Activity::Jumping);
        step_until(&mut battle, Activity::Recovering, 100);
        let position = battle.actors[0].position;
        for _ in 0..20 {
            battle.step_paused().unwrap();
            assert_eq!(battle.actors[0].position, position);
            assert_eq!(battle.activity(PLAYER), Activity::Recovering);
        }
        let owner = PLAYER;
        let mut select = ControlInput::neutral(owner);
        select.target.held = true;
        battle.play(Hold(select.into(), 10)).unwrap();
        assert_eq!(battle.snapshot().target_selector, Some(owner));
        battle.idle().unwrap();
        assert_eq!(battle.activity(owner), Activity::Recovering);
        assert_eq!(battle.actors[0].movement.direction, [-1., 0., 0.]);
        let remaining = step_until(&mut battle, Activity::Idle, 99);
        let mut attack = ControlInput::neutral(owner);
        attack.attack.pressed = true;
        battle.step(BattleInput::from(attack)).unwrap();
        assert_eq!(battle.activity(owner), Activity::Approaching);
        assert!(battle.actors[0].position[0] < position[0]);
        remaining
    };
    assert!(recover(true) < recover(false));
}
