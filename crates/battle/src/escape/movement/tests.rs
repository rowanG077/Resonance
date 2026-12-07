use super::*;
use crate::tests::scenario::commands;
use crate::{
    ActionDefinition, ActionKey,
    Activity::{Approaching, Escaping, Idle, Jumping, Recovering},
    Control::{self, Auto, Manual, SemiAuto},
    ControlInput, ControlMotions, EscapeActorDefinition, EscapeDefinition, MotionBinding,
    PolicyLimits, PreparedBattle, ResourceId,
    companion::tests::inert_decision,
    mobility::Mobility,
    tests::{
        self, assert_cue,
        scenario::{
            Step::{Hold, Pause, Start, Tick, Wait},
            approach, formation,
        },
    },
};
use resonance_content::{observe, scenarios};
use std::sync::Arc;

const PLAYER: ActorId = ActorId(0);
const NEAR: ActorId = ActorId(1);
const FAR: ActorId = ActorId(2);

fn motion(clip: u16) -> MotionBinding {
    MotionBinding {
        model: ResourceId(7),
        clip,
    }
}

fn prepared(control: Control, enemies: usize) -> PreparedBattle {
    let rows = [
        (Side::Party, control, [0.; 2]),
        (Side::Enemy, Control::Enemy, [100., 0.]),
        (Side::Enemy, Control::Enemy, [200., 0.]),
    ];
    let mut battle = formation(1, Some(1.), rows.into_iter().take(1 + enemies));
    battle.actors[0].hp = battle.actors[0].equipment.max_hp;
    let mut attack = crate::PreparedAttack::new(30);
    attack.recovery = 2;
    battle.resources.actor_setup[0].control = Some(battle.controls(3., attack));
    let controls = battle.resources.control_mut(0);
    for normal in &mut controls.normals {
        normal.reach = 50.;
    }
    controls.motions = Some(ControlMotions {
        walk: motion(1),
        run: motion(19),
        stop: motion(18),
        landing: motion(0),
    });
    let limits = PolicyLimits {
        tp_reserve_percent: 30,
        healing_threshold_percent: 0,
        buff_max_level_advantage: 8,
        idle_tp_reserve_percent: 30,
    };
    battle.resources.actor_setup[0].companion =
        Some(tests::companion_profile([1, 5, 1], [limits; 8]));
    if control == Auto {
        inert_decision(&mut battle, PLAYER);
    }
    battle
        .with_escape(EscapeDefinition {
            allowed: true,
            level_difference: 0,
            magic_mist: false,
            actors: vec![EscapeActorDefinition {
                actor: PLAYER,
                request: None,
                cancel: None,
                success: None,
            }],
        })
        .with_arena_boundary()
}

fn fixture(control: Control) -> Result<Battle> {
    prepared(control, 1).finish()
}

fn airborne(battle: &mut Battle, height: f32, movement: Mobility) {
    battle.actors[0].position[1] = height;
    battle.actors[0].movement.vertical = -2.;
    battle.set_task(0, ActorTask::Mobility(movement));
}

fn depart(battle: &mut Battle, forced: bool) -> Result<()> {
    battle.recognize_escape(forced)?;
    assert_eq!(battle.recognize_result(), Some(BattleResult::Escaped));
    Ok(())
}

fn blocked_buttons(taunt: bool) -> ControlInput {
    let mut input = ControlInput::neutral(PLAYER);
    input.attack.pressed = true;
    input.assigned_arte = Some(crate::TechniqueId(185));
    input.guard.held = true;
    input.taunt.pressed = taunt;
    input.stick = [127, 127];
    input
}

commands! {
    dash_run_motion_and_escape_share_the_live_speed_multiplier(b[PLAYER] = fixture(Manual)?) {
        {
            b.actors[PLAYER].equipment.speed_multiplier = 1.1;
            let mut input = ControlInput::neutral(PLAYER);
            input.stick[0] = 80;
        } Hold(input.into(), 17) [a] => [(a.movement.forward - 6.6).abs() < 0.00001];
        { depart(b, false)?; } Wait(16) [a] => [(a.movement.forward - 6.6).abs() < 0.00001];
        { b.actors[PLAYER].equipment.speed_multiplier = 1.; } Tick [a] => [a.movement.forward => 6.];
    }

    departure_replaces_combat_activity_and_respects_menu_pause(b[PLAYER] = fixture(Manual)?) {
        {
            for (mode, forced) in [(Manual, false), (Auto, true)] {
                let mut b = fixture(mode)?;
                if forced {
                    b.enter_stun(PLAYER, &mut vec![]);
                    b.prepared.escape = None;
                    b.actors[PLAYER].time_stop = 30;
                    b.timed_hold = Some(crate::overlimit::Hold { remaining: 30, actor: Some(NEAR) });
                } else {
                    b.enter_player_guard(0);
                }
                depart(&mut b, forced)?;
                let initial = b.actors[PLAYER].position;
                b.play(Pause)?;
                assert_eq!(b.actors[PLAYER].position, initial);
                let frame = b.step(blocked_buttons(true).into())?;
                assert_cue!(not frame.cues, Cue::Started { .. });
                let owner = &b.actors[PLAYER];
                observe!(format_args!("{mode:?} departure");
                    b.activity(PLAYER) => Escaping; owner.position[0] < initial[0];
                    !owner.guard.active; !b.is_diagnostic();
                );
                b.idle()?;
            }
            depart(b, false)?;
            b.actors[PLAYER].availability = crate::ActorAvailability::Petrified;
            let position = b.actors[PLAYER].position;
        } Tick [a] => [b.activity(PLAYER) != Escaping, a.position => position];
    }
}

fn paid_attack(chain_at: Option<u16>) -> Result<(Battle, crate::ActionId, u16)> {
    let mut battle = fixture(Manual)?;
    let attack = Arc::make_mut(&mut battle.prepared.actions.entries[0]);
    attack.tp_cost = 5;
    tests::attack_mut(attack).chain_at = chain_at;
    let action = battle.play(Start(0, 0, 1))?.first_start(PLAYER);
    let tp = battle.actors[0].tp;
    Ok((battle, action, tp))
}

/// While an action finishes, departure must neither interrupt it nor start a successor.
#[track_caller]
fn completes(frame: &crate::BattleFrame, action: crate::ActionId) -> bool {
    assert!(!frame.cues.contains(&Cue::Interrupted { action }));
    assert_cue!(not frame.cues, Cue::Started { .. });
    frame.cues.contains(&Cue::Completed { action })
}

scenarios! {
    ordinary_departure_finishes_the_active_action_and_recovery_before_running(
        @owned (mut b, action, tp) = paid_attack(Some(3))?
    ) {
        {
            // A successor already buffered at success must not extend the departing combo.
            use crate::{action_selection::BufferedAction::Normal, NormalAttack::Thrust};
            b.runtime[PLAYER].combo.buffered = Some(Normal(Thrust));
            depart(&mut b, false)?;
            let mut completed = false;
            let mut recovered = false;
            b.drive_until(64, |_, _| blocked_buttons(false).into(), |b, f| {
                completed |= completes(f, action);
                recovered |= b.activity(PLAYER) == Recovering;
                b.activity(PLAYER) == Escaping
            })?;
        } => [completed, recovered, b.sequence(&action).is_none(), b.actors[PLAYER].tp => tp];
    }
    forced_departure_cancels_an_active_action_without_repaying_or_completing_it(
        @owned (mut b, action, tp) = paid_attack(None)?
    ) {
        { depart(&mut b, true)?; let f = b.idle()?; } => [
            f.cues.contains(&Cue::Interrupted { action }), !f.cues.contains(&Cue::Completed { action }),
            b.sequence(&action).is_none(), b.activity(PLAYER) => Escaping, b.actors[PLAYER].tp => tp,
        ];
    }
}

commands! {
    ordinary_departure_finishes_the_current_jump_and_accepts_raw_double_jump(
        b[PLAYER] = fixture(Manual)?
    ) {
        {
            b.actors[PLAYER].equipment.control_ex.double_jump = true;
            airborne(b, 50., Jump);
            let mut combat = b.clone();
            depart(b, false)?;
            let mut input = ControlInput::neutral(PLAYER);
            input.vertical_pressed = 1;
            input.stick[1] = 127;
            combat.step(input.into())?;
        } input [a] => [
            b.activity(PLAYER) => Jumping, a.position[1] > 50., a.movement.vertical > 0.,
            a.control_ex_state.double_jump_used,
        ];
        {
            for tick in 0..64 {
                b.step(input.into())?;
                combat.step(input.into())?;
                observe!(format_args!("tick {tick}");
                    b.actors[PLAYER].position[1] => combat.actors[PLAYER].position[1];
                    b.activity(PLAYER) => combat.activity(PLAYER);
                );
            }
        } => [b.activity(PLAYER) => Idle];
        Tick [a] => [b.activity(PLAYER) => Escaping, a.position[1] => 0.];
    }
}

#[derive(Clone, Copy, Debug)]
enum JumpCase {
    Swing,
    Cycle { attack: u32, release: u32 },
    Departure { selected: bool },
}

/// Issue the same input in combat and ordinary escape. Until running begins,
/// every attack cue, active action and position must match on the two clocks.
fn compare_jump(mut combat: Battle, case: JumpCase) -> Result<()> {
    use JumpCase::*;
    let mut escaping = combat.clone();
    depart(&mut escaping, false)?;
    if let Departure { selected } = case {
        for b in [&mut combat, &mut escaping] {
            b.idle()?;
            let mut input = ControlInput::neutral(PLAYER);
            input.attack.pressed = selected;
            b.step(input.into())?;
            assert_eq!(b.actors[1].availability, crate::ActorAvailability::Absent);
            assert_eq!(b.actors[1].hp, b.actors[1].equipment.max_hp);
            assert_eq!(
                b.target(PLAYER),
                Some(NEAR),
                "the next actor visit must refresh this stale target"
            );
            if selected {
                assert!(b.jump_approach(0));
            }
        }
    }
    let mut started = None;
    let mut completed = false;
    let mut recovered = false;
    let swing = matches!(case, Swing);
    for tick in 0..if swing { 96 } else { 8 } {
        let mut input = ControlInput::neutral(PLAYER);
        input.attack.pressed = match case {
            Swing => tick == 0,
            Cycle { attack, release } => {
                input.target.pressed = tick == 0;
                input.target.held = tick < release;
                input.target.released = tick == release;
                tick == attack
            }
            Departure { selected } => !selected && tick == 0,
        };
        let height = combat.actors[0].position[1];
        let normal = combat.step(input.into())?;
        let frame = escaping.step(input.into())?;
        let action_event = |cue: &&Cue| matches!(cue, Cue::Started { .. } | Cue::Completed { .. });
        assert!(
            normal
                .cues
                .iter()
                .filter(action_event)
                .eq(frame.cues.iter().filter(action_event)),
            "{case:?} frame {tick}: {:?} / {:?}",
            normal.cues,
            frame.cues
        );
        let action = frame.started_actions(PLAYER).next();
        let activity = escaping.activity(PLAYER);
        match case {
            Swing => {
                if tick == 0 {
                    assert_eq!(activity, Approaching);
                }
                if action.is_some() {
                    assert_eq!(tick, 1, "the swing starts on the visit after jump input");
                    assert_eq!(combat.actors[0].position[1], height);
                    assert!(started.is_none(), "jump command unexpectedly chained");
                }
                started = action.or(started);
                completed |=
                    started.is_some_and(|action| frame.cues.contains(&Cue::Completed { action }));
                recovered |= activity == Recovering;
                if activity == Escaping {
                    assert!(started.is_some() && completed && recovered);
                    return Ok(());
                }
                assert_eq!(activity, combat.activity(PLAYER));
            }
            Cycle { release, .. } => {
                assert!(normal.target_selector.is_none() && frame.target_selector.is_none());
                assert_eq!(escaping.target(PLAYER), combat.target(PLAYER));
                if tick == release {
                    let changed = Cue::TargetChanged {
                        actor: PLAYER,
                        target: FAR,
                    };
                    assert!(normal.cues.contains(&changed) && frame.cues.contains(&changed));
                    assert_eq!(escaping.target(PLAYER), Some(FAR));
                    let settle = escaping.runtime[0].target_settle_remaining;
                    observe!(settle => combat.runtime[0].target_settle_remaining, settle > 0);
                }
                if let Some(action) = action {
                    let target = if tick < release { NEAR } else { FAR };
                    assert_eq!(combat.sequence(&action).unwrap().target, target);
                    assert_eq!(escaping.sequence(&action).unwrap().target, target);
                    started = Some(action);
                }
            }
            Departure { .. } => {
                for (b, f) in [(&combat, &normal), (&escaping, &frame)] {
                    assert_eq!(b.target(PLAYER), Some(FAR));
                    assert_cue!(not f.cues, Cue::Rejected { actor: PLAYER, .. });
                }
                if let Some(action) = action {
                    assert_eq!(escaping.sequence(&action).unwrap().target, FAR);
                    started = Some(action);
                }
            }
        }
        assert_eq!(frame.actions, normal.actions, "{case:?} frame {tick}");
        assert_eq!(
            escaping.actors[0].position, combat.actors[0].position,
            "{case:?} frame {tick}"
        );
    }
    assert!(!swing, "jump command never completed departure handoff");
    assert!(started.is_some(), "{case:?} never started a jump attack");
    Ok(())
}

#[test]
fn escape_jump_attack_keeps_combat_admission_and_recovery_timing() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        for breakfall in [false, true] {
            let mut battle = fixture(mode)?;
            battle.actors[0].equipment.control_ex.rebound = breakfall;
            airborne(&mut battle, 100., if breakfall { Breakfall } else { Jump });
            compare_jump(battle, JumpCase::Swing)?;
        }
    }
    Ok(())
}

#[test]
fn escape_jump_target_release_and_attack_keep_combat_target_and_timing() -> Result<()> {
    for (attack, release) in [(1, 1), (0, 1), (0, 4)] {
        for mode in [Manual, SemiAuto] {
            let mut battle = prepared(mode, 2).finish()?;
            airborne(&mut battle, 200., Jump);
            assert_eq!(battle.target(PLAYER), Some(NEAR));
            compare_jump(battle, JumpCase::Cycle { attack, release })?;
        }
    }
    Ok(())
}

#[test]
fn escape_jump_refreshes_target_after_a_living_enemy_leaves_the_arena() -> Result<()> {
    for selected in [false, true] {
        for mode in [Manual, SemiAuto] {
            let mut prepared = prepared(mode, 2);
            let departure = prepared.resources.actions.insert(ActionDefinition {
                normal: None,
                execution: crate::ActionExecution::LeaveArena,
                tp_cost: 0,
            });
            let row = tests::enemy_choice(departure);
            prepared.resources.actor_setup[1].enemy_decision =
                Some(tests::enemy_decision(vec![row]));
            let actor = &mut prepared.actors[1];
            actor.position = [899.5, 0., 0.];
            actor.hp = actor.equipment.max_hp;
            let mut battle = prepared.finish()?;
            battle.runtime[0].set_target(NEAR);
            airborne(&mut battle, 200., Jump);
            battle.start_admitted_action(NEAR.request(departure, PLAYER), &mut vec![])?;
            compare_jump(battle, JumpCase::Departure { selected })?;
        }
    }
    Ok(())
}

scenarios! {
    escape_refreshes_an_auto_characters_committed_airborne_target(@owned mut p = prepared(Auto, 2)) {
        {
            let action = p.resources.actions.insert(tests::action(90));
            let mut row = tests::technique(action, 185);
            row.capabilities.regal_family = Some(crate::RegalArteFamily::Aerial);
            row.capabilities.target = crate::TechniqueTarget::Enemy;
            p.resources.actor_setup[PLAYER].techniques = vec![row];
            let mut b = p.finish()?;
            b.runtime[PLAYER].set_target(NEAR);
            airborne(&mut b, 200., Jump);
        } => [b.queue_technique(PLAYER, action)?];
        { b.idle()?; } => [b.activity(PLAYER) => Approaching];
        {
            depart(&mut b, false)?;
            b.actors[NEAR].availability = crate::ActorAvailability::Absent;
            b.play(Wait(4))?;
        } => [
            b.target(PLAYER) => Some(FAR),
            b.sequences().any(|(_, s)| s.action == action && s.target == FAR),
        ];
    }
    departure_works_with_unavailable_run_feedback(
        @owned mut p = prepared(Manual, 1); binding in [false, true]
    ) {
        {
            if !binding { p.resources.control_mut(0).motions = None; }
            let mut b = p.finish()?;
            b.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(false));
            if binding {
                b.prepared.control_mut(0).motions.as_mut().unwrap().run.clip = 255;
            }
            depart(&mut b, false)?;
            b.idle()?;
        } => [
            b.activity(PLAYER) => Escaping, b.actors[PLAYER].position[0] < 0.,
            !b.is_diagnostic(), !b.diagnostics().has_errors(),
        ];
    }
}

#[test]
fn escape_raw_attack_does_not_start_ground_nonjump_or_forced_work() -> Result<()> {
    use ActorTask::Mobility as Moving;
    for (task, forced) in [
        (ActorTask::None, false),
        (Moving(Mobility::LaunchJump), false),
        (Moving(Mobility::LaunchBackstep), false),
        (Moving(Mobility::Landing(2)), false),
        (ActorTask::Taunt { remaining: 30 }, false),
        (Moving(Breakfall), false),
        (Moving(Jump), true),
    ] {
        let mut battle = fixture(Manual)?;
        let grounded = matches!(task, ActorTask::None);
        battle.set_task(0, task);
        if !grounded {
            battle.actors[0].position[1] = 100.;
            battle.actors[0].movement.vertical = -2.;
        }
        depart(&mut battle, forced)?;
        for tick in 0..8 {
            let mut input = ControlInput::neutral(PLAYER);
            input.attack.pressed = tick == 0;
            let frame = battle.step(input.into())?;
            assert_cue!(not frame.cues, Cue::Started { .. });
            if grounded || forced {
                assert_eq!(battle.activity(PLAYER), Escaping);
            }
        }
    }
    Ok(())
}

scenarios! {
    departure_leaves_the_arena_and_lands_even_with_a_coincident_target(
        @owned mut b = fixture(Manual)?; coincident in [false, true]
    ) {
        {
            b.actors[0].position = [849., 4., 0.];
            b.actors[0].facing_direction = [-1., 0., 0.];
            if coincident {
                b.actors[1].position = b.actors[0].position;
            }
            depart(&mut b, false)?;
            b.play(Wait(8))?;
        } => [
            b.actors[0].position[0] > 850., b.actors[0].position[1] => 0.,
            b.actors[0].movement.steering.arena_contact() => crate::ArenaContact::None,
        ];
    }
}

fn pending_departure(mut battle: Battle, actor: ActorId) -> Result<()> {
    let (target, range, clip, speed, activity) = if actor == PLAYER {
        (NEAR, 20., 19, 6., Escaping)
    } else {
        (PLAYER, 200., 0, 2., Idle)
    };
    Arc::make_mut(&mut battle.prepared.actions.entries[0]).tp_cost = 5;
    let request = actor.request(ActionKey(0), target);
    let mut path = approach([0., range]);
    path.motion = Some(motion(clip));
    path.speed = speed;
    assert!(battle.request_approach(request, target, path)?);
    let i = actor.index();
    let tp = battle.actors[i].tp;
    let uses = battle.technique_counts(actor).cloned();
    depart(&mut battle, false)?;
    let frame = if actor == PLAYER {
        battle.step(request.into())?
    } else {
        battle.idle()?
    };
    assert_cue!(
        frame.cues,
        Cue::Rejected { actor: id, reason: crate::Rejection::BattleEnding } if *id == actor
    );
    assert_cue!(not frame.cues, Cue::Started { actor: id, .. } if *id == actor);
    assert!(battle.runtime[i].task().approach().is_none());
    assert_eq!(battle.activity(actor), activity);
    assert_eq!(battle.actors[i].tp, tp);
    assert_eq!(battle.technique_counts(actor), uses.as_ref());
    if actor == NEAR {
        assert!(battle.actor_sequence(actor).is_none());
    }
    Ok(())
}

#[test]
fn escape_cancels_a_pending_attack_without_spending_tp_or_counting_use() -> Result<()> {
    pending_departure(fixture(SemiAuto)?, PLAYER)
}

fn enemy_fixture() -> Result<Battle> {
    let mut prepared = prepared(Manual, 1);

    prepared.resources.actor_setup[1].enemy_decision =
        Some(crate::tests::enemy_decision(vec![crate::EnemyChoice {
            return_to_formation: true,
            target_policy: Some(crate::TargetPolicy::Nearest),
            ..crate::tests::enemy_choice(crate::ActionKey(0))
        }]));

    inert_decision(&mut prepared, NEAR);
    prepared.finish()
}

scenarios! {
    escape_finishes_the_enemys_current_attack_without_followup_decisions(b = enemy_fixture()?) {
        {
            let action = Arc::make_mut(&mut b.prepared.actions.entries[0]);
            tests::attack_mut(action).chain_at = Some(3);
            let choices = &mut b.prepared.enemy_mut(1).choices;
            choices[0].chain_group = 1;
            choices[0].followup_chance = 100;
            let mut followup = choices[0].clone();
            followup.chain_group = 2;
            choices.push(followup);
            let id = b.play(Start(1, 0, 0))?.first_start(NEAR);
            b.runtime[NEAR].enemy_choice = Some(crate::EnemyChoiceId(0));
            depart(b, false)?;
            let mut completed = false;
            let mut visited = false;
            for _ in 0..64 {
                // Departure and idle resample guard chance. Live action visits cannot roll followups.
                let visit = b.activity(PLAYER) == Escaping && b.sequence(&id).is_some();
                visited |= visit && b.sequence(&id).is_some_and(|s| s.age >= 3);
                let random = b.random_state();
                completed |= completes(&b.idle()?, id);
                if visit { assert_eq!(b.random_state(), random); }
            }
        } => [completed, visited];
    }
}

#[test]
fn escape_stops_idle_enemies_without_selecting_actions() -> Result<()> {
    let mut b = enemy_fixture()?;
    b.runtime[NEAR].idle_timer = 2;
    b.actors[NEAR].movement.forward = 5.;
    let position = b.actors[NEAR].position;
    depart(&mut b, false)?;
    b.trace(std::iter::repeat_n((Tick, (Idle, position)), 3), |b, f| {
        assert_cue!(not f.cues, Cue::Started { actor: NEAR, .. });
        (b.activity(NEAR), f.actors[NEAR].position)
    })
}

#[test]
fn escape_rejects_a_pending_enemy_action_without_use() -> Result<()> {
    pending_departure(enemy_fixture()?, NEAR)
}
