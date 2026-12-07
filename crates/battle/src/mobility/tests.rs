use super::*;
use crate::conditions::{Condition, ConditionSet};
use crate::tests::scenario::{
    Step::{Hold, Pause, Tick, Wait},
    formation,
};
use crate::{ActionDefinition, BattleInput, ButtonInput, PreparedBattle, Side, tests::actor};
use crate::{
    ActionKey,
    Control::{Auto, Manual, SemiAuto},
    tests::{assert_close, assert_cue},
};
use crate::{
    Activity,
    Activity::{Action, Approaching, Guarding, Idle, Jumping, Recovering},
    NormalAttack::{AerialSlash, AerialThrust},
    tests::scenario::commands,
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
    owner.move_and_face([1., 0., 0.]);
    owner.movement.target_direction = owner.movement.direction;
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

#[track_caller]
pub(crate) fn incoming_hit(
    battle: &mut Battle,
    action: crate::ActionId,
    rule: crate::HitRule,
) -> crate::HitResult {
    battle.actors[1].position = battle.actors[0].position;
    let cues = battle
        .resolve_test_melee(ActorId(1), action, rule, 20.)
        .unwrap();
    crate::tests::cue_values!(cues, Cue::Hit { actor: PLAYER, result, .. } => *result)
        .next()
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

fn airborne_attack(stick: [i8; 2]) -> BattleInput {
    let mut attack = input(stick, false, 0);
    attack.controllers[0].attack.pressed = true;
    attack
}

#[test]
fn jump_and_landing_recover_without_artwork() -> Result<()> {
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
    assert_eq!(battle.until_activity(PLAYER, Activity::Idle, 100)?, 19);
    assert_eq!(battle.actors[0].position[1], 0.);
    assert!(!battle.is_diagnostic());
    Ok(())
}

fn descending() -> Result<Battle> {
    let mut b = battle();
    b.actors[PLAYER].control = Manual;
    b.actors[PLAYER].equipment.control_ex.double_jump = true;
    b.play(Hold(input([0, 80], false, 0), 8))?;
    b.play(Wait(39))?;
    assert_eq!(b.actors[PLAYER].position[1], 20.5);
    Ok(b)
}

commands! {
    double_jump_at_floor_contact_keeps_the_lift_and_landing_recovery(
        b[PLAYER] = descending()?;
        // Entry, floor contact (lift during recovery), and a rejected late input.
        (delay, activity, height) in [
            (0, Jumping, 41.), (1, Recovering, JUMP_SPEED), (2, Recovering, 0.),
        ]
    ) {
        {
            if delay >= 1 {
                b.idle()?;
                assert_eq!(b.actors[PLAYER].position[1], 0.);
            }
            if delay == 2 { b.idle()?; }
            let tap = ControlInput {
                vertical_pressed: 1, stick: [0, 80], ..ControlInput::neutral(PLAYER)
            };
        }
        tap [p] => [
            b.activity(PLAYER) => activity, p.position[1] => height,
            delay != 2 || !p.control_ex_state.double_jump_used,
        ];
        { if delay != 1 { continue; } } [p] => [p.movement.vertical => JUMP_SPEED - 1.];
        Wait(41) [p] => [
            p.position[1] => 0., p.control_ex_state.double_jump_used,
            matches!(b.runtime[PLAYER].task().mobility(),
                Some(Mobility::Landing(_) | Mobility::LandBreakfall(_))),
        ];
        Tick -> recovering => [
            recovering.actors[PLAYER].activity => Recovering,
            !recovering.actors[PLAYER].control_ex_state.double_jump_used,
        ];
        Tick -> done => [done.actors[PLAYER].activity => Idle];
    }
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

commands! {
    aerial_normals_preserve_jump_momentum_until_landing(
        b[PLAYER] = battle();
        (mode, stick, normal) in [Manual, SemiAuto].into_iter().flat_map(|mode| [
            (mode, [0, 0], AerialSlash), (mode, [0, -70], AerialThrust),
        ])
    ) {
        { b.actors[PLAYER].control = mode; }
        Hold(input([0, 70], mode == SemiAuto, 0), 7) => [b.activity(PLAYER) => Jumping];
        {
            let direction = [0.6, 0., 0.8];
            let owner = &mut b.actors[PLAYER];
            owner.position[1] = 100.;
            owner.movement.direction = direction;
            owner.facing_direction = direction;
            owner.movement.forward = 7.;
            owner.movement.vertical = 4.;
        }
        airborne_attack(stick) [p] => [
            p.movement.forward => 7., p.position => [direction[0] * 7., 104., direction[2] * 7.],
        ];
        // Selection flies, then holds a visit before integration resumes at admission.
        { let selected = p.position; }
        Tick [p] => [p.position => selected];
        Tick [p] => [
            b.activity(PLAYER) => Action, p.movement.airborne_action,
            p.position => [selected[0] * 2., 107., selected[2] * 2.],
            b.actor_sequence(PLAYER).unwrap().1.definition.normal => Some(normal),
        ];
        {
            let mut visits = 0;
            while b.actors[PLAYER].airborne() {
                let owner = &b.actors[PLAYER];
                assert_eq!(owner.movement.forward, 7.);
                assert_eq!(owner.movement.direction, direction);
                let before = owner.position;
                b.idle()?;
                let next = b.actors[PLAYER].position;
                assert!((next[0] - before[0] - 4.2).abs() < 0.001);
                assert!((next[2] - before[2] - 5.6).abs() < 0.001);
                visits += 1;
                assert!(visits < 60, "aerial normal never landed");
            }
        } => [visits > 10];
        { b.until_activity(PLAYER, Idle, 40)?; } [p] => [p.movement.forward => 0.];
    }

    last_airborne_normal_shows_one_attack_update_before_landing(b[PLAYER] = battle()) {
        {
            b.set_task(0, ActorTask::Mobility(Mobility::Jump));
            b.actors[PLAYER].position[1] = JUMP_SPEED;
            b.actors[PLAYER].movement.vertical = -JUMP_SPEED;
        }
        airborne_attack([0; 2]) -> f => [
            f.actors[PLAYER].activity => Approaching, f.actors[PLAYER].position[1] => 0.,
        ];
        Tick -> f => [f.actors[PLAYER].activity => Action];
        Tick -> f => [f.actors[PLAYER].activity => Recovering];
    }

    heavy_condition_blocks_jump_and_backstep(b[PLAYER] = battle()) {
        {
            heavy(b);
        } input([0, 0], true, 0),
        input([-70, 0], true, -1) => [b.activity(PLAYER) => Guarding];
        Hold(input([0, 70], true, 0), 6) => [
            b.activity(PLAYER) => Guarding,
            b.controller(PLAYER).unwrap().jump_charge => JumpCharge(0),
        ];
    }
}

#[test]
fn changing_control_mode_preserves_active_jump_movement() -> Result<()> {
    let mut setup = prepared();
    setup.resources.actor_setup[PLAYER].companion = Some(crate::tests::companion_profile(
        [1, 5, 2],
        [crate::PolicyLimits::default(); 8],
    ));
    let mut reference = setup.finish()?;
    reference.play(Hold(input([0, 70], true, 0), 7))?;
    let mut changed = reference.clone();
    assert_eq!(changed.activity(PLAYER), Jumping);
    changed.set_control_mode(PLAYER, Auto)?;
    let vertical = |b: &Battle| {
        let p = &b.actors[PLAYER];
        (p.position[1], p.movement.vertical)
    };
    for _ in 0..80 {
        changed.idle()?;
        reference.idle()?;
        assert_eq!(vertical(&changed), vertical(&reference));
        if changed.activity(PLAYER) == Idle {
            return Ok(());
        }
    }
    anyhow::bail!("mode switch prevented landing")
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
        battle
            .until_activity(PLAYER, Activity::Recovering, 100)
            .unwrap();
        let position = battle.actors[0].position;
        for _ in 0..20 {
            battle.play(Pause).unwrap();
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
        let remaining = battle.until_activity(PLAYER, Activity::Idle, 99).unwrap();
        battle.step(airborne_attack([0; 2])).unwrap();
        assert_eq!(battle.activity(owner), Activity::Approaching);
        assert!(battle.actors[0].position[0] < position[0]);
        remaining
    };
    assert!(recover(true) < recover(false));
}
