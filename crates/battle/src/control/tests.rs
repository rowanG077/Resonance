use super::*;
use crate::{
    ActionKey, BattleInput,
    Control::{Auto, Manual, SemiAuto},
    ResourceId, Side, TechniqueId,
    tests::{
        action_request, assert_close, assert_cue,
        scenario::{
            Step::{Hold, Input, Tick, Wait},
            approach, formation,
        },
        step_idle,
    },
};
use std::{iter::repeat_n, sync::Arc};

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

fn insufficient_tp(cue: &Cue) -> bool {
    matches!(
        cue,
        Cue::Rejected {
            reason: crate::Rejection::InsufficientTp,
            ..
        }
    )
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
    player.movement.direction = [1., 0., 0.];
    player.movement.target_direction = player.movement.direction;
    player.facing_direction = player.movement.direction;
    player.movement.braking = 1.;
    let mut attack = crate::tests::attack(90);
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
    let base = actions.insert(crate::tests::action(6));
    let mut attack = crate::tests::action(6);
    attack.tp_cost = 100;
    let hidden = actions.insert(attack);
    let fallback = actions.insert(crate::tests::action(6));
    let spell = actions.insert(crate::tests::cast(1, 40));
    let setup = &mut prepared.resources.actor_setup[0];
    setup.techniques = vec![
        crate::tests::technique(base, 150),
        crate::tests::technique(hidden, 153),
        crate::tests::technique(spell, 124),
        crate::tests::technique(fallback, 154),
    ];
    setup.techniques[1].capabilities.family = Some(crate::ArteFamily::Finisher);
    setup.techniques[1].capabilities.requires_overlimit = true;
    setup.techniques[1].capabilities.hp_below_percent = Some(15);
    setup.techniques[1].player_range = [0., 2000.];
    setup.techniques[2].capabilities.spell = true;
    setup.techniques[3].capabilities.family = Some(crate::ArteFamily::Finisher);
    setup.techniques[3].capabilities.hp_below_percent = Some(15);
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
    assert!(!battle.technique_ready(actor, hidden));
    let command = ControlInput {
        assigned_arte: Some(TechniqueId(150)),
        ..ControlInput::neutral(actor)
    };
    // Both ordinary fighters and dolls keep the finisher's longer reach after Over Limit ends.
    for battle_form in [false, true] {
        let mut expiring = battle.clone();
        expiring.prepared.actor_setup[0].battle_form = battle_form;
        expiring.actors[0].overlimit = crate::OverLimit::active(2)?;
        expiring.step(command.into())?;
        step_idle(&mut expiring, 2)?;
        assert_eq!(expiring.technique_uses(actor, TechniqueId(153)), Some(1));
        assert_eq!(expiring.actors[0].position[0], 0.);
    }
    battle.step(command.into())?;
    step_idle(&mut battle, 20)?;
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
    assert!(!battle.technique_ready(actor, spell));
    battle.terminal.result = Some(crate::BattleResult::Victory);
    battle.retire_combat()?;
    assert!(battle.technique_ready(actor, spell));
    assert!(!battle.technique_ready(actor, hidden));
    Ok(())
}

#[test]
fn button_finisher_checks_output_requirements_in_addition_to_the_trigger() -> Result<()> {
    let mut prepared = prepared(Manual);
    let output = prepared.resources.actions.insert(crate::tests::action(6));
    let setup = &mut prepared.resources.actor_setup[0];
    let mut row = crate::tests::technique(output, 153);
    row.capabilities.family = Some(crate::ArteFamily::Finisher);
    row.capabilities.requires_overlimit = true;
    row.capabilities.hp_below_percent = Some(50);
    setup.techniques.push(row);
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

fn missing_motions() -> ControlMotions {
    let motion = MotionBinding {
        model: ResourceId(7),
        clip: 99,
    };
    ControlMotions {
        walk: motion,
        run: motion,
        stop: motion,
        landing: motion,
    }
}

#[test]
fn locomotion_updates_walk_run_acceleration_and_live_speed() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        let mut prepared = prepared(mode);
        prepared.resources.control_mut(0).motions = Some(missing_motions());
        let mut battle = prepared.finish()?;
        battle.set_diagnostics(Default::default());
        open_arena(&mut battle);
        battle.actors[0].equipment.speed_multiplier = 1.1;
        battle.actors[0].body.scale = 1.25;
        battle.step(input([25, 0], false))?;
        battle.step(input([30, 0], false))?;
        assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Walk);
        assert_close(battle.actors[0].movement.forward, 6.875, 0.001);
        battle.step(input([80, 0], false))?;
        assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Run);
        assert_eq!(battle.actors[0].movement.forward, 5.5);
        battle.play(Hold(input([80, 0], false), 20))?;
        assert_eq!(battle.actors[0].movement.forward, 11.);
        let position = battle.actors[0].position[0];
        battle.actors[0].equipment.speed_multiplier = 1.;
        battle.step(input([80, 0], false))?;
        assert_eq!(battle.actors[0].movement.forward, 10.);
        assert_eq!(battle.actors[0].position[0] - position, 10.);
        battle.enter_idle(PLAYER);
        battle.step(input([80, 0], false))?;
        assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Run);
        assert_eq!(battle.actors[0].movement.forward, 5.5);
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
fn locomotion_reversal_brakes_before_turning_and_quick_turn_releases_stop() -> Result<()> {
    for (heading, stick) in [(90.00002, -80), (-90.00002, 80)] {
        let mut reversal = battle(Manual);
        reversal.actors[0].heading = heading;
        let facing = [heading.signum(), 0., 0.];
        reversal.actors[0].facing_direction = facing;
        reversal.actors[0].movement.direction = facing;
        reversal.actors[0].movement.target_direction = facing;
        reversal.step(input([stick, 0], false))?;
        assert_eq!(reversal.actors[0].movement.locomotion, Locomotion::Run);
        assert_close(reversal.actors[0].heading, heading - 22.5, 0.001);
        #[cfg(feature = "test-support")]
        {
            let actor = PLAYER;
            let mut saved =
                serde_json::to_value(crate::FixtureMotion::observe(&reversal.actors[0]))?;
            let mut restored = battle(Manual);
            restored.restore_fixture_motion(actor, serde_json::from_value(saved.clone())?)?;
            assert_eq!(
                restored.actors[0].movement.ground_turn_origin,
                Some(heading)
            );

            saved.as_object_mut().unwrap().remove("ground_turn_origin");
            restored.restore_fixture_motion(actor, serde_json::from_value(saved)?)?;
            assert_eq!(restored.actors[0].movement.ground_turn_origin, None);
        }
    }
    let mut short_run = battle(Manual);
    short_run.step(input([80, 0], false))?;
    short_run.step(input([-80, 0], false))?;
    assert_eq!(short_run.actors[0].movement.locomotion, Locomotion::Walk);
    assert!(short_run.actors[0].movement.direction[0] > 0.);
    short_run.step(input([-80, 0], false))?;
    assert!(short_run.actors[0].movement.direction[0] < 0.);

    for quick_turn in [false, true] {
        let mut battle = battle(Manual);
        open_arena(&mut battle);
        battle.actors[0].equipment.quick_turn = quick_turn;
        battle.play(Hold(input([80, 0], false), 24))?;
        battle.step(input([-80, 0], false))?;
        assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Stop);
        let position = battle.actors[0].position[0];
        battle.step(input([-80, 0], false))?;
        if quick_turn {
            assert!(battle.actors[0].position[0] < position);
            assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Walk);
        } else {
            assert!(battle.actors[0].position[0] > position);
            assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Stop);
            battle.play(Hold(input([0; 2], false), 20))?;
            assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Idle);
        }
    }
    Ok(())
}

#[test]
fn held_reversal_resumes_running_after_braking() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        let mut battle = battle(mode);
        open_arena(&mut battle);
        battle.play(Hold(input([80, 0], false), 24))?;
        let stop = [0, -80, -80, -80].map(|x| (Input(input([x, 0], false)), Locomotion::Stop));
        battle.trace_actor(PLAYER, stop, |a| a.movement.locomotion)?;
        let reversed = battle.drive_until(
            20,
            |_, _| input([-80, 0], false),
            |battle, _| battle.actors[0].movement.locomotion != Locomotion::Stop,
        )?;
        assert_eq!(reversed.actors[0].movement.locomotion, Locomotion::Idle);
        assert_eq!(battle.activity(PLAYER), Activity::Recovering);
        let position = battle.actors[0].position;
        let hp = battle.actors[0].hp;
        battle.step(input([-80, 0], false))?;
        assert_eq!(battle.activity(PLAYER), Activity::Idle);
        assert_eq!(battle.actors[0].position, position);
        assert_eq!(battle.actors[0].hp, hp);
        battle.step(input([-80, 0], false))?;
        assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Run);
        assert!(battle.actors[0].movement.forward > 5.);
    }
    Ok(())
}

#[test]
fn stopped_speed_waits_for_the_stop_pose_before_idle_initialization() -> Result<()> {
    let mut prepared = prepared(Manual);
    let binding = |clip| MotionBinding {
        model: ResourceId(7),
        clip,
    };
    prepared.resources.control_mut(0).motions = Some(ControlMotions {
        walk: binding(2),
        run: binding(19),
        stop: binding(18),
        landing: binding(18),
    });
    let mut battle = prepared.finish()?;
    open_arena(&mut battle);
    let mut model = crate::tests::model_definition(7, [(0, 60.), (2, 20.), (18, 20.), (19, 20.)]);
    model.idle_motions = [Some(0), None];
    model.reactions.walk = Some(2);
    model.reactions.run = Some(19);
    model.reactions.stopping = Some(18);
    battle.set_models(crate::tests::models(
        &battle.actors,
        vec![Some(Arc::new(model)), None, None],
    )?);
    battle.play(Hold(input([80, 0], false), 24))?;
    battle.step(input([0; 2], false))?;
    let mut attack = battle.clone();
    attack.step(input([0; 2], false))?;
    assert_eq!(attack.actors[0].movement.locomotion, Locomotion::Stop);
    let x = attack.actors[0].position[0];
    let stride = attack.actors[0].movement.forward;
    assert!(stride > 0.);
    let mut semi = attack.clone();
    semi.actors[0].control = SemiAuto;
    semi.actors[1].position[0] = x - 1000.;
    let continued_stop = semi.step(input([0; 2], true))?;
    assert_eq!(continued_stop.targets[0], Some(ActorId(1)));
    assert_eq!(
        continued_stop.actors[0].movement.locomotion,
        Locomotion::Stop
    );
    attack.step(input([0; 2], true))?;
    assert_eq!(attack.actors[0].position[0], x + stride);
    attack.step(input([0; 2], false))?;
    assert_eq!(attack.activity(PLAYER), Activity::Action);
    assert_eq!(attack.actors[0].position[0], x + stride);
    assert_eq!(attack.actors[0].movement.forward_step, stride);

    let reverse = |_: &Battle, _| input([-80, 0], false);
    battle.drive_until(32, reverse, |battle, _| {
        battle.actors[0].movement.forward == 0.
    })?;
    assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Stop);
    let position = battle.actors[0].position;
    let hp = battle.actors[0].hp;
    battle.drive_until(60, reverse, |battle, _| {
        let pose = battle
            .models()
            .unwrap()
            .main_motion_observation(PLAYER)
            .unwrap();
        assert_eq!(battle.actors[0].position, position);
        assert_eq!(battle.actors[0].hp, hp);
        let done = battle.activity(PLAYER) == Activity::Recovering;
        assert_eq!(pose.clip, if done { 0 } else { 18 });
        done
    })?;
    battle.step(input([-80, 0], false))?;
    assert_eq!(battle.activity(PLAYER), Activity::Idle);
    assert_eq!(battle.actors[0].position, position);
    battle.step(input([-80, 0], false))?;
    assert_eq!(battle.actors[0].movement.locomotion, Locomotion::Run);
    assert!(battle.actors[0].position[0] < position[0]);
    Ok(())
}

#[test]
fn locomotion_keeps_airborne_momentum_and_resumes_run_after_guard() -> Result<()> {
    let mut airborne = battle(Manual);
    airborne.actors[0].position[1] = 100.;
    airborne.actors[0].movement.forward = 3.;
    airborne.actors[0].movement.vertical = 2.;
    airborne.actors[0].movement.gravity = 0.;
    airborne.step(input([-80, 0], false))?;
    assert_eq!(airborne.actors[0].position, [3., 102., 0.]);
    assert_eq!(airborne.actors[0].movement.forward, 3.);
    assert_eq!(airborne.actors[0].movement.direction, [1., 0., 0.]);

    let mut guarded = battle(Manual);
    guarded.play(Hold(player_buttons(false, false, true, [80, 0]), 40))?;
    guarded.play(Hold(input([80, 0], false), 4))?;
    assert!(!guarded.actors[0].guard.active);
    assert_eq!(guarded.actors[0].movement.locomotion, Locomotion::Run);
    assert!(guarded.actors[0].movement.forward > 5.);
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
    if colette {
        let mut action = crate::tests::action(30);
        action.tp_cost = 5;
        candidate.resources.actions.entries.push(Arc::new(action));
    } else {
        candidate
            .resources
            .actions
            .insert(crate::tests::cast(30, 5));
    }
    let prepared = &mut candidate.resources;
    prepared.actor_setup[0].companion = Some(companion_policy(if colette { 2 } else { 5 }));
    prepared.actor_setup[0].techniques = vec![crate::PreparedTechnique {
        action: ActionKey(7),
        catalogue: TechniqueId(1),
        player_range: [400., 500.],
        ai_range: [400., 500.],
        capabilities: crate::TechniqueCapabilities {
            family: Some(crate::ArteFamily::Basic),
            spell: !colette,
            offensive: true,
            chains_without_contact: colette,
            target: crate::TechniqueTarget::Enemy,
            ..Default::default()
        },
        element: None,
    }];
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
    for (contact, expected) in [(false, ActionKey(0)), (true, ActionKey(7))] {
        let mut battle = companion_battle(true);
        battle.play(Wait(15))?;
        if contact {
            battle.confirm_actor_contact(PLAYER);
        }
        let tp = battle.actors[0].tp;
        battle.idle()?;
        assert!(battle.has_sequence(expected), "contact {contact}");
        if contact {
            assert_eq!(battle.actors[0].tp, tp);
            assert_eq!(battle.play(Wait(3))?.actors[0].tp, tp - 5);
        }
    }
    Ok(())
}

fn colette_approach(control: Control, normal: NormalAttack, target_x: f32) -> Battle {
    let mut prepared = prepared(control);
    prepared.actors[1].position[0] = target_x;
    prepared.actors[2].position[0] = 1000.;

    let setup = &mut prepared.resources.actor_setup[0];
    let thrust =
        &mut Arc::make_mut(setup.control.as_mut().unwrap()).normals[NormalAttack::Thrust as usize];
    thrust.minimum_reach = 320.;
    thrust.reach = 400.;
    setup.companion = Some(crate::CompanionDefinition {
        tactics: resonance_content::battle_profile::CompanionTactics {
            throws: Some(crate::tests::companion_throws()),
            ..Default::default()
        },
        initial_policy: [
            0,
            0,
            crate::companion::PositionStrategy::LongRangeSkills as u8,
        ],
        ..companion_policy(2)
    });
    let action = setup.control.as_ref().unwrap().normals[normal as usize].action;
    crate::companion::tests::inert_decision(&mut prepared, PLAYER);
    let mut battle = prepared.finish().unwrap();
    battle
        .request_approach(
            action_request(0, action, 1),
            ActorId(1),
            approach([0., 120.]),
        )
        .unwrap();
    battle
}

#[test]
fn running_normals_adapt_to_target_height_in_auto_and_semi_auto() -> Result<()> {
    for (initial, mode) in [(Auto, Auto), (SemiAuto, SemiAuto), (SemiAuto, Auto)] {
        let mut battle = colette_approach(initial, NormalAttack::Neutral, 600.);
        battle.idle()?;
        battle.set_control_mode(PLAYER, mode)?;
        battle.actors[1].position[1] = 120.;
        battle.actors[1].position[2] = 12.;
        battle.idle()?;
        assert_eq!(battle.approach_normal(PLAYER), Some(NormalAttack::Rising));
        battle.actors[1].position[1] = 0.;
        battle.idle()?;
        assert_eq!(battle.approach_normal(PLAYER), Some(NormalAttack::Thrust));
        // After the target lands to one side, all three pursuits turn gradually.
        let owner = &battle.actors[0];
        let lateral = owner.movement.direction[2];
        assert!(
            lateral > 0. && lateral < 0.01,
            "{initial:?} to {mode:?}: {lateral}"
        );
        assert_eq!(owner.facing_direction, owner.movement.direction);
    }
    Ok(())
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
                face_selected_normal(owner, direction, 18.),
                update == updates
            );
        }
        assert!(face_selected_normal(owner, direction, 18.));
        assert_eq!(owner.facing_direction, direction);
    }

    let mut battle = battle(SemiAuto);
    let owner = &mut battle.actors[0];
    for (heading, direction) in [(0., [0., 0., 1.]), (90., [1., 0., 0.])] {
        owner.heading = heading;
        assert!(face_selected_normal(owner, direction, 18.));
        assert_eq!(owner.facing_direction, direction);
        assert_close(owner.heading, heading, 0.00003);
    }
}

#[test]
fn running_semi_auto_finishes_its_turn_when_the_new_normal_reaches() -> Result<()> {
    let owner = PLAYER;
    let mut battle = colette_approach(SemiAuto, NormalAttack::Rising, 300.);
    battle.actors[0].heading = 0.;
    battle.idle()?;
    let heading = battle.actors[0].heading;
    battle.idle()?;
    assert_eq!(battle.approach_normal(owner), Some(NormalAttack::Thrust));
    assert_close(battle.actors[0].heading, heading + 45., 0.001);
    Ok(())
}

#[test]
fn semi_auto_keeps_a_rising_attack_selected_in_range() -> Result<()> {
    let owner = PLAYER;
    let mut battle = colette_approach(SemiAuto, NormalAttack::Rising, 100.);
    let action = battle.prepared.actor_setup[0]
        .control
        .as_ref()
        .unwrap()
        .normals[NormalAttack::Rising as usize]
        .action;
    battle.idle()?;
    assert_eq!(battle.approach_normal(owner), Some(NormalAttack::Rising));
    wait_for_action(&mut battle, action)?;
    Ok(())
}

#[test]
fn manual_mode_excludes_moving_normal_reevaluation() -> Result<()> {
    let mut battle = colette_approach(SemiAuto, NormalAttack::Neutral, 600.);
    battle.idle()?;
    // Preserve an already-moving request across an ordinary control-mode change.
    battle.actors[0].control = Manual;
    battle.actors[1].position[1] = 100.;

    battle.idle()?;
    assert_eq!(battle.approach_normal(PLAYER), Some(NormalAttack::Neutral));
    Ok(())
}

fn hold_target(pressed: bool, paused: bool) -> BattleInput {
    let mut value = input([0; 2], false);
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

impl Battle {
    fn buffer_first_arte(&mut self) -> Result<crate::BattleFrame> {
        self.step(input([0; 2], true))?;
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

fn button(pressed: bool) -> ButtonInput {
    ButtonInput {
        pressed,
        held: pressed,
        released: false,
    }
}

fn wait_for_action(battle: &mut Battle, definition: ActionKey) -> Result<ActionId> {
    for _ in 0..32 {
        if let Some((&id, _)) = battle.sequences().find(|(_, sequence)| {
            matches!(
                &sequence.definition.execution,
                crate::ActionExecution::Attack(_)
            ) && sequence.action == definition
                && sequence.age > 0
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

#[test]
fn only_attack_edges_start_and_buffered_neutral_uses_fallback() -> Result<()> {
    let mut battle = battle(Manual);
    let mut held = input([0; 2], false);
    held.controllers[0].attack.held = true;
    assert!(battle.step(held)?.actions.is_empty());
    let first = battle.press_attack([0; 2], ActionKey(0))?;
    let chained = battle.press_attack([0; 2], ActionKey(4))?;
    assert_ne!(first, chained);
    assert!(battle.sequence(&first).is_none());
    assert_eq!(battle.actors[0].attack_power, 85);

    Ok(())
}

#[test]
fn permitted_directions_chain_and_limit_prevents_a_fourth_normal() -> Result<()> {
    let mut battle = battle(Manual);
    let third = three_normals(&mut battle)?;
    assert_eq!(battle.actors[0].attack_power, 70);

    let next = battle.next_action;
    battle.step(input([80, 0], true))?;

    step_idle(&mut battle, 20)?;
    assert!(battle.sequence(&third).is_some());
    assert_eq!(battle.next_action, next);
    Ok(())
}

#[test]
fn hit_stop_accepts_an_edge_but_menu_pause_discards_it() -> Result<()> {
    let mut battle = battle(Manual);
    let action = battle.press_attack([0; 2], ActionKey(0))?;
    let age = battle.action_age(action);
    let mut paused = input([80, 0], true);
    paused.paused = true;
    battle.step(paused)?;
    assert_eq!(battle.action_age(action), age);

    battle.actors[0].hit_stop = 3;
    battle.step(input([80, 0], true))?;
    assert_eq!(battle.action_age(action), age);

    Ok(())
}

#[test]
fn semi_auto_approaches_before_attacking_and_manual_can_attack_at_distance() -> Result<()> {
    let mut semi = battle(SemiAuto);
    semi.actors[1].position[0] = -400.;

    let frame = semi.step(input([0; 2], true))?;
    assert_eq!(frame.actors[0].activity, Activity::Approaching);
    assert!(frame.actions.is_empty());
    assert_eq!(frame.targets[0], Some(ActorId(1)));
    assert!(frame.actors[0].position[0] < 0. && frame.actors[0].movement.forward <= 10.);
    semi.actors[1].position[0] = -100.;

    let action = wait_for_action(&mut semi, ActionKey(0))?;
    assert_eq!(semi.sequence(&action).unwrap().target, ActorId(1));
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
        narrow.step(input([0; 2], true))?;
        step_idle(&mut narrow, steps - 1)?;
        assert!(narrow.body_gap(PLAYER, ActorId(1)) <= 1.);
        if target_x == 32.5 {
            assert_eq!(narrow.actors[0].movement.forward_step, 10.);
        }
        wait_for_action(&mut narrow, ActionKey(0))?;
    }
    let mut manual = battle(Manual);
    manual.actors[1].position[0] = -1000.;

    manual.press_attack([0; 2], ActionKey(0))?;
    assert_eq!(manual.actors[0].position[0], 0.);
    assert_eq!(manual.actors[0].facing_direction, [1., 0., 0.]);

    for mode in [Manual, SemiAuto] {
        let mut turning = battle(mode);
        turning.actors[1].position[0] = 1000.;
        turning.play(Hold(input([-80, 0], false), 4))?;
        let heading = turning.actors[0].heading;
        let selected = turning.step(input([-80, 0], true))?;
        if mode == SemiAuto {
            assert_eq!(selected.actors[0].heading, heading);
            continue;
        }
        assert_eq!(selected.actors[0].heading, heading - 22.5);
        let x = selected.actors[0].position[0];
        let turns = repeat_n((Input(input([0; 2], false)), (x, true)), 2);
        turning.trace(turns, |_, frame| {
            (frame.actors[0].position[0], frame.actions.is_empty())
        })?;
        wait_for_action(&mut turning, ActionKey(3))?;
    }
    Ok(())
}

#[test]
fn automatic_approach_can_admit_an_attack_without_optional_body_volumes() -> Result<()> {
    let mut battle = battle(SemiAuto);
    for actor in &mut battle.actors {
        actor.body.collider = None;
    }
    battle.press_attack([0; 2], ActionKey(0))?;
    assert_eq!(battle.actors[0].position, [0.; 3]);
    Ok(())
}

#[test]
fn command_target_projection_does_not_consume_controller_navigation() -> Result<()> {
    let mut prepared = prepared(Manual);
    let attack = prepared.resources.actions.insert(crate::tests::action(6));
    prepared.resources.actor_setup[0]
        .techniques
        .push(crate::tests::technique(attack, 150));
    let mut battle = prepared.finish()?;
    let owner = PLAYER;
    let ordinary = battle.target(owner);
    battle.select_command_target(owner, owner, TechniqueId(150), Some(ActorId(2)), 0)?;
    let update = battle.snapshot().update;
    let selected = (Some(owner), Some(ActorId(2)), ordinary, update);
    let directions = [-1, 1, -1].map(|direction| {
        let mut sample = input([0; 2], false);
        sample.controllers[0].target_step = direction;
        (Input(sample), selected)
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
        battle.select_command_target(owner, owner, TechniqueId(150), Some(ActorId(2)), 0)?,
        Some(ActorId(1))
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
    parked.runtime[0].target = ActorId(1);
    let expected = (Some(ActorId(1)), [885., 0., 0.]);
    parked.trace(
        repeat_n((Input(input([0; 2], false)), expected), 2),
        |b, _| (b.target(owner), b.actors[2].position),
    )?;
    assert_eq!(
        parked.select_target_step(owner, Some(ActorId(1)), 0),
        Some(ActorId(2))
    );
    parked.actors[1].availability = crate::ActorAvailability::Dead;
    parked.step(input([0; 2], false))?;
    assert_eq!(parked.target(owner), Some(ActorId(2)));

    let mut battle = battle(Manual);
    battle.actors[1].position[0] = 10.;
    battle.actors[2].position[0] = 20.;
    let mut selected = Some(ActorId(1));
    for expected in [ActorId(2), ActorId(1), ActorId(2)] {
        selected = battle.select_target_step(owner, selected, 1);
        assert_eq!(selected, Some(expected));
    }
    battle.check_steps([(5., ActorId(2)), (20., ActorId(1))], |battle, &x| {
        battle.actors[2].position[0] = x;
        Ok(battle.select_target_step(owner, None, 0).unwrap())
    })?;
    battle.actors[2].availability = crate::ActorAvailability::Dead;
    selected = battle.select_target_step(owner, selected, 0);
    assert_eq!(selected, Some(ActorId(1)));
    battle.actors[1].availability = crate::ActorAvailability::Dead;
    assert_eq!(battle.select_target_step(owner, selected, 1), None);
    Ok(())
}

#[test]
fn selected_ground_normal_finishes_its_turn_and_attacks_the_current_target() -> Result<()> {
    let (owner, first, second) = (PLAYER, ActorId(1), ActorId(2));
    for (mode, initial_heading) in [(Manual, 0.), (SemiAuto, 0.), (SemiAuto, 90.)] {
        let mut selected = battle(mode);
        selected.actors[0].heading = initial_heading;
        selected.actors[2].position[0] = -200.;
        let mut attack = input([0; 2], true);
        attack.controllers[0].target = button(true);
        let selection = selected.step(attack)?;
        assert_eq!(selection.targets[0], Some(first));
        assert!(selection.actions.is_empty());

        for defeated in [false, true] {
            let mut active = selected.clone();
            let mut change = input([0; 2], false);
            if defeated {
                active.actors[first.index()].hp = 0;
                active.enter_death(first, &mut Vec::new());
                active.retarget_after_defeat(first)?;
            } else {
                change.controllers[0].target.released = true;
            }
            // Finish any turn already in progress before starting the swing.
            let mut heading = selection.actors[0].heading;
            while heading < 90. {
                heading += 22.5;
                let turn = active.step(std::mem::take(&mut change))?;
                assert_eq!(turn.targets[0], Some(second));
                assert_eq!(turn.actors[0].heading, heading);
                assert!(turn.actions.is_empty());
            }
            let opening = active.step(change)?;
            if initial_heading == 90. && !defeated {
                // A target tap on the opening update preserves the facing sampled for that update.
                assert_eq!(opening.actors[0].heading, initial_heading);
            }
            let (_, swing) = active
                .sequences()
                .find(|(_, sequence)| sequence.actor == owner)
                .expect("the selected normal starts after the turn");
            assert_eq!(swing.action, ActionKey(0));
            assert_eq!(swing.target, second);
            assert_eq!(active.target(owner), Some(second));
        }
    }
    Ok(())
}

#[test]
fn target_tap_avoids_current_and_held_selector_freezes_actor_time() -> Result<()> {
    let mut battle = battle(Manual);
    let mut tap = input([0; 2], false);
    tap.controllers[0].target.released = true;
    let tapped = battle.step(tap)?;
    assert_eq!(tapped.targets[0], Some(ActorId(2)));
    assert_eq!(
        tapped.cues,
        [Cue::TargetChanged {
            actor: PLAYER,
            target: ActorId(2)
        }]
    );
    battle.actors[0].reaction.protection.armor(90);
    let opened = battle.drive_until(
        16,
        |_, visit| hold_target(visit == 0, false),
        |_, frame| {
            assert_cue!(not frame.cues, Cue::TargetChanged { .. });
            frame.target_selector.is_some()
        },
    )?;
    assert_eq!(opened.target_selector, Some(PLAYER));
    assert_eq!(battle.snapshot().target_selector, Some(PLAYER));
    let clock = battle.snapshot().update;
    let remaining = battle.actors[0].reaction.protection.remaining;
    let position = battle.actors[0].position;
    battle.actors[0].hp = 39;
    let mut select = hold_target(false, false);
    select.controllers[0].target_step = -1;
    let frame = battle.step(select)?;
    assert_eq!(frame.update, clock);
    assert_eq!(frame.actors[0].reaction.protection.remaining, remaining);
    assert_eq!(frame.actors[0].position, position);
    assert_eq!(frame.targets[0], Some(ActorId(1)));
    assert_eq!(
        frame.cues,
        [Cue::TargetChanged {
            actor: PLAYER,
            target: ActorId(1)
        }]
    );
    let frame = battle.idle()?;
    assert_eq!(frame.target_selector, None);
    assert_eq!(frame.targets[0], Some(ActorId(1)));
    assert_eq!(frame.update, clock);
    assert_eq!(frame.actors[0].reaction.protection.remaining, remaining);
    assert_cue!(not frame.cues, Cue::TargetChanged { .. });
    let held = battle.step_paused()?;
    assert_eq!(held.update, clock);
    assert_eq!(held.actors[0].reaction.protection.remaining, remaining);
    let resumed = battle.idle()?;
    assert!(resumed.update > clock);
    assert!(resumed.actors[0].reaction.protection.remaining < remaining);
    Ok(())
}

#[test]
fn bad_controller_input_is_rejected_before_mutation() {
    let mut battle = battle(Manual);
    let mut duplicate = input([0; 2], true);
    duplicate.controllers.push(duplicate.controllers[0]);
    assert!(battle.step(duplicate).is_err());
    assert_eq!(battle.next_action, 1);
    assert!(battle.step(input([0; 2], true)).is_ok());
}

#[test]
fn victory_keeps_target_hold_clock_without_opening_a_selector() -> Result<()> {
    let mut battle = battle(SemiAuto);
    battle.terminal.result = Some(crate::BattleResult::Victory);
    for visit in 0..12 {
        battle.step(hold_target(visit == 0, false))?;
        assert!(battle.target_selector.is_none());
    }
    assert_eq!(battle.runtime[0].control.as_ref().unwrap().target_ticks, 12);
    assert!(!battle.decision_ready(PLAYER));
    Ok(())
}

#[test]
fn victory_input_stops_at_result_controller_retirement() -> Result<()> {
    let mut battle = battle(SemiAuto);
    battle.terminal.result = Some(crate::BattleResult::Victory);
    battle.retire_combat()?;
    battle.runtime[0].control = None;
    let position = battle.actors[0].position;

    let frame = battle.step(input([80, 0], true))?;
    assert_eq!(frame.actors[0].position, position);
    assert_eq!(frame.actors[0].activity, Activity::Idle);
    assert!(frame.actions.is_empty());
    assert!(battle.runtime[0].control.is_none());
    Ok(())
}

#[test]
fn result_poses_are_not_replaced_by_companion_ai() -> Result<()> {
    let mut battle = companion_battle(false);
    let owner = PLAYER;
    battle.terminal.result = Some(crate::BattleResult::Victory);
    battle.retire_combat()?;
    battle.reset_result_actor(owner)?;
    battle.runtime[0].idle_timer = 10;
    battle.play_victory_pose(
        owner,
        MotionBinding {
            model: ResourceId(7),
            clip: 1,
        },
    )?;
    step_idle(&mut battle, 20)?;

    assert!(battle.sequences().next().is_none());
    assert_eq!(battle.activity(PLAYER), Activity::Idle);
    Ok(())
}

#[test]
fn prepared_input_remains_valid_after_result_controller_retirement() -> Result<()> {
    let mut battle = battle(Manual);
    battle.recognize_escape(false)?;
    assert_eq!(
        battle.recognize_result(),
        Some(crate::BattleResult::Escaped)
    );
    battle.retire_combat()?;
    // Result construction replaces this mutable controller; its immutable
    // device binding still belongs to the same prepared generation.
    battle.runtime[0].control = None;
    let before = battle.snapshot();
    let frame = battle.step(input([80, 0], true))?;
    assert_eq!(frame.actors[0].position, before.actors[0].position);
    assert_eq!(battle.next_action, 1);
    assert!(battle.runtime[0].control.is_none());
    let mut unknown = input([0; 2], false);
    unknown.controllers[0].actor = ActorId(1);
    assert!(battle.step(unknown).is_err());
    Ok(())
}

#[test]
fn landing_cancels_the_airborne_attack_and_finishes_recovery() -> Result<()> {
    for chain in [false, true] {
        let mut prepared = shortcuts_prepared(Manual);
        prepared.resources.control_mut(0).motions = Some(missing_motions());
        let owner = &mut prepared.actors[0];
        owner.position[1] = 200.;
        owner.movement.gravity = crate::movement::GRAVITY;

        owner.equipment.combo_traits.aerial_arte = true;
        prepared.resources.actor_setup[0].techniques[0]
            .capabilities
            .aerial = true;
        prepared.actors[1].body.collider = Some(crate::Collider::sphere(0.1));
        let action = Arc::make_mut(&mut prepared.resources.actions.entries[5]);
        let contact = crate::tests::fixed_melee(
            crate::HitRule {
                reaction: crate::ReactionRule {
                    hitstun: 20,
                    ..Default::default()
                },
                power: crate::Power::Fixed(5),
                ..crate::tests::hit()
            },
            120.,
            0.1,
        );
        action.execution = crate::ActionExecution::Attack(crate::PreparedAttack {
            chain_at: Some(1),
            events: [(0, 30), (45, 1)]
                .map(|(age, duration)| {
                    (
                        age,
                        crate::AttackEvent::Contact {
                            definition: contact.clone(),
                            duration,
                        },
                    )
                })
                .into(),
            recovery: 2,
            ..crate::tests::attack(45)
        });
        let mut martial = action.clone();
        martial.normal = None;
        martial.tp_cost = 4;
        prepared.resources.actions.entries[7] = Arc::new(martial);
        let definition = prepared.resources.actor_setup[0].control.clone().unwrap();
        let mut battle = prepared.finish()?;
        let mut cues = vec![];
        battle.start_control_normal(PLAYER, &definition, NormalAttack::AerialSlash, &mut cues)?;
        let normal = cues
            .iter()
            .find_map(|cue| match cue {
                Cue::Started { action, .. } => Some(*action),
                _ => None,
            })
            .unwrap();
        let mut id = normal;
        assert!(battle.actors[0].movement.airborne_action);
        let mut landed = false;
        for update in 0..60 {
            let before = &battle.actors[0];
            let crosses_floor = before.position[1] + before.movement.vertical < 0.;
            let frame = battle.step(player_buttons(false, chain && update == 1, false, [0; 2]))?;
            for action in frame.started_actions(PLAYER) {
                assert!(chain);
                assert_eq!(battle.action_definition(action), Some(ActionKey(7)));
                assert!(frame.actors[0].position[1] > crate::movement::GROUND_TOLERANCE);
                assert!(battle.sequence(&normal).is_none());
                id = action;
            }
            let hits = frame.count_cues(|cue| matches!(cue,
                Cue::Hit { actor: ActorId(1), source: crate::ContactSource::Melee { action, .. }, .. }
                    if *action == id));
            if frame.actors[0].position[1] > 0.1 {
                assert_eq!(hits, 0);
                continue;
            }
            assert!(crosses_floor, "regression must exercise floor correction");
            assert_eq!(hits, 1, "final airborne contact was discarded");

            assert_eq!(frame.actors[1].hp, 45);
            assert_eq!(id != normal, chain, "requested aerial chain did not start");
            assert_eq!(frame.actors[0].normal_landing_attack, !chain);
            assert_eq!(battle.action_recovery_remaining(id).is_some(), !chain);
            assert_eq!(
                frame.model_requests.iter().any(|request| matches!(
                    request,
                    crate::ModelRequest::Play { actor: PLAYER, motion, pose }
                        if *motion == missing_motions().landing
                            && pose.rate == 0.4 && pose.blend == 6 && !pose.restart
                )),
                !chain,
            );
            assert_eq!(
                frame.actors[0].activity,
                if chain {
                    Activity::Action
                } else {
                    Activity::Recovering
                }
            );
            assert!(!frame.actors[0].movement.airborne_action);
            landed = true;
            break;
        }
        assert!(landed, "airborne normal never landed");
        let mut grounded_hits = 0;
        let mut portrait_edges = Vec::new();
        for _ in 0..60 {
            let frame = battle.step(input([80, 0], !chain))?;
            for _ in frame.hits_on(ActorId(1)) {
                assert!(chain);
                assert_eq!(frame.actors[0].position[1], 0.);
                grounded_hits += 1;
            }
            if !chain && let Some(remaining @ (2 | 3)) = battle.action_recovery_remaining(id) {
                portrait_edges.push((remaining, frame.actors[0].normal_landing_attack));
            }
            if battle.action_age(id).is_none() {
                break;
            }
            assert_eq!(
                battle.next_action,
                id.0 + 1,
                "landing cannot chain an attack"
            );
        }
        assert!(battle.action_age(id).is_none());
        assert_eq!(grounded_hits, u8::from(chain));
        if !chain {
            // The final chain visit precedes the two authored recovery updates.
            assert_eq!(portrait_edges, [(3, true), (2, false)]);
        }
    }
    Ok(())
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

fn shortcuts_prepared(control: Control) -> PreparedBattle {
    let mut candidate = prepared(control);
    let prepared = &mut candidate.resources;
    prepared.actor_setup[0].techniques = [1, 35, 34, 4]
        .into_iter()
        .map(|catalogue| {
            let action = prepared
                .actions
                .insert(crate::ActionDefinition::attack(crate::tests::attack(90), 4));
            crate::PreparedTechnique {
                player_range: [0., 800.],
                ai_range: [0., 800.],
                capabilities: crate::TechniqueCapabilities {
                    family: Some(crate::ArteFamily::Basic),
                    uses_weapon_reach: true,
                    ..Default::default()
                },
                ..crate::tests::technique(action, catalogue)
            }
        })
        .collect();
    candidate
}

fn shortcuts_battle(control: Control) -> Battle {
    shortcuts_prepared(control).finish().unwrap()
}

#[test]
fn held_guard_survives_countdown_and_hit_stop_then_allows_attack() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        for hit_stop in [0, 2] {
            let mut moving = prepared(mode);
            moving.actors[0].movement.forward = 6.;
            moving.actors[0].hit_stop = hit_stop;
            let mut moving = moving.finish()?;
            let x = if hit_stop == 0 { 6. } else { 0. };
            let mut rows = vec![(Input(guard_input()), (x, false))];
            rows.extend((1..hit_stop).map(|_| (Tick, (x, false))));
            rows.push((Tick, (x + 6., true)));
            moving.trace_actor(PLAYER, rows, |a| (a.position[0], a.guard.active))?;
        }
        let mut battle = battle(mode);
        battle.set_diagnostics(Default::default());
        let selected = battle.step(guard_input())?;
        assert_eq!(selected.actors[0].activity, Activity::Guarding);
        let mut tap = battle.clone();
        let held = tap.idle()?;
        assert!(held.actors[0].guard.active);
        if mode == SemiAuto {
            let mut approach = tap.clone();
            approach.actors[1].position[0] = -400.;
            let selected = approach.step(player_buttons(true, false, true, [0; 2]))?;
            assert_eq!(selected.targets[0], Some(ActorId(1)));
            assert_eq!(selected.actors[0].activity, Activity::Approaching);
            assert_eq!(selected.actors[0].position, held.actors[0].position);
            assert_ne!(selected.actors[0].heading, held.actors[0].heading);
            let braking = approach.step(guard_input())?;
            assert_eq!(braking.actors[0].movement.locomotion, Locomotion::Stop);
        }
        for _ in 1..crate::guard::BLOCK_RECOVERY_TICKS {
            assert_eq!(tap.idle()?.actors[0].activity, Activity::Guarding);
        }
        assert_eq!(tap.idle()?.actors[0].activity, Activity::Idle);
        assert!(!selected.actors[0].guard.active);
        let paused = battle.step_paused()?;
        assert_eq!(paused.update, selected.update);
        assert!(!paused.actors[0].guard.active);
        let admitted = battle.step(guard_input())?;
        assert!(admitted.actors[0].guard.active);
        battle.play(Hold(guard_input(), 40))?;
        assert!(battle.actors[0].guard.active);
        let position = battle.actors[0].position;
        battle.step(player_buttons(false, false, true, [80, 0]))?;
        assert_eq!(battle.actors[0].position, position);

        battle.actors[0].hit_stop = 2;
        battle.trace_actor(
            PLAYER,
            [
                (Tick, (Activity::Guarding, true)),
                (Tick, (Activity::Guarding, true)),
                (Tick, (Activity::Idle, false)),
            ],
            |actor| (actor.activity, actor.guard.active),
        )?;
        battle.step(guard_input())?;
        battle.step(player_buttons(true, false, true, [0; 2]))?;
        wait_for_action(&mut battle, ActionKey(0))?;
        assert!(!battle.actors[0].guard.active);
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}

#[test]
fn resolved_artes_take_priority_over_attack_and_guard_and_pay_tp_once() -> Result<()> {
    for (stick, catalogue, selected) in [
        ([48, 48], 1, 7),
        ([-49, 48], 4, 10),
        ([80, 49], 35, 8),
        ([-80, -49], 34, 9),
    ] {
        let mut battle = shortcuts_battle(Manual);
        let mut pressed = player_buttons(true, true, true, stick);
        pressed.controllers[0].assigned_arte = Some(TechniqueId(catalogue));
        battle.step(pressed)?;
        let action = wait_for_action(&mut battle, ActionKey(selected))?;
        assert!(!battle.is_diagnostic());
        assert_eq!(battle.sequence(&action).unwrap().target, ActorId(1));
        assert_eq!(battle.actors[0].tp, 36);
        let mut held = guard_input();
        held.controllers[0].technique.held = true;
        battle.trace(repeat_n((Input(held), (36, true)), 3), |b, _| {
            (b.actors[0].tp, b.sequence(&action).is_some())
        })?;
    }
    Ok(())
}

#[test]
fn insufficient_tp_and_unbound_tech_button_do_not_admit_or_spend() -> Result<()> {
    let mut battle = shortcuts_battle(Manual);
    battle.actors[0].tp = 3;
    let frame = battle.step(player_buttons(false, true, true, [0; 2]))?;
    assert_eq!(frame.actors[0].activity, Activity::Guarding);
    assert_eq!(frame.actors[0].tp, 3);
    assert!(frame.has_cue(insufficient_tp));
    let mut empty = shortcuts_battle(Manual);
    let mut pressed = arte_input(1);
    pressed.controllers[0].assigned_arte = None;
    let frame = empty.step(pressed)?;
    assert_eq!(frame.actors[0].tp, 40);
    assert!(frame.actions.is_empty());
    assert_eq!(frame.actors[0].activity, Activity::Idle);
    Ok(())
}

#[test]
fn technique_uses_player_range_and_approach_defers_payment_until_arrival() -> Result<()> {
    for (distance, approaches) in [(100., false), (1000., true)] {
        let mut battle = shortcuts_battle(SemiAuto);
        battle.actors[1].position[0] = distance;
        let frame = battle.step(player_buttons(false, true, false, [0; 2]))?;
        assert!(frame.actions.is_empty());
        assert_eq!(battle.actors[0].tp, 40);
        if approaches {
            assert!(frame.actors[0].position[0] > 0.);
            assert_eq!(frame.actors[0].activity, Activity::Approaching);
            assert_eq!(frame.actors[0].tp, 40);
            battle.actors[1].position[0] = 100.;
        }
        wait_for_action(&mut battle, ActionKey(7))?;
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
        wait_for_action(&mut retreat, ActionKey(7))?;
        assert_eq!(retreat.actors[0].movement.direction[0], facing);
        assert_eq!(retreat.actors[0].tp, 36);
    }
    Ok(())
}

#[test]
fn third_normal_can_buffer_a_technique_during_hit_stop_without_a_fourth_normal() -> Result<()> {
    let mut battle = shortcuts_battle(Manual);
    let third = three_normals(&mut battle)?;

    let age = battle.action_age(third);
    battle.actors[0].hit_stop = 2;
    battle.step(arte_input(1))?;
    assert_eq!(battle.action_age(third), age);

    assert_eq!(battle.actors[0].tp, 40);
    wait_for_action(&mut battle, ActionKey(7))?;
    assert_eq!(battle.actors[0].tp, 36);
    assert_eq!(battle.actors[0].attack_power, 70);
    Ok(())
}

#[test]
fn technique_chain_checks_tp_at_consumption_and_keeps_the_normal_on_rejection() -> Result<()> {
    let mut battle = shortcuts_battle(Manual);
    battle.actors[0].tp = 3;
    let frame = battle.buffer_first_arte()?;
    assert_cue!(not frame.cues, Cue::Rejected { .. });

    step_idle(&mut battle, 14)?;

    assert!(battle.sequence(&ActionId(1)).is_some());
    assert_eq!(battle.next_action, 2);
    assert_eq!(battle.actors[0].tp, 3);
    Ok(())
}

fn active_normal() -> Result<Battle> {
    let mut battle = battle(Manual);
    assert!(battle.start_actor_command(action_request(0, ActionKey(0), 1), &mut vec![])?);
    battle.idle()?;
    battle.actors[0].heading = 0.;
    battle.actors[0].facing_direction = [0., 0., 1.];
    battle.actors[0].movement.direction = [1., 0., 0.];
    battle.actors[0].movement.forward = 6.;
    Ok(battle)
}

fn pending_technique(control: Control, casting: bool) -> Result<Battle> {
    let mut candidate = shortcuts_prepared(control);
    if casting {
        candidate.resources.actions.entries[7] = Arc::new(crate::tests::cast(90, 4));
    }
    let owner = &mut candidate.actors[0];
    owner.tp = 20;
    owner.heading = 0.;
    owner.facing_direction = [0., 0., 1.];
    owner.movement.direction = [1., 0., 0.];
    owner.movement.forward = 6.;
    let mut battle = candidate.finish()?;
    battle.start(action_request(0, ActionKey(7), 1), &mut vec![])?;
    Ok(battle)
}

#[test]
fn admitted_actions_wait_for_facing_then_move_without_repaying() -> Result<()> {
    for (mut battle, waiting_tp, opening_tp) in [
        (active_normal()?, 40, 40),
        (pending_technique(Manual, false)?, 20, 16),
        (pending_technique(Auto, false)?, 20, 16),
        (pending_technique(Manual, true)?, 20, 20),
    ] {
        let age = battle.action_age(ActionId(1)).unwrap();
        let mut held = false;
        battle.idle_until(8, |battle, _| {
            let owner = &battle.actors[0];
            assert_eq!(owner.facing_direction, [1., 0., 0.]);
            if battle.action_age(ActionId(1)).unwrap() > age {
                return true;
            }
            assert_eq!(owner.tp, waiting_tp);
            assert_eq!(owner.position, [0.; 3]);
            held = true;
            false
        })?;
        let owner = &battle.actors[0];
        assert!(held, "an admitted action must wait for the turn");
        assert_eq!(owner.tp, opening_tp);
        assert!((owner.heading - 90.).abs() < 0.001);
        assert!(owner.position[0] > 0.);
        battle.idle()?;
        assert_eq!(battle.actors[0].tp, opening_tp);
    }
    Ok(())
}

#[test]
fn airborne_party_and_turn_disabled_actions_do_not_wait_for_facing() -> Result<()> {
    for (side, height, turning_disabled, advances) in [
        (Side::Party, 50., false, true),
        (Side::Enemy, 50., false, false),
        (Side::Party, 0., true, true),
    ] {
        let mut candidate = prepared(Manual);
        if side == Side::Enemy {
            candidate.actors[0].side = Side::Enemy;
            candidate.actors[1].side = Side::Party;
            candidate.resources.actor_setup[0].control = None;
            crate::tests::assign_action(&mut candidate, 0, ActionKey(0));
            let setup = &mut candidate.resources.actor_setup[0];
            setup.decision = None;
            let decision = setup.enemy_decision.as_mut().unwrap();
            decision.walk_speed = 5.;
            decision.turn_ticks = 8;
            decision.choices[0].requirements = Default::default();
            decision.choices[0].target_policy = Some(crate::TargetPolicy::Nearest);
            decision.choices[0].return_to_formation = true;
        }
        let owner = &mut candidate.actors[0];
        owner.position[1] = height;
        owner.heading = 0.;
        owner.facing_direction = [0., 0., 1.];
        owner.movement.turning_disabled = turning_disabled;
        candidate.targets = [1, 0, 1].map(ActorId).to_vec();
        let mut battle = candidate.finish()?;
        battle.start(action_request(0, ActionKey(0), 1), &mut vec![])?;
        battle.idle()?;
        assert_eq!(battle.action_age(ActionId(1)).unwrap() > 0, advances);
        if advances {
            assert_eq!(battle.actors[0].heading, 0.);
        } else {
            assert!(battle.actors[0].heading > 0. && battle.actors[0].heading < 90.);
        }
    }
    Ok(())
}

#[test]
fn hit_stop_holds_the_admitted_action_and_movement_without_repaying() -> Result<()> {
    let mut battle = pending_technique(Manual, false)?;
    battle.actors[0].heading = 90.;
    battle.actors[0].hit_stop = 2;
    battle.actors[0].position[1] = -1.;
    let action = ActionId(1);
    let hold = [1, 0].map(|remaining| (Tick, (remaining, 0, [0.; 3], 20)));
    battle.trace(hold, |b, _| {
        let owner = &b.actors[0];
        (
            owner.hit_stop,
            b.action_age(action).unwrap(),
            owner.position,
            owner.tp,
        )
    })?;
    let paid = |battle: &Battle, frame: &crate::BattleFrame| {
        (frame.actors[0].tp, battle.action_age(action))
    };
    battle.trace([(Tick, (16, Some(1)))], paid)?;
    let settled = battle.play(Wait(6))?;
    assert_eq!(settled.actors[0].tp, 16);
    assert!(battle.action_age(action).unwrap() > 0);
    assert!(battle.actors[0].position[0] > 0.);
    Ok(())
}

#[test]
fn recovery_keeps_movement_and_resumes_input_without_repaying() -> Result<()> {
    for mut battle in [
        active_normal()?,
        pending_technique(Manual, false)?,
        pending_technique(Manual, true)?,
    ] {
        // Recovery follows the real entry visit, which owns no movement.
        let active = |battle: &Battle| battle.action_age(ActionId(1)).is_some_and(|age| age > 0);
        if !active(&battle) {
            battle.idle_until(8, |battle, _| active(battle))?;
        }
        let paid_tp = battle.actors[0].tp;
        let before = battle.actors[0].position;
        battle.sequence_mut(&ActionId(1)).unwrap().execution =
            crate::action::Execution::Recovering { remaining: 5 };
        battle.idle()?;
        assert!(battle.actors[0].position[0] > before[0]);
        assert_eq!(battle.actors[0].tp, paid_tp);
        battle.idle_until(16, |battle, _| battle.activity(PLAYER) == Activity::Idle)?;
        assert_eq!(battle.activity(PLAYER), Activity::Idle);
        let position = battle.actors[0].position;
        battle.step(input([70, 0], false))?;
        assert_ne!(battle.actors[0].position, position);
        assert_eq!(battle.actors[0].tp, paid_tp);
    }
    Ok(())
}

#[test]
fn player_normal_approach_ignores_the_authored_auto_minimum() -> Result<()> {
    let mut battle = battle(SemiAuto);
    battle.prepared.control_mut(0).normals[0].minimum_reach = 100.;
    battle.step(input([0; 2], true))?;
    assert_eq!(battle.actors[0].movement.forward, 0.);
    assert_eq!(battle.actors[0].position, [0.; 3]);
    let frame = battle.idle()?;
    assert_eq!(
        frame.actions.len(),
        1,
        "in-range admission does not retreat to Auto's minimum"
    );
    Ok(())
}

#[test]
fn physical_target_holds_continue_during_pause_but_selection_waits_for_gameplay() -> Result<()> {
    for pause in 0..2 {
        let mut battle = battle(Manual);
        if pause == 1 {
            battle.request_timed_hold(10, None);
        }
        let holding =
            (1..=10).map(|tick| (Input(hold_target(tick == 1, pause == 0)), (None, tick)));
        let released = Input(input([0; 2], false));
        // A fresh press during a menu restarts the physical duration.
        let resume = [
            (Input(hold_target(false, false)), (Some(PLAYER), 11)),
            (released, (None, 0)),
            (Input(hold_target(true, true)), (None, 1)),
            (Input(hold_target(false, false)), (None, 2)),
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

#[test]
fn target_selector_pauses_all_actors_and_actions_until_release() -> Result<()> {
    let mut candidate = prepared(Manual);
    crate::tests::assign_action(&mut candidate, 1, ActionKey(0));
    crate::tests::assign_action(&mut candidate, 2, ActionKey(0));
    let mut battle = candidate.finish()?;
    battle.release_test_spell(ActorId(1), crate::SpellSlot::Primary, &mut vec![])?;
    for count in 1..=9 {
        let mut held = hold_target(false, false);
        if count == 1 {
            held.actions = vec![
                action_request(1, ActionKey(0), 0),
                action_request(2, ActionKey(0), 0),
            ];
        }
        assert_eq!(battle.step(held)?.target_selector, None);
    }
    let before = battle.snapshot();
    let ages = |battle: &Battle| [1, 2, 3].map(|id| battle.action_age(ActionId(id)).unwrap());
    let frozen = ages(&battle);
    for _ in 0..4 {
        let mut held = input([70, 0], true);
        held.controllers[0].target.held = true;
        let paused = battle.step(held)?;
        assert_eq!(paused.target_selector, Some(PLAYER));
        assert_eq!(paused.update, before.update);
        assert_eq!(paused.actions.len(), before.actions.len());
        assert!(paused.cues.is_empty());
        for (actor, previous) in paused.actors.iter().zip(&before.actors) {
            assert_eq!(
                (actor.position, actor.activity, actor.hp),
                (previous.position, previous.activity, previous.hp)
            );
        }
        assert_eq!(ages(&battle), frozen);
    }
    let mut released = input([0; 2], false);
    released.controllers[0].target.released = true;
    assert_eq!(battle.step(released)?.target_selector, None);
    let resumed = battle.idle()?;
    assert_eq!(resumed.actions.len(), before.actions.len());
    assert_eq!(ages(&battle), frozen.map(|age| age + 1));
    Ok(())
}

#[test]
fn selector_release_changes_desired_facing_without_moving_or_turning_while_paused() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        let mut battle = battle(mode);
        let heading = 90_f32.next_up();
        battle.actors[0].heading = heading;
        for _ in 0..3 {
            let idle = battle.idle()?;
            assert_eq!(idle.actors[0].heading, heading);
        }
        battle.actors[0].heading = 0.;
        battle.actors[0].movement.direction = [0., 0., -1.];
        battle.actors[1].position = [200., 0., 0.];
        battle.target_selector = Some(PLAYER);
        let before = battle.snapshot();
        let released = battle.idle()?;
        assert_eq!(released.target_selector, None);
        assert_eq!(released.update, before.update);
        assert_eq!(released.actors[0].heading, before.actors[0].heading);
        assert_eq!(released.actors[0].position, before.actors[0].position);
        assert_eq!(
            released.actors[0].movement.direction,
            released.actors[0].facing_direction
        );
        assert!(released.actors[0].facing_direction[0] > 0.99);
        let held = battle.step_paused()?;
        assert_eq!(held.actors[0].heading, before.actors[0].heading);
        step_idle(&mut battle, 8)?;
        assert!((battle.actors[0].heading - 90.).abs() < 0.01);
    }
    Ok(())
}

#[test]
fn changing_live_target_preserves_the_committed_attack() -> Result<()> {
    let mut battle = active_normal()?;
    let committed = battle.sequence(&ActionId(1)).unwrap().target;
    battle.set_decision_target(PLAYER, ActorId(2))?;
    assert_eq!(battle.target(PLAYER), Some(ActorId(2)));
    assert_eq!(battle.sequence(&ActionId(1)).unwrap().target, committed);
    assert_eq!(
        battle.runtime[0].control.as_ref().unwrap().attack_target,
        committed
    );
    Ok(())
}

#[test]
fn arte_boost_shortcuts_and_approach_check_live_cost() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        for tp in [4, 5] {
            let mut battle = shortcuts_battle(mode);
            battle.actors[0].equipment.damage.physical_arte_boost = true;
            battle.actors[0].tp = tp;
            let frame = battle.step(arte_input(1))?;
            if tp == 4 {
                assert!(frame.has_cue(insufficient_tp));
                assert!(battle.runtime[0].task().approach().is_none());
                assert_eq!(battle.actors[0].tp, 4);
            } else {
                wait_for_action(&mut battle, ActionKey(7))?;
                assert_eq!(battle.actors[0].tp, 0);
                battle.idle()?;
                assert_eq!(battle.actors[0].tp, 0);
            }
        }
    }
    // Direct callers cannot bypass the shortcut's earlier affordability gate.
    for mode in [Manual, SemiAuto, Auto] {
        let mut battle = shortcuts_battle(mode);
        battle.actors[0].equipment.damage.physical_arte_boost = true;
        battle.actors[0].tp = 4;
        let request = action_request(0, ActionKey(7), 1);
        for (tp, expected) in [(4, false), (5, true)] {
            battle.actors[0].tp = tp;
            let accepted = battle.request_approach(request, ActorId(1), approach([0., 800.]))?;
            assert_eq!(accepted, expected, "{mode:?} TP {tp}");
            if !expected {
                assert!(battle.runtime[0].task().approach().is_none());
            }
        }
        assert_eq!(battle.actors[0].tp, 5);
    }
    Ok(())
}

#[test]
fn ex134_buffered_player_chain_rechecks_quote_at_consumption() -> Result<()> {
    let mut battle = shortcuts_battle(Manual);
    battle.actors[0].equipment.damage.physical_arte_boost = true;
    battle.actors[0].tp = 5;
    battle.buffer_first_arte()?;

    battle.actors[0].tp = 4; // Still enough for raw cost, insufficient for quote5.

    let mut rejected = false;
    for _ in 0..14 {
        rejected |= battle.idle()?.has_cue(insufficient_tp);
    }
    assert!(rejected);

    assert!(battle.sequence(&ActionId(1)).is_some());
    assert_eq!(battle.next_action, 2);
    assert_eq!(battle.actors[0].tp, 4);
    Ok(())
}

#[test]
fn arte_boost_companion_chain_uses_live_cost() -> Result<()> {
    {
        let mut battle = companion_battle(true);
        battle.actors[0].equipment.damage.physical_arte_boost = true;

        let action = &battle.prepared.actions[ActionKey(7)];
        assert_eq!(battle.action_quote(PLAYER, ActionKey(7)), 6);
        assert_eq!(action.tp_cost, 5);
        battle.actors[0].tp = 5;
        assert!(!battle.queue_companion_chain(PLAYER, ActionKey(7))?);

        battle.actors[0].tp = 6;
        assert!(battle.queue_companion_chain(PLAYER, ActionKey(7))?);

        assert_eq!(battle.actors[0].tp, 6);
    }
    let mut battle = companion_battle(true);
    battle.actors[0].equipment.damage.physical_arte_boost = true;
    battle.actors[0].tp = 5;
    step_idle(&mut battle, 15)?;
    battle.confirm_actor_contact(PLAYER);
    battle.idle()?;
    assert!(!battle.has_sequence(ActionKey(7)));
    assert_eq!(battle.actors[0].tp, 5);

    Ok(())
}

fn usage_shortcuts_battle() -> Battle {
    let prepared = shortcuts_prepared(Manual)
        .trained(PLAYER, &[1, 35, 34, 4], &[(1, 49)])
        .unwrap();
    prepared.finish().unwrap()
}

#[test]
fn martial_chain_counts_the_accepted_new_catalogue_at_consumption_only() -> Result<()> {
    for (tp, expected) in [(40, (50, 1, 36)), (3, (49, 0, 3))] {
        let mut battle = usage_shortcuts_battle();
        battle.actors[0].tp = tp;
        battle.buffer_first_arte()?;
        assert_eq!(battle.technique_uses(PLAYER, TechniqueId(1)), Some(49));
        battle.play(Wait(16))?;
        let owner = &battle.actors[0];
        let count = battle.technique_uses(PLAYER, TechniqueId(1)).unwrap();
        assert_eq!(
            (count, owner.proficiency, owner.tp),
            expected,
            "starting TP {tp}"
        );
    }
    Ok(())
}

mod shortcut_tests;

#[test]
fn equipped_combo_limit_allows_an_extra_normal() -> Result<()> {
    for extra in [0, 1] {
        let mut battle = battle(Manual);
        battle.actors[0].equipment.normal_combo_limit = 3 + extra;
        for (x, delay) in [(0, 1), (80, 15), (0, 15), (80, 14)] {
            battle.step(input([x, 0], true))?;
            step_idle(&mut battle, delay)?;
        }
        assert_eq!(battle.next_action, 4 + u64::from(extra));
    }
    Ok(())
}

#[test]
fn assigned_artes_ignore_stick_direction_and_keep_manual_and_auto_tp_admission() -> Result<()> {
    for mode in [Manual, SemiAuto, Auto] {
        let mut prepared = shortcuts_prepared(mode);
        if mode == Auto {
            prepared.resources.actor_setup[0].companion = Some(companion_policy(1));
            crate::companion::tests::inert_decision(&mut prepared, PLAYER);
        }

        let mut battle = prepared.finish()?;
        let initial = battle.actors[0].tp;
        battle.step(BattleInput::from(ControlInput {
            assigned_arte: Some(TechniqueId(34)),
            stick: [70, 70], // The physical direction cannot choose a different arte.
            ..ControlInput::neutral(PLAYER)
        }))?;
        let action = wait_for_action(&mut battle, ActionKey(9))
            .with_context(|| format!("assigned arte in {mode:?}"))?;
        assert!(battle.sequence(&action).is_some());
        assert_eq!(battle.actors[0].tp, initial - 4);
        crate::tests::step_idle(&mut battle, 3)?;
        assert_eq!(battle.actors[0].tp, initial - 4);
    }
    let mut battle = shortcuts_battle(Manual);
    battle.actors[0].tp = 3;
    let frame = battle.step(BattleInput::from(ControlInput {
        assigned_arte: Some(TechniqueId(34)),
        ..ControlInput::neutral(PLAYER)
    }))?;
    assert_eq!(battle.actors[0].tp, 3);
    assert!(frame.has_cue(insufficient_tp));
    Ok(())
}
