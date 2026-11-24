use super::*;
use crate::Activity;
use crate::conditions::{Condition, ConditionSet};
use crate::{
    ActionDefinition, ActorSetup, BattleInput, ButtonInput, ControlDefinition, DecisionDefinition,
    PreparedBattle, Side, tests::actor,
};
use std::sync::Arc;

#[path = "backstep_guard_tests.rs"]
mod backstep_guard_tests;

pub(crate) fn battle() -> Battle {
    prepared().finish().unwrap()
}

pub(crate) fn prepared() -> PreparedBattle {
    let mut actions = Default::default();
    let normals = crate::tests::normal_controls(&mut actions, crate::tests::attack(90), [0., 120.]);
    let mut owner = actor(Side::Party);
    owner.control = Control::SemiAuto;
    owner.movement.direction = [1., 0., 0.];
    owner.movement.target_direction = owner.movement.direction;
    owner.facing_direction = owner.movement.direction;
    let mut target = actor(Side::Enemy);
    target.position = [1000., 0., 0.];
    let setup = vec![
        ActorSetup {
            control: Some(Arc::new(ControlDefinition {
                walk_speed: 5.,
                run_speed: 10.,
                turn_ticks: 8,
                motions: None,
                shortcuts: [None; 4],
                normals,
            })),
            decision: Some(DecisionDefinition {
                idle_ticks: 0,
                idle_variation: 0,
            }),
            ..Default::default()
        },
        ActorSetup::default(),
    ];
    PreparedBattle::new(
        vec![owner, target].into_iter().zip(setup).collect(),
        actions,
        0x13572468,
    )
    .unwrap()
}

fn input(stick: [i8; 2], guard: bool, edge: i8) -> BattleInput {
    BattleInput::from(ControlInput {
        stick,
        horizontal_pressed: edge,
        guard: ButtonInput {
            held: guard,
            ..Default::default()
        },
        ..ControlInput::neutral(ActorId(0))
    })
}

fn pause(battle: &mut Battle) -> crate::BattleFrame {
    battle
        .step(BattleInput {
            paused: true,
            ..Default::default()
        })
        .unwrap()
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
        battle.step(BattleInput::default()).unwrap();
        if battle.activity(ActorId(0)) == activity {
            return visits;
        }
    }
    panic!("actor did not reach {activity:?} within {limit} updates");
}

#[test]
fn jump_and_landing_recover_without_artwork() {
    let mut prepared = prepared();
    prepared.actors[0].control = Control::Manual;
    let mut battle = prepared.finish().unwrap();
    battle.set_diagnostics(Default::default());
    for _ in 0..JUMP_CHARGE_UPDATES {
        battle.step(input([0, 80], false, 0)).unwrap();
    }
    assert_eq!(battle.activity(ActorId(0)), Activity::Jumping);
    assert_eq!(battle.actors[0].position[1], 0.);
    battle.step(BattleInput::default()).unwrap();
    assert_eq!(battle.actors[0].position[1], JUMP_SPEED);
    let airborne = battle.actors[0].position;
    pause(&mut battle);
    assert_eq!(battle.actors[0].position, airborne);
    // At jump age 42 the actor touches the floor with the fall still active.
    for _ in 1..42 {
        battle.step(BattleInput::default()).unwrap();
    }
    assert_eq!(battle.activity(ActorId(0)), Activity::Jumping);
    assert_eq!(battle.actors[0].position[1], 0.);
    battle.step(BattleInput::default()).unwrap();
    assert_eq!(battle.activity(ActorId(0)), Activity::Recovering);
    assert_eq!(step_until(&mut battle, Activity::Idle, 100), 19);
    assert_eq!(battle.actors[0].position[1], 0.);
    assert!(!battle.is_diagnostic());
}

#[test]
fn double_jump_at_floor_contact_keeps_the_lift_and_landing_recovery() -> anyhow::Result<()> {
    let owner = ActorId(0);
    let mut battle = battle();
    battle.actors[0].control = Control::Manual;
    battle.actors[0].equipment.control_ex.double_jump = true;
    let tap_up = ControlInput {
        vertical_pressed: 1,
        stick: [0, 80],
        ..ControlInput::neutral(owner)
    };
    for update in 0..=46 {
        let controls = if update < 8 {
            input([0, 80], false, 0)
        } else {
            BattleInput::default()
        };
        battle.step(controls)?;
    }
    assert_eq!(battle.actors[0].position[1], 20.5);

    // On the last airborne visit, Up starts an ordinary second jump.
    let mut early = battle.clone();
    early.step(tap_up.into())?;
    assert_eq!(early.activity(owner), Activity::Jumping);
    assert_eq!(early.actors[0].position[1], 41.);

    battle.step(BattleInput::default())?;
    assert_eq!(battle.actors[0].position[1], 0.);
    // One visit after landing was selected, Up can no longer consume the skill.
    let mut late = battle.clone();
    late.step(BattleInput::default())?;
    late.step(tap_up.into())?;
    assert_eq!(late.activity(owner), Activity::Recovering);
    assert_eq!(late.actors[0].position[1], 0.);
    assert!(!late.actors[0].control_ex_state.double_jump_used);

    // On floor contact the fighter gains height while the landing pose plays.
    battle.step(tap_up.into())?;
    assert_eq!(battle.activity(owner), Activity::Recovering);
    assert_eq!(battle.actors[0].position[1], JUMP_SPEED);
    assert_eq!(battle.actors[0].movement.vertical, JUMP_SPEED - 1.);
    for _ in 49..=89 {
        battle.step(BattleInput::default())?;
    }
    assert_eq!(battle.actors[0].position[1], 0.);
    assert!(matches!(
        battle.runtime[0].task().mobility(),
        Some(Mobility::Landing { .. })
    ));
    assert!(battle.actors[0].control_ex_state.double_jump_used);
    battle.step(BattleInput::default())?;
    assert!(!battle.actors[0].control_ex_state.double_jump_used);
    assert_eq!(battle.activity(owner), Activity::Recovering);
    battle.step(BattleInput::default())?;
    assert_eq!(battle.activity(owner), Activity::Idle);
    Ok(())
}

#[test]
fn jump_charge_requires_six_qualifying_visits_and_preserves_unguarded_up() {
    let mut charge = JumpCharge::default();
    for _ in 0..12 {
        assert!(!charge.sample(Control::SemiAuto, 48, true, false));
    }
    for _ in 0..5 {
        assert!(!charge.sample(Control::SemiAuto, 49, true, false));
    }
    for _ in 0..9 {
        assert!(!charge.sample(Control::SemiAuto, 70, false, false));
    }
    assert!(charge.sample(Control::SemiAuto, 49, true, false));
    for _ in 0..5 {
        assert!(!charge.sample(Control::Manual, 70, false, false));
    }
    assert!(charge.sample(Control::Manual, 70, false, false));
    charge.sample(Control::SemiAuto, 70, true, false);
    charge.sample(Control::SemiAuto, 70, true, true);
    assert_eq!(charge, JumpCharge(0));
    for _ in 0..9 {
        assert!(!charge.sample(Control::Auto, 70, true, false));
    }
}

#[test]
fn aerial_normals_preserve_jump_momentum_until_landing() -> anyhow::Result<()> {
    for mode in [Control::Manual, Control::SemiAuto] {
        for (stick, normal) in [
            ([0, 0], crate::NormalAttack::AerialSlash),
            ([0, -70], crate::NormalAttack::AerialThrust),
        ] {
            let mut battle = battle();
            battle.actors[0].control = mode;
            for _ in 0..7 {
                battle.step(input([0, 70], mode == Control::SemiAuto, 0))?;
            }
            assert_eq!(battle.activity(ActorId(0)), Activity::Jumping);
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
            battle.step(BattleInput::default())?;
            assert_eq!(battle.actors[0].position, selected);
            battle.step(BattleInput::default())?;
            assert_eq!(battle.activity(ActorId(0)), Activity::Action);
            assert!(battle.actors[0].movement.airborne_action);
            assert_eq!(
                battle.actors[0].position,
                [selected[0] * 2., 107., selected[2] * 2.]
            );
            assert_eq!(
                battle.runtime[0]
                    .task()
                    .action()
                    .unwrap()
                    .1
                    .definition
                    .normal,
                Some(normal)
            );

            let mut moving_updates = 0;
            while battle.actors[0].airborne() {
                assert_eq!(
                    battle.actors[0].movement.forward, 7.,
                    "{mode:?}, {normal:?}"
                );
                assert_eq!(battle.actors[0].movement.direction, direction);
                let position = battle.actors[0].position;
                battle.step(BattleInput::default())?;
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
    let actor = ActorId(0);
    battle.set_task(0, ActorTask::Mobility(Mobility::Jump { launched: true }));
    battle.actors[0].position[1] = JUMP_SPEED;
    battle.actors[0].movement.vertical = -JUMP_SPEED;
    let mut attack = ControlInput::neutral(actor);
    attack.attack.pressed = true;
    battle.step(BattleInput::from(attack))?;
    assert_eq!(battle.actors[0].position[1], 0.);
    assert_eq!(battle.activity(actor), Activity::Approaching);
    battle.step(BattleInput::default())?;
    assert_eq!(battle.activity(actor), Activity::Action);
    battle.step(BattleInput::default())?;
    assert_eq!(battle.activity(actor), Activity::Recovering);
    Ok(())
}

#[test]
fn heavy_condition_blocks_jump_and_backstep() {
    let mut battle = battle();
    battle.actors[0].conditions = crate::conditions::Conditions::new(crate::conditions::Layers {
        intrinsic: ConditionSet::of(&[Condition::Heavy]),
        ..Default::default()
    });
    battle.step(input([0, 0], true, 0)).unwrap();
    battle.step(input([-70, 0], true, -1)).unwrap();
    assert_eq!(battle.activity(ActorId(0)), Activity::Guarding);
    for _ in 0..6 {
        battle.step(input([0, 70], true, 0)).unwrap();
    }
    assert_eq!(battle.activity(ActorId(0)), Activity::Guarding);
    assert_eq!(
        battle.runtime[0].control.as_ref().unwrap().jump_charge,
        JumpCharge(0)
    );
}

#[test]
fn changing_control_mode_preserves_active_jump_movement() -> Result<()> {
    let setup = || -> Result<Battle> {
        let mut prepared = prepared();
        let actors = &mut prepared.resources.actor_setup;
        actors[0].companion = Some(crate::CompanionDefinition {
            character: Some(crate::Character::Lloyd),
            target_strategies: crate::TargetPolicy::PARTY,
            positioning: crate::tests::companion_positioning(),
            normal_selection: crate::tests::companion_normal_selection(),
            initial_policy: [0; 3],
            defaults: [1, 5, 2],
            limits: [crate::PolicyLimits::default(); 8],
        });
        prepared.finish()
    };
    let mut changed = setup()?;
    let mut reference = setup()?;
    for _ in 0..7 {
        changed.step(input([0, 70], true, 0))?;
        reference.step(input([0, 70], true, 0))?;
    }
    assert_eq!(changed.activity(ActorId(0)), Activity::Jumping);
    changed.set_control_mode(ActorId(0), Control::Auto)?;
    let mut landed = false;
    for _ in 0..80 {
        changed.step(BattleInput::default())?;
        reference.step(BattleInput::default())?;
        assert_eq!(
            changed.actors[0].position[1],
            reference.actors[0].position[1]
        );
        assert_eq!(
            changed.actors[0].movement.vertical,
            reference.actors[0].movement.vertical
        );
        if changed.activity(ActorId(0)) == Activity::Idle {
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
        for _ in 0..JUMP_CHARGE_UPDATES {
            battle.step(input([0, 70], true, 0)).unwrap();
        }
        assert_eq!(battle.activity(ActorId(0)), Activity::Jumping);
        step_until(&mut battle, Activity::Recovering, 100);
        let position = battle.actors[0].position;
        for _ in 0..20 {
            pause(&mut battle);
            assert_eq!(battle.actors[0].position, position);
            assert_eq!(battle.activity(ActorId(0)), Activity::Recovering);
        }
        let owner = ActorId(0);
        let mut select = ControlInput::neutral(owner);
        select.target.held = true;
        for _ in 0..10 {
            battle.step(BattleInput::from(select)).unwrap();
        }
        assert_eq!(battle.snapshot().target_selector, Some(owner));
        battle.step(BattleInput::default()).unwrap();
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
