use super::*;
use crate::{
    ActorAvailability::{Dead, Petrified},
    TechniqueTarget::{Ally, SelfTarget},
};

#[test]
fn assigned_arte_wins_over_stick_attack_and_guard_and_pays_only_once() -> Result<()> {
    for mode in [Manual, SemiAuto, Auto] {
        let mut p = shortcuts_prepared(mode);
        if mode == Auto {
            p.resources.actor_setup[PLAYER].companion = Some(companion_policy(1));
            crate::companion::tests::inert_decision(&mut p, PLAYER);
        }
        let mut ready = p.finish()?;
        if mode != Auto {
            let neutral = ready.step(player_arte(None, [0; 2]))?;
            observe!(neutral.actions.is_empty(), neutral.actors[0].activity => Activity::Idle,
                neutral.actors[0].tp => 40);
        }
        for (id, selected, stick) in [
            (1, 7, [48, 48]),
            (4, 10, [-49, 48]),
            (35, 8, [80, 49]),
            (34, 9, [-80, -49]),
        ] {
            let mut order = assigned(TechniqueId(id));
            order.stick = [70, 70];
            let mut presses = vec![order.into()];
            if mode != Auto {
                presses.push(arte_input(id));
            }
            if mode == Manual {
                let mut all = player_buttons(true, true, true, stick);
                all.controllers[0].assigned_arte = Some(TechniqueId(id));
                presses.push(all);
            }
            for pressed in presses {
                let mut b = ready.clone();
                b.step(pressed)?;
                b.idle()?;
                let action = b
                    .sequence(&OPENER)
                    .with_context(|| format!("{mode:?} assigned arte {id}"))?;
                observe!(!b.is_diagnostic(), action.action => ActionKey(selected),
                    action.target => FIRST, b.actors[PLAYER].tp => 36);
                let mut held = guard_input();
                held.controllers[0].technique.held = true;
                b.trace(repeat_n((held, (36, true)), 3), |b, _| {
                    (b.actors[PLAYER].tp, b.sequence(&OPENER).is_some())
                })?;
            }
        }
    }
    Ok(())
}

#[test]
fn unbound_or_unaffordable_shortcuts_preserve_control_without_spending_tp() -> Result<()> {
    let mut unbound = player_buttons(false, true, false, [0; 2]);
    unbound.controllers[0].assigned_arte = None;
    for (press, tp, activity) in [
        (
            player_buttons(false, true, true, [0; 2]),
            3,
            Activity::Guarding,
        ),
        (assigned(TechniqueId(34)).into(), 3, Activity::Idle),
        (unbound, 40, Activity::Idle),
    ] {
        let mut b = shortcuts_battle(Manual);
        b.actors[PLAYER].tp = tp;
        let f = b.step(press)?;
        observe!(f.actors[PLAYER].tp => tp, f.actors[PLAYER].activity => activity,
            f.has_cue(insufficient_tp) => tp < 4, f.actions.is_empty());
    }
    Ok(())
}

fn support(
    mut prepared: PreparedBattle,
    fallen: bool,
    target: crate::TechniqueTarget,
    revives: bool,
) -> Result<Battle> {
    prepared.actors[1].side = Side::Party;
    if fallen {
        prepared.actors[1].mark_dead();
    }
    prepared.select_targets([SECOND, SECOND, PLAYER]);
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
            fresh.runtime[PLAYER].repertoire.set_enabled(ARTE, false);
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
    invalid_controller_input_does_not_replace_a_buffered_arte(b = shortcuts_battle(Manual)) {
        {
            let mut duplicate = strike();
            duplicate.controllers.push(duplicate.controllers[0]);
            assert!(b.step(duplicate.clone()).is_err());
            assert_eq!(b.next_action, 1);
            b.buffer_first_arte()?;
            let frame = b.snapshot();
            let ledger = b.ledger().clone();
            assert!(b.step(duplicate).is_err());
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

#[test]
fn companion_chain_checks_contact_policy_and_tp_before_counting_or_spending() -> Result<()> {
    let opener = |id, disabled| -> Result<Battle> {
        let mut setup = companion_prepared(true);
        let row = &mut setup.resources.actor_setup[PLAYER];
        row.techniques[0].catalogue = TechniqueId(id);
        if disabled {
            row.repertoire.set_enabled(ARTE, false);
        }
        let mut b = setup.trained(PLAYER, &[id], &[(id, 49)])?.finish()?;
        assert_eq!(b.technique_enabled(PLAYER, ARTE), !disabled);
        assert!(b.start_actor_command(PLAYER.request(ActionKey(0), FIRST))?);
        Ok(b)
    };

    let mut miss = opener(1, false)?;
    let mut short = boosted(miss.clone(), 5);
    observe!(short.action_quote(PLAYER, ARTE) => 6, short.prepared.actions[ARTE].cost() => 5,
        !short.queue_companion_chain(PLAYER, ARTE)?);
    let mut enough = boosted(short.clone(), 6);
    assert!(enough.queue_companion_chain(PLAYER, ARTE)?);
    assert_eq!(enough.actors[PLAYER].tp, 6);
    let mut disabled = opener(35, true)?;
    for b in [&mut miss, &mut short, &mut disabled] {
        b.play(Wait(15))?;
    }
    let mut queued = miss.clone();
    assert!(queued.queue_companion_chain(PLAYER, ARTE)?);

    let mut hit = miss.clone();
    for b in [&mut hit, &mut short, &mut disabled] {
        b.confirm_actor_contact(PLAYER);
    }
    let mut enabled = disabled.clone();
    assert!(enabled.set_technique_enabled(PLAYER, ARTE, true)?);
    assert!(!enabled.set_technique_enabled(PLAYER, ARTE, true)?);
    let mut explicit = hit.clone();
    explicit.set_technique_enabled(PLAYER, ARTE, false)?;
    assert!(explicit.queue_technique(PLAYER, ARTE)?);
    let mut drained = hit.clone();
    assert!(drained.queue_technique(PLAYER, ARTE)?);
    drained.actors[PLAYER].tp = 0;

    // When autonomous use is blocked the companion can still chain a normal.
    // An unaffordable explicit order remains queued on its original attack.
    let stay = (false, false);
    let normal = (true, false);
    let arte = (true, true);
    for (case, mut b, id, (complete, linked), tp, pending) in [
        ("miss", miss, 1, stay, 40, None),
        ("hit", hit, 1, arte, 35, None),
        ("preselected miss", queued, 1, stay, 40, None),
        ("disabled", disabled, 35, normal, 40, None),
        ("enabled", enabled, 35, arte, 35, None),
        ("ordered despite policy", explicit, 1, arte, 35, None),
        ("drained", drained, 1, stay, 0, Some(ARTE)),
        ("boosted", short, 1, normal, 5, None),
    ] {
        let before = if linked { 40 } else { tp };
        let account = |b: &Battle| {
            (
                b.actors[PLAYER].tp,
                b.technique_uses(PLAYER, TechniqueId(id)),
            )
        };
        assert_eq!(account(&b), (before, Some(49)));
        let f = b.idle()?;
        let uses = Some(if linked { 50 } else { 49 });
        observe!(case;
            f.cues.contains(&Cue::Completed { action: OPENER }) => complete;
            b.has_sequence(ARTE) => linked;
            b.sequence(&OPENER).is_none() => complete;
            b.pending_technique(PLAYER) => pending;
            account(&b) => (before, uses);
        );
        b.trace(repeat_n((Tick, (tp, uses)), 3), |b, _| account(b))?;
    }
    Ok(())
}

#[test]
fn explicit_support_validates_the_recipient_cost_and_duplicate_before_payment() -> Result<()> {
    for revive in [false, true] {
        let mut b = support(shortcuts_prepared(Manual), true, Ally, revive)?;
        let (valid, invalid) = if revive {
            (FIRST, PLAYER)
        } else {
            (PLAYER, FIRST)
        };
        let queue = |b: &mut Battle, target| b.queue_technique_target(PLAYER, ARTE, target);
        for id in [invalid, SECOND, ActorId(u8::MAX)] {
            observe!(!queue(&mut b, id)?, b.pending_technique(PLAYER) => None, b.actors[PLAYER].tp => 40);
        }
        observe!(queue(&mut b, valid)?, !queue(&mut b, valid)?,
            b.pending_technique(PLAYER) => Some(ARTE),
            b.pending_technique_target(PLAYER) => Some(valid), b.actors[PLAYER].tp => 40);
    }
    let mut empty = shortcuts_battle(Manual);
    empty.actors[PLAYER].tp = 0;
    observe!(!empty.queue_technique_target(PLAYER, ARTE, FIRST)?, empty.pending_technique(PLAYER) => None);
    Ok(())
}

#[test]
fn orders_pay_once_for_the_selected_recipient_or_cancel_if_the_target_is_lost() -> Result<()> {
    for (aim, recipient, revive, lost) in [
        (Ally, FIRST, false, false),
        (SelfTarget, PLAYER, false, false),
        (Ally, FIRST, true, false),
        (Ally, FIRST, false, true),
        (Enemy, FIRST, false, true),
    ] {
        let mut setup = companion_prepared(true);
        if !lost {
            setup.actors[SECOND].position[0] = 10_000.;
        }
        let mut b = if aim == Enemy {
            setup.finish()?
        } else {
            support(setup, revive, aim, revive)?
        };
        let position = b.actors[PLAYER].position;
        assert!(b.queue_technique_target(PLAYER, ARTE, recipient)?);
        if aim == Enemy {
            b.idle()?;
            assert_eq!(b.activity(PLAYER), Activity::Approaching);
        }
        if lost {
            b.actors[FIRST].mark_dead();
        }
        let frame = b.idle()?;
        observe!(format_args!("{aim:?}, revive={revive}, lost={lost}");
            frame.started_actions(PLAYER).count() => usize::from(!lost);
            b.has_sequence(ARTE) => !lost;
            b.pending_technique(PLAYER) => None;
            b.pending_technique_target(PLAYER) => None;
            b.pending_technique_issuer(PLAYER) => None;
            b.actors[PLAYER].tp => if lost { 40 } else { 35 };
        );
        if !lost {
            let id = frame.first_start(PLAYER);
            observe!(b.sequence(&id).unwrap().target => recipient, b.target(PLAYER) => Some(SECOND),
                b.actors[PLAYER].position => position);
            let next = b.idle()?;
            observe!(next.started_actions(PLAYER).next().is_none(), b.actors[PLAYER].tp => 35,
                b.actors[PLAYER].position => position);
        }
    }
    Ok(())
}
