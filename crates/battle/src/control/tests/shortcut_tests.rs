use super::*;
use crate::TechniqueId;

#[test]
fn tech_live_mode_and_queue_edits_preserve_the_current_battle_prefix() -> Result<()> {
    let mut battle = shortcuts_battle(Manual);
    let snapshot = battle.snapshot();

    let ledger = battle.ledger().clone();

    battle.set_control_mode(PLAYER, SemiAuto)?;
    assert_eq!(battle.actors[0].control, SemiAuto);
    let mut expected = snapshot;
    expected.actors[0].control = SemiAuto;
    assert_eq!(battle.snapshot(), expected);
    assert_eq!(battle.ledger(), &ledger);

    assert!(battle.queue_technique(PLAYER, ActionKey(7))?);
    assert!(!battle.queue_technique(PLAYER, ActionKey(7))?);
    assert_eq!(
        battle.publish(Vec::new()).cues,
        [Cue::TechniqueQueued { actor: PLAYER }]
    );
    assert_eq!(battle.pending_technique(PLAYER), Some(ActionKey(7)));
    assert!(
        battle
            .validate_forget_technique(PLAYER, ActionKey(7))
            .is_err()
    );

    let mut fresh = shortcuts_battle(Manual);
    fresh
        .runtime
        .get_mut(0)
        .and_then(|state| state.control.as_mut())
        .unwrap()
        .disabled_techniques
        .insert(ActionKey(7));
    // The AI policy toggle does not reject an explicit player command.
    assert!(fresh.queue_technique(PLAYER, ActionKey(7))?);
    assert!(fresh.set_control_mode(PLAYER, Auto).is_err());
    assert!(fresh.set_control_mode(ActorId(u8::MAX), Manual).is_err());
    Ok(())
}

#[test]
fn manual_tech_queue_does_not_bypass_the_player_callback() -> Result<()> {
    let mut battle = shortcuts_battle(Manual);
    assert!(battle.queue_technique(PLAYER, ActionKey(7))?);
    step_idle(&mut battle, 8)?;
    assert_eq!(battle.pending_technique(PLAYER), Some(ActionKey(7)));
    assert!(battle.sequences().next().is_none());
    assert_eq!(battle.actors[0].tp, 40);
    Ok(())
}

#[test]
fn the_same_input_direction_can_trigger_any_assigned_arte() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        for (id, action) in [(35, 8), (34, 9), (4, 10), (1, 7)] {
            let mut battle = shortcuts_battle(mode);
            let empty = battle.step(player_arte(None, [0; 2]))?;
            assert!(empty.actions.is_empty());
            assert_eq!(empty.actors[0].activity, Activity::Idle);
            assert_eq!(empty.actors[0].tp, 40);
            battle.step(arte_input(id))?;
            battle.idle()?;
            assert_eq!(
                battle.sequence(&ActionId(1)).unwrap().action,
                ActionKey(action)
            );
            assert_eq!(battle.actors[0].tp, 36);
        }
    }
    Ok(())
}

#[test]
fn invalid_controller_input_does_not_replace_a_buffered_arte() -> Result<()> {
    let mut battle = shortcuts_battle(Manual);
    battle.buffer_first_arte()?;
    let frame = battle.snapshot();
    let ledger = battle.ledger().clone();
    for actor in [ActorId(u8::MAX), ActorId(1)] {
        let mut invalid = arte_input(35);
        invalid.controllers[0].actor = actor;
        assert!(battle.step(invalid).is_err());
        assert_eq!(battle.snapshot(), frame);
        assert_eq!(battle.ledger(), &ledger);
    }
    let inputs = std::iter::repeat_n(BattleInput::default(), 30);
    let starts = battle.starts_during(PLAYER, inputs)?;
    assert_eq!(
        starts.len(),
        1,
        "rejected inputs lost or duplicated the buffered technique"
    );
    assert_eq!(starts[0].1, Some(ActionKey(7)));
    assert_eq!(battle.actors()[0].tp, 36);
    Ok(())
}

#[test]
fn unavailable_actors_and_retired_controllers_do_not_admit_artes() -> Result<()> {
    for availability in [
        crate::ActorAvailability::Dead,
        crate::ActorAvailability::Petrified,
    ] {
        let mut battle = shortcuts_battle(Auto);
        battle.actors[0].availability = availability;
        assert!(!battle.technique_queue_admitted(PLAYER, ActionKey(8)));
        assert_eq!(battle.actors[0].availability, availability);
    }
    let mut battle = shortcuts_battle(Manual);
    battle.recognize_escape(true)?;
    assert_eq!(
        battle.recognize_result(),
        Some(crate::BattleResult::Escaped)
    );
    battle.retire_combat()?;
    assert!(!battle.technique_queue_admitted(PLAYER, ActionKey(8)));
    let frame = battle.step(arte_input(35))?;
    assert!(frame.actions.is_empty());
    assert_eq!(frame.actors[0].tp, 40);
    Ok(())
}

#[test]
fn assigned_arte_requires_an_action_and_current_learning() -> Result<()> {
    let mut battle = shortcuts_prepared(Manual)
        .trained(PLAYER, &[2, 34], &[(1, 0)])?
        .finish()?;
    // Arte 2 is learned but lacks a prepared action. Arte 1 is prepared but unlearned.
    let blocked = |id| (Input(arte_input(id)), (true, 40));
    let state =
        |_: &Battle, frame: &crate::BattleFrame| (frame.actions.is_empty(), frame.actors[0].tp);
    battle.trace([blocked(2), blocked(1)], state)?;
    assert_eq!(
        battle.record_technique_acquisition(PLAYER, TechniqueId(1))?,
        ActionKey(7)
    );
    assert!(battle.technique_queue_admitted(PLAYER, ActionKey(7)));
    battle.forget_technique(PLAYER, ActionKey(7))?;
    battle.trace([blocked(1)], state)?;
    battle.step(arte_input(34))?;
    wait_for_action(&mut battle, ActionKey(9))?;
    assert_eq!(battle.actors[0].tp, 36);
    Ok(())
}

#[test]
fn running_arte_keeps_turning_after_the_input_edge() -> Result<()> {
    let mut battle = shortcuts_battle(Manual);
    battle.step(arte_input(1))?;
    battle.idle()?;
    battle.actors[0].heading = 0.;
    battle.actors[0].movement.direction = [1., 0., 0.];
    let age = battle.sequence(&ActionId(1)).unwrap().age;
    step_idle(&mut battle, 5)?;
    assert_eq!(battle.actors[0].heading, 90.);
    assert!(battle.sequence(&ActionId(1)).unwrap().age > age);
    Ok(())
}

#[test]
fn automatic_captured_action_records_its_own_technique_on_contact() -> Result<()> {
    let mut battle = companion_prepared(true)
        .trained(PLAYER, &[1], &[(1, 49)])?
        .finish()?;
    battle.start_actor_command(action_request(0, ActionKey(0), 1), &mut vec![])?;
    step_idle(&mut battle, 15)?;
    assert_eq!(battle.actors[0].tp, 40);
    assert_eq!(battle.technique_uses(PLAYER, TechniqueId(1)), Some(49));
    battle.confirm_actor_contact(PLAYER);

    let frame = battle.idle()?;
    assert_cue!(
        frame.cues,
        Cue::Completed {
            action: ActionId(1)
        }
    );
    assert!(battle.has_sequence(ActionKey(7)));
    assert_eq!(battle.actors[0].tp, 40);
    assert_eq!(battle.technique_uses(PLAYER, TechniqueId(1)), Some(50));
    battle.trace(repeat_n((Tick, (35, Some(50))), 3), |b, _| {
        (b.actors[0].tp, b.technique_uses(PLAYER, TechniqueId(1)))
    })?;
    Ok(())
}

#[test]
fn outside_visit_preselection_does_not_bypass_auto_contact_admission() -> Result<()> {
    let mut battle = companion_battle(true);
    step_idle(&mut battle, 15)?;
    assert!(battle.queue_companion_chain(PLAYER, ActionKey(7))?);

    let frame = battle.idle()?;
    assert_cue!(not frame.cues, Cue::Completed { action: ActionId(1) });
    assert!(battle.sequence(&ActionId(1)).is_some());
    assert!(!battle.has_sequence(ActionKey(7)));
    assert_eq!(battle.actors[0].tp, 40);
    Ok(())
}

#[test]
fn saved_disabled_arte_can_be_reenabled_for_autonomous_combo() -> Result<()> {
    for enable in [false, true] {
        let mut prepared = companion_prepared(true);
        prepared.resources.actor_setup[0].techniques[0].catalogue = TechniqueId(35);
        prepared.resources.actor_setup[0]
            .disabled_techniques
            .insert(ActionKey(7));
        let prepared = prepared.trained(PLAYER, &[35], &[])?;
        let mut battle = prepared.finish()?;
        assert!(!battle.technique_enabled(PLAYER, ActionKey(7)));
        battle.start_actor_command(action_request(0, ActionKey(0), 1), &mut vec![])?;
        step_idle(&mut battle, 15)?;
        battle.confirm_actor_contact(PLAYER);
        if enable {
            assert!(battle.set_technique_enabled(PLAYER, ActionKey(7), true)?);
            assert!(!battle.set_technique_enabled(PLAYER, ActionKey(7), true)?);
        }
        let tp = battle.actors[0].tp;
        let mut admitted = false;
        for _ in 0..4 {
            battle.idle()?;
            admitted |= battle.has_sequence(ActionKey(7));
        }
        assert_eq!(admitted, enable);
        assert_eq!(battle.actors[0].tp, tp - if enable { 5 } else { 0 });
    }
    Ok(())
}

#[test]
fn explicit_command_chains_even_when_autonomous_use_is_disabled() -> Result<()> {
    let mut battle = companion_battle(true);
    step_idle(&mut battle, 15)?;
    battle.confirm_actor_contact(PLAYER);
    battle.set_technique_enabled(PLAYER, ActionKey(7), false)?;
    assert!(battle.queue_technique(PLAYER, ActionKey(7))?);

    battle.idle()?;
    assert!(battle.has_sequence(ActionKey(7)));
    assert_eq!(battle.pending_technique(PLAYER), None);
    Ok(())
}

#[test]
fn explicit_martial_losing_tp_keeps_the_normal_and_queue() -> Result<()> {
    let mut battle = companion_battle(true);
    step_idle(&mut battle, 15)?;
    battle.confirm_actor_contact(PLAYER);
    assert!(battle.queue_technique(PLAYER, ActionKey(7))?);
    battle.actors[0].tp = 0;

    battle.idle()?;
    assert!(battle.sequence(&ActionId(1)).is_some());
    assert_eq!(battle.pending_technique(PLAYER), Some(ActionKey(7)));
    Ok(())
}

fn support_ally(prepared: &mut PreparedBattle, fallen: bool) -> &mut crate::TechniqueCapabilities {
    prepared.actors[1].side = Side::Party;
    if fallen {
        prepared.actors[1].hp = 0;
        prepared.actors[1].availability = crate::ActorAvailability::Dead;
    }
    prepared.targets = [2, 2, 0].map(ActorId).to_vec();
    let capabilities = &mut prepared.resources.actor_setup[0].techniques[0].capabilities;
    capabilities.target = crate::TechniqueTarget::Ally;
    capabilities
}

#[test]
fn explicit_tech_target_admission_checks_recipient_cost_and_duplicate_queue() -> Result<()> {
    let mut prepared = shortcuts_prepared(Manual);
    support_ally(&mut prepared, true);
    let mut battle = prepared.finish()?;
    let owner = PLAYER;
    let ally = ActorId(1);
    let action = ActionKey(7);
    let before_tp = battle.actors()[0].tp;
    let blocked = [ally, ActorId(2), ActorId(u8::MAX)].map(|id| (id, false));
    let attempt = |battle: &mut Battle, &target: &ActorId| {
        battle.queue_technique_target(owner, action, target)
    };
    battle.check_steps(blocked, attempt)?;
    assert_eq!(battle.pending_technique(owner), None);
    assert_eq!(battle.actors()[0].tp, before_tp);
    battle.check_steps([(owner, true), (owner, false)], attempt)?;
    assert_eq!(battle.pending_technique(owner), Some(action));
    assert_eq!(battle.pending_technique_target(owner), Some(owner));
    assert_eq!(
        battle.actors()[0].tp,
        before_tp,
        "queuing does not pay before action admission"
    );

    let mut prepared = shortcuts_prepared(Manual);
    prepared.actors[0].tp = 0;
    let mut battle = prepared.finish()?;
    assert!(!battle.queue_technique_target(owner, action, ActorId(1))?);
    assert_eq!(battle.pending_technique(owner), None);
    Ok(())
}

#[test]
fn revival_tech_target_accepts_only_fallen_allies() -> Result<()> {
    let mut prepared = shortcuts_prepared(Manual);
    support_ally(&mut prepared, true).revives = true;
    let mut battle = prepared.finish()?;
    assert!(!battle.queue_technique_target(PLAYER, ActionKey(7), PLAYER)?);
    assert!(battle.queue_technique_target(PLAYER, ActionKey(7), ActorId(1))?);
    Ok(())
}

#[test]
fn support_commands_start_on_the_selected_recipient_without_enemy_approach() -> Result<()> {
    for (target_kind, recipient, revive) in [
        (crate::TechniqueTarget::Ally, ActorId(1), false),
        (crate::TechniqueTarget::SelfTarget, PLAYER, false),
        (crate::TechniqueTarget::Ally, ActorId(1), true),
    ] {
        let mut prepared = companion_prepared(true);
        let capabilities = support_ally(&mut prepared, revive);
        capabilities.target = target_kind;
        capabilities.revives = revive;
        prepared.actors[2].position = [10_000., 0., 0.];
        let mut battle = prepared.finish()?;
        let owner = PLAYER;
        let position = battle.actors()[0].position;
        let tp = battle.actors()[0].tp;
        assert!(battle.queue_technique_target(owner, ActionKey(7), recipient)?);
        let starts = [(Tick, Some(recipient)), (Tick, None)];
        battle.trace(
            starts.map(|(step, start)| (step, (start, tp - 5, position))),
            |b, frame| {
                let target = frame
                    .started_actions(owner)
                    .next()
                    .map(|id| b.sequence(&id).unwrap().target);
                if target.is_some() {
                    assert_eq!(b.target(owner), Some(ActorId(2)));
                }
                (target, b.actors()[0].tp, b.actors()[0].position)
            },
        )?;
    }
    Ok(())
}

#[test]
fn queued_support_losing_its_recipient_is_cancelled_without_payment() -> Result<()> {
    let mut prepared = companion_prepared(true);
    support_ally(&mut prepared, false);
    let mut battle = prepared.finish()?;
    let owner = PLAYER;
    let tp = battle.actors()[0].tp;
    assert!(battle.queue_technique_target(owner, ActionKey(7), ActorId(1))?);
    battle.actors[1].hp = 0;
    battle.actors[1].availability = crate::ActorAvailability::Dead;
    let frame = battle.idle()?;
    assert!(frame.started_actions(owner).next().is_none());
    assert_eq!(battle.pending_technique(owner), None);
    assert_eq!(battle.pending_technique_target(owner), None);
    assert_eq!(battle.pending_technique_issuer(owner), None);
    assert_eq!(battle.actors()[0].tp, tp);
    Ok(())
}

#[test]
fn approaching_command_losing_its_recipient_does_not_retarget_or_pay() -> Result<()> {
    let mut battle = companion_prepared(true).finish()?;
    let owner = PLAYER;
    let tp = battle.actors()[0].tp;
    assert!(battle.queue_technique_target(owner, ActionKey(7), ActorId(1))?);
    battle.idle()?;
    assert_eq!(battle.activity(PLAYER), Activity::Approaching);
    battle.actors[1].hp = 0;
    battle.actors[1].availability = crate::ActorAvailability::Dead;
    battle.idle()?;
    assert_eq!(battle.pending_technique(owner), None);
    assert!(!battle.has_sequence(ActionKey(7)));
    assert_eq!(battle.actors()[0].tp, tp);
    Ok(())
}
