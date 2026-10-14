use super::*;
use crate::ActorAvailability::{Absent, Active, Dead, Petrified};
use crate::GuardResult;
use crate::tests::{
    actor, prepared,
    scenario::Step::{Pause, Start, Tick, Wait},
};
use crate::{ActorId, Battle, Cue, Rejection, Side};

fn battle(owner: Actor) -> Battle {
    crate::tests::prepare_actors(vec![owner, actor(Side::Enemy)], 0)
        .finish()
        .unwrap()
}

#[test]
fn recovery_down_extends_stagger_only_while_active() {
    let recovery = crate::conditions::Condition::RecoveryDown;
    let duration = resonance_content::battle_conditions::Duration {
        ticks: 900,
        prolonged: 1350,
    };
    let apply = |battle: &mut Battle| {
        battle
            .apply_recovery_down(
                ActorId(0),
                ActorId(1),
                [40, 40, 112],
                duration,
                &mut Vec::new(),
            )
            .unwrap();
    };
    let mut battle = battle(actor(Side::Party));
    apply(&mut battle);
    for (base, expected) in [(30, 40), (45, 55)] {
        assert_eq!(
            hitstun(&battle.actors[0], &battle.actors[1], base),
            expected
        );
    }
    let lifetime = battle.actors[1].conditions.remaining(recovery).unwrap();
    assert_eq!(lifetime, 900);
    battle.actors[1].advance_condition_ticks(lifetime + 1);
    assert_eq!(hitstun(&battle.actors[0], &battle.actors[1], 30), 30);
    battle.actors[0].equipment.contact.prolong = true;
    apply(&mut battle);
    assert_eq!(battle.actors[1].conditions.remaining(recovery), Some(1350));
}

#[track_caller]
fn expect_hurt(battle: &Battle, remaining: u32) {
    let ActorTask::Hurt { remaining: actual } = battle.runtime[0].task() else {
        panic!("expected hurt, got {:?}", battle.activity(ActorId(0)))
    };
    assert_eq!(*actual, remaining);
}

#[test]
fn hurt_recovery_waits_for_movement_and_landing() -> Result<()> {
    for flying in [false, true] {
        let mut owner = actor(Side::Party);
        owner.movement.flying = flying;
        owner.reaction.recover_in_air = flying;
        let mut battle = battle(owner);
        battle.begin_hurt(ActorId(0), 3, &mut vec![]);
        battle.actors[0].position[1] = 20.;
        battle.actors[0].movement.gravity = if flying { 0. } else { crate::movement::GRAVITY };
        battle.actors[0].hit_stop = 2;
        let before = battle.actors[0].clone();
        for _ in 0..10 {
            battle.step_paused()?;
            assert_eq!(battle.actors[0], before);
        }
        let stopped = (before.position, Activity::Hurt);
        battle.trace_actor(ActorId(0), std::iter::repeat_n((Tick, stopped), 2), |a| {
            (a.position, a.activity)
        })?;
        battle.idle_until(30, |battle, _| {
            battle.activity(ActorId(0)) == Activity::Idle
        })?;
        assert_eq!(battle.actors[0].hp, before.hp);
        assert_eq!(battle.actors[0].position[1] > 0., flying);
    }

    let owner = ActorId(0);
    let mut battle = battle(actor(Side::Party));
    battle.begin_hurt(owner, 3, &mut Vec::new());
    for remaining in (0..3).rev() {
        battle.idle()?;
        expect_hurt(&battle, remaining);
        assert!(!battle.actor_command_ready(owner));
    }
    battle.idle()?;
    assert_eq!(battle.activity(owner), Activity::Recovering);
    assert!(matches!(
        battle.runtime[0].task(),
        ActorTask::Recovering {
            remaining: 0,
            after_hit: true,
            idle_pose: None,
        }
    ));
    assert!(!battle.actor_command_ready(owner));
    battle.idle()?;
    assert_eq!(battle.activity(owner), Activity::Idle);
    assert!(battle.actor_command_ready(owner));

    // Local hit-stop holds movement; recovery and delayed recoil keep counting.
    let mut delayed = self::battle(actor(Side::Party));
    delayed.begin_hurt(owner, 4, &mut Vec::new());
    delayed.actors[0].hit_stop = 2;
    delayed.actors[0].reaction.recoil.delay = 3;
    delayed.actors[0].reaction.recoil.pending = [6., 0.];
    delayed.actors[0].reaction.direction = [1., 0., 0.];
    let start = delayed.actors[0].position;
    for (remaining, delay) in [(3, 2), (2, 1)] {
        delayed.idle()?;
        assert_eq!(delayed.actors[0].position, start);
        assert_eq!(delayed.actors[0].reaction.recoil.delay, delay);
        expect_hurt(&delayed, remaining);
    }
    delayed.idle()?;
    assert_eq!(delayed.actors[0].position[0], start[0] + 6.);
    expect_hurt(&delayed, 1);

    for after_hit in [false, true] {
        let mut prepared = prepared(vec![actor(Side::Party), actor(Side::Enemy)], 1);
        prepared.resources.actor_setup[1].decision = Some(crate::DecisionDefinition {
            idle_ticks: 160,
            idle_variation: 80,
        });
        let mut reset = prepared.finish()?;
        // An armored contact may leave combo data during ordinary action recovery.
        reset.actors[1].reaction.combo_hits = 2;
        let mut direct = reset.clone();
        reset.set_task(
            1,
            ActorTask::Recovering {
                remaining: 0,
                after_hit,
                idle_pose: None,
            },
        );
        if after_hit {
            direct.set_task(1, ActorTask::Hurt { remaining: 0 });
        }
        let owner = &mut reset.actors[1];
        owner.hp /= 2;
        owner.tp /= 2;
        let restored = [owner.hp_percent(), owner.tp_percent()];
        assert_eq!(owner.gauge_trail_targets, [0; 2]);
        reset.enter_idle(ActorId(1));
        assert_eq!(reset.actors[1].gauge_trail_targets, restored);
        direct.enter_idle(ActorId(1));
        assert_eq!(reset.runtime[1].idle_timer, direct.runtime[1].idle_timer);
        assert_eq!(reset.random_state(), direct.random_state());
        assert_eq!(reset.actors[1].guard, direct.actors[1].guard);
    }
    Ok(())
}

#[test]
fn hurt_interrupts_actor_tasks_and_rejects_commands_without_spending_tp() -> Result<()> {
    let mut prepared = prepared(vec![actor(Side::Party), actor(Side::Enemy)], 30);
    prepared.attack_mut(0).events =
        vec![(2, crate::AttackEvent::sound(Some(crate::Sound::Stream(1))))];
    let mut battle = prepared.finish()?;
    let started = battle.play(Start(0, 0, 1))?;
    let id = started.actions[0].0;
    let mut cues = vec![];
    battle.begin_hurt(ActorId(0), 4, &mut cues);
    assert_eq!(cues, vec![Cue::Interrupted { action: id }]);
    let interrupted = battle.play(Start(0, 0, 1))?;
    assert_eq!(
        interrupted.cues,
        vec![Cue::Rejected {
            actor: ActorId(0),
            reason: Rejection::Busy
        }]
    );
    assert_eq!(interrupted.actors[0].tp, started.actors[0].tp);
    assert!(interrupted.actions.is_empty());
    for _ in 0..5 {
        let frame = battle.idle()?;
        assert_eq!(frame.actors[0].hp, started.actors[0].hp);
        assert!(!frame.has_cue(|c| matches!(c, Cue::Completed { .. } | Cue::Sound { .. })));
    }
    Ok(())
}

fn suppressed(battle: &Battle, attacker: u8, target: u8) -> bool {
    battle.suppress_recoil(ActorId(attacker), ActorId(target), 400.)
}

fn suppression_battle() -> Battle {
    let mut actors = [Side::Party, Side::Party, Side::Enemy, Side::Enemy].map(actor);
    actors[0].control = Control::SemiAuto;
    actors[1].control = Control::Auto;
    let mut battle = prepared(actors.into(), 1).finish().unwrap();
    battle.runtime[0].target = ActorId(2);
    battle.actors[2].position = [100., 0., 0.];
    battle.actors[3].position = [100., 0., 0.];
    battle
}

#[test]
fn leader_recoil_suppression_uses_live_planar_distance_and_strict_range() {
    let mut battle = suppression_battle();
    for (distance, expected) in [(399.9999, true), (400., false), (400.0001, false)] {
        battle.actors[2].position = [distance, 1000., 0.];
        assert_eq!(suppressed(&battle, 1, 2), expected);
    }
    battle.actors[2].position = [0.; 3];
    assert!(!battle.suppress_recoil(ActorId(1), ActorId(2), 0.));
}

#[test]
fn leader_recoil_suppression_preserves_control_target_and_current_kind_gates() {
    let mut battle = suppression_battle();
    for (owner, target, expected, case) in [
        (1, 2, true, "companion hits selected target"),
        (0, 2, false, "leader's own hit"),
        (1, 3, false, "unselected target"),
        (2, 0, false, "selected enemy hits leader"),
        (3, 0, true, "unselected enemy hits leader"),
    ] {
        assert_eq!(suppressed(&battle, owner, target), expected, "{case}");
    }
    for kind in [RecoilKind::Down, RecoilKind::Launched] {
        battle.actors[2].reaction.recoil.kind = kind;
        assert!(!suppressed(&battle, 1, 2));
    }
    battle.actors[2].reaction.recoil.kind = RecoilKind::Normal;
    for availability in [Absent, Dead, Petrified] {
        battle.actors[0].availability = availability;
        battle.actors[1].control = Control::Manual;
        battle.runtime[1].target = ActorId(2);
        assert!(!suppressed(&battle, 0, 2), "do not skip unavailable leader");
    }
    battle.actors[0].availability = Active;
    battle.actors[0].control = Control::Auto;
    assert!(suppressed(&battle, 0, 2), "next non-auto member leads");
    battle.actors[1].control = Control::Auto;
    assert!(!suppressed(&battle, 1, 2), "all auto");
    for actor in &mut battle.actors {
        actor.side = Side::Enemy;
    }
    battle.actors[0].control = Control::Manual;
    assert!(!suppressed(&battle, 1, 2), "no party leader");
}

#[test]
fn recoil_suppression_tracks_the_live_target() -> Result<()> {
    let mut battle = suppression_battle();
    assert!(suppressed(&battle, 1, 2));
    battle.set_decision_target(ActorId(0), ActorId(3))?;
    assert_eq!(battle.target(ActorId(0)), Some(ActorId(3)));
    assert!(!suppressed(&battle, 1, 2));
    assert!(suppressed(&battle, 1, 3));
    Ok(())
}

#[test]
fn lethal_damage_preserves_leader_suppression_operands_until_response() {
    let mut battle = suppression_battle();
    battle.actors[0].hp = 1;
    let previous_direction = [0., 0., -1.];
    battle.actors[0].reaction.direction = previous_direction;
    let mut rule = crate::tests::hit();
    rule.overlimit_pause = true;
    rule.arte = true;
    rule.power = crate::Power::Fixed(25);
    rule.reaction.recoil.impulse = [4., 0.];
    rule.reaction.recoil.suppression_distance = 400.;
    let before = suppressed(&battle, 3, 0);
    assert!(before);
    let [owner, target] = battle.actors.get_disjoint_mut([3, 0]).unwrap();
    let direction = [1., 0., 0.];
    let mode = crate::damage::ContactMode::Ordinary;
    let (hit, _) = crate::damage::resolve_contact(
        owner,
        target,
        Activity::Idle,
        rule,
        100,
        direction,
        &mut |_| battle.random.next_u16(),
        false,
        [2; 2],
        mode,
    );
    assert_eq!(battle.actors[0].hp, 0);
    assert!(
        battle.actors[0].available(),
        "death admission is in the later contact tail"
    );
    assert_eq!(battle.actors[0].reaction.recoil.kind, RecoilKind::Normal);
    assert_eq!(suppressed(&battle, 3, 0), before);
    let enemy = actor(Side::Enemy);
    let victim = &mut battle.actors[0];
    assert_eq!(
        respond(&enemy, victim, rule.reaction, hit, direction, before, mode),
        None
    );
    assert_eq!(battle.actors[0].movement.forward, 0.);
    assert_eq!(battle.actors[0].reaction.direction, previous_direction);
}

#[test]
fn frozen_targets_take_no_guard_or_hurt_reaction() {
    for guard in [
        GuardResult::None,
        GuardResult::FIRST_BLOCK,
        GuardResult::Broken,
    ] {
        let mut target = actor(Side::Enemy);
        target.time_stop = 30;
        let hit = crate::HitResult {
            guard,
            ..crate::damage::damage_result(1)
        };
        assert_eq!(
            respond(
                &actor(Side::Party),
                &mut target,
                ReactionRule::default(),
                hit,
                [1., 0., 0.],
                false,
                crate::damage::ContactMode::Ordinary
            ),
            None
        );
        assert_eq!(target.guard.recovery, 0);
        assert_eq!(target.time_stop, 30);
    }
}

#[test]
fn recent_hurt_timer_uses_common_visits_including_hit_stop_but_excluding_pauses() -> Result<()> {
    let mut battle = battle(actor(Side::Party));
    battle.actors[0].guard.recent_hurt_ticks = 3;
    battle.actors[0].reaction.hit_shake_ticks = 3;
    battle.actors[0].hit_stop = 8;
    let clocks = |a: &crate::ActorFrame| (a.guard.recent_hurt_ticks, a.reaction.hit_shake_ticks);
    let id = ActorId(0);
    battle.trace_actor(
        id,
        [(Pause, (3, 3)), (Pause, (3, 3)), (Tick, (2, 2))],
        clocks,
    )?;
    battle.actors[0].availability = Petrified;
    battle.trace_actor(id, [(Tick, (1, 1))], clocks)?;
    battle.actors[0].availability = Active;
    battle.trace_actor(id, [(Wait(3), (0, 0))], clocks)
}
