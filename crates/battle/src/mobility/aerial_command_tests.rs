use super::*;
use crate::TechniqueId;
use crate::conditions::Condition;
use crate::{Ex, RegalArteFamily, TechniqueCapabilities};

const DIVE: ActionKey = ActionKey(7);
const GROUND: ActionKey = ActionKey(8);

fn fixture(mode: Control) -> Battle {
    let mut prepared = prepared();
    let setup = &mut prepared.resources.actor_setup[PLAYER];
    setup.contact_recovery = true;
    setup.techniques.clear();
    for (key, catalogue, family) in [
        (DIVE, 185, RegalArteFamily::Aerial),
        (GROUND, 176, RegalArteFamily::AntiAir),
    ] {
        let attack = ActionDefinition::attack(crate::tests::attack(90), 8);
        assert_eq!(prepared.resources.actions.insert(attack), key);
        let mut row = crate::tests::technique(key, catalogue);
        row.capabilities = TechniqueCapabilities {
            regal_family: Some(family),
            target: crate::TechniqueTarget::Enemy,
            offensive: true,
            uses_weapon_reach: true,
            ..Default::default()
        };
        setup.techniques.push(row);
    }
    prepared.actors[0].control = mode;
    let prepared = prepared.trained(PLAYER, &[176, 185], &[(185, 49)]).unwrap();
    let mut battle = prepared.finish().unwrap();
    battle.set_task(crate::ActorId(0), ActorTask::Mobility(Mobility::Jump));
    let owner = &mut battle.actors[0];
    owner.set_vertical_motion(200., -2.);
    owner.movement.forward = 3.;
    owner.tp = 20;
    battle
}

fn buttons(attack: bool, technique: bool) -> BattleInput {
    use crate::tests::button;
    BattleInput::from(ControlInput {
        attack: button(attack),
        technique: button(technique),
        assigned_arte: technique.then_some(TechniqueId(185)),
        ..ControlInput::neutral(PLAYER)
    })
}

const OPPONENT: ActorId = ActorId(1);
type Command = (Option<ActionKey>, u16, u16);
const READY: Command = (None, 20, 49);
const QUEUED: Command = (Some(DIVE), 20, 49);
const SPENT: Command = (None, 12, 50);

#[track_caller]
fn command(b: &Battle) -> Command {
    let order = b.pending_technique(PLAYER);
    assert_eq!(b.pending_technique_target(PLAYER), order.map(|_| OPPONENT));
    let port = order.map(|_| crate::ControllerPort::One);
    assert_eq!(b.pending_technique_issuer(PLAYER), port);
    (
        order,
        b.actors[PLAYER].tp,
        b.technique_uses(PLAYER, TechniqueId(185)).unwrap(),
    )
}

#[derive(Debug)]
enum DiveBlock {
    Height(f32),
    LowTp,
    Curse,
    Forgotten,
}
use DiveBlock::*;

commands! {
    falling_queue_targets_the_live_opponent_and_pays_once(
        b[PLAYER] = fixture(mode); mode in [Manual, SemiAuto, Auto]
    ) {
        {} => [!b.queue_technique_target(PLAYER, DIVE, PLAYER)?, command(b) => READY];
        {} => [b.queue_technique(PLAYER, DIVE)?];
        Wait(4) => [
            b.sequences().find(|s| s.action == DIVE).unwrap().target => OPPONENT,
            command(b) => SPENT,
        ];
    }
    rejected_falling_queue_is_consumed_without_spending_tp(b[PLAYER] = fixture(Manual)) {
        {
            for reason in [Height(0.), LowTp, Curse, Forgotten, Height(175.)] {
                let mut dive = fixture(Manual);
                assert!(dive.queue_technique(PLAYER, DIVE)?);
                assert_eq!(command(&dive), QUEUED);
                let owner = &mut dive.actors[PLAYER];
                match reason {
                    Height(y) => owner.position[1] = y,
                    LowTp => owner.tp = 7,
                    Curse => owner.conditions = crate::tests::base_condition(Condition::Curse),
                    Forgotten => { dive.runtime[PLAYER].repertoire.training.as_mut().unwrap().forget(TechniqueId(185))?; }
                }
                let tp = owner.tp;
                dive.idle()?;
                assert_eq!(command(&dive), (None, tp, 49), "{reason:?}");
            }
        } => [b.queue_technique(PLAYER, GROUND)?];
        Tick => [b.pending_technique(PLAYER) => Some(GROUND)];
    }
    queued_dive_waits_for_descent_and_respects_menu_pause(b[PLAYER] = fixture(Manual)) {
        {} => [b.queue_technique(PLAYER, DIVE)?];
        { b.actors[PLAYER].movement.vertical = 5.; }
        Tick [a] => [b.pending_technique(PLAYER) => Some(DIVE)];
        { let position = a.position; } Pause [a] => [a.position => position];
        { b.actors[PLAYER].movement.vertical = -1.; } Wait(3) => [command(b) => SPENT];
    }
    fresh_aerial_technique_starts_on_the_next_update_and_keeps_falling(b[PLAYER] = fixture(Manual)) {
        { b.actors[PLAYER].position[1] = 175.001; }
        buttons(true, true) -> selected[a] => [a.activity => Approaching, command(b) => READY];
        Tick -> first[after] => [after.position[1] < a.position[1], command(b) => SPENT];
        {
            for frame in [&selected, &first] {
                assert_cue!(not frame.cues, Cue::TechniqueLinked { .. });
            }
            let seq = b.actor_sequence(PLAYER).unwrap();
        } => [(seq.action, seq.age) => (DIVE, 1)];
        Tick => [command(b) => SPENT];
    }
    ordinary_escape_keeps_eligible_fresh_jump_technique_admission(
        b[PLAYER] = fixture(mode); mode in [Manual, SemiAuto]
    ) {
        { b.recognize_escape(false)?; } => [b.recognize_result() => Some(crate::BattleResult::Escaped)];
        {
            let mut combat = fixture(mode);
            for tick in 0..4 {
                let input = buttons(false, tick == 0);
                let normal = combat.step(input.clone())?;
                let escaping = b.step(input)?;
                resonance_content::observe!(format_args!("tick {tick}");
                    escaping.actions => normal.actions;
                    b.activity(PLAYER) => combat.activity(PLAYER);
                    b.actors[PLAYER].position => combat.actors[PLAYER].position;
                );
            }
        } => [b.has_sequence(DIVE), command(b) => SPENT];
    }
    held_aerial_technique_does_not_execute_without_a_fresh_edge(b[PLAYER] = fixture(Manual)) {
        {
            let mut input = buttons(false, false);
            input.controllers[0].technique.held = true;
        } input => [b.activity(PLAYER) => Jumping, command(b) => READY];
    }
    rebound_allows_one_queued_aerial_technique_from_breakfall(
        b[PLAYER] = fixture(Manual); (enabled, expected) in [(false, READY), (true, SPENT)]
    ) {
        {
            b.actors[PLAYER].equipment.ex.set(Ex::Rebound, enabled);
            b.set_task(crate::ActorId(0), ActorTask::Mobility(Mobility::Breakfall));
        } => [b.queue_technique(PLAYER, DIVE)?];
        { let position = b.actors[PLAYER].position; }
        Pause [a] -> paused => [command(b) => QUEUED, a.position => position];
        {
            assert_cue!(not paused.cues, Cue::Started { .. });
            let started = b.starts_during(PLAYER, [Wait(12)])?;
            if enabled {
                let seq = b.sequence(&started[0].0).unwrap();
                assert_eq!((seq.action, seq.target), (DIVE, OPPONENT));
            } else {
                assert_eq!(b.activity(PLAYER), Jumping);
            }
        } => [command(b) => expected, started.len() => usize::from(enabled)];
    }
}
