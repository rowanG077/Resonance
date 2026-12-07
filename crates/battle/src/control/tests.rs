use super::*;
use crate::{
    ActionKey, Actor,
    ArteFamily::{Basic, Finisher},
    BattleInput,
    Control::{Auto, Manual, SemiAuto},
    Locomotion::{Run, Stop, Walk},
    NormalAttack::{Neutral, Rising, Thrust},
    PreparedTechnique, ResourceId, Side, TechniqueCapabilities, TechniqueId,
    TechniqueTarget::Enemy,
    tests::{
        action, action_request, assert_close, assert_cue, attack, button, cast, cue_values,
        scenario::{
            Step::{Hold, Pause, Tick, Wait},
            approach, commands, formation,
        },
        technique,
    },
};
use resonance_content::observe;
use std::{iter::repeat_n, sync::Arc};

use resonance_content::scenarios;

const PLAYER: ActorId = ActorId(0);

#[path = "combo_tests.rs"]
mod combo_tests;
#[path = "heavy_tests.rs"]
mod heavy_tests;
#[path = "normal_guard_tests.rs"]
mod normal_guard_tests;
#[path = "paralysis_tests.rs"]
mod paralysis_tests;
#[path = "party_tests.rs"]
mod party_tests;

const FIRST: ActorId = ActorId(1);
const SECOND: ActorId = ActorId(2);
const ARTE: ActionKey = ActionKey(7);
const OPENER: ActionId = ActionId(1);

fn insufficient_tp(cue: &Cue) -> bool {
    use crate::Rejection::InsufficientTp;
    matches!(
        cue,
        Cue::Rejected {
            reason: InsufficientTp,
            ..
        }
    )
}

fn finisher(action: ActionKey, id: u16, hp: u8, requires_overlimit: bool) -> PreparedTechnique {
    let mut row = technique(action, id);
    row.capabilities.family = Some(Finisher);
    row.capabilities.requires_overlimit = requires_overlimit;
    row.capabilities.hp_below_percent = Some(hp);
    row
}

fn prepared(control: Control) -> PreparedBattle {
    let mut prepared = formation(
        0,
        Some(10.),
        [
            (Side::Party, control, [0.; 2]),
            (Side::Enemy, Manual, [100., 0.]),
            (Side::Enemy, Manual, [200., 0.]),
        ],
    );
    let player = &mut prepared.actors[0];
    player.heading = 90.;
    player.move_and_face([1., 0., 0.]);
    player.movement.target_direction = player.movement.direction;
    player.movement.braking = 1.;
    let mut attack = attack(90);
    attack.chain_at = Some(15);
    prepared.resources.actor_setup[0].control = Some(prepared.controls(5., attack));
    prepared
}

fn battle(control: Control) -> Battle {
    prepared(control).finish().unwrap()
}

#[test]
fn hidden_finisher_replaces_the_trained_command_once_and_teaches_a_spell_on_victory() -> Result<()>
{
    let mut prepared = prepared(SemiAuto);
    prepared.actors[1].position[0] = 900.;
    let actor = PLAYER;
    let owner = &mut prepared.actors[0];
    owner.hp = 15;
    owner.equipment.max_tp = 200;
    owner.tp = 200;
    owner.overlimit = crate::OverLimit::active(1000)?;
    let actions = &mut prepared.resources.actions;
    let base = actions.insert(action(6));
    let hidden = actions.insert(crate::ActionDefinition::attack(attack(6), 100));
    let fallback = actions.insert(action(6));
    let spell = actions.insert(cast(1, 40));
    let setup = &mut prepared.resources.actor_setup[0];
    setup.techniques = vec![
        technique(base, 150),
        finisher(hidden, 153, 15, true),
        technique(spell, 124),
        finisher(fallback, 154, 15, false),
    ];
    setup.techniques[1].player_range = [0., 2000.];
    setup.techniques[2].capabilities.spell = true;
    setup.martial_finishers.push(crate::MartialFinisher {
        trigger: crate::MartialTrigger::Overlimit {
            input: TechniqueId(150),
            uses: 100,
            condition: resonance_content::battle_rules::FinisherCondition::LowHp {
                maximum_hp_percent: 15,
            },
        },
        output: hidden,
        learn_on_victory: Some(TechniqueId(124)),
    });
    setup.martial_finishers.push(crate::MartialFinisher {
        trigger: setup.martial_finishers[0].trigger.clone(),
        output: fallback,
        learn_on_victory: None,
    });
    let mut battle = prepared
        .trained(actor, &[150], &[(150, 100), (153, 0), (124, 0), (154, 0)])?
        .finish()?;
    // At 15% the trigger passes, but the output requires strictly less HP.
    assert_eq!(battle.technique_readiness(actor, base), Ok(base));
    battle.actors[0].hp = 14;
    assert_eq!(battle.technique_readiness(actor, base), Ok(hidden));
    assert!(battle.technique_readiness(actor, hidden).is_err());
    let command = assigned(TechniqueId(150));
    // Both ordinary fighters and dolls keep the finisher's longer reach after Over Limit ends.
    for battle_form in [false, true] {
        let mut expiring = battle.clone();
        expiring.prepared.actor_setup[0].battle_form = battle_form;
        expiring.actors[0].overlimit = crate::OverLimit::active(2)?;
        expiring.step(command.into())?;
        expiring.play(Wait(2))?;
        assert_eq!(expiring.technique_uses(actor, TechniqueId(153)), Some(1));
        assert_eq!(expiring.actors[0].position[0], 0.);
    }
    battle.step(command.into())?;
    battle.play(Wait(20))?;
    assert_eq!(battle.actors[0].position[0], 0.);
    assert_eq!(battle.actors[0].tp, 100);
    assert!(!battle.actors[0].overlimit.is_active());
    assert_eq!(battle.technique_uses(actor, TechniqueId(153)), Some(1));
    assert_eq!(battle.technique_uses(actor, TechniqueId(150)), Some(100));
    battle.actors[0].overlimit = crate::OverLimit::active(1000)?;
    // As with Presea's two Beast finishers, the used winner blocks a lower priority move.
    assert_eq!(battle.attack_finisher(actor, base), None);
    battle.prepared.actor_setup[0].martial_finishers.swap(0, 1);
    assert_eq!(battle.attack_finisher(actor, base), Some(fallback));
    assert!(battle.technique_readiness(actor, spell).is_err());
    battle.terminal.result = Some(crate::BattleResult::Victory);
    battle.retire_combat()?;
    assert!(battle.technique_readiness(actor, spell).is_ok());
    assert!(battle.technique_readiness(actor, hidden).is_err());
    Ok(())
}

#[test]
fn button_finisher_checks_output_requirements_in_addition_to_the_trigger() -> Result<()> {
    let mut prepared = prepared(Manual);
    let output = prepared.resources.actions.insert(action(6));
    let setup = &mut prepared.resources.actor_setup[0];
    setup.techniques.push(finisher(output, 153, 50, true));
    setup.martial_finishers.push(crate::MartialFinisher {
        trigger: crate::MartialTrigger::Buttons {
            hp_below_percent: 60,
            weapon: None,
            unless_equipped: None,
        },
        output,
        learn_on_victory: None,
    });
    let mut battle = prepared.finish()?;
    let buttons = player_buttons(true, true, true, [0, 0]).controllers[0];
    let mut cues = Vec::new();
    battle.actors[0].hp = 49;
    assert!(!battle.try_button_finisher(buttons, &mut cues)?);
    battle.actors[0].overlimit = crate::OverLimit::active(1000)?;
    battle.actors[0].hp = 50;
    assert!(!battle.try_button_finisher(buttons, &mut cues)?);
    battle.actors[0].hp = 49;
    assert!(battle.try_button_finisher(buttons, &mut cues)?);
    assert!(battle.used_finishers.contains(&(PLAYER, output)));
    Ok(())
}

fn open_arena(battle: &mut Battle) {
    for (actor, x) in battle.actors[1..].iter_mut().zip([10_000., 20_000.]) {
        actor.position[0] = x;
    }
}

fn binding(clip: u16) -> MotionBinding {
    MotionBinding {
        model: ResourceId(7),
        clip,
    }
}

fn motions([walk, run, stop, landing]: [u16; 4]) -> ControlMotions {
    let [walk, run, stop, landing] = [walk, run, stop, landing].map(binding);
    ControlMotions {
        walk,
        run,
        stop,
        landing,
    }
}

fn missing_motions() -> ControlMotions {
    motions([99; 4])
}

fn arena(mode: Control, motions: Option<ControlMotions>) -> Result<Battle> {
    let mut setup = prepared(mode);
    if let Some(set) = motions {
        setup.resources.control_mut(0).motions = Some(set);
    }
    let mut b = setup.finish()?;
    open_arena(&mut b);
    Ok(b)
}

fn braking() -> Result<Battle> {
    let mut b = arena(Manual, Some(motions([2, 19, 18, 18])))?;
    let mut model = crate::tests::model_definition(7, [(0, 60.), (2, 20.), (18, 20.), (19, 20.)]);
    model.idle_motions = [Some(0), None];
    model.reactions.walk = Some(2);
    model.reactions.run = Some(19);
    model.reactions.stopping = Some(18);
    b.set_models(crate::tests::models(
        &b.actors,
        [Some(Arc::new(model)), None, None],
    )?);
    b.play(Hold(run(80), 24))?;
    b.step(neutral())?;
    Ok(b)
}

commands! {
    locomotion_updates_walk_run_acceleration_and_live_speed(
        b[PLAYER] = arena(mode, Some(missing_motions()))?; mode in [Manual, SemiAuto]
    ) {
        {
            b.set_diagnostics(Default::default());
            b.actors[PLAYER].equipment.speed_multiplier = 1.1;
            b.actors[PLAYER].body.scale = 1.25;
        } run(25), run(30) [p] => [p.movement.locomotion => Walk];
        { assert_close(p.movement.forward, 6.875, 0.001); }
        run(80) [p] => [p.movement.locomotion => Run, p.movement.forward => 5.5];
        Hold(run(80), 20) [p] => [p.movement.forward => 11.];
        {
            let position = p.position[0];
            b.actors[PLAYER].equipment.speed_multiplier = 1.;
        }
        run(80) [p] => [p.movement.forward => 10., p.position[0] - position => 10.];
        { b.enter_idle(PLAYER); }
        run(80) [p] => [p.movement.locomotion => Run, p.movement.forward => 5.5, !b.is_diagnostic()];
    }

    held_reversal_resumes_running_after_braking(
        b[PLAYER] = arena(mode, None)?; mode in [Manual, SemiAuto]
    ) {
        {
            b.play(Hold(run(80), 24))?;
            let stop = [0, -80, -80, -80].map(|x| (run(x), Stop));
            b.trace_actor(PLAYER, stop, |a| a.movement.locomotion)?;
            let reversed = b.drive_until(20, |_, _| run(-80), |b, _| {
                b.actors[PLAYER].movement.locomotion != Stop
            })?;
        } [p] => [
            reversed.actors[PLAYER].movement.locomotion => Locomotion::Idle,
            b.activity(PLAYER) => Activity::Recovering,
        ];
        { let original = (p.position, p.hp); }
        run(-80) [p] => [b.activity(PLAYER) => Activity::Idle, (p.position, p.hp) => original];
        run(-80) [p] => [p.movement.locomotion => Run, p.movement.forward > 5.];
    }

    stopped_speed_waits_for_the_stop_pose_before_idle_initialization(b[PLAYER] = braking()?) {
        {
            let mut attack = b.clone();
            attack.step(neutral())?;
            let p = &attack.actors[PLAYER];
            let x = p.position[0];
            let stride = p.movement.forward;
        } => [p.movement.locomotion => Stop, stride > 0.];
        {
            let mut semi = attack.clone();
            semi.actors[PLAYER].control = SemiAuto;
            semi.actors[FIRST].position[0] = x - 1000.;
            let stop = semi.step(strike())?;
        } => [stop.targets[0] => Some(FIRST), stop.actors[PLAYER].movement.locomotion => Stop];
        { attack.step(strike())?; } => [attack.actors[PLAYER].position[0] => x + stride];
        { attack.step(neutral())?; } => [
            attack.activity(PLAYER) => Activity::Action, attack.actors[PLAYER].position[0] => x + stride,
            attack.actors[PLAYER].movement.forward_step => stride,
        ];
        {
            let reverse = |_: &Battle, _| run(-80);
            b.drive_until(32, reverse, |b, _| b.actors[PLAYER].movement.forward == 0.)?;
        } [p] => [p.movement.locomotion => Stop];
        {
            let (position, hp) = (p.position, p.hp);
            b.drive_until(60, reverse, |b, _| {
                let pose = b.motion(PLAYER);
                assert_eq!(b.actors[PLAYER].position, position);
                assert_eq!(b.actors[PLAYER].hp, hp);
                let done = b.activity(PLAYER) == Activity::Recovering;
                assert_eq!(pose.clip, if done { 0 } else { 18 });
                done
            })?;
        }
        run(-80) [p] => [b.activity(PLAYER) => Activity::Idle, p.position => position];
        run(-80) [p] => [p.movement.locomotion => Run, p.position[0] < position[0]];
    }

    locomotion_keeps_airborne_momentum_and_resumes_run_after_guard(b[PLAYER] = battle(Manual)) {
        {
            let p = &mut b.actors[PLAYER];
            p.position[1] = 100.;
            p.movement.forward = 3.;
            p.movement.vertical = 2.;
            p.movement.gravity = 0.;
        }
        run(-80) [p] => [
            p.position => [3., 102., 0.], p.movement.forward => 3., p.movement.direction => [1., 0., 0.],
        ];
        { *b = battle(Manual); }
        Hold(player_buttons(false, false, true, [80, 0]), 40), Hold(run(80), 4) [p] => [
            !p.guard.active, p.movement.locomotion => Run, p.movement.forward > 5.,
        ];
    }
}

#[test]
fn locomotion_reversal_brakes_before_turning_and_quick_turn_releases_stop() -> Result<()> {
    for (heading, stick) in [(90.00002, -80), (-90.00002, 80)] {
        let mut b = battle(Manual);
        let owner = &mut b.actors[PLAYER];
        owner.heading = heading;
        let facing = [heading.signum(), 0., 0.];
        owner.move_and_face(facing);
        owner.movement.target_direction = facing;
        b.step(run(stick))?;
        let owner = &b.actors[PLAYER];
        assert_eq!(owner.movement.locomotion, Run);
        assert_close(owner.heading, heading - 22.5, 0.001);
        #[cfg(feature = "test-support")]
        {
            let mut saved = serde_json::to_value(crate::FixtureMotion::observe(owner))?;
            let mut restored = battle(Manual);
            for origin in [Some(heading), None] {
                if origin.is_none() {
                    saved.as_object_mut().unwrap().remove("ground_turn_origin");
                }
                restored.restore_fixture_motion(PLAYER, serde_json::from_value(saved.clone())?)?;
                assert_eq!(restored.actors[PLAYER].movement.ground_turn_origin, origin);
            }
        }
    }

    let mut short = battle(Manual);
    short.step(run(80))?;
    short.step(run(-80))?;
    assert_eq!(short.actors[PLAYER].movement.locomotion, Walk);
    assert!(short.actors[PLAYER].movement.direction[0] > 0.);
    short.step(run(-80))?;
    assert!(short.actors[PLAYER].movement.direction[0] < 0.);
    for (quick, after) in [(false, Stop), (true, Walk)] {
        let mut b = arena(Manual, None)?;
        b.actors[PLAYER].equipment.quick_turn = quick;
        b.play(Hold(run(80), 24))?;
        b.step(run(-80))?;
        assert_eq!(b.actors[PLAYER].movement.locomotion, Stop);
        let position = b.actors[PLAYER].position[0];
        b.step(run(-80))?;
        let p = &b.actors[PLAYER];
        assert_eq!(p.movement.locomotion, after);
        assert!(if quick {
            p.position[0] < position
        } else {
            p.position[0] > position
        });
        if !quick {
            b.play(Hold(neutral(), 20))?;
            assert_eq!(b.actors[PLAYER].movement.locomotion, Locomotion::Idle);
        }
    }
    Ok(())
}

fn companion_policy(technique: u8) -> crate::CompanionDefinition {
    crate::tests::companion_profile(
        [3, 6, technique],
        [crate::PolicyLimits {
            tp_reserve_percent: 30,
            healing_threshold_percent: 65,
            buff_max_level_advantage: 8,
            idle_tp_reserve_percent: 30,
        }; 8],
    )
}

fn companion_prepared(colette: bool) -> PreparedBattle {
    let mut candidate = prepared(Auto);
    let action = if colette {
        crate::ActionDefinition::attack(attack(30), 5)
    } else {
        cast(30, 5)
    };
    candidate.resources.actions.insert(action);
    let setup = &mut candidate.resources.actor_setup[0];
    setup.companion = Some(companion_policy(if colette { 2 } else { 5 }));
    let caps = TechniqueCapabilities {
        family: Some(Basic),
        spell: !colette,
        offensive: true,
        chains_without_contact: colette,
        target: Enemy,
        ..Default::default()
    };
    setup.techniques = vec![arte(ARTE, 1, [400., 500.], caps)];
    crate::companion::tests::inert_decision(&mut candidate, PLAYER);
    candidate.actors[0].tp = candidate.actors[0].equipment.max_tp;
    candidate
}

fn companion_battle(colette: bool) -> Battle {
    let mut battle = companion_prepared(colette).finish().unwrap();
    battle
        .start_actor_command(action_request(0, ActionKey(0), 1), &mut vec![])
        .unwrap();
    battle
}

#[test]
fn automatic_chain_requires_contact_then_initializes_once() -> Result<()> {
    for (contact, expected) in [(false, ActionKey(0)), (true, ARTE)] {
        let mut battle = companion_battle(true);
        battle.play(Wait(15))?;
        if contact {
            battle.confirm_actor_contact(PLAYER);
        }
        let tp = battle.actors[0].tp;
        battle.idle()?;
        assert!(battle.has_sequence(expected), "contact {contact}");
        if contact {
            observe!(battle.actors[0].tp => tp, battle.play(Wait(3))?.actors[0].tp => tp - 5);
        }
    }
    Ok(())
}

fn colette_approach(control: Control, normal: NormalAttack, target_x: f32) -> Battle {
    let mut prepared = prepared(control);
    prepared.actors[1].position[0] = target_x;
    prepared.actors[2].position[0] = 1000.;

    let thrust = &mut prepared.resources.control_mut(0).normals[NormalAttack::Thrust as usize];
    thrust.minimum_reach = 320.;
    thrust.reach = 400.;
    let action = prepared.resources.control_mut(0).normals[normal as usize].action;
    let mut companion = companion_policy(2);
    companion.tactics.throws = Some(crate::tests::companion_throws());
    companion.initial_policy = [
        0,
        0,
        crate::companion::PositionStrategy::LongRangeSkills as u8,
    ];
    prepared.resources.actor_setup[0].companion = Some(companion);
    crate::companion::tests::inert_decision(&mut prepared, PLAYER);
    let mut battle = prepared.finish().unwrap();
    battle
        .request_approach(action_request(0, action, 1), FIRST, approach([0., 120.]))
        .unwrap();
    battle
}

commands! {
    running_normals_adapt_to_target_height_in_auto_and_semi_auto(
        b[PLAYER] = colette_approach(initial, Neutral, 600.);
        (initial, mode) in [(Auto, Auto), (SemiAuto, SemiAuto), (SemiAuto, Auto)]
    ) {
        {
            b.idle()?;
            b.set_control_mode(PLAYER, mode)?;
            b.actors[FIRST].position[1] = 120.;
            b.actors[FIRST].position[2] = 12.;
        }
        Tick => [b.approach_normal(PLAYER) => Some(Rising)];
        // All three pursuits turn gradually after the target lands to one side.
        { b.actors[FIRST].position[1] = 0.; }
        Tick [p] => [
            b.approach_normal(PLAYER) => Some(Thrust),
            p.movement.direction[2] > 0. && p.movement.direction[2] < 0.01,
            p.facing_direction => p.movement.direction,
        ];
    }

    running_semi_auto_finishes_its_turn_when_the_new_normal_reaches(
        b[PLAYER] = colette_approach(SemiAuto, Rising, 300.)
    ) {
        {
            b.actors[PLAYER].heading = 0.;
            b.idle()?;
            let heading = b.actors[PLAYER].heading;
            b.idle()?;
            assert_close(b.actors[PLAYER].heading, heading + 45., 0.001);
        } => [b.approach_normal(PLAYER) => Some(Thrust)];
    }

    semi_auto_keeps_a_rising_attack_selected_in_range(
        b[PLAYER] = colette_approach(SemiAuto, Rising, 100.)
    ) {
        { let action = b.controls_for(PLAYER).normals[Rising as usize].action; }
        Tick => [b.approach_normal(PLAYER) => Some(Rising)];
        { let id = wait_for_action(b, action)?; } => [b.action_definition(id) => Some(action)];
    }

    manual_mode_excludes_moving_normal_reevaluation(
        b[PLAYER] = colette_approach(SemiAuto, Neutral, 600.)
    ) {
        {
            b.idle()?;
            // Preserve a moving request across the ordinary control-mode change.
            b.actors[PLAYER].control = Manual;
            b.actors[FIRST].position[1] = 100.;
        }
        Tick => [b.approach_normal(PLAYER) => Some(Neutral)];
    }
}

#[test]
fn selected_semi_auto_normals_reach_oblique_targets_on_the_correct_turn() {
    for (direction_x, start, updates) in [(0.9858558, -9.64804, 6), (-0.9858558, -170.35196, 5)] {
        let mut battle = battle(SemiAuto);
        let owner = &mut battle.actors[0];
        let direction = [direction_x, 0., 0.1675955];
        owner.heading = start;
        for update in 1..=updates {
            assert_eq!(
                Turn::SelectedNormal.toward(owner, direction, 18.),
                update == updates
            );
        }
        assert!(Turn::SelectedNormal.toward(owner, direction, 18.));
        assert_eq!(owner.facing_direction, direction);
    }

    let mut battle = battle(SemiAuto);
    let owner = &mut battle.actors[0];
    for (heading, direction) in [(0., [0., 0., 1.]), (90., [1., 0., 0.])] {
        owner.heading = heading;
        assert!(Turn::SelectedNormal.toward(owner, direction, 18.));
        assert_eq!(owner.facing_direction, direction);
        assert_close(owner.heading, heading, 0.00003);
    }
}

fn hold_target(pressed: bool, paused: bool) -> BattleInput {
    let mut value = neutral();
    value.paused = paused;
    value.controllers[0].target = ButtonInput {
        pressed,
        held: true,
        released: false,
    };
    value
}

fn guard_input() -> BattleInput {
    player_buttons(false, false, true, [0; 2])
}

fn arte_input(catalogue: u16) -> BattleInput {
    player_arte(Some(TechniqueId(catalogue)), [0; 2])
}

fn assigned(id: TechniqueId) -> ControlInput {
    ControlInput {
        assigned_arte: Some(id),
        ..ControlInput::neutral(PLAYER)
    }
}

fn run(x: i8) -> BattleInput {
    input([x, 0], false)
}
fn strike() -> BattleInput {
    input([0; 2], true)
}
fn neutral() -> BattleInput {
    input([0; 2], false)
}

impl Battle {
    fn buffer_first_arte(&mut self) -> Result<crate::BattleFrame> {
        self.step(strike())?;
        self.idle()?;
        self.step(arte_input(1))
    }

    fn press_attack(&mut self, stick: [i8; 2], expected: ActionKey) -> Result<ActionId> {
        self.step(input(stick, true))?;
        wait_for_action(self, expected)
    }
}

fn input(stick: [i8; 2], pressed: bool) -> BattleInput {
    player_buttons(pressed, false, false, stick)
}

fn wait_for_action(battle: &mut Battle, definition: ActionKey) -> Result<ActionId> {
    for _ in 0..32 {
        if let Some((&id, _)) = battle.sequences().find(|(_, s)| {
            s.action == definition
                && s.age > 0
                && matches!(s.definition.execution, crate::ActionExecution::Attack(_))
        }) {
            return Ok(id);
        }
        battle.idle()?;
    }
    anyhow::bail!("action {definition} did not start")
}

fn three_normals(battle: &mut Battle) -> Result<ActionId> {
    battle.press_attack([0; 2], ActionKey(0))?;
    battle.press_attack([80, 0], ActionKey(3))?;
    battle.press_attack([0; 2], ActionKey(0))
}

commands! {
    only_attack_edges_start_and_buffered_neutral_uses_fallback(b = battle(Manual)) {
        {
            let mut held = neutral();
            held.controllers[0].attack.held = true;
        } => [b.step(held)?.actions.is_empty()];
        {
            let first = b.press_attack([0; 2], ActionKey(0))?;
            let chained = b.press_attack([0; 2], ActionKey(4))?;
            assert_ne!(first, chained);
        } => [b.sequence(&first).is_none(), b.actors[0].attack_power => 85];
    }
    permitted_directions_chain_and_limit_prevents_a_fourth_normal(b = battle(Manual)) {
        { let third = three_normals(b)?; } => [b.actors[0].attack_power => 70];
        {
            let next = b.next_action;
        } input([80, 0], true), Wait(20) => [b.sequence(&third).is_some(), b.next_action => next];
    }
    hit_stop_accepts_an_edge_but_menu_pause_discards_it(b = battle(Manual)) {
        {
            let action = b.press_attack([0; 2], ActionKey(0))?;
            let age = b.action_age(action);
            let mut paused = input([80, 0], true);
            paused.paused = true;
        } paused => [b.action_age(action) => age];
        {
            b.actors[0].hit_stop = 3;
        } input([80, 0], true) => [b.action_age(action) => age];
    }
}

#[test]
fn semi_auto_approaches_before_attacking_and_manual_can_attack_at_distance() -> Result<()> {
    let mut semi = battle(SemiAuto);
    semi.actors[1].position[0] = -400.;

    let frame = semi.step(strike())?;
    assert_eq!(frame.actors[0].activity, Activity::Approaching);
    assert!(frame.actions.is_empty());
    assert_eq!(frame.targets[0], Some(FIRST));
    assert!(frame.actors[0].position[0] < 0. && frame.actors[0].movement.forward <= 10.);
    semi.actors[1].position[0] = -100.;

    let action = wait_for_action(&mut semi, ActionKey(0))?;
    assert_eq!(semi.sequence(&action).unwrap().target, FIRST);
    // A ten-unit stride can cross the entire reach of a short attack, on
    // either the opening visit or a later one. The last case lands in reach at full speed.
    for (target_x, steps) in [(5., 1), (25., 3), (32.5, 3)] {
        let mut prepared = prepared(SemiAuto);
        let control = prepared.resources.control_mut(0);
        control.normals[NormalAttack::Neutral as usize].reach = 1.;
        let mut narrow = prepared.finish()?;
        narrow.actors[1].position[0] = target_x;
        for fighter in &mut narrow.actors[..2] {
            fighter.body.collider = Some(crate::Collider::sphere(1.));
        }
        narrow.step(strike())?;
        for _ in 1..steps {
            narrow.idle()?;
        }
        assert!(narrow.body_gap(PLAYER, FIRST) <= 1.);
        if target_x == 32.5 {
            assert_eq!(narrow.actors[0].movement.forward_step, 10.);
        }
        wait_for_action(&mut narrow, ActionKey(0))?;
    }
    let mut manual = battle(Manual);
    manual.actors[1].position[0] = -1000.;

    manual.press_attack([0; 2], ActionKey(0))?;
    observe!(manual.actors[0].position[0] => 0., manual.actors[0].facing_direction => [1., 0., 0.]);

    for mode in [Manual, SemiAuto] {
        let mut turning = battle(mode);
        turning.actors[1].position[0] = 1000.;
        turning.play(Hold(run(-80), 4))?;
        let heading = turning.actors[0].heading;
        let selected = turning.step(input([-80, 0], true))?;
        if mode == SemiAuto {
            assert_eq!(selected.actors[0].heading, heading);
            continue;
        }
        assert_eq!(selected.actors[0].heading, heading - 22.5);
        let x = selected.actors[0].position[0];
        let turns = repeat_n((neutral(), (x, true)), 2);
        turning.trace(turns, |_, frame| {
            (frame.actors[0].position[0], frame.actions.is_empty())
        })?;
        wait_for_action(&mut turning, ActionKey(3))?;
    }
    Ok(())
}

scenarios! {
    automatic_approach_can_admit_an_attack_without_optional_body_volumes(b = battle(SemiAuto)) {
        {
            for actor in &mut b.actors {
                actor.body.collider = None;
            }
            b.press_attack([0; 2], ActionKey(0))?;
        } => [b.actors[0].position => [0.; 3]];
    }
}

#[test]
fn command_target_projection_does_not_consume_controller_navigation() -> Result<()> {
    let mut prepared = prepared(Manual);
    let attack = prepared.resources.actions.insert(action(6));
    prepared.resources.actor_setup[0]
        .techniques
        .push(technique(attack, 150));
    let mut battle = prepared.finish()?;
    let owner = PLAYER;
    let ordinary = battle.target(owner);
    battle.select_command_target(owner, owner, TechniqueId(150), Some(SECOND), 0)?;
    let update = battle.snapshot().update;
    let selected = (Some(owner), Some(SECOND), ordinary, update);
    let directions = [-1, 1, -1].map(|direction| {
        let mut sample = neutral();
        sample.controllers[0].target_step = direction;
        (sample, selected)
    });
    battle.trace(directions, |battle, frame| {
        (
            frame.target_selector,
            frame.targets[owner.index()],
            battle.target(owner),
            frame.update,
        )
    })?;
    battle.clear_command_target();
    assert_eq!(battle.snapshot().target_selector, None);
    assert_eq!(battle.snapshot().targets[owner.index()], ordinary);
    battle.actors[2].availability = crate::ActorAvailability::Dead;
    assert_eq!(
        battle.select_command_target(owner, owner, TechniqueId(150), Some(SECOND), 0)?,
        Some(FIRST)
    );
    Ok(())
}

#[test]
fn target_navigation_cycles_live_targets_and_drops_unavailable_choices() -> Result<()> {
    let owner = PLAYER;
    let mut parked = prepared(Manual).with_arena_boundary().finish()?;
    parked.actors[1].side = Side::Party;
    parked.actors[1].position[0] = 300.;
    parked.actors[2].position[0] = 1800.;
    parked.runtime[0].target = FIRST;
    let expected = (Some(FIRST), [885., 0., 0.]);
    parked.trace(repeat_n((neutral(), expected), 2), |b, _| {
        (b.target(owner), b.actors[2].position)
    })?;
    assert_eq!(
        parked.select_target_step(owner, Some(FIRST), 0),
        Some(SECOND)
    );
    parked.actors[1].availability = crate::ActorAvailability::Dead;
    parked.step(neutral())?;
    assert_eq!(parked.target(owner), Some(SECOND));

    let mut battle = battle(Manual);
    battle.actors[1].position[0] = 10.;
    battle.actors[2].position[0] = 20.;
    let mut selected = Some(FIRST);
    for expected in [SECOND, FIRST, SECOND] {
        selected = battle.select_target_step(owner, selected, 1);
        assert_eq!(selected, Some(expected));
    }
    battle.check_steps([(5., SECOND), (20., FIRST)], |battle, &x| {
        battle.actors[2].position[0] = x;
        Ok(battle.select_target_step(owner, None, 0).unwrap())
    })?;
    battle.actors[2].availability = crate::ActorAvailability::Dead;
    selected = battle.select_target_step(owner, selected, 0);
    assert_eq!(selected, Some(FIRST));
    battle.actors[1].availability = crate::ActorAvailability::Dead;
    assert_eq!(battle.select_target_step(owner, selected, 1), None);
    Ok(())
}

fn release_target() -> BattleInput {
    let mut tap = neutral();
    tap.controllers[0].target.released = true;
    tap
}

commands! {
    selected_ground_normal_finishes_its_turn_and_attacks_the_current_target(
        b[PLAYER] = battle(mode);
        (mode, initial_heading) in [(Manual, 0.), (SemiAuto, 0.), (SemiAuto, 90.)]
    ) {
        {
            b.actors[PLAYER].heading = initial_heading;
            b.actors[SECOND].position[0] = -200.;
            let mut attack = strike();
            attack.controllers[0].target = button(true);
        } attack -> selection[owner] => [
            selection.actions.is_empty(),
        ];
        {
            for defeated in [false, true] {
                let mut active = b.clone();
                let mut change = release_target();
                if defeated {
                    active.actors[FIRST].hp = 0;
                    active.enter_death(FIRST, &mut Vec::new());
                    active.retarget_after_defeat(FIRST)?;
                    change = neutral();
                }
                // Finish any turn already in progress before starting the swing.
                let mut heading = owner.heading;
                while heading < 90. {
                    heading += 22.5;
                    let turn = active.step(std::mem::take(&mut change))?;
                    resonance_content::observe!(
                        turn.targets[0] => Some(SECOND), turn.actors[PLAYER].heading => heading,
                        turn.actions.is_empty()
                    );
                }
                let opening = active.step(change)?;
                // A tap on the opening update preserves that update's facing.
                if initial_heading == 90. && !defeated {
                    assert_eq!(opening.actors[PLAYER].heading, initial_heading);
                }
                let (_, swing) = active.actor_sequence(PLAYER).expect("normal after the turn");
                resonance_content::observe!(
                    swing.action => ActionKey(0), swing.target => SECOND,
                    active.target(PLAYER) => Some(SECOND)
                );
            }
        } => [selection.targets[0] => Some(FIRST)];
    }
    target_tap_avoids_current_and_held_selector_freezes_actor_time(b[PLAYER] = battle(Manual)) {
        {
            let changed = |target| [Cue::TargetChanged { actor: PLAYER, target }];
        } release_target() -> tap => [tap.targets[0] => Some(SECOND), tap.cues => changed(SECOND)];
        {
            b.actors[PLAYER].reaction.protection.armor(90);
            let opened = b.drive_until(16, |_, i| hold_target(i == 0, false), |_, frame| {
                assert_cue!(not frame.cues, Cue::TargetChanged { .. });
                frame.target_selector.is_some()
            })?;
        } [owner] => [opened.target_selector => Some(PLAYER), b.snapshot().target_selector => Some(PLAYER)];
        {
            let clock = b.snapshot().update;
            let remaining = owner.reaction.protection.remaining;
            let position = owner.position;
            b.actors[PLAYER].hp = 39;
            let mut select = hold_target(false, false);
            select.controllers[0].target_step = -1;
        } select -> f[player] => [
            f.update => clock, player.reaction.protection.remaining => remaining,
            player.position => position, f.targets[0] => Some(FIRST), f.cues => changed(FIRST),
        ];
        Tick -> f[player] => [
            f.target_selector => None, f.targets[0] => Some(FIRST), f.update => clock,
            player.reaction.protection.remaining => remaining,
        ];
        { assert_cue!(not f.cues, Cue::TargetChanged { .. }); }
        Pause -> f[player] => [f.update => clock, player.reaction.protection.remaining => remaining];
        Tick -> f[player] => [f.update > clock, player.reaction.protection.remaining < remaining];
    }
}

commands! {
    bad_controller_input_is_rejected_before_mutation(b = battle(Manual)) {
        {
            let mut duplicate = strike();
            duplicate.controllers.push(duplicate.controllers[0]);
        } => [b.step(duplicate).is_err(), b.next_action => 1, b.step(strike()).is_ok()];
    }
    victory_keeps_target_hold_clock_without_opening_a_selector(b = battle(SemiAuto)) {
        {
            b.terminal.result = Some(crate::BattleResult::Victory);
            for visit in 0..12 {
                b.step(hold_target(visit == 0, false))?;
                assert!(b.target_selector.is_none());
            }
        } => [b.controller(PLAYER).unwrap().target_ticks => 12, !b.decision_ready(PLAYER)];
    }
    victory_input_stops_at_result_controller_retirement(b = battle(SemiAuto)) {
        {
            b.terminal.result = Some(crate::BattleResult::Victory);
            b.retire_combat()?;
            b.runtime[0].control = None;
            let position = b.actors[0].position;
        } input([80, 0], true) -> frame => [
            frame.actors[0].position => position, frame.actors[0].activity => Activity::Idle,
            frame.actions.is_empty(), b.runtime[0].control.is_none(),
        ];
    }
    result_poses_are_not_replaced_by_companion_ai(b = companion_battle(false)) {
        {
            let owner = PLAYER;
            b.terminal.result = Some(crate::BattleResult::Victory);
            b.retire_combat()?;
            b.reset_result_actor(owner)?;
            b.runtime[0].idle_timer = 10;
            b.play_victory_pose(owner, binding(1))?;
        } Wait(20) => [b.sequences().next().is_none(), b.activity(PLAYER) => Activity::Idle];
    }
    prepared_input_remains_valid_after_result_controller_retirement(b = battle(Manual)) {
        { b.recognize_escape(false)?; } =>
            [b.recognize_result() => Some(crate::BattleResult::Escaped)];
        {
            b.retire_combat()?;
            // Result construction replaces this mutable controller; its immutable
            // device binding still belongs to the same prepared generation.
            b.runtime[0].control = None;
            let before = b.snapshot();
        } input([80, 0], true) -> frame => [
            frame.actors[0].position => before.actors[0].position, b.next_action => 1,
            b.runtime[0].control.is_none(),
        ];
        {
            let mut unknown = neutral();
            unknown.controllers[0].actor = FIRST;
        } => [b.step(unknown).is_err()];
    }
}

fn airborne_chain() -> Result<Battle> {
    let mut p = shortcuts_prepared(Manual);
    p.resources.control_mut(0).motions = Some(missing_motions());
    let owner = &mut p.actors[PLAYER];
    owner.position[1] = 200.;
    owner.movement.gravity = crate::movement::GRAVITY;
    owner.equipment.combo_traits.aerial_arte = true;
    p.resources.actor_setup[PLAYER].techniques[0]
        .capabilities
        .aerial = true;
    p.actors[FIRST].body.collider = Some(crate::Collider::sphere(0.1));
    let mut hit = crate::tests::hit();
    hit.hitstun = 20;
    hit.power = crate::Power::Fixed(5);
    let contact = crate::tests::fixed_melee(hit, 120., 0.1);
    *p.attack_mut(5) = crate::PreparedAttack {
        chain_at: Some(1),
        events: vec![
            (0, crate::AttackEvent::strike(contact.clone(), 30)),
            (45, crate::AttackEvent::strike(contact, 1)),
        ],
        recovery: 2,
        ..attack(45)
    };
    let mut martial = p.action_mut(5).clone();
    martial.normal = None;
    martial.tp_cost = 4;
    p.resources.actions.entries[7] = Arc::new(martial);
    p.finish()
}

scenarios! {
    landing_cancels_the_airborne_attack_and_finishes_recovery(
        b = airborne_chain()?; chain in [false, true]
    ) {
        {
            let mut cues = vec![];
            b.start_control_normal(PLAYER, NormalAttack::AerialSlash, &mut cues)?;
            let normal = cue_values!(cues, Cue::Started { action, .. } => *action).next().unwrap();
        } => [b.actors[PLAYER].movement.airborne_action];
        {
            let mut id = normal;
            let mut crosses_floor = false;
            let landing = b.drive_until(60, |b, i| {
                let a = &b.actors[PLAYER];
                crosses_floor = a.position[1] + a.movement.vertical < 0.;
                player_buttons(false, chain && i == 1, false, [0; 2])
            }, |b, frame| {
                let height = frame.actors[PLAYER].position[1];
                for action in frame.started_actions(PLAYER) {
                    resonance_content::observe!(
                        chain, b.action_definition(action) => Some(ARTE),
                        height > crate::movement::GROUND_TOLERANCE, b.sequence(&normal).is_none()
                    );
                    id = action;
                }
                let hits = frame.count_cues(|cue| matches!(cue, Cue::Hit {
                    actor: FIRST, source: crate::ContactSource::Melee { action, .. }, ..
                } if *action == id));
                assert_eq!(hits, usize::from(height <= 0.1), "only the final airborne visit hits");
                height <= 0.1
            })?;
            let a = &landing.actors[PLAYER];
            let landing_pose = landing.model_requests.iter().any(|r| matches!(r,
                crate::ModelRequest::Play { actor: PLAYER, motion, pose }
                    if *motion == missing_motions().landing && pose.rate == 0.4
                        && pose.blend == 6 && !pose.restart
            ));
        } => [
            crosses_floor, landing.actors[FIRST].hp => 45, id != normal => chain,
            a.normal_landing_attack => !chain, b.action_recovery_remaining(id).is_some() => !chain,
            landing_pose => !chain,
            a.activity => if chain { Activity::Action } else { Activity::Recovering },
            !a.movement.airborne_action,
        ];
        {
            let mut grounded_hits = 0;
            let mut portrait_edges = Vec::new();
            b.drive_until(60, |_, _| input([80, 0], !chain), |b, f| {
                for _ in f.hits_on(FIRST) {
                    assert!(chain);
                    assert_eq!(f.actors[PLAYER].position[1], 0.);
                    grounded_hits += 1;
                }
                if !chain && let Some(n @ (2 | 3)) = b.action_recovery_remaining(id) {
                    portrait_edges.push((n, f.actors[PLAYER].normal_landing_attack));
                }
                if b.action_age(id).is_none() {
                    return true;
                }
                assert_eq!(b.next_action, id.0 + 1, "landing cannot chain an attack");
                false
            })?;
            // The final chain visit precedes the two authored recovery updates.
        } => [grounded_hits => u8::from(chain), chain || portrait_edges == [(3, true), (2, false)]];
    }
}

#[test]
fn target_projection_keeps_perspective_depth() {
    let camera = crate::CameraPose {
        eye: [0., 0., 1000.],
        focus: [0.; 3],
        pitch: 0.,
        yaw: 0.,
        radius: 1000.,
    };
    assert_eq!(project_screen_x(camera, [0., 10., 0.]), 320.);
    assert!(project_screen_x(camera, [50., 10., 700.]) > project_screen_x(camera, [100., 10., 0.]));
}

fn player_buttons(attack: bool, technique: bool, guard: bool, stick: [i8; 2]) -> BattleInput {
    BattleInput::from(ControlInput {
        attack: button(attack),
        assigned_arte: technique.then_some(TechniqueId(1)),
        technique: button(technique),
        guard: button(guard),
        stick,
        ..ControlInput::neutral(PLAYER)
    })
}

fn player_arte(id: Option<TechniqueId>, stick: [i8; 2]) -> BattleInput {
    let mut input = player_buttons(false, id.is_some(), false, stick);
    input.controllers[0].assigned_arte = id;
    input
}

fn arte(
    action: ActionKey,
    catalogue: u16,
    range: [f32; 2],
    capabilities: TechniqueCapabilities,
) -> PreparedTechnique {
    PreparedTechnique {
        player_range: range,
        ai_range: range,
        capabilities,
        ..technique(action, catalogue)
    }
}

fn shortcuts_prepared(control: Control) -> PreparedBattle {
    let mut prepared = prepared(control);
    let capabilities = TechniqueCapabilities {
        family: Some(Basic),
        uses_weapon_reach: true,
        ..Default::default()
    };
    for catalogue in [1, 35, 34, 4] {
        let action = prepared
            .resources
            .actions
            .insert(crate::ActionDefinition::attack(attack(90), 4));
        let row = arte(action, catalogue, [0., 800.], capabilities);
        prepared.resources.actor_setup[0].techniques.push(row);
    }
    prepared
}

fn shortcuts_battle(control: Control) -> Battle {
    shortcuts_prepared(control).finish().unwrap()
}

commands! {
    held_guard_survives_countdown_and_hit_stop_then_allows_attack(
        b[PLAYER] = battle(mode); mode in [Manual, SemiAuto]
    ) {
        {
            for (hit_stop, x) in [(0, 6.), (2, 0.)] {
                let mut p = prepared(mode);
                p.actors[PLAYER].movement.forward = 6.;
                p.actors[PLAYER].hit_stop = hit_stop;
                let mut rows = vec![(guard_input().into(), (x, false))];
                rows.extend((1..hit_stop).map(|_| (Tick, (x, false))));
                rows.push((Tick, (x + 6., true)));
                p.finish()?.trace_actor(PLAYER, rows, |a| (a.position[0], a.guard.active))?;
            }
            b.set_diagnostics(Default::default());
            let guarded_strike = player_buttons(true, false, true, [0; 2]);
        } guard_input() -> selected[a] => [a.activity => Activity::Guarding, !a.guard.active];
        {
            let mut tap = b.clone();
            let held = &tap.idle()?.actors[PLAYER];
        } => [held.guard.active];
        {
            if mode == SemiAuto {
                let mut approach = tap.clone();
                approach.actors[FIRST].position[0] = -400.;
                let frame = approach.step(guarded_strike.clone())?;
                let player = &frame.actors[PLAYER];
                resonance_content::observe!(
                    frame.targets[0] => Some(FIRST), player.activity => Activity::Approaching,
                    player.position => held.position, player.heading != held.heading,
                    approach.step(guard_input())?.actors[PLAYER].movement.locomotion => Stop
                );
            }
            let countdown = 1..crate::guard::BLOCK_RECOVERY_TICKS;
            tap.trace_actor(PLAYER, countdown.map(|_| (Tick, Activity::Guarding)), |a| a.activity)?;
        } => [tap.idle()?.actors[PLAYER].activity => Activity::Idle];
        Pause -> f[a] => [f.update => selected.update, !a.guard.active];
        guard_input() -> _f[a] => [a.guard.active];
        Hold(guard_input(), 40) [owner] => [owner.guard.active];
        { let position = owner.position; }
        player_buttons(false, false, true, [80, 0]) [owner] => [owner.position => position];
        {
            b.actors[PLAYER].hit_stop = 2;
            let held = (Tick, (Activity::Guarding, true));
            let released = (Tick, (Activity::Idle, false));
            b.trace_actor(PLAYER, [held.clone(), held, released], |a| (a.activity, a.guard.active))?;
            b.step(guard_input())?;
            b.step(guarded_strike)?;
            wait_for_action(b, ActionKey(0))?;
        } [owner] => [!owner.guard.active, !b.is_diagnostic()];
    }
}

#[test]
fn resolved_artes_take_priority_over_attack_and_guard_and_pay_tp_once() -> Result<()> {
    for (stick, catalogue, selected) in [
        ([48, 48], 1, 7),
        ([-49, 48], 4, 10),
        ([80, 49], 35, 8),
        ([-80, -49], 34, 9),
    ] {
        let mut b = shortcuts_battle(Manual);
        let mut pressed = player_buttons(true, true, true, stick);
        pressed.controllers[0].assigned_arte = Some(TechniqueId(catalogue));
        b.step(pressed)?;
        let action = wait_for_action(&mut b, ActionKey(selected))?;
        resonance_content::observe!(
            !b.is_diagnostic(), b.sequence(&action).unwrap().target => FIRST, b.actors[PLAYER].tp => 36
        );
        let mut held = guard_input();
        held.controllers[0].technique.held = true;
        b.trace(repeat_n((held, (36, true)), 3), |b, _| {
            (b.actors[PLAYER].tp, b.sequence(&action).is_some())
        })?;
    }
    Ok(())
}

scenarios! {
    insufficient_tp_and_unbound_tech_button_do_not_admit_or_spend(
        b = shortcuts_battle(Manual); (assigned, tp, activity) in [
            (true, 3, Activity::Guarding), (false, 40, Activity::Idle)
        ]
    ) {
        {
            b.actors[PLAYER].tp = tp;
            let mut pressed = player_buttons(false, true, assigned, [0; 2]);
            pressed.controllers[0].assigned_arte = assigned.then_some(TechniqueId(1));
            let frame = b.step(pressed)?;
        } => [
            frame.actors[PLAYER].tp => tp, frame.actors[PLAYER].activity => activity,
            if assigned { frame.has_cue(insufficient_tp) } else { frame.actions.is_empty() },
        ];
    }
}

#[test]
fn technique_uses_player_range_and_approach_defers_payment_until_arrival() -> Result<()> {
    for (distance, approaches) in [(100., false), (1000., true)] {
        let mut battle = shortcuts_battle(SemiAuto);
        battle.actors[1].position[0] = distance;
        let frame = battle.step(arte_input(1))?;
        observe!(frame.actions.is_empty(), battle.actors[0].tp => 40);
        if approaches {
            assert!(frame.actors[0].position[0] > 0.);
            assert_eq!(frame.actors[0].activity, Activity::Approaching);
            assert_eq!(frame.actors[0].tp, 40);
            battle.actors[1].position[0] = 100.;
        }
        wait_for_action(&mut battle, ARTE)?;
        assert_eq!(battle.actors[0].tp, 36);
        if !approaches {
            assert_eq!(battle.actors[0].position[0], 0.);
        }
    }

    // A minimum range can require a backward stride, including after the target crosses behind.
    let mut prepared = shortcuts_prepared(SemiAuto).with_arena_boundary();
    prepared.resources.actor_setup[0].techniques[0].player_range = [60., 120.];
    prepared.actors[0].position[0] = 780.;
    prepared.actors[0].movement.direction = [-1., 0., 0.];
    prepared.actors[1].position[0] = 800.;
    let mut retreat = prepared.finish()?;
    let selected = retreat.step(arte_input(1))?;
    assert!(selected.actors[0].position[0] < 780.);
    assert_eq!(selected.actors[0].facing_direction, [1., 0., 0.]);
    for (target_x, facing) in [(800., 1.), (740., -1.)] {
        let mut retreat = retreat.clone();
        retreat.actors[1].position[0] = target_x;
        let stride = retreat.idle()?;
        assert_eq!(stride.actors[0].movement.direction[0], -facing);
        assert_eq!(stride.actors[0].facing_direction[0], facing);
        assert_eq!(stride.actors[0].tp, 40);
        wait_for_action(&mut retreat, ARTE)?;
        observe!(retreat.actors[0].movement.direction[0] => facing, retreat.actors[0].tp => 36);
    }
    Ok(())
}

commands! {
    third_normal_can_buffer_a_technique_during_hit_stop_without_a_fourth_normal(
        b = shortcuts_battle(Manual)
    ) {
        {
            let third = three_normals(b)?;

            let age = b.action_age(third);
            b.actors[0].hit_stop = 2;
        } arte_input(1) => [b.action_age(third) => age, b.actors[0].tp => 40];
        { wait_for_action(b, ARTE)?; } =>
            [b.actors[0].tp => 36, b.actors[0].attack_power => 70];
    }
    technique_chain_checks_tp_at_consumption_and_keeps_the_normal_on_rejection(
        b = shortcuts_battle(Manual)
    ) {
        {
            b.actors[0].tp = 3;
            let frame = b.buffer_first_arte()?;
            assert_cue!(not frame.cues, Cue::Rejected { .. });
        } Wait(14) => [b.sequence(&OPENER).is_some(), b.next_action => 2, b.actors[0].tp => 3];
    }
}

fn moving(owner: &mut Actor) {
    owner.heading = 0.;
    owner.facing_direction = [0., 0., 1.];
    owner.movement.direction = [1., 0., 0.];
    owner.movement.forward = 6.;
}

#[derive(Clone, Copy, Debug)]
enum Admission {
    Normal,
    Arte(Control),
    Cast,
}

use Admission::*;

fn admitted(action: Admission) -> Result<Battle> {
    let request = |key| PLAYER.request(key, FIRST);
    if let Normal = action {
        let mut b = battle(Manual);
        assert!(b.start_actor_command(request(ActionKey(0)), &mut vec![])?);
        b.idle()?;
        moving(&mut b.actors[PLAYER]);
        return Ok(b);
    }
    let mut candidate = shortcuts_prepared(if let Arte(mode) = action {
        mode
    } else {
        Manual
    });
    if let Cast = action {
        *candidate.action_mut(ARTE.0) = cast(90, 4);
    }
    candidate.actors[PLAYER].tp = 20;
    moving(&mut candidate.actors[PLAYER]);
    let mut b = candidate.finish()?;
    b.start(request(ARTE), &mut vec![])?;
    Ok(b)
}

commands! {
    admitted_actions_wait_for_facing_then_move_without_repaying(
        b = admitted(action)?;
        (action, waiting_tp, opening_tp) in [
            (Normal, 40, 40), (Arte(Manual), 20, 16), (Arte(Auto), 20, 16), (Cast, 20, 20)
        ]
    ) {
        {
            let age = b.action_age(OPENER).unwrap();
            let mut held = false;
            b.idle_until(8, |b, _| {
                let owner = &b.actors[PLAYER];
                assert_eq!(owner.facing_direction, [1., 0., 0.]);
                if b.action_age(OPENER).unwrap() > age {
                    return true;
                }
                assert_eq!(owner.tp, waiting_tp);
                assert_eq!(owner.position, [0.; 3]);
                held = true;
                false
            })?;
            let owner = &b.actors[PLAYER];
        } => [
            held, owner.tp => opening_tp, (owner.heading - 90.).abs() < 0.001,
            owner.position[0] > 0.,
        ];
        Tick => [b.actors[PLAYER].tp => opening_tp];
    }

    hit_stop_holds_the_admitted_action_and_movement_without_repaying(
        b = admitted(Arte(Manual))?
    ) {
        {
            let owner = &mut b.actors[PLAYER];
            owner.heading = 90.;
            owner.hit_stop = 2;
            owner.position[1] = -1.;
            let hold = [1, 0].map(|ticks| (Tick, (ticks, 0, [0.; 3], 20)));
            b.trace(hold, |b, _| {
                let a = &b.actors[PLAYER];
                (a.hit_stop, b.action_age(OPENER).unwrap(), a.position, a.tp)
            })?;
        } Tick -> paid => [paid.actors[PLAYER].tp => 16, b.action_age(OPENER) => Some(1)];
        Wait(6) -> settled => [
            settled.actors[PLAYER].tp => 16, b.action_age(OPENER).unwrap() > 0,
            b.actors[PLAYER].position[0] > 0.,
        ];
    }

    recovery_keeps_movement_and_resumes_input_without_repaying(
        b = admitted(action)?; action in [Normal, Arte(Manual), Cast]
    ) {
        {
            // Recovery follows the real entry visit, which owns no movement.
            let active = |b: &Battle| b.action_age(OPENER).is_some_and(|age| age > 0);
            if !active(b) {
                b.idle_until(8, |b, _| active(b))?;
            }
            let paid_tp = b.actors[PLAYER].tp;
            let before = b.actors[PLAYER].position;
            b.sequence_mut(&OPENER).unwrap().execution =
                crate::action::Execution::Recovering { remaining: 5 };
        } Tick => [b.actors[PLAYER].position[0] > before[0], b.actors[PLAYER].tp => paid_tp];
        { b.until_activity(PLAYER, Activity::Idle, 16)?; } =>
            [b.activity(PLAYER) => Activity::Idle];
        {
            let position = b.actors[PLAYER].position;
        } run(70) => [b.actors[PLAYER].position != position, b.actors[PLAYER].tp => paid_tp];
    }

    player_normal_approach_ignores_the_authored_auto_minimum(b = battle(SemiAuto)) {
        {
            b.prepared.control_mut(0).normals[0].minimum_reach = 100.;
        } strike() => [b.actors[PLAYER].movement.forward => 0., b.actors[PLAYER].position => [0.; 3]];
        Tick -> frame => [frame.actions.len() => 1];
    }

    changing_live_target_preserves_the_committed_attack(b = admitted(Normal)?) {
        {
            let committed = b.sequence(&OPENER).unwrap().target;
            b.set_decision_target(PLAYER, SECOND)?;
        } => [
            b.target(PLAYER) => Some(SECOND), b.sequence(&OPENER).unwrap().target => committed,
            b.controller(PLAYER).unwrap().attack_target => committed,
        ];
    }
}

scenarios! {
    airborne_party_and_turn_disabled_actions_do_not_wait_for_facing(
        @owned mut p = prepared(Manual); (side, height, disabled, advances) in [
            (Side::Party, 50., false, true), (Side::Enemy, 50., false, false),
            (Side::Party, 0., true, true),
        ]
    ) {
        {
            if side == Side::Enemy {
                p.actors[PLAYER].side = Side::Enemy;
                p.actors[FIRST].side = Side::Party;
                p.resources.actor_setup[PLAYER].control = None;
                crate::tests::assign_action(&mut p, 0, ActionKey(0));
                p.resources.actor_setup[PLAYER].decision = None;
                let profile = p.resources.enemy_mut(0);
                profile.walk_speed = 5.;
                profile.turn_ticks = 8;
                let row = &mut profile.choices[0];
                row.requirements = Default::default();
                row.target_policy = Some(crate::TargetPolicy::Nearest);
                row.return_to_formation = true;
            }
            let owner = &mut p.actors[PLAYER];
            owner.position[1] = height;
            owner.heading = 0.;
            owner.facing_direction = [0., 0., 1.];
            owner.movement.turning_disabled = disabled;
            p.targets = vec![FIRST, PLAYER, FIRST];
            let mut b = p.finish()?;
            b.start(PLAYER.request(ActionKey(0), FIRST), &mut vec![])?;
            b.idle()?;
            let heading = b.actors[PLAYER].heading;
        } => [
            b.action_age(OPENER).unwrap() > 0 => advances,
            if advances { heading == 0. } else { heading > 0. && heading < 90. },
        ];
    }
}

#[test]
fn physical_target_holds_continue_during_pause_but_selection_waits_for_gameplay() -> Result<()> {
    for pause in 0..2 {
        let mut battle = battle(Manual);
        if pause == 1 {
            battle.request_timed_hold(10, None);
        }
        let holding = (1..=10).map(|tick| (hold_target(tick == 1, pause == 0), (None, tick)));
        let released = neutral();
        // A fresh press during a menu restarts the physical duration.
        let resume = [
            (hold_target(false, false), (Some(PLAYER), 11)),
            (released, (None, 0)),
            (hold_target(true, true), (None, 1)),
            (hold_target(false, false), (None, 2)),
        ];
        battle.trace(holding.chain(resume), |battle, frame| {
            (
                frame.target_selector,
                battle.target_hold_counts().next().flatten().unwrap(),
            )
        })?;
    }
    Ok(())
}

fn selector_battle() -> Result<Battle> {
    let mut p = prepared(Manual);
    for id in [FIRST, SECOND] {
        crate::tests::assign_action(&mut p, id.index(), ActionKey(0));
    }
    let mut b = p.finish()?;
    b.release_test_spell(FIRST, crate::SpellSlot::Primary, &mut vec![])?;
    Ok(b)
}

commands! {
    target_selector_pauses_all_actors_and_actions_until_release(b[PLAYER] = selector_battle()?) {
        {
            let press = hold_target(false, false);
            let mut open = press.clone();
            open.actions = [FIRST, SECOND].map(|id| id.request(ActionKey(0), PLAYER)).into();
            let visits = [(open, None)].into_iter().chain(repeat_n((press, None), 8));
            b.trace(visits, |_, f| f.target_selector)?;
            let before = b.snapshot();
            let ages = |b: &Battle| [1, 2, 3].map(|id| b.action_age(ActionId(id)).unwrap());
            let frozen = ages(b);
            let mut held = input([70, 0], true);
            held.controllers[0].target.held = true;
            let state = |a: &crate::ActorFrame| (a.position, a.activity, a.hp);
            b.trace(repeat_n((held, frozen), 4), |b,f| {
                resonance_content::observe!(
                    f.target_selector => Some(PLAYER), f.update => before.update,
                    f.actions.len() => before.actions.len(), f.cues.is_empty()
                );
                for (a, saved) in f.actors.iter().zip(&before.actors) {
                    assert_eq!(state(a), state(saved));
                }
                ages(b)
            })?;
        } release_target() -> f => [f.target_selector => None];
        Tick -> f => [f.actions.len() => before.actions.len(), ages(b) => frozen.map(|age| age + 1)];
    }
    selector_release_changes_desired_facing_without_moving_or_turning_while_paused(
        b[PLAYER] = battle(mode); mode in [Manual, SemiAuto]
    ) {
        {
            let heading = 90_f32.next_up();
            b.actors[PLAYER].heading = heading;
            b.trace_actor(PLAYER, repeat_n((Tick, heading), 3), |a| a.heading)?;
            b.actors[PLAYER].heading = 0.;
            b.actors[PLAYER].movement.direction = [0., 0., -1.];
            b.actors[FIRST].position = [200., 0., 0.];
            b.target_selector = Some(PLAYER);
            let before = b.snapshot();
            let previous = &before.actors[PLAYER];
        } Tick -> f[a] => [
            f.target_selector => None, f.update => before.update, a.heading => previous.heading,
            a.position => previous.position, a.movement.direction => a.facing_direction,
            a.facing_direction[0] > 0.99,
        ];
        Pause -> _frame[a] => [a.heading => previous.heading];
        Wait(8) [owner] => [(owner.heading - 90.).abs() < 0.01];
    }
}

fn boosted(mut battle: Battle, tp: u16) -> Battle {
    battle.actors[0].equipment.damage.physical_arte_boost = true;
    battle.actors[0].tp = tp;
    battle
}

scenarios! {
    arte_boost_shortcuts_and_approach_check_live_cost(
        b = boosted(shortcuts_battle(mode), 4); mode in [Manual, SemiAuto, Auto]
    ) {
        {
            // Button presses exercise the same price as a direct approach.
            if mode != Auto {
                let mut short = b.clone();
                let mut ready = boosted(shortcuts_battle(mode), 5);
                let frame = short.step(arte_input(1))?;
                assert!(frame.has_cue(insufficient_tp));
                assert!(short.runtime[0].task().approach().is_none());
                assert_eq!(short.actors[0].tp, 4);
                ready.step(arte_input(1))?;
                wait_for_action(&mut ready, ARTE)?;
                assert_eq!(ready.actors[0].tp, 0);
                ready.idle()?;
                assert_eq!(ready.actors[0].tp, 0);
            }
            let request = PLAYER.request(ARTE, FIRST);
            let reach = approach([0., 800.]);
        } => [
            !b.request_approach(request, FIRST, reach)?,
            b.runtime[0].task().approach().is_none(),
        ];
        { b.actors[0].tp = 5; } =>
            [b.request_approach(request, FIRST, reach)?, b.actors[0].tp => 5];
    }

    ex134_buffered_player_chain_rechecks_quote_at_consumption(
        b = boosted(shortcuts_battle(Manual), 5)
    ) {
        {
            b.buffer_first_arte()?;
            b.actors[0].tp = 4; // Enough for the raw cost, insufficient for the live quote.
            let rejected = b.record([Wait(14)])?.iter().any(insufficient_tp);
        } => [
            rejected, b.sequence(&OPENER).is_some(), b.next_action => 2, b.actors[0].tp => 4,
        ];
    }

    arte_boost_companion_chain_uses_live_cost(b = companion_battle(true)) {
        { b.actors[0].equipment.damage.physical_arte_boost = true; } =>
            [b.action_quote(PLAYER, ARTE) => 6, b.prepared.actions[ARTE].tp_cost => 5];
        { b.actors[0].tp = 5; } => [!b.queue_companion_chain(PLAYER, ARTE)?];
        { b.actors[0].tp = 6; } => [b.queue_companion_chain(PLAYER, ARTE)?, b.actors[0].tp => 6];
        {
            let mut short = boosted(companion_battle(true), 5);
            short.play(Wait(15))?;
            short.confirm_actor_contact(PLAYER);
            short.idle()?;
        } => [!short.has_sequence(ARTE), short.actors[0].tp => 5];
    }
}

fn usage_shortcuts_battle() -> Battle {
    shortcuts_prepared(Manual)
        .trained(PLAYER, &[1, 35, 34, 4], &[(1, 49)])
        .unwrap()
        .finish()
        .unwrap()
}

scenarios! {
    martial_chain_counts_the_accepted_new_catalogue_at_consumption_only(
        b = usage_shortcuts_battle();
        (tp, expected) in [(40, (50, 1, 36)), (3, (49, 0, 3))]
    ) {
        {
            b.actors[0].tp = tp;
            b.buffer_first_arte()?;
        } => [b.technique_uses(PLAYER, TechniqueId(1)) => Some(49)];
        {
            b.play(Wait(16))?;
            let owner = &b.actors[0];
            let count = b.technique_uses(PLAYER, TechniqueId(1)).unwrap();
        } => [(count, owner.proficiency, owner.tp) => expected];
    }
}

mod shortcut_tests;

scenarios! {
    equipped_combo_limit_allows_an_extra_normal(b = battle(Manual); extra in [0, 1]) {
        {
            b.actors[0].equipment.normal_combo_limit = 3 + extra;
            for (x, delay) in [(0, 1), (80, 15), (0, 15), (80, 14)] {
                b.step(input([x, 0], true))?;
                b.play(Wait(delay))?;
            }
        } => [b.next_action => 4 + u64::from(extra)];
    }
}

commands! {
    assigned_artes_ignore_stick_direction_and_keep_manual_and_auto_tp_admission(
        b[PLAYER] = shortcuts_battle(Manual)
    ) {
        {
            for mode in [Manual, SemiAuto, Auto] {
                let mut p = shortcuts_prepared(mode);
                if mode == Auto {
                    p.resources.actor_setup[PLAYER].companion = Some(companion_policy(1));
                    crate::companion::tests::inert_decision(&mut p, PLAYER);
                }
                let mut b = p.finish()?;
                let initial = b.actors[PLAYER].tp;
                let mut command = assigned(TechniqueId(34));
                command.stick = [70, 70]; // Direction cannot choose a different arte.
                b.step(command.into())?;
                let id = wait_for_action(&mut b, ActionKey(9))
                    .with_context(|| format!("assigned arte in {mode:?}"))?;
                assert!(b.sequence(&id).is_some());
                assert_eq!(b.actors[PLAYER].tp, initial - 4);
                b.play(Wait(3))?;
                assert_eq!(b.actors[PLAYER].tp, initial - 4);
            }
            b.actors[PLAYER].tp = 3;
        } assigned(TechniqueId(34)) [a] -> f => [a.tp => 3, f.has_cue(insufficient_tp)];
    }
}
