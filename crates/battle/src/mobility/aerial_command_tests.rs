use super::*;
use crate::TechniqueId;
use crate::conditions::{Condition, ConditionSet};
use crate::tests::step_idle;
use crate::{RegalArteFamily, TechniqueCapabilities};

const DIVE: crate::ActionKey = crate::ActionKey(7);
const GROUND: crate::ActionKey = crate::ActionKey(8);

fn fixture(mode: Control) -> Battle {
    let mut prepared = prepared();
    let setup = &mut prepared.resources.actor_setup;
    setup[0].contact_recovery = true;
    for _ in [DIVE, GROUND] {
        prepared
            .resources
            .actions
            .entries
            .push(Arc::new(ActionDefinition {
                normal: None,
                execution: crate::ActionExecution::Attack(crate::tests::attack(90)),
                tp_cost: 8,
            }));
    }
    setup[0].techniques = [
        (DIVE, 185, RegalArteFamily::Aerial),
        (GROUND, 176, RegalArteFamily::AntiAir),
    ]
    .map(|(action, catalogue, family)| crate::PreparedTechnique {
        capabilities: TechniqueCapabilities {
            regal_family: Some(family),
            target: crate::TechniqueTarget::Enemy,
            offensive: true,
            uses_weapon_reach: true,
            ..Default::default()
        },
        ..crate::tests::technique(action, catalogue)
    })
    .to_vec();
    Arc::make_mut(setup[0].control.as_mut().unwrap()).shortcuts = [Some(TechniqueId(185)); 4];
    prepared.actors[0].control = mode;
    let prepared = prepared
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            ActorId(0),
            &[176, 185],
            &[(185, 49)],
        )])
        .unwrap();
    let mut battle = prepared.finish().unwrap();
    battle.set_task(
        0,
        crate::state::ActorTask::Mobility(Mobility::Jump { launched: true }),
    );
    let owner = &mut battle.actors[0];
    owner.position[1] = 200.;
    owner.movement.vertical = -2.;
    owner.movement.forward = 3.;
    owner.tp = 20;
    battle
}

fn buttons(attack: bool, technique: bool) -> BattleInput {
    let button = |pressed| ButtonInput {
        pressed,
        held: pressed,
        ..Default::default()
    };
    BattleInput::from(ControlInput {
        attack: button(attack),
        technique: button(technique),
        ..ControlInput::neutral(ActorId(0))
    })
}

#[track_caller]
fn assert_command(battle: &Battle, pending: Option<crate::ActionKey>, tp: u16, uses: u16) {
    let actor = ActorId(0);
    let target = pending.map(|_| ActorId(1));
    assert_eq!(battle.pending_technique(actor), pending);
    assert_eq!(battle.pending_technique_target(actor), target);
    assert_eq!(
        battle.pending_technique_issuer(actor),
        pending.map(|_| crate::ControllerPort::One)
    );
    assert_eq!(battle.actors[0].tp, tp);
    assert_eq!(battle.technique_uses(actor, TechniqueId(185)), Some(uses));
}

#[test]
fn falling_queue_targets_the_live_opponent_and_pays_once() -> Result<()> {
    for mode in [Control::Manual, Control::SemiAuto, Control::Auto] {
        let mut battle = fixture(mode);
        assert!(!battle.queue_technique_target(ActorId(0), DIVE, ActorId(0))?);
        assert_command(&battle, None, 20, 49);
        assert!(battle.queue_technique(ActorId(0), DIVE)?);
        step_idle(&mut battle, 4)?;
        let action = battle
            .sequences()
            .map(|(_, sequence)| sequence)
            .find(|row| row.action == DIVE)
            .unwrap();
        assert_eq!(action.target, ActorId(1));
        assert_command(&battle, None, 12, 50);
    }
    Ok(())
}

#[test]
fn rejected_falling_queue_is_consumed_without_spending_tp() -> Result<()> {
    for reason in 0..5 {
        let mut battle = fixture(Control::Manual);
        assert!(battle.queue_technique(ActorId(0), DIVE)?);
        assert_command(&battle, Some(DIVE), 20, 49);
        match reason {
            0 => battle.actors[0].position[1] = 0.,
            1 => battle.actors[0].tp = 7,
            2 => {
                battle.actors[0].conditions =
                    crate::conditions::Conditions::new(crate::conditions::Layers {
                        base: ConditionSet::of(&[Condition::Curse]),
                        ..Default::default()
                    })
            }
            3 => {
                battle.learning_members[0].member.forget(TechniqueId(185))?;
            }
            4 => battle.actors[0].position[1] = 175.,
            _ => unreachable!(),
        }
        let tp = battle.actors[0].tp;
        battle.step(BattleInput::default())?;
        assert_command(&battle, None, tp, 49);
    }
    let mut other = fixture(Control::Manual);
    assert!(other.queue_technique(ActorId(0), GROUND)?);
    other.step(BattleInput::default())?;
    assert_eq!(other.pending_technique(ActorId(0)), Some(GROUND));
    Ok(())
}

#[test]
fn queued_dive_waits_for_descent_and_respects_menu_pause() -> Result<()> {
    let mut battle = fixture(Control::Manual);
    assert!(battle.queue_technique(ActorId(0), DIVE)?);
    battle.actors[0].movement.vertical = 5.;
    battle.step(BattleInput::default())?;
    assert_eq!(battle.pending_technique(ActorId(0)), Some(DIVE));
    let position = battle.actors[0].position;
    pause(&mut battle);
    assert_eq!(battle.actors[0].position, position);
    battle.actors[0].movement.vertical = -1.;
    step_idle(&mut battle, 3)?;
    assert_command(&battle, None, 12, 50);
    Ok(())
}

#[test]
fn fresh_aerial_technique_starts_on_the_next_update_and_keeps_falling() -> Result<()> {
    let mut battle = fixture(Control::Manual);
    battle.actors[0].position[1] = 175.001;
    let selected = battle.step(buttons(true, true))?;
    assert_eq!(selected.actors[0].activity, Activity::Approaching);
    assert_command(&battle, None, 20, 49);

    let first = battle.step(BattleInput::default())?;
    let (_, sequence) = battle.runtime[0].task().action().unwrap();
    assert_eq!((sequence.action, sequence.age), (DIVE, 1));
    assert!(
        selected
            .cues
            .iter()
            .chain(&first.cues)
            .all(|cue| !matches!(cue, Cue::TechniqueLinked { .. }))
    );
    assert!(first.actors[0].position[1] < selected.actors[0].position[1]);
    assert_command(&battle, None, 12, 50);

    battle.step(BattleInput::default())?;
    assert_command(&battle, None, 12, 50);
    Ok(())
}

#[test]
fn ordinary_escape_keeps_eligible_fresh_jump_technique_admission() -> Result<()> {
    for mode in [Control::Manual, Control::SemiAuto] {
        let mut combat = fixture(mode);
        let mut escaping = fixture(mode);
        escaping.recognize_escape(false)?;
        assert_eq!(
            escaping.recognize_result(),
            Some(crate::BattleResult::Escaped)
        );
        for tick in 0..4 {
            let combat_frame = combat.step(buttons(false, tick == 0))?;
            let escape_frame = escaping.step(buttons(false, tick == 0))?;
            assert_eq!(escape_frame.actions, combat_frame.actions);
            assert_eq!(escaping.activity(ActorId(0)), combat.activity(ActorId(0)));
            assert_eq!(escaping.actors[0].position, combat.actors[0].position);
        }
        assert!(
            escaping
                .sequences()
                .any(|(_, sequence)| sequence.action == DIVE)
        );
        assert_command(&escaping, None, 12, 50);
    }
    Ok(())
}

#[test]
fn held_aerial_technique_does_not_execute_without_a_fresh_edge() -> Result<()> {
    let mut battle = fixture(Control::Manual);
    let mut input = buttons(false, false);
    input.controllers[0].technique.held = true;
    battle.step(input)?;
    assert_eq!(battle.activity(ActorId(0)), Activity::Jumping);
    assert_command(&battle, None, 20, 49);
    Ok(())
}

#[test]
fn rebound_allows_one_queued_aerial_technique_from_breakfall() {
    for (enabled, tp, uses) in [(false, 20, 49), (true, 12, 50)] {
        let mut battle = fixture(Control::Manual);
        battle.actors[0].equipment.control_ex.rebound = enabled;
        battle.set_task(
            0,
            crate::state::ActorTask::Mobility(crate::mobility::Mobility::Breakfall),
        );
        assert!(battle.queue_technique(ActorId(0), DIVE).unwrap());
        let position = battle.actors[0].position;
        let paused = pause(&mut battle);
        assert_command(&battle, Some(DIVE), 20, 49);
        assert_eq!(battle.actors[0].position, position);
        assert!(
            !paused
                .cues
                .iter()
                .any(|cue| matches!(cue, Cue::Started { .. }))
        );
        let mut started = Vec::new();
        for _ in 0..12 {
            let frame = battle.step(BattleInput::default()).unwrap();
            started.extend(frame.cues.iter().filter_map(|cue| match cue {
                Cue::Started { action, actor, .. } if *actor == ActorId(0) => Some(*action),
                _ => None,
            }));
        }
        assert_command(&battle, None, tp, uses);
        if enabled {
            assert_eq!(started.len(), 1);
            let action = battle.sequence(&started[0]).unwrap();
            assert_eq!(action.action, DIVE);
            assert_eq!(action.target, ActorId(1));
        } else {
            assert!(started.is_empty());
            assert_eq!(battle.activity(ActorId(0)), Activity::Jumping);
        }
    }
}
