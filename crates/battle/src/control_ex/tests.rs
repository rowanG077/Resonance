use super::*;
use crate::tests::scenario::Step::{Pause, Tick};
use crate::{
    Activity, ButtonInput, Control, ControlInput, ProtectionMode, tests::scenario::commands,
};
use resonance_content::scenarios;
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
    battle.actors[0].equipment.control_ex.charge = true;
    battle.sample_cast_inputs(&[attack(true, false)]);
    let mut cues = vec![];
    use ChargeLevel::{None, Normal};
    for (ticks, expected) in [(89, (None, 0)), (1, (Normal, 1)), (200, (Normal, 1))] {
        for _ in 0..ticks {
            battle.advance_attack_charge(OWNER, &mut cues);
        }
        let state = &battle.actors[0].control_ex_state;
        assert_eq!((state.charge, cues.len()), expected, "+{ticks} visits");
        if ticks == 1 {
            assert_eq!(state.charge_remaining, 300);
            assert!(matches!(cues.as_slice(), [Cue::Charged { .. }]));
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
    battle.sample_cast_inputs(&[attack(false, true)]);
    battle.advance_attack_charge(OWNER, &mut cues);
    assert_eq!(battle.actors[0].control_ex_state.charge_hold, 0);
}

scenarios! {
    lucky_charge_clears_hold_and_reports_the_result(b = battle()) {
        {
            b.actors[0].equipment.control_ex.charge = true;
            b.actors[0].equipment.control_ex.lucky_charge = true;
            b.actors[0].control_ex_state.charge_hold = 89;
            b.sample_cast_inputs(&[attack(true, false)]);
            let mut cues = vec![];
            b.advance_attack_charge(OWNER, &mut cues);
            let state = &b.actors[0].control_ex_state;
        } => [
            state.charge_hold => 0,
            matches!(state.charge, ChargeLevel::None | ChargeLevel::Strong),
            state.charge_remaining => if state.charge.charged() { 300 } else { 0 },
            matches!(cues.first(), Some(Cue::Charged { level,.. }) if *level == state.charge),
        ];
    }
}

commands! {
    timed_guard_advances_under_hitstop_but_menu_holds_and_ordinary_recovery_clears_low_flags(
        b[OWNER] = battle()
    ) {
        {
            b.actors[OWNER].control = Control::Manual;
            b.actors[OWNER].equipment.control_ex.timed_guard = true;
            b.enter_player_guard(0);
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
            b.actors[OWNER].equipment.control_ex.counter = true;
            b.actors[OWNER].guard.recovery = remaining;
            let mut cues = vec![];
            b.activate_counter(OWNER, &mut cues);
        } [a] => [a.control_ex_state.counter_active => active];
        {
            if !active { assert!(cues.is_empty()); continue; }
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
            a.equipment.control_ex.aerial_guard = true;
            a.equipment.control_ex.double_jump = true;
            a.position[1] = 50.;
            a.movement.vertical = -2.;
            b.set_task(0, crate::state::ActorTask::Mobility(crate::mobility::Mobility::Jump));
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
            a.equipment.control_ex.taunt_vitals = true;
            a.equipment.control_ex.taunt_hp = true;
            a.equipment.recovery.lucky = true;
            a.equipment.max_hp = 1000;
            a.hp = 950;
            a.equipment.max_tp = 50;
            a.tp = 49;
            let mut cues = vec![];
            b.complete_taunt_recovery(OWNER, &mut cues);
            // 1% truncates to zero, then clamps to one.
            for (kind, nominal, applied) in [(Hp, 20, 20), (Tp, 1, 1), (Hp, 80, 30)] {
                assert!(cues.contains(&Cue::Recovered {
                    floating: false, actor: OWNER, kind, nominal, applied,
                }));
            }
        } [a] => [a.hp => 1000, a.tp => 50];
    }

    equipment_rebuild_changes_traits_and_preserves_every_retained_control_operand(
        b[OWNER] = battle()
    ) {
        {
            let state = ControlExState {
                charge: ChargeLevel::Strong, charge_remaining: 111, charge_hold: 7,
                guard_hold: 179, guard_ready: false, counter_active: true, double_jump_used: true,
            };
            b.actors[OWNER].control_ex_state = state;
            let mut replacement = b.actors[OWNER].clone();
            replacement.equipment.control_ex.charge = true;
            replacement.equipment.control_ex.rebound = true;
            replacement.control_ex_state = Default::default();
            crate::tests::equip(b, OWNER, replacement)?;
        } [a] => [
            a.control_ex_state => state,
            a.equipment.control_ex.charge, a.equipment.control_ex.rebound,
        ];
    }
}
