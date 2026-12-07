use super::*;
use crate::{
    ActionId, Affinity, Control, Cue, GuardResult, HitRule, Power, RecoilKind, Rejection,
    damage::cases::Combat,
    tests::scenario::Step::{Interrupt, Pause, Tick, Wait},
    tests::{
        action, action_request, actor, actor_with_collider, assert_cue, count_cues, cue_values,
        model_definition, prepare_actors,
    },
};
use resonance_content::observe;

const VICTIM: ActorId = ActorId(1);

fn hit() -> HitRule {
    let mut rule = crate::tests::hit();
    rule.power = Power::Fixed(32);
    rule.stagger = 5;
    rule.hitstun = 20;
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

fn assert_paused(battle: &mut Battle, id: ActorId) {
    let before = battle.actors[id].clone();
    let motion = |state: &Battle| {
        state
            .models()
            .and_then(|models| models.main_motion_observation(id))
    };
    let pose = motion(battle);
    battle.play(Pause).unwrap();
    observe!(battle.actors[id] => before, motion(battle) => pose);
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
    observe!(
        battle.activity(id) => Activity::Idle,
        battle.actors[id].reaction.protection.mode => ProtectionMode::Recovery,
    );
}

#[track_caller]
fn down_remaining(b: &Battle) -> u32 {
    let ActorTask::Knockdown(Recovery::Down { remaining }) = b.runtime[VICTIM].task() else {
        panic!("expected knockdown, got {:?}", b.activity(VICTIM));
    };
    *remaining
}

#[test]
fn protection_preserves_side_window_and_hits_down_rules() {
    use HitProtection::{Armored, Avoided, Reduced};
    use ProtectionMode::{Down, Recovery};
    use Side::{Enemy, Party};
    for (mode, side, window, hits_down, protection, amount) in [
        (Down, Party, 0, false, Avoided, 0),
        (Down, Enemy, 0, false, Reduced, 8),
        (Down, Party, 1, false, Reduced, 4),
        (Down, Enemy, 1, false, Reduced, 4),
        (Down, Party, 1, true, Armored, 32),
        (Down, Enemy, 1, true, Armored, 32),
        (Down, Party, 0, true, Avoided, 0),
        (Recovery, Party, 1, true, Avoided, 0),
        (Recovery, Enemy, 1, true, Reduced, 4),
    ] {
        let mut c = knockdown();
        c.rule.armor_damage = 3;
        c.target = actor(side);
        c.target.reaction.protection.mode = mode;
        c.target.reaction.stagger.window = window;
        c.target.reaction.armor.threshold = 1;
        c.rule.hits_down = hits_down;
        let hit = c.strike().hit;
        let reaction = &c.target.reaction;
        resonance_content::observe!(format_args!("{mode:?} {side:?} {window} {hits_down}");
            hit.protection => protection; hit.amount => amount; c.target.hp => 50 - hit.amount;
            reaction.armor.received => u8::from(hit.protection != Avoided);
            reaction.stagger.received => 0;
        );
    }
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
    observe!(c.strike().hit.blocked(), c.target.reaction.stagger.received => 2);
    c.rule.breaks_guard = true;
    observe!(c.strike().hit.guard => GuardResult::Broken, c.target.reaction.stagger.received => 7);
}

#[test]
fn knockdown_without_models_recovers_and_preserves_pause() -> Result<()> {
    let mut target = actor(Side::Enemy);
    target.reaction.stagger.duration = 2;
    let mut battle = prepare_actors([target], 1).finish()?;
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
    battle.play(Wait(120))?;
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
        let mut battle = prepare_actors([actor(Side::Party), target], 1).finish()?;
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
        rule.stun_chance = 100;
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
    let mut prepared = prepare_actors([actor(Side::Party), stagger_target(20)], 1);
    let key = prepared.bind_action(VICTIM, action(30));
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
    let shots = |frame: &crate::BattleFrame| count_cues!(frame.cues, Cue::ProjectileStarted { .. });
    let mut emitted = shots(&frame);
    let mut started = cue_values!(frame.cues, Cue::Started { action, .. } => *action);
    let interrupted = started.next().expect("stagger victim started an action");
    assert_eq!(started.next(), None);
    let cues = contact(&mut battle, hit());
    let interruptions = cue_values!(cues, Cue::Interrupted { action } => *action);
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
    battle.visit([Wait(35)], |_, frame| emitted += shots(&frame))?;
    assert_eq!(emitted, 3, "stagger must not interrupt the released volley");
    assert!(battle.play(Interrupt(interrupted)).is_err());
    Ok(())
}

fn contact_battle(mut target: Actor) -> Battle {
    let mut owner = actor(Side::Party).at(target.position);
    owner.control = Control::Manual;
    target.hp = 500;
    target.equipment.max_hp = 500;
    target.control = Control::Enemy;
    target.heading = 180.;
    target.facing_direction = [0., 0., -1.];
    target.body.collider = Some(crate::Collider::sphere(1.));
    prepare_actors([owner, target], 1).finish().unwrap()
}

fn submit_contact(battle: &mut Battle, knock_down: bool) {
    let mut rule = hit();
    rule.arte = true;
    rule.stagger = 1;
    rule.hitstun = 45;
    rule.recoil.impulse = [16., 0.];
    rule.knock_down = knock_down;
    contact(battle, rule);
}

crate::tests::scenario::commands! {
    contact_down_waits_then_gets_up_and_recovers(
        b[VICTIM] = {
            let mut target = actor(Side::Enemy);
            target.reaction.stagger.duration = 2;
            contact_battle(target)
        }
    ) {
        { submit_contact(b, true); } [victim] => [
            b.activity(VICTIM) => Activity::Hurt, victim.reaction.recoil.kind => RecoilKind::Down,
            victim.movement.forward => 16., victim.reaction.stagger.received => 1,
        ];
        // The landing visit consumes the first tick of the down duration.
        Tick [victim] => [
            b.activity(VICTIM) => Activity::KnockedDown,
            victim.reaction.stagger.received => 1, victim.reaction.stagger.window => 59,
        ];
        {
            assert_paused(b, VICTIM);
            b.trace_actor(VICTIM, [(Tick, Activity::KnockedDown), (Tick, Activity::GettingUp)],
                |a| a.activity)?;
            expect_get_up(b, VICTIM, 90);
        } [victim] => [victim.reaction.recoil.kind => RecoilKind::Down];

        {
            let mut model = model_definition(7, [(0, 20.), (4, 2.), (8, 2.), (10, 2.)]);
            model.initial = crate::Playback::new(4, 1., 0.5, false);
            model.idle_motions = [Some(0), None];
            model.reactions.down = Some(8);
            model.reactions.get_up = Some(10);
            set_target_model(b, model);
            b.set_task(VICTIM.index(), ActorTask::Knockdown(Recovery::Down { remaining: 3 }));
            let pose = |b: &Battle| {
                let motion = b.motion(VICTIM);
                (motion.clip, motion.frame, motion.finished)
            };
        } Tick => [down_remaining(b) => 3, pose(b) => (4, 2., false)];
        // Replacing the completed hurt pose consumes its final ready tick.
        { assert_paused(b, VICTIM); } Tick => [b.motion(VICTIM).clip => 8, down_remaining(b) => 2];
        {
            b.idle_until(32, |b, _| {
                if b.motion(VICTIM).finished {
                    return true;
                }
                assert_eq!(down_remaining(b), 2);
                false
            })?;
        } => [down_remaining(b) => 1];
        Tick => [down_remaining(b) => 0];
        Tick => [b.activity(VICTIM) => Activity::GettingUp, b.motion(VICTIM).clip => 10];
        { b.until_activity(VICTIM, Activity::Idle, 32)?; } => [
            b.activity(VICTIM) => Activity::Idle, b.actor_command_ready(VICTIM),
            pose(b) => (10, 2., true),
        ];
        {
            assert_paused(b, VICTIM);
            b.idle()?;
            let mut idle = b.motion(VICTIM);
        } => [(idle.clip, idle.frame, idle.repeat) => (0, 0., true)];
        {
            for age in 1..=8 {
                b.idle()?;
                idle.blend_age = age;
                assert_eq!(b.motion(VICTIM), idle, "idle blend tick {age}");
            }
        } Tick => [b.motion(VICTIM).frame => 0.5];
    }

    contact_down_waits_for_landing_even_with_air_recovery(
        b[VICTIM] = {
            let mut target = actor(Side::Enemy).at([0., 30., 0.]);
            target.reaction.recover_in_air = true;
            target.reaction.stagger.duration = 12;
            contact_battle(target)
        }
    ) {
        { submit_contact(b, true); } Tick [victim] => [
            b.activity(VICTIM) => Activity::Hurt, victim.position[1] > 0.1,
        ];
        { b.idle_until(30, |b, _| b.activity(VICTIM) != Activity::Hurt)?; } => [
            b.activity(VICTIM) => Activity::KnockedDown,
        ];
    }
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
    let target = actor(Side::Party).at([0., 10., 0.]);
    let mut battle = contact_battle(target);
    battle.actors[1].reaction.recoil.kind = RecoilKind::Launched;
    let mut cues = Vec::new();
    for (height, count) in [(10., 0), (0., 1), (0., 1)] {
        battle.actors[1].position[1] = height;
        battle.apply_knockdown_impact(VICTIM, &mut cues);
        assert_eq!(battle.ledger.achievements[1].knockdowns, count);
    }
}
