use super::*;
use crate::tests::prelude::*;
use crate::tests::scenario::commands;
use crate::{
    ActionDefinition,
    Activity::{Approaching, Escaping, Idle, Jumping, Recovering},
    Control::{Auto, Manual, SemiAuto},
    ControlInput, ControlMotions, EscapeActorDefinition, EscapeDefinition, MotionBinding,
    PolicyLimits, ResourceId,
    companion::tests::inert_decision,
    mobility::Mobility,
    tests::{
        self,
        scenario::{Step::Hold, approach, formation},
    },
};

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
    battle.settings.arena_boundary = true;
    battle.with_escape(EscapeDefinition {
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
}

fn fixture(control: Control) -> Result<Battle> {
    prepared(control, 1).finish()
}

fn airborne(battle: &mut Battle, height: f32, movement: Mobility) {
    battle.actors[0].set_vertical_motion(height, -2.);
    battle.set_task(crate::ActorId(0), ActorTask::Mobility(movement));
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
                    b.enter_stun(PLAYER);
                    b.rules_mut().escape = None;
                    b.actors[PLAYER].time_stop = 30;
                    b.timed_hold = Some(crate::overlimit::Hold { remaining: 30, actor: Some(NEAR) });
                } else {
                    b.enter_player_guard(crate::ActorId(0));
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
    let attack = &mut battle.rules_mut().actions.entries[0];
    attack.set_cost(5);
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

/// A departure must keep running the combat version of a jump until the
/// first escape stride. Replay each input against the same starting battle.
struct JumpReplay {
    combat: Battle,
    leaving: Battle,
}

impl JumpReplay {
    fn new(mut combat: Battle, height: f32, movement: Mobility) -> Result<Self> {
        airborne(&mut combat, height, movement);
        let mut leaving = combat.clone();
        depart(&mut leaving, false)?;
        Ok(Self { combat, leaving })
    }

    fn step(&mut self, input: ControlInput) -> Result<crate::BattleFrame> {
        let normal = self.combat.step(input.into())?;
        let frame = self.leaving.step(input.into())?;
        assert_eq!(frame.cues, normal.cues, "jump input {input:?}");
        if self.leaving.activity(PLAYER) != Escaping {
            observe!(format_args!("jump update {}", frame.update);
                frame.actions => normal.actions;
                frame.target_selector => normal.target_selector;
                self.leaving.target(PLAYER) => self.combat.target(PLAYER);
                self.leaving.activity(PLAYER) => self.combat.activity(PLAYER);
                self.leaving.actors[PLAYER].position => self.combat.actors[PLAYER].position;
                self.leaving.actors[PLAYER].target_settle_remaining =>
                    self.combat.actors[PLAYER].target_settle_remaining;
            );
            for action in frame.started_actions(PLAYER) {
                assert_eq!(
                    self.leaving.sequence(&action).unwrap().target,
                    self.combat.sequence(&action).unwrap().target,
                );
            }
        }
        Ok(frame)
    }
}

#[test]
fn ordinary_departure_finishes_the_current_jump_and_accepts_raw_double_jump() -> Result<()> {
    let mut battle = fixture(Manual)?;
    battle.actors[PLAYER].equip_ex([Ex::DoubleJump]);
    let mut replay = JumpReplay::new(battle, 50., Jump)?;
    let mut input = ControlInput::neutral(PLAYER);
    input.vertical_pressed = 1;
    input.stick[1] = 127;
    replay.step(input)?;
    let actor = &replay.leaving.actors[PLAYER];
    observe!("raw double jump";
        replay.leaving.activity(PLAYER) => Jumping;
        actor.position[1] > 50.;
        actor.movement.vertical > 0.;
        actor.control_ex_state.double_jump_used;
    );
    for _ in 0..64 {
        replay.step(input)?;
    }
    let b = &mut replay.leaving;
    assert_eq!(b.activity(PLAYER), Idle);
    b.idle()?;
    observe!(b.activity(PLAYER) => Escaping, b.actors[PLAYER].position[1] => 0.);
    Ok(())
}

#[test]
fn escape_jump_attack_keeps_combat_admission_and_recovery_timing() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        for movement in [Jump, Breakfall] {
            let mut battle = fixture(mode)?;
            battle.actors[PLAYER]
                .equipment
                .ex
                .set(Ex::Rebound, movement == Breakfall);
            let mut replay = JumpReplay::new(battle, 100., movement)?;
            let mut input = ControlInput::neutral(PLAYER);
            input.attack.pressed = true;
            replay.step(input)?;
            assert_eq!(replay.leaving.activity(PLAYER), Approaching);
            let height = replay.combat.actors[PLAYER].position[1];
            input.attack.pressed = false;
            let action = replay.step(input)?.first_start(PLAYER);
            assert_eq!(replay.combat.actors[PLAYER].position[1], height);
            let mut completed = false;
            let mut recovered = false;
            for _ in 2..96 {
                completed |= completes(&replay.step(input)?, action);
                match replay.leaving.activity(PLAYER) {
                    Escaping => break,
                    Recovering => recovered = true,
                    _ => {}
                }
            }
            observe!(format_args!("{mode:?} after {movement:?}");
                completed; recovered; replay.leaving.activity(PLAYER) => Escaping;
            );
        }
    }
    Ok(())
}

#[test]
fn escape_jump_retargets_when_cycling_or_when_a_living_enemy_leaves() -> Result<()> {
    // Attack on, before or after a target change. In the last two rows the
    // old target actually departs on the second airborne visit.
    for (attack, release) in [
        (1, Some(1)),
        (0, Some(1)),
        (0, Some(4)),
        (1, None),
        (2, None),
    ] {
        for mode in [Manual, SemiAuto] {
            let mut setup = prepared(mode, 2);
            let battle = if release.is_some() {
                setup.finish()?
            } else {
                let key = setup.bind_action(NEAR, ActionDefinition::LeaveArena);
                let actor = &mut setup.actors[NEAR];
                actor.position = [899.5, 0., 0.];
                actor.hp = actor.equipment.max_hp;
                let mut battle = setup.finish()?;
                battle.actors[PLAYER].set_target(NEAR);
                battle.start_admitted_action(NEAR.request(key, PLAYER))?;
                battle
            };
            assert_eq!(battle.target(PLAYER), Some(NEAR));
            let mut replay = JumpReplay::new(battle, 200., Jump)?;
            let mut started = false;
            let changed_at = release.unwrap_or(2);
            for tick in 0..if release.is_some() { 8 } else { 10 } {
                let mut input = ControlInput::neutral(PLAYER);
                input.attack.pressed = tick == attack;
                if let Some(release) = release {
                    input.target.pressed = tick == 0;
                    input.target.held = tick < release;
                    input.target.released = tick == release;
                }
                let frame = replay.step(input)?;
                let b = &replay.leaving;
                let target = if tick < changed_at { NEAR } else { FAR };
                assert_eq!(b.target(PLAYER), Some(target));
                if release.is_some() {
                    assert!(frame.target_selector.is_none());
                    if tick == changed_at {
                        assert!(frame.cues.contains(&Cue::TargetChanged {
                            actor: PLAYER,
                            target: FAR
                        }));
                        assert!(b.actors[PLAYER].target_settle_remaining > 0);
                    }
                } else if tick == 1 {
                    let departed = &b.actors[NEAR];
                    observe!("stale target";
                        departed.availability => crate::ActorAvailability::Absent;
                        departed.hp => departed.equipment.max_hp;
                        attack == 1 => b.jump_approach(PLAYER);
                    );
                }
                assert_cue!(not frame.cues, Cue::Rejected { actor: PLAYER, .. });
                for action in frame.started_actions(PLAYER) {
                    assert_eq!(b.sequence(&action).unwrap().target, target);
                    started = true;
                }
            }
            assert!(started, "{mode:?} attack {attack} release {release:?}");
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
            b.actors[PLAYER].set_target(NEAR);
            airborne(&mut b, 200., Jump);
        } => [b.queue_technique(PLAYER, action)?];
        { b.idle()?; } => [b.activity(PLAYER) => Approaching];
        {
            depart(&mut b, false)?;
            b.actors[NEAR].availability = crate::ActorAvailability::Absent;
            b.play(Wait(4))?;
        } => [
            b.target(PLAYER) => Some(FAR),
            b.sequences().any(|s| s.action == action && s.target == FAR),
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
                b.rules_mut().control_mut(0).motions.as_mut().unwrap().run.clip = 255;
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
        battle.set_task(crate::ActorId(0), task);
        if !grounded {
            battle.actors[0].set_vertical_motion(100., -2.);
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
    battle.rules_mut().actions.entries[0].set_cost(5);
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
            let action = &mut b.rules_mut().actions.entries[0];
            tests::attack_mut(action).chain_at = Some(3);
            let choices = &mut b.rules_mut().enemy_mut(1).choices;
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
