use super::*;
use crate::tests::prelude::*;
use crate::{ButtonInput, ControlInput, ProtectionMode, tests::scenario::commands};
const OWNER: ActorId = ActorId(0);

fn battle() -> Battle {
    crate::mobility::tests::battle()
}
fn attack(held: bool, pressed: bool) -> ControlInput {
    ControlInput {
        attack: ButtonInput {
            held,
            pressed,
            ..Default::default()
        },
        ..ControlInput::neutral(OWNER)
    }
}

#[test]
fn charge_uses_held_input_once_and_preserves_charge_through_recovery() {
    let mut battle = battle();
    battle.actors[0].equip_ex([Ex::Charge]);
    battle.sample_controls(&[attack(true, false)]);
    use ChargeLevel::{None, Normal};
    for (ticks, expected) in [(89, (None, 0)), (1, (Normal, 1)), (200, (Normal, 1))] {
        for _ in 0..ticks {
            battle.advance_attack_charge(OWNER);
        }
        let state = &battle.actors[0].control_ex_state;
        assert_eq!(
            (state.charge, battle.cues.len()),
            expected,
            "+{ticks} visits"
        );
        if ticks == 1 {
            assert_eq!(state.charge_remaining, 300);
            assert!(matches!(battle.cues.as_slice(), [Cue::Charged { .. }]));
        }
    }
    battle.enter_idle(OWNER);
    let state = &mut battle.actors[0].control_ex_state;
    assert_eq!((state.charge, state.charge_remaining), (Normal, 300));
    for (ticks, charged) in [(299, true), (1, false)] {
        for _ in 0..ticks {
            state.advance_charge();
        }
        assert_eq!(state.charge.charged(), charged);
    }
    battle.sample_controls(&[attack(false, true)]);
    battle.advance_attack_charge(OWNER);
    assert_eq!(battle.actors[0].control_ex_state.charge_hold, 0);
}

scenarios! {
    lucky_charge_clears_hold_and_reports_the_result(b = battle()) {
        {
            b.actors[0].equip_ex([Ex::Charge, Ex::LuckyCharge]);
            b.actors[0].control_ex_state.charge_hold = 89;
            b.sample_controls(&[attack(true, false)]);
            b.advance_attack_charge(OWNER);
            let state = &b.actors[0].control_ex_state;
        } => [
            state.charge_hold => 0,
            matches!(state.charge, ChargeLevel::None | ChargeLevel::Strong),
            state.charge_remaining => if state.charge.charged() { 300 } else { 0 },
            matches!(b.cues.first(), Some(Cue::Charged { level,.. }) if *level == state.charge),
        ];
    }
}

commands! {
    timed_guard_advances_under_hitstop_but_menu_holds_and_ordinary_recovery_clears_low_flags(
        b[OWNER] = battle()
    ) {
        {
            b.actors[OWNER].control = Control::Manual;
            b.actors[OWNER].equip_ex([Ex::TimedGuard]);
            b.enter_player_guard(crate::ActorId(0));
            b.actors[OWNER].control_ex_state.guard_hold = 179;
            b.actors[OWNER].hit_stop = 4;
            b.trace([(Pause, (false, 179, 0)), (Tick, (true, 180, 1))], |b, f| {
                let s = &b.actors[OWNER].control_ex_state;
                let cues = f.count_cues(|cue| matches!(cue, Cue::GuardReady { .. }));
                (s.guard_ready, s.guard_hold, cues)
            })?;
            let state = &mut b.actors[OWNER].control_ex_state;
            state.counter_active = true;
            state.double_jump_used = true;
            b.enter_idle(OWNER);
            let state = &b.actors[OWNER].control_ex_state;
        } => [!state.guard_ready, !state.counter_active, !state.double_jump_used];
    }

    counter_requires_recent_guard_contact_and_holds_other_actors(
        b[OWNER] = battle(); (remaining, active) in [(0, false), (20, false), (30, true)]
    ) {
        {
            b.actors[OWNER].equip_ex([Ex::Counter]);
            b.actors[OWNER].guard.recovery = remaining;
            b.activate_counter(OWNER);
        } [a] => [a.control_ex_state.counter_active => active];
        {
            if !active { assert!(b.cues.is_empty()); continue; }
            let p = &a.reaction.protection;
        } => [
            p.mode => ProtectionMode::Escape, p.remaining => 15,
            b.timed_hold.unwrap().remaining => 10, b.is_paused(),
        ];
    }

    airborne_guard_combines_commands_and_double_jump_precedes_falling_attempt(b[OWNER] = battle()) {
        {
            let a = &mut b.actors[OWNER];
            a.control = Control::Manual;
            a.equip_ex([Ex::AerialGuard, Ex::DoubleJump]);
            a.set_vertical_motion(50., -2.);
            b.set_task(crate::ActorId(0), crate::state::ActorTask::Mobility(crate::mobility::Mobility::Jump));
            let mut input = attack(true, true);
            input.vertical_pressed = 1;
            input.stick = [0, 60];
            input.guard.held = true;
        } input [a] => [
            b.activity(OWNER) => Activity::Jumping, a.movement.vertical > 0.,
            a.control_ex_state.double_jump_used,
        ];
        { b.actors[OWNER].movement.vertical = -2.; } input [a] => [a.movement.vertical < 0.];
    }

    taunt_recovery_stacks_traits_caps_vitals_and_does_not_roll_lucky_healing(b[OWNER] = battle()) {
        {
            use crate::RecoveryKind::{Hp, Tp};
            let a = &mut b.actors[OWNER];
            a.equip_ex([Ex::TauntVitals, Ex::TauntHp, Ex::LuckyRecovery]);
            a.set_test_vitals((950, 1000), (49, 50));
            b.complete_taunt_recovery(OWNER);
            // 1% truncates to zero, then clamps to one.
            for (kind, nominal, applied) in [(Hp, 20, 20), (Tp, 1, 1), (Hp, 80, 30)] {
                assert!(b.cues.contains(&Cue::Recovered {
                    floating: false, actor: OWNER, kind, nominal, applied,
                }));
            }
        } [a] => [a.hp => 1000, a.tp => 50];
    }
}
