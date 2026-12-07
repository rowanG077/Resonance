use super::*;
use crate::{
    ActorAvailability::{Dead, Petrified},
    TechniqueTarget::{Ally, SelfTarget},
};

// The fixture owner is always slot zero, with the first learned shortcut on action seven.
fn contact_window() -> Result<Battle> {
    let mut battle = companion_battle(true);
    battle.play(Wait(15))?;
    battle.confirm_actor_contact(PLAYER);
    Ok(battle)
}

fn support(
    mut prepared: PreparedBattle,
    fallen: bool,
    target: crate::TechniqueTarget,
    revives: bool,
) -> Result<Battle> {
    prepared.actors[1].side = Side::Party;
    if fallen {
        prepared.actors[1].hp = 0;
        prepared.actors[1].availability = Dead;
    }
    prepared.targets = vec![SECOND, SECOND, PLAYER];
    let row = &mut prepared.resources.actor_setup[0].techniques[0];
    row.capabilities.target = target;
    row.capabilities.revives = revives;
    prepared.finish()
}

commands! {
    tech_live_mode_and_queue_edits_preserve_the_current_battle_prefix(
        b = shortcuts_battle(Manual)
    ) {
        {
            let mut expected = b.snapshot();
            let ledger = b.ledger().clone();
            b.set_control_mode(PLAYER, SemiAuto)?;
            expected.actors[0].control = SemiAuto;
        } => [b.actors[0].control => SemiAuto, b.snapshot() => expected, b.ledger() => &ledger];
        { let queued = b.queue_technique(PLAYER, ARTE)?; } => [
            queued, !b.queue_technique(PLAYER, ARTE)?,
            b.publish(Vec::new()).cues => [Cue::TechniqueQueued { actor: PLAYER }],
            b.pending_technique(PLAYER) => Some(ARTE),
            b.validate_forget_technique(PLAYER, ARTE).is_err(),
        ];
        {
            // The AI policy toggle does not reject an explicit player command.
            let mut fresh = shortcuts_battle(Manual);
            fresh.controller_mut(PLAYER).unwrap().disabled_techniques.insert(ARTE);
        } => [
            fresh.queue_technique(PLAYER, ARTE)?, fresh.set_control_mode(PLAYER, Auto).is_err(),
            fresh.set_control_mode(ActorId(u8::MAX), Manual).is_err(),
        ];
    }
    manual_tech_queue_does_not_bypass_the_player_callback(b = shortcuts_battle(Manual)) {
        { let queued = b.queue_technique(PLAYER, ARTE)?; } => [queued];
        Wait(8) => [
            b.pending_technique(PLAYER) => Some(ARTE), b.sequences().next().is_none(),
            b.actors[0].tp => 40,
        ];
    }
    the_same_input_direction_can_trigger_any_assigned_arte(
        b = shortcuts_battle(mode); (mode, id, action) in
        [Manual, SemiAuto].into_iter().flat_map(|m| {
            [(35, 8), (34, 9), (4, 10), (1, 7)].map(|(id, action)| (m, id, ActionKey(action)))
        })
    ) {
        player_arte(None, [0; 2]) -> f => [
            f.actions.is_empty(), f.actors[0].activity => Activity::Idle, f.actors[0].tp => 40,
        ];
        arte_input(id), Tick => [
            b.sequence(&OPENER).unwrap().action => action, b.actors[0].tp => 36,
        ];
    }
    invalid_controller_input_does_not_replace_a_buffered_arte(b = shortcuts_battle(Manual)) {
        {
            b.buffer_first_arte()?;
            let frame = b.snapshot();
            let ledger = b.ledger().clone();
            for actor in [ActorId(u8::MAX), FIRST] {
                let mut invalid = arte_input(35);
                invalid.controllers[0].actor = actor;
                assert!(b.step(invalid).is_err());
                assert_eq!(b.snapshot(), frame);
                assert_eq!(b.ledger(), &ledger);
            }
            let starts = b.starts_during(PLAYER, [Wait(30)])?;
        } => [starts.len() => 1, starts[0].1 => Some(ARTE), b.actors()[0].tp => 36];
    }
    unavailable_actors_and_retired_controllers_do_not_admit_artes(b = shortcuts_battle(Manual)) {
        {
            for availability in [Dead, Petrified] {
                let mut auto = shortcuts_battle(Auto);
                auto.actors[0].availability = availability;
                assert!(!auto.technique_queue_admitted(PLAYER, ActionKey(8)));
                assert_eq!(auto.actors[0].availability, availability);
            }
            b.recognize_escape(true)?;
        } => [b.recognize_result() => Some(crate::BattleResult::Escaped)];
        { b.retire_combat()?; } => [!b.technique_queue_admitted(PLAYER, ActionKey(8))];
        arte_input(35) -> f => [f.actions.is_empty(), f.actors[0].tp => 40];
    }
    assigned_arte_requires_an_action_and_current_learning(
        b = shortcuts_prepared(Manual).trained(PLAYER, &[2, 34], &[(1, 0)])?.finish()?
    ) {
        {
            // Arte 2 is learned but lacks a prepared action. Arte 1 is prepared but unlearned.
            let blocked = |id| (arte_input(id), (true, 40));
            let state = |_: &Battle, f: &crate::BattleFrame| (f.actions.is_empty(), f.actors[0].tp);
            b.trace([blocked(2), blocked(1)], state)?;
            let acquired = b.record_technique_acquisition(PLAYER, TechniqueId(1))?;
        } => [acquired => ARTE, b.technique_queue_admitted(PLAYER, ARTE)];
        {
            b.forget_technique(PLAYER, ARTE)?;
            b.trace([blocked(1)], state)?;
            b.step(arte_input(34))?;
            wait_for_action(b, ActionKey(9))?;
        } => [b.actors[0].tp => 36];
    }
    running_arte_keeps_turning_after_the_input_edge(b = shortcuts_battle(Manual)) {
        {
            b.step(arte_input(1))?;
            b.idle()?;
            b.actors[0].heading = 0.;
            b.actors[0].movement.direction = [1., 0., 0.];
            let age = b.sequence(&OPENER).unwrap().age;
        } Wait(5) => [b.actors[0].heading => 90., b.sequence(&OPENER).unwrap().age > age];
    }
}

commands! {
    automatic_captured_action_records_its_own_technique_on_contact(
        b = companion_prepared(true).trained(PLAYER, &[1], &[(1, 49)])?.finish()?
    ) {
        {
            b.start_actor_command(PLAYER.request(ActionKey(0), FIRST), &mut vec![])?;
        } Wait(15) => [b.actors[0].tp => 40, b.technique_uses(PLAYER, TechniqueId(1)) => Some(49)];
        {
            b.confirm_actor_contact(PLAYER);
        } Tick -> f => [
            f.cues.contains(&Cue::Completed { action: OPENER }), b.has_sequence(ARTE),
            b.actors[0].tp => 40, b.technique_uses(PLAYER, TechniqueId(1)) => Some(50),
        ];
        {
            b.trace(repeat_n((Tick, (35, Some(50))), 3), |b, _| {
                (b.actors[0].tp, b.technique_uses(PLAYER, TechniqueId(1)))
            })?;
        } => [b.actors[0].tp => 35];
    }
    outside_visit_preselection_does_not_bypass_auto_contact_admission(b = companion_battle(true)) {
        Wait(15) => [b.queue_companion_chain(PLAYER, ARTE)?];
        Tick -> f => [
            !f.cues.contains(&Cue::Completed { action: OPENER }), b.sequence(&OPENER).is_some(),
            !b.has_sequence(ARTE), b.actors[0].tp => 40,
        ];
    }
    explicit_command_chains_even_when_autonomous_use_is_disabled(b = contact_window()?) {
        { b.set_technique_enabled(PLAYER, ARTE, false)?; } => [b.queue_technique(PLAYER, ARTE)?];
        Tick => [b.has_sequence(ARTE), b.pending_technique(PLAYER) => None];
    }
    explicit_martial_losing_tp_keeps_the_normal_and_queue(b = contact_window()?) {
        { let accepted = b.queue_technique(PLAYER, ARTE)?; } => [accepted];
        {
            b.actors[0].tp = 0;
        } Tick => [b.sequence(&OPENER).is_some(), b.pending_technique(PLAYER) => Some(ARTE)];
    }
}

fn disabled_companion() -> Result<Battle> {
    let mut prepared = companion_prepared(true);
    let setup = &mut prepared.resources.actor_setup[0];
    setup.techniques[0].catalogue = TechniqueId(35);
    setup.disabled_techniques.insert(ARTE);
    prepared.trained(PLAYER, &[35], &[])?.finish()
}

scenarios! {
    saved_disabled_arte_can_be_reenabled_for_autonomous_combo(
        b = disabled_companion()?; enable in [false, true]
    ) {
        {} => [!b.technique_enabled(PLAYER, ARTE)];
        {
            b.start_actor_command(PLAYER.request(ActionKey(0), FIRST), &mut vec![])?;
            b.play(Wait(15))?;
            b.confirm_actor_contact(PLAYER);
            if enable {
                assert!(b.set_technique_enabled(PLAYER, ARTE, true)?);
                assert!(!b.set_technique_enabled(PLAYER, ARTE, true)?);
            }
            let tp = b.actors[0].tp;
            let mut admitted = false;
            for _ in 0..4 {
                b.idle()?;
                admitted |= b.has_sequence(ARTE);
            }
        } => [admitted => enable, b.actors[0].tp => tp - if enable { 5 } else { 0 }];
    }
    explicit_tech_target_admission_checks_recipient_cost_and_duplicate_queue(
        b = support(shortcuts_prepared(Manual), true, Ally, false)?
    ) {
        {
            let tp = b.actors()[0].tp;
            let attempt = |battle: &mut Battle, &id: &ActorId| {
                battle.queue_technique_target(PLAYER, ARTE, id)
            };
            b.check_steps([FIRST, SECOND, ActorId(u8::MAX)].map(|id| (id, false)), attempt)?;
        } => [b.pending_technique(PLAYER) => None, b.actors()[0].tp => tp];
        { b.check_steps([(PLAYER, true), (PLAYER, false)], attempt)?; } => [
            b.pending_technique(PLAYER) => Some(ARTE),
            b.pending_technique_target(PLAYER) => Some(PLAYER), b.actors()[0].tp => tp,
        ];
        {
            let mut prepared = shortcuts_prepared(Manual);
            prepared.actors[0].tp = 0;
            let mut empty = prepared.finish()?;
        } => [
            !empty.queue_technique_target(PLAYER, ARTE, FIRST)?,
            empty.pending_technique(PLAYER) => None,
        ];
    }
    revival_tech_target_accepts_only_fallen_allies(
        b = support(shortcuts_prepared(Manual), true, Ally, true)?
    ) {
        {} => [
            !b.queue_technique_target(PLAYER, ARTE, PLAYER)?,
            b.queue_technique_target(PLAYER, ARTE, FIRST)?,
        ];
    }
    support_commands_start_on_the_selected_recipient_without_enemy_approach(
        b = {
            let mut prepared = companion_prepared(true);
            prepared.actors[2].position = [10_000., 0., 0.];
            support(prepared, revive, target, revive)?
        }; (target, recipient, revive) in
            [(Ally, FIRST, false), (SelfTarget, PLAYER, false), (Ally, FIRST, true)]
    ) {
        {
            let position = b.actors()[0].position;
            let tp = b.actors()[0].tp;
        } => [b.queue_technique_target(PLAYER, ARTE, recipient)?];
        {
            let frame = b.idle()?;
            let id = frame.first_start(PLAYER);
        } => [
            b.sequence(&id).unwrap().target => recipient, b.target(PLAYER) => Some(SECOND),
            b.actors()[0].tp => tp - 5, b.actors()[0].position => position,
        ];
        { let next = b.idle()?; } => [
            next.started_actions(PLAYER).next().is_none(),
            b.actors()[0].tp => tp - 5, b.actors()[0].position => position,
        ];
    }
}

fn lose_recipient(mut battle: Battle, pursuing: bool) -> Result<()> {
    let tp = battle.actors()[0].tp;
    assert!(battle.queue_technique_target(PLAYER, ARTE, FIRST)?);
    if pursuing {
        battle.idle()?;
        assert_eq!(battle.activity(PLAYER), Activity::Approaching);
    }
    battle.actors[1].hp = 0;
    battle.actors[1].availability = Dead;
    let frame = battle.idle()?;
    assert!(frame.started_actions(PLAYER).next().is_none());
    assert!(!battle.has_sequence(ARTE));
    assert_eq!(battle.pending_technique(PLAYER), None);
    assert_eq!(battle.pending_technique_target(PLAYER), None);
    assert_eq!(battle.pending_technique_issuer(PLAYER), None);
    assert_eq!(battle.actors()[0].tp, tp);
    Ok(())
}

#[test]
fn queued_support_losing_its_recipient_is_cancelled_without_payment() -> Result<()> {
    lose_recipient(
        support(companion_prepared(true), false, Ally, false)?,
        false,
    )
}

#[test]
fn approaching_command_losing_its_recipient_does_not_retarget_or_pay() -> Result<()> {
    lose_recipient(companion_prepared(true).finish()?, true)
}
