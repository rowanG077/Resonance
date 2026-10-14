use super::*;
use crate::{
    ActionId, Affinity, Control, Cue, GuardResult, HitRule, Power, RecoilKind, Rejection,
    damage::cases::Combat,
    tests::scenario::Step::Tick,
    tests::{
        action, action_request, actor, actor_with_collider, assert_cue, assign_action,
        model_definition, prepare_actors,
    },
};

const VICTIM: ActorId = ActorId(1);

fn hit() -> HitRule {
    let mut rule = crate::tests::hit();
    rule.power = Power::Fixed(32);
    rule.reaction.stagger = 5;
    rule.reaction.hitstun = 20;
    rule
}

fn knockdown() -> Combat {
    let mut c = Combat::new(crate::DamageKind::Slash, Power::Fixed(32));
    c.rule = hit();
    c.fallback = |_| 99;
    c
}

fn contact(battle: &mut Battle, rule: HitRule) -> Vec<Cue> {
    let cues = battle
        .resolve_test_melee(ActorId(0), ActionId(0), rule, 2.)
        .unwrap();
    assert_cue!(cues, Cue::Hit { .. });
    cues
}

fn set_target_model(battle: &mut Battle, model: crate::ModelDefinition) {
    battle.set_models(
        crate::Models::new(
            battle.actors(),
            vec![None, Some(std::sync::Arc::new(model))],
            Default::default(),
            Default::default(),
        )
        .unwrap(),
    );
}

fn motion(battle: &Battle) -> crate::MainMotionObservation {
    battle
        .models()
        .unwrap()
        .main_motion_observation(ActorId(1))
        .unwrap()
}

fn assert_paused(battle: &mut Battle, id: ActorId) {
    let before = battle.actors[id.index()].clone();
    let motion = |state: &Battle| {
        state
            .models()
            .and_then(|models| models.main_motion_observation(id))
    };
    let pose = motion(battle);
    battle.step_paused().unwrap();
    assert_eq!(battle.actors[id.index()], before);
    assert_eq!(motion(battle), pose);
}

#[track_caller]
fn expect_get_up(battle: &mut Battle, id: ActorId, limit: usize) {
    let mut rising = false;
    battle
        .idle_until(limit, |battle, _| {
            let activity = battle.activity(id);
            rising |= activity == Activity::GettingUp;
            activity == Activity::Idle
        })
        .unwrap();
    assert!(rising, "actor {id:?} skipped the get-up phase");
    assert_eq!(battle.activity(id), Activity::Idle);
    assert_eq!(
        battle.actors[id.index()].reaction.protection.mode,
        ProtectionMode::Recovery
    );
}

#[track_caller]
fn assert_down_remaining(battle: &Battle, remaining: u32) {
    assert!(matches!(
        battle.runtime[1].task(),
        ActorTask::Knockdown(Recovery::Down { remaining: actual }) if *actual == remaining
    ));
}

#[test]
fn protection_preserves_side_window_and_hits_down_rules() {
    use HitProtection::{Armored, Avoided, Reduced};
    use ProtectionMode::{Down, Recovery};
    use Side::{Enemy, Party};
    let mut c = knockdown();
    c.rule.reaction.armor_damage = 3;
    c.check(
        [
            ((Down, Party, 0, false), (Avoided, 0)),
            ((Down, Enemy, 0, false), (Reduced, 8)),
            ((Down, Party, 1, false), (Reduced, 4)),
            ((Down, Enemy, 1, false), (Reduced, 4)),
            ((Down, Party, 1, true), (Armored, 32)),
            ((Down, Enemy, 1, true), (Armored, 32)),
            ((Down, Party, 0, true), (Avoided, 0)),
            ((Recovery, Party, 1, true), (Avoided, 0)),
            ((Recovery, Enemy, 1, true), (Reduced, 4)),
        ],
        |c, (mode, side, window, hits_down)| {
            c.target = actor(side);
            c.target.reaction.protection.mode = mode;
            c.target.reaction.stagger.window = window;
            c.target.reaction.armor.threshold = 1;
            c.rule.reaction.hits_down = hits_down;
        },
        |c, i| {
            let hit = i.hit;
            let reaction = &c.target.reaction;
            assert_eq!(c.target.hp, 50 - hit.amount);
            assert_eq!(reaction.armor.received, u8::from(hit.protection != Avoided));
            assert_eq!(reaction.stagger.received, 0);
            (hit.protection, hit.amount)
        },
    );
    let mut c = knockdown();
    c.target = actor(Party);
    c.target.reaction.protection.mode = Recovery;
    // Absorption precedes avoidance.
    for (affinity, expected) in [(Affinity::Absorb, 32), (Affinity::Immune, 0)] {
        c.target.equipment.affinities[0] = affinity;
        assert_eq!(c.strike().hit.hp_change, expected);
    }
    c.target.side = Enemy;
    c.target.hp = 1;
    c.target.equipment.affinities[0] = Affinity::Normal;
    assert_eq!(c.strike().hit.protection, HitProtection::None); // Lethal flags replace protection.
    assert_eq!(c.target.hp, 0);
}

#[test]
fn armor_preserves_longer_and_stronger_protection() {
    for (mode, remaining, expected_remaining) in [
        (ProtectionMode::Armor, 3, 10),
        (ProtectionMode::Armor, 40, 40),
        (ProtectionMode::Armor, u32::MAX, u32::MAX),
        (ProtectionMode::Recovery, 2, 2),
        (ProtectionMode::Escape, 180, 180),
    ] {
        let mut protection = Protection { mode, remaining };
        protection.armor(10);
        assert_eq!(
            (protection.mode, protection.remaining),
            (mode, expected_remaining)
        );
    }
}

#[test]
fn buildup_saturates_and_only_guard_break_allows_guarded_buildup() {
    let mut c = knockdown();
    c.target.reaction.stagger.received = 253;
    c.strike();
    assert_eq!(c.target.reaction.stagger.received, u8::MAX);
    c.target.reaction.stagger.received = 2;
    for affinity in [Affinity::Absorb, Affinity::Immune] {
        c.target.equipment.affinities[0] = affinity;
        c.strike();
        assert_eq!(c.target.reaction.stagger.received, 2);
    }
    c.target.equipment.affinities[0] = Affinity::Normal;
    c.target.hp = 100;
    c.target.time_stop = u16::MAX;
    c.strike();
    assert_eq!(c.target.reaction.stagger.received, 2);
    c.target.time_stop = 0;
    c.target.guard.active = true;
    c.target.guard.break_pressure = 10;
    c.target.guard.reduction = 75;
    assert!(c.strike().hit.blocked());
    assert_eq!(c.target.reaction.stagger.received, 2);
    c.rule.guard.breaks = true;
    assert_eq!(c.strike().hit.guard, GuardResult::Broken);
    assert_eq!(c.target.reaction.stagger.received, 7);
}

#[test]
fn knockdown_without_models_recovers_and_preserves_pause() -> Result<()> {
    let mut target = actor(Side::Enemy);
    target.reaction.stagger.duration = 2;
    let mut battle = prepare_actors(vec![target], 1).finish()?;
    battle.enter_knockdown(ActorId(0), &mut vec![]);
    battle.set_diagnostics(resonance_content::diagnostics::Diagnostics::default());
    assert_paused(&mut battle, ActorId(0));
    battle.trace_actor(
        ActorId(0),
        std::iter::repeat_n((Tick, Activity::KnockedDown), 2),
        |a| a.activity,
    )?;
    expect_get_up(&mut battle, ActorId(0), 20);
    assert!(battle.actors[0].reaction.protection.remaining > 0);
    assert!(!battle.is_diagnostic());
    crate::tests::step_idle(&mut battle, 120)?;
    assert_eq!(battle.actors[0].reaction.protection, Protection::default());
    Ok(())
}

fn stagger_target(duration: u8) -> Actor {
    let mut target = actor_with_collider(Side::Enemy, 1.);
    target.reaction.stagger.threshold = 5;
    target.reaction.stagger.duration = duration;
    target
}

#[test]
fn reaching_threshold_precedes_stun_even_for_knockdown_immune_profiles() -> Result<()> {
    for immune in [false, true] {
        let mut target = stagger_target(12);
        target.reaction.profile.can_knock_down = !immune;
        let mut battle = prepare_actors(vec![actor(Side::Party), target], 1).finish()?;
        let mut model =
            model_definition(7, [(0, 20.), (3, 3.), (7, 2.), (8, 2.), (9, 2.), (10, 2.)]);
        model.reactions.hurt = [Some(3); 2];
        model.reactions.stagger_down = Some(7);
        model.reactions.stagger_get_up = Some(9);
        model.reactions.down = Some(8);
        model.reactions.get_up = Some(10);
        model.idle_motions[0] = Some(0);
        set_target_model(&mut battle, model);
        let mut rule = hit();
        rule.reaction.stun_chance = 100;
        let cues = contact(&mut battle, rule);
        let target = &battle.actors[1];
        let expected = if immune {
            Activity::Hurt
        } else {
            Activity::KnockedDown
        };
        assert_eq!(battle.activity(VICTIM), expected);
        assert_eq!(target.reaction.stagger.received, if immune { 5 } else { 0 });
        let mut frame = battle.publish(cues);
        battle.advance_models(&mut frame, crate::BattleClock::Running, true)?;
        assert_eq!(frame.models[0].clip, 3, "contact keeps the hurt pose");
        if !immune {
            let mut got_up = false;
            for _ in 0..80 {
                let frame = battle.model_step(Tick, true)?;
                match frame.actors[1].activity {
                    Activity::KnockedDown => assert_eq!(frame.models[0].clip, 7),
                    Activity::GettingUp => {
                        assert_eq!(frame.models[0].clip, 9);
                        got_up = true;
                    }
                    Activity::Idle => break,
                    activity => panic!("unexpected stagger recovery activity: {activity:?}"),
                }
            }
            assert!(got_up, "stagger uses its own get-up pose before recovery");
            assert_eq!(battle.activity(VICTIM), Activity::Idle);
        }
    }
    Ok(())
}

#[test]
fn stagger_interrupts_actor_tasks_but_preserves_released_work() -> Result<()> {
    let mut prepared = prepare_actors(vec![actor(Side::Party), stagger_target(20)], 1);
    let key = prepared.resources.actions.insert(action(30));
    assign_action(&mut prepared, 1, key);
    let mut battle = prepared.finish()?;
    let resident = battle
        .release_volley(
            std::sync::Arc::new(crate::tests::volley()),
            ActorId(1),
            ActorId(1),
            crate::SpellSlot::Primary,
            None,
            &mut vec![],
        )?
        .unwrap();
    let request = action_request(1, key, 1);
    let frame = battle.step(request.into())?;
    let shots = |frame: &crate::BattleFrame| {
        frame.count_cues(|cue| matches!(cue, Cue::ProjectileStarted { .. }))
    };
    let mut emitted = shots(&frame);
    let mut started = frame.cues.iter().filter_map(|cue| match cue {
        Cue::Started { action, .. } => Some(*action),
        _ => None,
    });
    let interrupted = started.next().expect("stagger victim started an action");
    assert_eq!(started.next(), None);
    let cues = contact(&mut battle, hit());
    let interruptions = cues.iter().filter_map(|cue| match cue {
        Cue::Interrupted { action } => Some(*action),
        _ => None,
    });
    assert!(interruptions.eq([interrupted]), "{cues:?}");
    assert!(battle.sequence(&interrupted).is_none());
    assert!(battle.volleys.contains_key(&resident));
    assert_eq!(battle.actors[1].hp, 18);
    let frame = battle.step(request.into())?;
    emitted += shots(&frame);
    assert!(frame.cues.contains(&Cue::Rejected {
        actor: ActorId(1),
        reason: Rejection::Busy
    }));
    for _ in 0..35 {
        emitted += shots(&battle.idle()?);
    }
    assert_eq!(emitted, 3, "stagger must not interrupt the released volley");
    assert!(battle.step_interrupt(interrupted).is_err());
    Ok(())
}

fn contact_battle(mut target: Actor) -> Battle {
    let mut owner = actor(Side::Party);
    owner.control = Control::Manual;
    owner.position = target.position;
    target.hp = 500;
    target.equipment.max_hp = 500;
    target.control = Control::Enemy;
    target.heading = 180.;
    target.facing_direction = [0., 0., -1.];
    target.body.collider = Some(crate::Collider::sphere(1.));
    prepare_actors(vec![owner, target], 1).finish().unwrap()
}

fn submit_contact(battle: &mut Battle, knock_down: bool) {
    let mut rule = hit();
    rule.arte = true;
    rule.reaction.stagger = 1;
    rule.reaction.hitstun = 45;
    rule.reaction.recoil.impulse = [16., 0.];
    rule.reaction.recoil.knock_down = knock_down;
    contact(battle, rule);
}

#[test]
fn contact_down_waits_then_gets_up_and_recovers() -> Result<()> {
    let mut target = actor(Side::Enemy);
    target.reaction.stagger.duration = 2;
    let mut battle = contact_battle(target);
    submit_contact(&mut battle, true);
    assert_eq!(battle.activity(VICTIM), Activity::Hurt);
    assert_eq!(battle.actors[1].reaction.recoil.kind, RecoilKind::Down);

    assert_eq!(battle.actors[1].movement.forward, 16.);
    assert_eq!(battle.actors[1].reaction.stagger.received, 1);
    battle.idle()?;
    // The landing visit consumes the first tick of the down duration.
    assert_eq!(battle.activity(VICTIM), Activity::KnockedDown);

    assert_eq!(battle.actors[1].reaction.stagger.received, 1);
    assert_eq!(battle.actors[1].reaction.stagger.window, 59);

    assert_paused(&mut battle, VICTIM);

    battle.trace_actor(
        VICTIM,
        [(Tick, Activity::KnockedDown), (Tick, Activity::GettingUp)],
        |a| a.activity,
    )?;
    expect_get_up(&mut battle, VICTIM, 90);
    assert_eq!(battle.actors[1].reaction.recoil.kind, RecoilKind::Down);

    let mut definition = model_definition(7, [(0, 20.), (4, 2.), (8, 2.), (10, 2.)]);
    definition.initial = crate::Playback {
        clip: 4,
        frame: 1.,
        rate: 0.5,
        repeat: false,
    };
    definition.idle_motions = [Some(0), None];
    definition.reactions.down = Some(8);
    definition.reactions.get_up = Some(10);
    set_target_model(&mut battle, definition);
    battle.set_task(
        VICTIM.index(),
        ActorTask::Knockdown(Recovery::Down { remaining: 3 }),
    );

    battle.idle()?;
    assert_down_remaining(&battle, 3);
    let hurt = motion(&battle);
    assert_eq!((hurt.clip, hurt.frame, hurt.finished), (4, 2., false));
    assert_paused(&mut battle, VICTIM);

    battle.idle()?;
    assert_eq!(motion(&battle).clip, 8);
    // Replacing the completed hurt pose consumes its final ready tick.
    assert_down_remaining(&battle, 2);
    battle.idle_until(32, |battle, _| {
        if motion(battle).finished {
            return true;
        }
        assert_down_remaining(battle, 2);
        false
    })?;
    assert_down_remaining(&battle, 1);
    battle.idle()?;
    assert_down_remaining(&battle, 0);
    battle.idle()?;
    assert_eq!(battle.activity(VICTIM), Activity::GettingUp);
    assert_eq!(motion(&battle).clip, 10);
    battle.idle_until(32, |battle, _| battle.activity(VICTIM) == Activity::Idle)?;
    assert_eq!(battle.activity(VICTIM), Activity::Idle);
    assert!(battle.actor_command_ready(VICTIM));
    let completed = motion(&battle);
    assert_eq!(
        (completed.clip, completed.frame, completed.finished),
        (10, 2., true)
    );
    assert_paused(&mut battle, VICTIM);
    battle.idle()?;
    let idle = motion(&battle);
    assert_eq!((idle.clip, idle.frame, idle.repeat), (0, 0., true));
    battle.trace(std::iter::repeat_n((Tick, idle), 8), |b, _| motion(b))?;
    battle.idle()?;
    assert_eq!(motion(&battle).frame, 0.5);
    Ok(())
}

#[test]
fn contact_down_waits_for_landing_even_with_air_recovery() -> Result<()> {
    let mut target = actor(Side::Enemy);
    target.position[1] = 30.;
    target.reaction.recover_in_air = true;
    target.reaction.stagger.duration = 12;
    let mut battle = contact_battle(target);
    submit_contact(&mut battle, true);
    battle.idle()?;
    assert_eq!(battle.activity(VICTIM), Activity::Hurt);
    assert!(battle.actors[1].position[1] > 0.1);
    battle.idle_until(30, |battle, _| battle.activity(VICTIM) != Activity::Hurt)?;
    assert_eq!(battle.activity(VICTIM), Activity::KnockedDown);
    Ok(())
}

#[test]
fn contact_down_retains_existing_guard_profile_and_protection_gates() -> Result<()> {
    for (guarded, immune, clear_pending, armored) in [
        (true, false, false, false),
        (false, true, false, false),
        (false, false, true, false),
        (false, false, false, true),
    ] {
        let mut target = actor(Side::Enemy);
        target.guard.active = guarded;
        target.guard.break_pressure = 100;
        target.reaction.profile.can_knock_down = !immune;
        target.reaction.profile.clear_pending = clear_pending;
        if armored {
            target.reaction.protection.mode = ProtectionMode::Armor;
        }
        let mut battle = contact_battle(target);
        submit_contact(&mut battle, true);
        assert_eq!(battle.actors[1].reaction.recoil.kind, RecoilKind::Normal);
        assert_ne!(battle.activity(VICTIM), Activity::KnockedDown);
        if guarded {
            assert_eq!(battle.activity(VICTIM), Activity::Guarding);
        }
        if armored {
            assert_eq!(battle.activity(VICTIM), Activity::Idle);
        }
    }
    let mut target = actor(Side::Enemy);
    target.reaction.stagger.duration = 12;
    let mut battle = contact_battle(target);
    submit_contact(&mut battle, true);
    // A new inclusive hit window clears the previous contact cache.
    submit_contact(&mut battle, false);
    assert_eq!(battle.actors[1].reaction.recoil.kind, RecoilKind::Normal);
    battle.idle()?;
    assert_eq!(battle.activity(VICTIM), Activity::Hurt);
    Ok(())
}

#[test]
fn pratfall_counts_ground_impacts_once_and_not_airborne_knockdowns() {
    let mut target = actor(Side::Party);
    target.position[1] = 10.;
    let mut battle = contact_battle(target);
    battle.actors[1].reaction.recoil.kind = RecoilKind::Launched;
    let mut cues = Vec::new();
    for (height, count) in [(10., 0), (0., 1), (0., 1)] {
        battle.actors[1].position[1] = height;
        battle.apply_knockdown_impact(VICTIM, &mut cues);
        assert_eq!(battle.ledger.achievements[1].knockdowns, count);
    }
}
