use super::*;
use crate::ActorAvailability::{Absent, Active, Dead, Petrified};
use crate::GuardResult;
use crate::conditions::Condition::RecoveryDown;
use resonance_content::{battle_conditions::Duration, observe, scenarios};

use crate::tests::{
    actor, prepared,
    scenario::Step::{Pause, Start, Tick, Wait},
};
use crate::{ActorId, Battle, Cue, Rejection, Side};

const OWNER: ActorId = ActorId(0);
const TARGET: ActorId = ActorId(1);

fn duel() -> Battle {
    crate::tests::prepare_actors([Side::Party, Side::Enemy], 0)
        .finish()
        .unwrap()
}

scenarios! {
    recovery_down_extends_stagger_only_while_active(b = duel()) {
        {
            let time = Duration { ticks: 900, prolonged: 1350 };
            let apply = |b: &mut Battle| b.apply_recovery_down(
                OWNER, TARGET, [40, 40, 112], time, &mut vec![],
            );
            let stun = |b: &Battle, n| hitstun(&b.actors[0], &b.actors[1], n);
            apply(b)?;
        } => [
            stun(b, 30) => 40, stun(b, 45) => 55,
            b.actors[1].conditions.remaining(RecoveryDown) => Some(900),
        ];
        { b.actors[1].advance_condition_ticks(901); } => [stun(b, 30) => 30];
        {
            b.actors[0].equipment.contact.prolong = true;
            apply(b)?;
        } => [b.actors[1].conditions.remaining(RecoveryDown) => Some(1350)];
    }

    frozen_targets_take_no_guard_or_hurt_reaction(
        target = actor(Side::Enemy);
        guard in [GuardResult::None, GuardResult::FIRST_BLOCK, GuardResult::Broken]
    ) {
        {
            target.time_stop = 30;
            let hit = crate::HitResult { guard, ..crate::damage::damage_result(1) };
            let reaction = respond(
                &actor(Side::Party), target, HitRule::default(), hit, [1., 0., 0.],
                false, crate::damage::ContactMode::Ordinary,
            );
        } => [reaction => None, target.guard.recovery => 0, target.time_stop => 30];
    }
}

#[track_caller]
fn expect_hurt(battle: &Battle, remaining: u32) {
    let ActorTask::Hurt { remaining: actual } = battle.runtime[0].task() else {
        panic!("expected hurt, got {:?}", battle.activity(OWNER))
    };
    assert_eq!(*actual, remaining);
}

#[test]
fn hurt_recovery_waits_for_movement_and_landing() -> Result<()> {
    for flying in [false, true] {
        let mut owner = actor(Side::Party);
        owner.movement.flying = flying;
        owner.reaction.recover_in_air = flying;
        let mut battle = crate::tests::prepare_actors([owner, actor(Side::Enemy)], 0).finish()?;
        battle.begin_hurt(OWNER, 3, &mut vec![]);
        let victim = &mut battle.actors[OWNER];
        victim.position[1] = 20.;
        victim.movement.gravity = if flying { 0. } else { crate::movement::GRAVITY };
        victim.hit_stop = 2;
        let before = victim.clone();
        for _ in 0..10 {
            battle.play(Pause)?;
            assert_eq!(battle.actors[OWNER], before);
        }
        let stopped = (before.position, Activity::Hurt);
        battle.trace_actor(OWNER, std::iter::repeat_n((Tick, stopped), 2), |a| {
            (a.position, a.activity)
        })?;
        battle.until_activity(OWNER, Activity::Idle, 30)?;
        observe!(battle.actors[0].hp => before.hp, battle.actors[0].position[1] > 0. => flying);
    }

    let mut battle = duel();
    battle.begin_hurt(OWNER, 3, &mut vec![]);
    for remaining in (0..3).rev() {
        battle.idle()?;
        expect_hurt(&battle, remaining);
        assert!(!battle.actor_command_ready(OWNER));
    }
    let exits = [
        (Tick, (Activity::Recovering, false)),
        (Tick, (Activity::Idle, true)),
    ];
    battle.trace(exits, |b, _| {
        let activity = b.activity(OWNER);
        if activity == Activity::Recovering {
            assert!(matches!(
                b.runtime[OWNER].task(),
                ActorTask::Recovering {
                    remaining: 0,
                    after_hit: true,
                    idle_pose: None,
                }
            ));
        }
        (activity, b.actor_command_ready(OWNER))
    })?;

    // Local hit-stop holds movement; recovery and delayed recoil keep counting.
    let mut delayed = duel();
    delayed.begin_hurt(OWNER, 4, &mut vec![]);
    let victim = &mut delayed.actors[OWNER];
    victim.hit_stop = 2;
    victim.reaction.recoil.delay = 3;
    victim.reaction.recoil.pending = [6., 0.];
    victim.reaction.direction = [1., 0., 0.];
    let start = victim.position;
    for (remaining, delay) in [(3, 2), (2, 1)] {
        delayed.idle()?;
        let victim = &delayed.actors[OWNER];
        assert_eq!(
            (victim.position, victim.reaction.recoil.delay),
            (start, delay)
        );
        expect_hurt(&delayed, remaining);
    }
    delayed.idle()?;
    assert_eq!(delayed.actors[0].position[0], start[0] + 6.);
    expect_hurt(&delayed, 1);

    for after_hit in [false, true] {
        let mut prepared = prepared([Side::Party, Side::Enemy], 1);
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
        reset.enter_idle(TARGET);
        assert_eq!(reset.actors[1].gauge_trail_targets, restored);
        direct.enter_idle(TARGET);
        assert_eq!(reset.runtime[1].idle_timer, direct.runtime[1].idle_timer);
        assert_eq!(reset.random_state(), direct.random_state());
        assert_eq!(reset.actors[1].guard, direct.actors[1].guard);
    }
    Ok(())
}

#[test]
fn hurt_interrupts_actor_tasks_and_rejects_commands_without_spending_tp() -> Result<()> {
    let mut prepared = prepared([Side::Party, Side::Enemy], 30);
    let sound = crate::AttackEvent::sound(Some(crate::Sound::Stream(1)));
    prepared.attack_mut(0).events = vec![(2, sound)];
    let mut battle = prepared.finish()?;
    let started = battle.play(Start(0, 0, 1))?;
    let action = started.actions[0].0;
    let mut cues = vec![];
    battle.begin_hurt(OWNER, 4, &mut cues);
    assert_eq!(cues, [Cue::Interrupted { action }]);
    let interrupted = battle.play(Start(0, 0, 1))?;
    observe!("interrupt";
        interrupted.cues => [Cue::Rejected { actor: OWNER, reason: Rejection::Busy }];
        interrupted.actors[0].tp => started.actors[0].tp;
        interrupted.actions.is_empty();
    );
    let expected = (started.actors[0].hp, false);
    battle.trace(std::iter::repeat_n((Tick, expected), 5), |_, frame| {
        let late = frame.has_cue(|c| matches!(c, Cue::Completed { .. } | Cue::Sound { .. }));
        (frame.actors[0].hp, late)
    })
}

fn suppressed(battle: &Battle, attacker: u8, target: u8) -> bool {
    battle.suppress_recoil(ActorId(attacker), ActorId(target), 400.)
}

scenarios! {
    setup {
        use Control::{Auto, SemiAuto};
        let mut actors = [Side::Party, Side::Party, Side::Enemy, Side::Enemy].map(actor);
        actors[0].control = SemiAuto;
        actors[1].control = Auto;
        let mut b = prepared(actors, 1).finish()?;
        b.runtime[0].target = ActorId(2);
        b.actors[2].position = [100., 0., 0.];
        b.actors[3].position = [100., 0., 0.];
    }

    leader_recoil_suppression_uses_live_planar_distance_and_strict_range {
        for (distance, expected) in [(399.9999, true), (400., false), (400.0001, false)] {
            b.actors[2].position = [distance, 1000., 0.];
            assert_eq!(suppressed(&b, 1, 2), expected, "{distance}");
        }
        b.actors[2].position = [0.; 3];
    } => [!b.suppress_recoil(ActorId(1), ActorId(2), 0.)];

    leader_recoil_suppression_preserves_control_target_and_current_kind_gates {
        observe!("leader, companion and two enemies";
            suppressed(&b, 1, 2), "companion hits selected target";
            !suppressed(&b, 0, 2), "leader's own hit";
            !suppressed(&b, 1, 3), "unselected target";
            !suppressed(&b, 2, 0), "selected enemy hits leader";
            suppressed(&b, 3, 0), "unselected enemy hits leader";
        );
        for kind in [RecoilKind::Down, RecoilKind::Launched] {
            b.actors[2].reaction.recoil.kind = kind;
            assert!(!suppressed(&b, 1, 2), "{kind:?}");
        }
        b.actors[2].reaction.recoil.kind = RecoilKind::Normal;
        b.actors[1].control = Control::Manual;
        b.runtime[1].target = ActorId(2);
        for availability in [Absent, Dead, Petrified] {
            b.actors[0].availability = availability;
            assert!(!suppressed(&b, 0, 2), "do not skip unavailable leader");
        }
        b.actors[0].availability = Active;
        b.actors[0].control = Auto;
        assert!(suppressed(&b, 0, 2), "next non-auto member leads");
        b.actors[1].control = Auto;
        assert!(!suppressed(&b, 1, 2), "all auto");
        for actor in &mut b.actors {
            actor.side = Side::Enemy;
        }
        b.actors[0].control = Control::Manual;
    } => [!suppressed(&b, 1, 2)];

    recoil_suppression_tracks_the_live_target {
        assert!(suppressed(&b, 1, 2));
        b.set_decision_target(OWNER, ActorId(3))?;
    } => [b.target(OWNER) => Some(ActorId(3)), !suppressed(&b, 1, 2), suppressed(&b, 1, 3)];

    lethal_damage_preserves_leader_suppression_operands_until_response {
        let previous = [0., 0., -1.];
        b.actors[0].hp = 1;
        b.actors[0].reaction.direction = previous;
        let mut rule = crate::damage::cases::fixed_arte_hit(25);
        rule.recoil.impulse = [4., 0.];
        rule.recoil.suppression_distance = 400.;
        let before = suppressed(&b, 3, 0);
        assert!(before);
        let [owner, victim] = b.actors.get_disjoint_mut([3, 0]).unwrap();
        let direction = [1., 0., 0.];
        let context = crate::damage::HitContext { incoming: direction, ..Default::default() };
        let (hit, _) = context.resolve(rule, owner, victim, &mut |_| b.random.next_u16());
        // Death admission is in the later contact tail.
        observe!("before response";
            victim.hp => 0;
            victim.available();
            victim.reaction.recoil.kind => RecoilKind::Normal;
            suppressed(&b, 3, 0) => before;
        );
        let enemy = actor(Side::Enemy);
        let victim = &mut b.actors[OWNER];
        let response = respond(&enemy, victim, rule, hit, direction, before, context.mode);
    } => [response => None, victim.movement.forward => 0., victim.reaction.direction => previous];
}

#[test]
fn recent_hurt_timer_uses_common_visits_including_hit_stop_but_excluding_pauses() -> Result<()> {
    let mut battle = duel();
    battle.actors[0].guard.recent_hurt_ticks = 3;
    battle.actors[0].reaction.hit_shake_ticks = 3;
    battle.actors[0].hit_stop = 8;
    let clocks = |a: &crate::ActorFrame| (a.guard.recent_hurt_ticks, a.reaction.hit_shake_ticks);
    let id = OWNER;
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
