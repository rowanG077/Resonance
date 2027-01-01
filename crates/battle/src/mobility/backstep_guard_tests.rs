use super::*;
use crate::{
    Activity::{Defeated, Evading, Hurt},
    ActorAvailability::Dead,
};
use crate::{HitProtection, HitResult, HitRule, Protection, ProtectionMode};

fn guarding(enabled: bool) -> Battle {
    let mut battle = battle();
    battle.actors[0]
        .equipment
        .ex
        .set(Ex::BackstepGuard, enabled);
    battle.actors[0].control = Manual;
    battle.step(input([0, 0], true, 0)).unwrap();
    observe!(!battle.is_diagnostic(), battle.activity(PLAYER) => Activity::Guarding);
    battle
}

fn begin(battle: &mut Battle) -> crate::BattleFrame {
    let frame = battle.step(input([-70, 0], true, -1)).unwrap();
    observe!(!battle.is_diagnostic(), battle.activity(PLAYER) => Activity::Evading);
    frame
}

fn contact(b: &mut Battle, stun_chance: u8) -> HitResult {
    b.actors[0].body.collider = Some(crate::Collider::sphere(2.));
    let rule = HitRule {
        overlimit_pause: true,
        hitstun: 60,
        stagger: if stun_chance == 0 { 0 } else { 200 },
        stun_chance,
        ..crate::tests::fixed_hit(9)
    };
    let hit = incoming_hit(b, ActionId(1), rule);
    assert!(!b.is_diagnostic());
    hit
}

fn equip_guard(b: &mut Battle, enabled: bool) -> Result<()> {
    let mut gear = b.actors[PLAYER].clone();
    gear.equipment.ex.set(Ex::BackstepGuard, enabled);
    crate::tests::equip(b, PLAYER, gear)?;
    assert_eq!(b.actors[PLAYER].has_ex(Ex::BackstepGuard), enabled);
    Ok(())
}

commands! {
    backstep_starts_moving_with_optional_armor(
        b[PLAYER] = guarding(enabled); enabled in [false, true]
    ) {
        {
            let mut model = crate::tests::model_definition(1, [(0, 30.), (1, 30.)]);
            model.reactions.backstep = Some(1);
            b.show_models_with([(PLAYER, model)], Default::default())?;
            let position = b.actors[PLAYER].position;
            let frame = begin(b);
        } [p] => [
            frame.model_requests.is_empty(),
            count_cues!(frame.cues, Cue::Backstepped { actor: PLAYER }) => 1,
            p.position[0] < position[0], p.position[1] > position[1],
            !p.guard.active, !p.movement.turning_disabled,
            p.reaction.protection.mode =>
                if enabled { ProtectionMode::Armor } else { ProtectionMode::None },
        ];
        input([-70, 0], true, 0) -> next => [count_cues!(next.cues, Cue::Backstepped { .. }) => 0];
    }

    backstep_guard_common_clock_holds_in_menus_and_expires_during_local_hit_stop(
        b[PLAYER] = guarding(true)
    ) {
        {
            begin(b);
            let position = b.actors[PLAYER].position;
        }
        Pause [p] => [!b.is_diagnostic(), p.reaction.protection.remaining => 29, p.position => position];
        {
            use ProtectionMode::{Armor, None};
            b.actors[PLAYER].hit_stop = 100;
            let visits = (1u8..=29).map(|visit| {
                let mode = if visit == 29 { None } else { Armor };
                (Tick, (100 - visit, 29 - u32::from(visit), mode))
            });
            b.trace(visits, |b, _| {
                assert!(!b.is_diagnostic());
                let p = &b.actors[PLAYER];
                let guard = p.reaction.protection;
                (p.hit_stop, guard.remaining, guard.mode)
            })?;
            let hit = contact(b, 0); // Disable stun/stagger for ordinary hurt.
        } => [hit.protection => HitProtection::None, hit.hp_change => -9, b.activity(PLAYER) => Hurt];
    }

    backstep_armor_allows_damage_but_prevents_interruption(
        b[PLAYER] = guarding(armored);
        (armored, chance, expected) in [(false, 0, Hurt), (true, 255, Evading)]
    ) {
        {
            b.actors[1].tp = 0;
            begin(b);
            let hp = b.actors[PLAYER].hp;
            let hit = contact(b, chance);
        } [p] => [
            p.hp => hp - 9, hit.suppresses_reaction() => armored,
            b.activity(PLAYER) => expected, b.actors[1].tp => 1,
        ];
        Wait(120) => [b.activity(PLAYER) => Idle];
    }

    backstep_guard_lethal_contact_normalizes_result_and_clears_the_live_timer(
        b[PLAYER] = guarding(true)
    ) {
        {
            b.actors[PLAYER].hp = 1;
            begin(b);
            let hit = contact(b, 0);
        } [p] => [
            hit.hp_change => -1, hit.protection => HitProtection::None, !hit.suppresses_reaction(),
            b.activity(PLAYER) => Defeated, p.availability => Dead,
            p.reaction.protection => Protection::default(),
        ];
    }

    backstep_guard_equipment_and_mode_refresh_preserve_existing_entry_and_timer(
        b[PLAYER] = guarding(true)
    ) {
        {
            begin(b);
            let before = b.actors[PLAYER].reaction.clone();
            equip_guard(b, false)?;
        } [p] => [p.reaction => before];
        { b.actors[PLAYER].control = Auto; }
        Tick [p] => [
            !b.is_diagnostic(), b.activity(PLAYER) => Evading, p.reaction.protection.remaining => 28,
        ];
        { equip_guard(b, true)?; } [p] => [p.reaction.protection.remaining => 28];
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
        let mut battle = guarding(true);
        battle.rules_mut().actor_setup[0].floating_backstep = floating;
        let mut model = crate::tests::model_definition(1, [(0, 60.), (1, 60.), (2, 60.)]);
        model.reactions.backstep = Some(1);
        model.reactions.landing = Some(2);
        model.idle_motions[0] = Some(0);
        battle
            .show_models_with([(PLAYER, model)], Default::default())
            .unwrap();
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
        let motion = battle.motion(PLAYER);
        assert_eq!(motion.repeat, floating);
        assert!(battle.actors[0].movement.forward > 0.);
        assert_eq!(battle.activity(PLAYER), Activity::Evading);
        battle.until_activity(PLAYER, Activity::Idle, 30).unwrap();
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
        let mut battle = guarding(true);
        battle.actors[0].hit_stop = hit_stop;
        if blocked {
            heavy(&mut battle);
        }
        battle.step(input(stick, held, edge)).unwrap();
        assert!(!battle.is_diagnostic());
        let expected = if held || hit_stop > 0 { Guarding } else { Idle };
        unprotected(&battle, expected);
    }
    let mut idle = battle();
    idle.actors[0].equip_ex([Ex::BackstepGuard]);
    idle.step(input([-70, 0], true, -1)).unwrap();
    unprotected(&idle, Activity::Guarding);

    let mut jump = guarding(true);
    for _ in 0..6 {
        jump.step(input([0, 70], true, 0)).unwrap();
        assert!(!jump.is_diagnostic());
    }
    unprotected(&jump, Activity::Jumping);

    let mut automatic = guarding(true);
    automatic.actors[0].control = Auto;
    automatic.step(input([-70, 0], true, -1)).unwrap();
    unprotected(&automatic, Activity::Idle);
}
