use super::*;
use crate::tests::scenario::Step::Pause;
use crate::{ActorAvailability, Control, Cue, ProtectionMode, Sound, tests::actor};
use resonance_content::observe;
use resonance_content::scenarios;
#[path = "ex71_tests.rs"]
mod ex71_tests;

fn line(index: u16) -> Option<Sound> {
    Some(Sound::Cue(index))
}

fn definition(count: usize, difference: i8) -> EscapeDefinition {
    EscapeDefinition {
        allowed: true,
        level_difference: difference,
        magic_mist: false,
        actors: (0..count)
            .map(|index| EscapeActorDefinition {
                actor: ActorId(index as u8),
                request: line(51),
                cancel: line(53),
                success: line(52),
            })
            .collect(),
    }
}

// Isolated gauge/recognition arithmetic does not require pose resources. The
// movement tests cover complete preparation with model and control bindings.
fn battle(party: usize, difference: i8) -> Battle {
    let mut actors = vec![actor(Side::Party); party];
    actors.push(actor(Side::Enemy));
    let mut battle = crate::tests::prepare_actors(actors, 17).finish().unwrap();
    battle.prepared.escape = Some(definition(party, difference));
    battle
}

scenarios! {
    success_requires_a_full_gauge_and_a_gameplay_update(
        b = battle(1, 0);
        (before, after, expected) in [
            (1023, 1021, None),
            (1024, 1024, Some(BattleResult::Escaped)),
        ]
    ) {
        { b.escape.gauge = before; } => [
            b.recognize_result() => None, b.escape.gauge => before,
            b.recognize_update() => expected, b.escape.gauge => after,
            b.recognize_update() => expected, b.escape.gauge => after,
        ];
    }
}

scenarios! {
    cancellation_retains_progress_until_it_drains(b = battle(1, 0)) {
        {
            b.toggle_escape(ActorId(0)).unwrap();
            b.escape.gauge = 2;
        } => [
            !b.toggle_escape(ActorId(0)).unwrap(), b.escape.gauge => 2,
            b.ledger.escape_cancellations => 1,
        ];
        { b.recognize_update(); } => [b.escape.gauge => 0];
        {
            for _ in 0..5 {
                b.toggle_escape(ActorId(0)).unwrap();
                b.toggle_escape(ActorId(0)).unwrap();
            }
        } => [b.ledger.escape_cancellations => 6];
    }
}

#[test]
fn whole_update_runs_late_gain_and_next_prefix_success_with_menu_holds() {
    let mut battle = battle(1, 0);
    battle.toggle_escape(ActorId(0)).unwrap();
    for update in 0..205 {
        // The game lifecycle recognizes before dispatching its World native;
        // Battle::step repeats that prefix in the same simulation update.
        assert_eq!(battle.recognize_update(), None);
        let frame = battle.idle().unwrap();
        observe!(
            frame.recognized_result => None,
            frame.escape.unwrap().gauge => (7 + 5 * update).min(MAX_ESCAPE_GAUGE),
        );
        if update == 100 {
            let held = battle.play(Pause).unwrap();
            assert_eq!(held.escape, frame.escape);
            let held = battle.play(Pause).unwrap();
            assert_eq!(held.escape, frame.escape);
        }
    }
    assert_eq!(battle.escape.gauge, 1024);
    assert_eq!(battle.recognize_update(), Some(BattleResult::Escaped));
    assert_eq!(battle.escape.gauge, 1024);
    assert_eq!(battle.ledger.ordinary_escape, Some(ActorId(0)));
}

#[test]
fn magic_mist_changes_only_the_current_battle() {
    let mut equipped = battle(1, 0);
    equipped.refresh_escape_magic_mist(true);
    equipped.toggle_escape(ActorId(0)).unwrap();
    equipped.advance_escape();
    observe!(equipped.escape.gauge => 11, !equipped.all_divide_active());
    let mut ordinary = battle(1, 0);
    ordinary.toggle_escape(ActorId(0)).unwrap();
    ordinary.advance_escape();
    assert_eq!(ordinary.escape.gauge, 7);
}

#[test]
fn progress_is_bounded_and_requires_escape_capability() {
    for (difference, expected) in [(-8, 3), (-4, 3), (0, 7), (8, 15)] {
        let mut battle = battle(1, difference);
        battle.toggle_escape(ActorId(0)).unwrap();
        battle.advance_escape();
        assert_eq!(battle.escape.gauge, expected);
    }
    let mut battle = battle(1, 8);
    battle.escape.requested = true;
    battle.escape.gauge = i16::MAX;
    battle.advance_escape();
    assert_eq!(battle.escape.gauge, MAX_ESCAPE_GAUGE);
    battle.prepared.escape.as_mut().unwrap().allowed = false;
    battle.advance_escape();
    assert_eq!(battle.escape.gauge, MAX_ESCAPE_GAUGE);
}

scenarios! {
    global_timed_hold_stops_both_escape_visits_but_local_stop_does_not(b = battle(1, 0)) {
        {
            b.toggle_escape(ActorId(0)).unwrap();
            b.escape.gauge = 100;

            b.timed_hold = Some(crate::overlimit::Hold {
                remaining: 3,
                actor: None,
            });
        } => [b.recognize_update() => None];
        { b.advance_escape(); } => [b.escape.gauge => 100];
        {
            b.timed_hold = None;
            b.actors[0].hit_stop = 3;
            b.recognize_update();
            b.advance_escape();
        } => [b.escape.gauge => 105];
    }
}

scenarios! {
    escape_toggle_requests_feedback_only_for_available_owners(b = battle(2, 0)) {
        { let random = b.random_state(); } =>
            [b.toggle_escape(ActorId(0)).unwrap(), !b.toggle_escape(ActorId(0)).unwrap()];
        {
            let frame = b.idle().unwrap();
            let sounds: Vec<_> = frame
                .cues
                .iter()
                .filter_map(|cue| match cue {
                    Cue::Voice {
                        actor: ActorId(0),
                        sound,
                        ..
                    } => Some(*sound),
                    _ => None,
                })
                .collect();
        } => [sounds => [Sound::Cue(51), Sound::Cue(53)]];
        { b.actors[0].availability = ActorAvailability::Petrified; } =>
            [b.toggle_escape(ActorId(0)).unwrap()];
        { let frame = b.idle().unwrap(); } => [
            !frame.cues.iter().any(|cue| matches!(cue, Cue::Voice { actor: ActorId(0),.. })),
            b.random_state() => random,
        ];
    }
}

scenarios! {
    ordinary_success_selects_non_auto_leader_even_unavailable(b = battle(3, 0)) {
        {
            b.actors[0].control = Control::Auto;
            b.actors[1].control = Control::SemiAuto;
            b.actors[1].availability = ActorAvailability::Petrified;
            b.actors[2].control = Control::Manual;
            for actor in &mut b.actors {
                actor.hit_stop = 7;
            }
            b.actors[0].reaction.protection.remaining = 220;
            b.escape.gauge = 1024;

            let random = b.random_state();
            b.recognize_update();
        } => [
            b.ledger.ordinary_escape => Some(ActorId(1)), b.pending_cues.is_empty(),
            b.actors.iter().map(|actor| actor.hit_stop).collect::<Vec<_>>() => [0, 7, 0, 0],
            b.actors[0].reaction.protection.remaining => 220,
            b.actors[0].reaction.protection.mode => ProtectionMode::Escape,
            b.actors[1].reaction.protection.mode => ProtectionMode::None,
            b.actors[2].reaction.protection.remaining => 180, b.random_state() => random,
            b.escape_frame() => Some(EscapeFrame { requested: false, gauge: 1024, }),
        ];
        { b.advance_escape(); } => [b.escape.gauge => 1024];
    }
}

#[test]
fn terminal_priority_prevents_ordinary_gauge_success_and_forced_metadata() {
    for (forced, party_dead, enemy_dead, expected) in [
        (true, true, true, BattleResult::Escaped),
        (false, true, true, BattleResult::Defeat),
        (false, false, true, BattleResult::Victory),
    ] {
        let mut battle = battle(1, 0);
        battle.escape.gauge = 1024;
        if party_dead {
            battle.actors[0].availability = ActorAvailability::Dead;
        }
        if enemy_dead {
            battle.actors[1].availability = ActorAvailability::Dead;
        }
        if forced {
            battle.recognize_escape(true).unwrap();
        }
        observe!(
            battle.recognize_update() => Some(expected),
            battle.escape.gauge => 1024,
            battle.ledger.ordinary_escape => None,
            battle.actors[0].reaction.protection.mode => ProtectionMode::None,
        );
    }
}

#[test]
fn prepared_escape_rejects_missing_bindings_without_mutating_runtime() {
    let prepared = || crate::tests::prepare_actors(vec![actor(Side::Party), actor(Side::Enemy)], 0);
    assert!(prepared().with_escape(definition(1, 0)).finish().is_err());
    assert!(prepared().with_escape(definition(0, 0)).finish().is_err());
    assert!(prepared().with_escape(definition(1, 9)).finish().is_err());
    let mut battle = battle(1, 0);
    battle.prepared.escape.as_mut().unwrap().allowed = false;
    assert!(battle.toggle_escape(ActorId(0)).is_err());
    assert!(!battle.escape.requested);
    assert_eq!(battle.ledger.escape_cancellations, 0);
    assert!(battle.toggle_escape(ActorId(1)).is_err());
}
