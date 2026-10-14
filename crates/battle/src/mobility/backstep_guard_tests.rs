use super::*;
use crate::{
    ActionId, ActorAvailability, HitProtection, HitResult, HitRule, Power, Protection,
    ProtectionMode, ReactionRule,
};

fn guarding(enabled: bool, control: Control) -> Battle {
    let mut battle = battle();
    battle.actors[0].equipment.backstep_guard = enabled;
    battle.actors[0].control = control;
    battle.step(input([0, 0], true, 0)).unwrap();
    assert!(!battle.is_diagnostic());
    assert_eq!(battle.activity(PLAYER), Activity::Guarding);
    battle
}

fn begin(battle: &mut Battle) -> crate::BattleFrame {
    let frame = battle.step(input([-70, 0], true, -1)).unwrap();
    assert!(!battle.is_diagnostic());
    assert_eq!(battle.activity(PLAYER), Activity::Evading);
    frame
}

fn contact(battle: &mut Battle, stun_chance: u8) -> HitResult {
    battle.actors[0].body.collider = Some(crate::Collider::sphere(2.));

    let result = incoming_hit(
        battle,
        ActionId(1),
        HitRule {
            overlimit_pause: true,
            power: Power::Fixed(9),
            reaction: ReactionRule {
                hitstun: 60,
                stagger: if stun_chance == 0 { 0 } else { 200 },
                stun_chance,
                ..Default::default()
            },
            ..crate::tests::hit()
        },
    );
    assert!(!battle.is_diagnostic());
    result
}

#[test]
fn backstep_starts_moving_with_optional_armor() {
    for enabled in [false, true] {
        let mut battle = guarding(enabled, Manual);
        let mut model = crate::tests::model_definition(1, [(0, 30.), (1, 30.)]);
        model.reactions.backstep = Some(1);
        set_model(&mut battle, model);

        let position = battle.actors[0].position;
        let frame = begin(&mut battle);
        assert!(frame.model_requests.is_empty());
        assert_eq!(
            frame.count_cues(|cue| matches!(cue, Cue::Backstepped { actor: PLAYER })),
            1,
            "audio feedback survives contact-pose preparation"
        );
        let owner = &battle.actors[0];
        assert!(owner.position[0] < position[0]);
        assert!(owner.position[1] > position[1]);
        assert!(!owner.guard.active && !owner.movement.turning_disabled);
        assert_eq!(
            owner.reaction.protection.mode,
            if enabled {
                ProtectionMode::Armor
            } else {
                ProtectionMode::None
            }
        );
        let next = battle.step(input([-70, 0], true, 0)).unwrap();
        assert_cue!(not next.cues, Cue::Backstepped { .. });
    }
}

#[test]
fn backstep_forms_use_distinct_movement_and_recovery() {
    let step = |battle: &mut Battle, input| {
        let mut frame = battle.step(input).unwrap();
        let clock = frame.clock;
        battle.advance_models(&mut frame, clock, false).unwrap();
        frame.models[0].clip
    };
    for (floating, speed, lift, recovery, delay) in
        [(false, 11., 12.5, 2, 17), (true, 14.3, 0., 0, 12)]
    {
        let mut battle = guarding(true, Manual);
        battle.prepared.actor_setup[0].floating_backstep = floating;
        let mut model = crate::tests::model_definition(1, [(0, 60.), (1, 60.), (2, 60.)]);
        model.reactions.backstep = Some(1);
        model.reactions.landing = Some(2);
        model.idle_motions[0] = Some(0);
        set_model(&mut battle, model);
        let origin = battle.actors[0].position;
        assert_eq!(step(&mut battle, input([-70, 0], true, -1)), 1);
        assert_close(origin[0] - battle.actors[0].position[0], speed, 0.0001);
        assert_eq!(battle.actors[0].position[1], lift);
        for update in 1..=delay {
            assert_eq!(
                step(&mut battle, BattleInput::default()),
                if update < delay { 1 } else { recovery }
            );
        }
        let motion = battle
            .models()
            .unwrap()
            .main_motion_observation(PLAYER)
            .unwrap();
        assert_eq!(motion.repeat, floating);
        assert!(battle.actors[0].movement.forward > 0.);
        assert_eq!(battle.activity(PLAYER), Activity::Evading);
        step_until(&mut battle, Activity::Idle, 30);
        if floating {
            assert!(battle.actors[0].reaction.protection.remaining > 0);
        }
        assert!(!battle.is_diagnostic());
    }
}

#[test]
fn backstep_guard_requires_the_actual_guard_away_edge_and_excludes_jump() {
    #[track_caller]
    fn unprotected(battle: &Battle, expected: Activity) {
        assert!(!battle.is_diagnostic());
        assert_eq!(battle.activity(PLAYER), expected);
        assert_eq!(battle.actors[0].reaction.protection, Protection::default());
    }
    for (stick, edge, held, hit_stop, blocked) in [
        ([-70, 0], 0, true, 0, false),
        ([70, 0], 1, true, 0, false),
        ([-29, 0], -1, true, 0, false),
        ([-70, 0], -1, false, 0, false),
        ([-70, 0], -1, true, 2, false),
        ([-70, 0], -1, true, 0, true),
    ] {
        let mut battle = guarding(true, Manual);
        battle.actors[0].hit_stop = hit_stop;
        if blocked {
            heavy(&mut battle);
        }
        battle.step(input(stick, held, edge)).unwrap();
        assert!(!battle.is_diagnostic());
        let guarding = held || hit_stop > 0;
        unprotected(
            &battle,
            if guarding {
                Activity::Guarding
            } else {
                Activity::Idle
            },
        );
    }
    let mut idle = battle();
    idle.actors[0].equipment.backstep_guard = true;
    idle.step(input([-70, 0], true, -1)).unwrap();
    unprotected(&idle, Activity::Guarding);

    let mut jump = guarding(true, Manual);
    for _ in 0..6 {
        jump.step(input([0, 70], true, 0)).unwrap();
        assert!(!jump.is_diagnostic());
    }
    unprotected(&jump, Activity::Jumping);

    let mut automatic = guarding(true, Manual);
    automatic.actors[0].control = Auto;
    automatic.step(input([-70, 0], true, -1)).unwrap();
    unprotected(&automatic, Activity::Idle);
}

#[test]
fn backstep_guard_common_clock_holds_in_menus_and_expires_during_local_hit_stop() {
    let mut battle = guarding(true, Manual);
    begin(&mut battle);
    let position = battle.actors[0].position;
    battle.step_paused().unwrap();
    assert!(!battle.is_diagnostic());
    assert_eq!(battle.actors[0].reaction.protection.remaining, 29);
    assert_eq!(battle.actors[0].position, position);
    battle.actors[0].hit_stop = 100;
    use ProtectionMode::{Armor, None};
    let visits = (1u8..=29).map(|visit| {
        let mode = if visit == 29 { None } else { Armor };
        (Tick, (100 - visit, 29 - u32::from(visit), mode))
    });
    battle
        .trace(visits, |battle, _| {
            assert!(!battle.is_diagnostic());
            let actor = &battle.actors[0];
            let protection = actor.reaction.protection;
            (actor.hit_stop, protection.remaining, protection.mode)
        })
        .unwrap();
    let hit = contact(&mut battle, 0); // Disable stun/stagger for ordinary hurt.
    assert_eq!(hit.protection, HitProtection::None);
    assert_eq!(hit.hp_change, -9);
    assert_eq!(battle.activity(PLAYER), Activity::Hurt);
}

#[test]
fn backstep_armor_allows_damage_but_prevents_interruption() {
    for (armored, chance, expected) in [(false, 0, Activity::Hurt), (true, 255, Activity::Evading)]
    {
        let mut battle = guarding(armored, Manual);
        battle.actors[1].tp = 0;
        begin(&mut battle);
        let hp = battle.actors[0].hp;
        let hit = contact(&mut battle, chance);
        assert_eq!(battle.actors[0].hp, hp - 9);
        assert_eq!(hit.suppresses_reaction(), armored);
        assert_eq!(battle.activity(PLAYER), expected);
        assert_eq!(battle.actors[1].tp, 1);
        step_idle(&mut battle, 120).unwrap();
        assert_eq!(battle.activity(PLAYER), Activity::Idle);
    }
}

#[test]
fn backstep_guard_lethal_contact_normalizes_result_and_clears_the_live_timer() {
    let mut battle = guarding(true, Manual);
    battle.actors[0].hp = 1;
    begin(&mut battle);
    let hit = contact(&mut battle, 0);
    assert_eq!(hit.hp_change, -1);
    assert_eq!(hit.protection, HitProtection::None);
    assert!(!hit.suppresses_reaction());
    assert_eq!(battle.activity(PLAYER), Activity::Defeated);
    assert_eq!(battle.actors[0].availability, ActorAvailability::Dead);
    assert_eq!(battle.actors[0].reaction.protection, Protection::default());
}

#[test]
fn backstep_guard_equipment_and_mode_refresh_preserve_existing_entry_and_timer() {
    let mut battle = guarding(true, Manual);
    begin(&mut battle);
    let before = battle.actors[0].reaction.clone();
    let mut replacement = battle.actors[0].clone();
    replacement.equipment.backstep_guard = false;
    crate::tests::equip(&mut battle, PLAYER, replacement).unwrap();
    assert!(!battle.actors[0].equipment.backstep_guard);
    assert_eq!(battle.actors[0].reaction, before);
    // Active movement continues after a control-mode edit.
    battle.actors[0].control = Auto;
    battle.idle().unwrap();
    assert!(!battle.is_diagnostic());
    assert_eq!(battle.activity(PLAYER), Activity::Evading);
    assert_eq!(battle.actors[0].reaction.protection.remaining, 28);
    let mut replacement = battle.actors[0].clone();
    replacement.equipment.backstep_guard = true;
    crate::tests::equip(&mut battle, PLAYER, replacement).unwrap();
    assert!(battle.actors[0].equipment.backstep_guard);
    assert_eq!(battle.actors[0].reaction.protection.remaining, 28);
}
