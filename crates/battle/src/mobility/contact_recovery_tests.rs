use super::*;
use crate::Activity::{Hurt, KnockedDown};
use crate::{ActionId, Cue, Ex, HitRule, RecoilKind, RecoilRule};

fn recovery_actor(owner: &mut crate::Actor, mode: Control) {
    owner.control = mode;
    owner.set_test_hp(500, 500);
    owner.guard.auto_disabled = true;
    owner.reaction.stagger.duration = 40;
    owner.body.collider = Some(crate::Collider::sphere(2.));
}

fn recovery_battle(mode: Control) -> Battle {
    let mut prepared = prepared();
    let action = prepared.resources.actions.insert(crate::tests::action(90));
    let setup = &mut prepared.resources.actor_setup[0];
    setup.contact_recovery = true;
    setup.techniques = vec![crate::tests::arte(
        action,
        1,
        [0., 1200.],
        Default::default(),
    )];
    recovery_actor(&mut prepared.actors[0], mode);
    prepared.finish().unwrap()
}

fn guard(pressed: bool) -> BattleInput {
    let mut value = input([0, 0], true, 0);
    value.controllers[0].guard.pressed = pressed;
    value
}

fn hit(battle: &mut Battle, delay: u8) {
    hit_recoil(battle, delay, false);
}

fn hit_recoil(b: &mut Battle, delay: u8, launch: bool) {
    let impulse = [16., if launch { 6. } else { 0. }];
    let rule = HitRule {
        arte: true,
        hitstun: 45,
        stagger: 1,
        knock_down: !launch,
        launch,
        recoil_delay: delay,
        recoil: RecoilRule {
            impulse,
            ..Default::default()
        },
        ..crate::tests::fixed_hit(9)
    };
    incoming_hit(b, ActionId(99), rule);
    let kind = if launch {
        RecoilKind::Launched
    } else {
        RecoilKind::Down
    };
    assert_eq!(b.activity(PLAYER), Hurt);
    assert_eq!(b.actors[PLAYER].reaction.recoil.kind, kind);
}

commands! {
    breakfall_after_free_run_restores_aerial_guard(b[PLAYER] = recovery_battle(SemiAuto)) {
        {
            b.actors[PLAYER].equip_ex([Ex::AerialGuard]);
            b.actors[PLAYER].guard.auto_chance = 100;
            b.play(crate::tests::free_run(PLAYER, [0, 70]))?;
            hit(b, 0);
        }
        guard(true), Tick [p] => [b.activity(PLAYER) => Jumping, p.airborne()];
        {
            let mut follow_up = crate::tests::fixed_hit(9);
            follow_up.unbreakable_guard = true;
        } => [incoming_hit(b, ActionId(100), follow_up).blocked()];
    }

    fresh_guard_breakfall_preserves_impulse_pause_and_landing_recovery(
        b[PLAYER] = recovery_battle(Manual)
    ) {
        {
            b.set_diagnostics(Default::default());
            hit(b, 0);
            b.actors[PLAYER].guard.pressure = 7;
            b.actors[PLAYER].movement.gravity = -0.75;
        }
        guard(true) [p] -> frame => [
            b.activity(PLAYER) => Jumping,
            b.runtime[PLAYER].task().mobility() => Some(Mobility::Breakfall),
            p.movement.vertical > 0. && p.movement.vertical <= 16.5,
            p.guard.pressure => 0, p.reaction.combo_hits => 0,
            frame.cues.contains(&Cue::Breakfall { actor: PLAYER }),
        ];
        { let position = p.position; }
        Pause [p] => [p.position => position];
        {
            let mut fall = false;
            let mut landing = false;
            b.idle_until(130, |b, _| {
                assert!(!b.is_diagnostic());
                fall |= b.actors[PLAYER].movement.vertical < 0.;
                landing |= matches!(b.runtime[PLAYER].task().mobility(),
                    Some(Mobility::LandBreakfall(_)));
                b.activity(PLAYER) == Idle
            })?;
        } [p] => [fall, landing, !p.movement.airborne_action];
    }

    guard_breakfall_requires_a_fresh_press_after_the_hurt_delay(
        b[PLAYER] = recovery_battle(mode); mode in [Manual, SemiAuto]
    ) {
        {
            hit(b, 2);
            b.actors[PLAYER].hit_stop = 2;
        }
        guard(true) => [b.activity(PLAYER) => Hurt];
        {
            b.drive_until(10, |_, _| guard(false), |b, _| {
                assert_ne!(b.activity(PLAYER), Jumping, "held Guard replayed the hit-stop edge");
                b.activity(PLAYER) == KnockedDown
            })?;
        } => [b.activity(PLAYER) => KnockedDown];
        guard(true) => [b.activity(PLAYER) => Jumping];
    }

    queued_technique_survives_breakfall_landing(b[PLAYER] = recovery_battle(Manual)) {
        {
            hit(b, 0);
            b.step(guard(true))?;
            b.until_activity(PLAYER, Recovering, 100)?;
            let order = ActionKey(7);
        } => [b.queue_technique(PLAYER, order)?, b.pending_technique(PLAYER) => Some(order)];
        { b.until_activity(PLAYER, Idle, 20)?; } => [b.pending_technique(PLAYER) => Some(order)];
    }

    enemy_breakfall_lands_and_recovers_without_a_model(b[PLAYER] = enemy_recovery_battle()) {
        {
            b.set_diagnostics(Default::default());
            hit_recoil(b, 0, true);
            let hp = b.actors[PLAYER].hp;
            b.actors[PLAYER].reaction.contact_recovery_command = true;
        } => [b.begin_contact_recovery(PLAYER, true), b.activity(PLAYER) => Jumping];
        {
            let mut rose = false;
            let mut landed = false;
            b.idle_until(120, |b, _| {
                assert_eq!(b.actors[PLAYER].hp, hp);
                rose |= b.actors[PLAYER].position[1] > 0.;
                landed |= b.activity(PLAYER) == Recovering;
                b.activity(PLAYER) == Idle
            })?;
        } [p] => [
            rose, landed, p.position[1] => 0., !b.is_diagnostic(), !b.diagnostics.has_errors(),
        ];
    }
}

#[test]
fn roll_reduces_landing_damage() {
    let [ordinary, rolled] = [false, true].map(|roll| {
        let mut b = recovery_battle(Manual);
        b.actors[PLAYER].equipment.ex.set(Ex::Roll, roll);
        hit_recoil(&mut b, 0, true);
        let hp = b.actors[PLAYER].hp;
        b.until_activity(PLAYER, Idle, 150).unwrap();
        hp - b.actors[PLAYER].hp
    });
    assert!(ordinary > 0);
    assert!(rolled < ordinary);
}

#[path = "launch_tests.rs"]
mod launch_tests;
fn enemy_recovery_battle() -> Battle {
    let mut enemy = actor(Side::Enemy);
    recovery_actor(&mut enemy, Control::Enemy);
    enemy.move_and_face([1., 0., 0.]);
    let attacker = actor(Side::Party).at([1000., 0., 0.]);
    let mut prepared = crate::tests::prepare_actors(vec![enemy, attacker], 1);
    prepared.resources.actor_setup[0].contact_recovery = true;
    prepared.finish().unwrap()
}

#[test]
fn automatic_breakfall_tries_once_on_descent_and_retains_the_decision() {
    use crate::knockdown::sample_contact_recovery;

    for (control, roll, expected) in [
        (Auto, 49, true),
        (Auto, 50, false),
        (Control::Enemy, 49, true),
        (Control::Enemy, 50, false),
    ] {
        let mut owner = actor(Side::Enemy).controlled(control);
        owner.set_test_hp(50, 100);
        owner.reaction.recoil.kind = RecoilKind::Launched;
        owner.position = [1000., 100., 0.];
        owner.movement.vertical = 1.;
        sample_contact_recovery(&mut owner, Activity::Hurt, true, false, || {
            panic!("still rising")
        });
        assert!(!owner.reaction.contact_recovery_command);
        owner.movement.vertical = 0.;
        sample_contact_recovery(&mut owner, Activity::Hurt, true, false, || roll);
        assert_eq!(owner.reaction.contact_recovery_command, expected);
        sample_contact_recovery(&mut owner, Activity::Hurt, true, false, || {
            panic!("already tried")
        });
        assert_eq!(owner.reaction.contact_recovery_command, expected);

        crate::reaction::enter_hurt(&mut owner);
        assert!(!owner.reaction.contact_recovery_command);
        sample_contact_recovery(&mut owner, Activity::Hurt, true, false, || 0);
        assert!(owner.reaction.contact_recovery_command);
    }
}
