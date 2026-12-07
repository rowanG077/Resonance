use super::*;
use crate::{
    ActionId,
    Activity::{Defeated, Escaping, Guarding, Idle, Taunting},
    BattleInput, ControlInput, Cue, HitResult, HitRule, Side,
    tests::{assert_cue, count_cues},
};
use crate::{
    tests::scenario::Step::{Tick, Wait},
    tests::scenario::commands,
};

const PLAYER: ActorId = ActorId(0);

#[path = "cancel_tests.rs"]
mod cancel_tests;
#[path = "guard_tests.rs"]
mod guard_tests;

fn prepared(gauge: i16, unlocked: bool) -> PreparedBattle {
    let mut prepared = crate::mobility::tests::prepared();
    prepared.resources.unison_available = unlocked;
    prepared.actors[0].equipment.taunt_enabled = true;
    prepared.resources.unison_gauge = gauge;
    prepared
}

fn battle(gauge: i16, unlocked: bool) -> Battle {
    prepared(gauge, unlocked).finish().unwrap()
}

fn taunt(pressed: bool) -> BattleInput {
    let mut button = ControlInput::neutral(PLAYER);
    button.taunt.held = true;
    button.taunt.pressed = pressed;
    button.into()
}

#[track_caller]
fn contact(battle: &mut Battle, rule: HitRule) -> HitResult {
    battle.actors[0].body.collider = Some(crate::Collider::sphere(2.));
    let hit = crate::mobility::tests::incoming_hit(battle, ActionId(1), rule);
    assert!(!battle.is_diagnostic());
    hit
}

commands! {
    taunt_completes_once_without_waiting_for_artwork(b[PLAYER] = battle(0, true)) {
        { b.set_diagnostics(Default::default()); }
        taunt(false) => [b.activity(PLAYER) => Idle];
        taunt(true) -> frame => [
            count_cues!(frame.cues, Cue::Taunted { .. }) => 1,
            b.activity(PLAYER) => Taunting,
        ];
        {
            for _ in 1..TAUNT_DURATION_TICKS - 1 {
                assert_cue!(not b.step(taunt(false))?.cues, Cue::Taunted { .. });
            }
        } => [b.unison_gauge() => 0];
        taunt(false) => [b.activity(PLAYER) => Idle, b.unison_gauge() => TAUNT_GAUGE_GAIN];
        taunt(false) => [
            b.unison_gauge() => TAUNT_GAUGE_GAIN, b.saved_unison_gauge() => 3, !b.is_diagnostic(),
        ];
    }

    taunt_respects_gauge_cap_unlock_and_interruption(b[PLAYER] = battle(3190, true)) {
        taunt(true), Wait(TAUNT_DURATION_TICKS - 1) -> frame => [
            b.unison_gauge() => 3200, count_cues!(frame.cues, Cue::UnisonReady) => 1,
        ];
        taunt(true) => [b.activity(PLAYER) => Idle];
        {
            let mut locked = battle(100, false);
            locked.step(taunt(true))?;
            locked.play(Wait(TAUNT_DURATION_TICKS))?;
        } => [locked.unison_gauge() => 100];
        { b.add_unison_gauge(i16::MIN, &mut vec![]); } => [b.unison_gauge() => 0];
    }

    taunt_healing_requires_completion(b[PLAYER] = battle(0, true); cancelled in [false, true]) {
        {
            let owner = &mut b.actors[PLAYER];
            owner.equipment.taunt_cancel = true;
            owner.equipment.control_ex.taunt_hp = true;
            owner.equipment.max_hp = 100;
            owner.hp = 10;
        }
        taunt(true) => [b.activity(PLAYER) => Taunting];
        { if cancelled { b.step(cancel_tests::guard())?; } }
        Wait(TAUNT_DURATION_TICKS) [p] => [p.hp => if cancelled { 10 } else { 18 }];
    }
}

fn startup(saved: u8, unlocked: bool, initial_full: bool) -> Battle {
    let prepared = crate::tests::prepare_actors([Side::Party, Side::Enemy], 0x13572468)
        .with_unison_gauge(saved, unlocked, initial_full)
        .unwrap();
    prepared.finish().unwrap()
}

#[test]
fn unison_startup_restores_gauge_and_applies_override_once() {
    for (saved, gauge) in [(0, 0), (199, 3184), (200, 3200)] {
        for (initial_full, expected) in [(false, (gauge, saved)), (true, (3200, 200))] {
            for unlocked in [false, true] {
                let mut battle = startup(saved, unlocked, initial_full);
                let initial = battle.snapshot();
                resonance_content::observe!(format_args!("stored {saved}, full {initial_full}");
                    (initial.unison_gauge, battle.saved_unison_gauge()) => expected;
                    initial.unison_available => unlocked;
                    initial.cues.is_empty();
                );
                let frame = battle.idle().unwrap();
                assert_eq!(frame.unison_gauge, expected.0);
                assert_cue!(not frame.cues, Cue::UnisonReady);
            }
        }
    }
    let mut battle = startup(0, true, true);
    battle.unison_gauge = 160;
    assert_eq!(battle.idle().unwrap().unison_gauge, 160);
    let saved = battle.saved_unison_gauge();
    assert_eq!(saved, 10);
    assert_eq!(startup(saved, true, true).unison_gauge(), 3200);
    assert_eq!(startup(saved, true, false).unison_gauge(), 160);
}
