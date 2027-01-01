//! A contact has several consumers. A blocked strike can leave a last-hit
//! recovery budget without awarding TP or Unison. A hit through armor can
//! award both without clearing trails or draining health.
use super::*;
use crate::{
    GuardKind::{Normal, Special},
    GuardResult::Broken,
    OverLimit, ProtectionMode,
    damage::cases::ContactCase::*,
};

fn duel_with_gauges(side: Side, unlocked: bool) -> Result<Battle> {
    let mut owner = actor(side);
    owner.set_test_vitals((990, 1000), (0, 40));
    let mut target = contact_target(opposite(side), 500, 2.);
    face_attack(&mut target, false);
    target.overlimit = OverLimit::new(73)?;
    let mut prepared = prepare_actors([owner, target], 1).with_unison_gauge(0, unlocked, false)?;
    prepared.resources.actor_setup[1].overlimit_gain = 15;
    let mut b = prepared.finish()?;
    let history = &mut b.runtime[TARGET].recovery;
    history.last_hit_damage = 149;
    history.last_hit_recovery = 73;
    Ok(b)
}

#[test]
fn one_contact_reports_damage_and_commits_each_reward_independently() -> Result<()> {
    use GuardResult::None as Free;
    let armor = Protected(ProtectionMode::Armor);
    let recovery = Protected(ProtectionMode::Recovery);
    // Outcome = (guard, clear trails, drain HP, gain TP). Unison can
    // still build on a suppressed strike, unlike TP.
    let clean = (Free, true, true, true);
    let blocked = (GuardResult::FIRST_BLOCK, true, false, false);
    let special = (GuardResult::SPECIAL_BLOCK, true, false, false);
    let broken = (Broken, true, false, true);
    let through_armor = (Free, false, false, true);
    let silent = (Free, false, false, false);
    for (status, extra, delta, gauge, (guard, clear, drain, earns)) in [
        (Open, Open, -99, 88, clean),
        (Guard(Normal), Open, -99, 73, blocked),
        (Guard(Special), Open, -19, 73, special),
        (BreakGuard, Open, -99, 88, broken),
        (HitArmor, Open, -99, 88, through_armor),
        (armor, Open, -99, 88, through_armor),
        (armor, Guard(Normal), -99, 88, through_armor),
        (armor, BreakGuard, -99, 88, through_armor),
        (Avoid, Open, 0, 73, silent),
        (Absorb, Open, 99, 73, silent),
        (Immune, Open, 0, 73, silent),
        (Suppressed, Open, -99, 88, silent),
        (Active(1000), Open, -49, 995, through_armor),
        (Active(3), Immune, 0, 3, silent),
        (Lethal, Open, -1, 15, clean),
        (Lethal, Active(1000), -1, 15, clean),
        (recovery, Open, 0, 73, silent),
    ] {
        for (side, control) in [
            (Party, Control::Manual),
            (Party, Control::Auto),
            (Enemy, Control::Manual),
            (Enemy, Control::Auto),
        ] {
            // Recovery invulnerability belongs to the party.
            if status == recovery && side == Party {
                continue;
            }
            for (arte, tp, unlocked, pause) in [
                (false, 0, true, false),
                (false, 39, false, true),
                (false, 40, true, true),
                (true, 0, true, true),
                (true, 17, true, true),
                (true, 17, true, false),
            ] {
                let mut b = duel_with_gauges(side, unlocked)?;
                b.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(false));
                b.actors[0].tp = tp;
                b.actors[0].control = control;
                let mut hit = HitRule {
                    arte,
                    hp_drain: true,
                    overlimit_pause: pause,
                    ..rule(99)
                };
                let target = &mut b.actors[TARGET];
                target.reaction.hit_shake_disabled = status == Suppressed;
                status.apply(target, &mut hit);
                extra.apply(target, &mut hit);
                let active = target.overlimit.is_active();
                let hp = target.hp;
                let lethal = hp + delta == 0;
                let expected = if active && !lethal {
                    OverLimit::active(gauge)?
                } else {
                    OverLimit::new(gauge)?
                };
                let cues = b.resolve_test_melee(OWNER, ActionId(1), hit, 2.)?;
                let result = hit_result(&cues);
                let target = &b.actors[TARGET];
                let history = &b.runtime[TARGET].recovery;
                let budget = if delta < 0 {
                    (result.amount, result.amount / 2)
                } else {
                    (149, 73)
                };
                let gain = earns || status == Suppressed;
                let awarded = side == Party && unlocked && gain;
                let killed = lethal && side == Party;
                observe!(format_args!("{status:?} + {extra:?}, {side:?} {control:?}, arte={arte}, TP={tp}, pause={pause}");
                    (target.hp, result.hp_change, result.guard) => (hp + delta, delta, guard);
                    (history.last_hit_damage, history.last_hit_recovery) => budget;
                    b.ledger.achievements[1].guard_breaks => u8::from(guard == Broken);
                    target.overlimit => expected;
                    b.is_paused() => active && pause;
                    b.unison_gauge() => if awarded { 16 } else { 0 };
                    b.actors[0].tp => (tp + u16::from(!arte && earns)).min(40);
                    b.actors[0].hp => if drain { 1000 } else { 990 };
                    count_cues!(cues, Cue::Recovered { .. }) => usize::from(drain);
                    cues.contains(&Cue::ClearWeaponTrails { actor: TARGET }) => clear;
                    target.available() => !lethal;
                    b.activity(TARGET) == Activity::Defeated => lethal;
                    b.ledger.kills() => [u16::from(killed), 0];
                    b.ledger.last_party_killer => killed.then_some(OWNER);
                    b.ledger.party_was_hit => side == Enemy;
                    b.ledger.deaths() => [0, u8::from(lethal && side == Enemy)];
                    !b.is_diagnostic();
                );
                if status == Suppressed {
                    assert_eq!(target.reaction.hit_shake_ticks, 0);
                }
                if lethal {
                    assert!(strike(&mut b, hit)?.is_empty());
                    assert_eq!(b.ledger.achievements[0].kills, u16::from(killed));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn drain_uses_nominal_loss_but_last_hit_recovery_needs_combat_damage() -> Result<()> {
    for (hp, prevents_defeat, expected_hp) in [(25, false, 0), (1, true, 1)] {
        let mut b = duel_with_gauges(Enemy, true)?;
        b.actors[1].hp = hp;
        let cues = strike(
            &mut b,
            HitRule {
                hp_drain: true,
                prevents_defeat,
                ..rule(100)
            },
        )?;
        let recovery = Cue::recovered(OWNER, crate::RecoveryKind::Hp, (100, 10), true);
        observe!(b.actors[1].hp => expected_hp, b.actors[0].hp => 1000, cues.contains(&recovery),
            cues.contains(&Cue::ClearWeaponTrails { actor: TARGET }));
        assert_cue!(not cues, Cue::EffectNotice { .. });
    }
    for (affinity, ended, history) in [
        (Affinity::Normal, false, (101, 50)),
        (Affinity::Resistant, false, (50, 25)),
        (Affinity::Normal, true, (149, 73)),
    ] {
        let mut b = duel_with_gauges(Party, true)?;
        b.actors[1].equipment.affinities[0] = affinity;
        if ended {
            b.recognize_escape(false)?;
            b.recognize_result();
        }
        let cues = strike(&mut b, rule(101))?;
        let recent = &b.runtime[1].recovery;
        assert!(hit_result(&cues).amount > 0);
        assert_eq!((recent.last_hit_damage, recent.last_hit_recovery), history);
    }
    Ok(())
}

#[test]
fn low_hp_special_guard_allows_no_drain_or_trails() -> Result<()> {
    for protected in [false, true] {
        let mut b = duel_with_gauges(Enemy, true)?;
        let target = &mut b.actors[1];
        target.hp = 100;
        target.equipment.ex.set(Ex::LowHpSpecialGuard, protected);
        let mut hit = rule(100);
        hit.hp_drain = true;
        Guard(Special).apply(target, &mut hit);
        let cues = strike(&mut b, hit)?;
        let result = hit_result(&cues);
        observe!(result.guard => GuardResult::SPECIAL_BLOCK, b.actors[0].hp => 990,
            cues.contains(&Cue::ClearWeaponTrails { actor: TARGET }) => !protected,
            result.hp_change < 0 => !protected);
    }
    Ok(())
}

#[test]
fn ready_notification_counts_victims_and_only_fires_on_crossing() -> Result<()> {
    for (victims, initial, expected, ready) in [
        (0, 0, 0, 0),
        (1, 3183, 3199, 0),
        (1, 3184, 3200, 1),
        (1, 3200, 3200, 0),
        (2, 3170, 3200, 1),
    ] {
        let hp = if victims == 1 { 1 } else { 500 };
        let actors = [
            actor(Party),
            contact_target(Enemy, hp, 2.),
            contact_target(Enemy, hp, 2.),
        ];
        let mut b = prepare_actors(actors, 1)
            .with_unison_gauge(0, true, false)?
            .finish()?;
        b.unison_gauge = initial;
        let mut pass = ActionPass::default();
        for _ in 0..victims.max(1) {
            let mut hit = rule(54);
            hit.hp_drain = true;
            let mut marker = contact_fixture(hit);
            if victims == 0 {
                marker.origin = Origin::World([1000.; 3]);
            }
            pass.push(marker)?;
        }
        let cues = pass.resolve_test(&mut b)?;
        if victims == 0 {
            observe!(cues.is_empty(), b.actors[0].hp => 50);
        }
        assert_eq!(count_cues!(cues, Cue::Hit { .. }), victims);
        for cue in &cues {
            if let Cue::Hit {
                owner,
                position,
                element,
                defender_voice,
                ..
            } = cue
            {
                observe!(*owner => OWNER, position.iter().all(|v| v.is_finite()), *element => None);
                assert_ne!(*defender_voice, Some(crate::DefenderVoice::InterruptedCast));
            }
        }
        assert_eq!(
            (b.unison_gauge(), count_cues!(cues, Cue::UnisonReady)),
            (expected, ready)
        );
    }
    Ok(())
}

#[test]
fn combo_grade_and_titles_follow_the_last_accepted_hit_on_either_side() -> Result<()> {
    // A block cannot replay fifth-hit credit. Death clears the live combo
    // only after the final hit and its damage have entered the ledger.
    for (side, prior, guarded, lethal, grade) in [
        (Enemy, 0, false, false, 0),
        (Enemy, 3, false, false, 0),
        (Enemy, 4, false, false, 2),
        (Enemy, 5, false, false, 0),
        (Enemy, 9, false, false, 2),
        (Enemy, 5, true, false, 0),
        (Party, 0, false, false, -1),
        (Party, 3, false, false, -1),
        (Party, 4, false, false, -10),
        (Party, 5, false, false, -1),
        (Party, 9, false, false, -10),
        (Party, 9, true, false, 0),
        (Party, 9, false, true, -110),
        (Enemy, 3, false, true, 0),
        (Enemy, 4, false, true, 2),
        (Enemy, i32::from(u16::MAX), false, false, 0),
        (Enemy, i32::MAX, false, false, 0),
    ] {
        let mut b = duel_with_gauges(opposite(side), true)?;
        b.actors[0].tp = 40;
        let victim = &mut b.actors[1];
        victim.hp = if lethal { 31 } else { 1000 };
        victim.guard.active = guarded;
        victim.reaction.combo_hits = prior;
        victim.reaction.combo_damage = 210;
        let cues = strike(&mut b, rule(54))?;
        let count = prior.saturating_add(i32::from(!guarded));
        let maximum = u16::try_from(count).unwrap_or(u16::MAX);
        let party = usize::from(side == Party);
        let live = &b.actors[TARGET].reaction;
        let announced = !guarded && count > 1 && count != prior;
        observe!(format_args!("{side:?}, prior {prior}, guarded={guarded}, lethal={lethal}");
            hit_result(&cues).blocked() => guarded;
            live.combo_hits => if lethal { 0 } else { count };
            b.ledger.grade() => grade;
            b.ledger.party_was_hit => side == Party;
            b.ledger.deaths() => [0, u8::from(side == Party && lethal)];
            b.ledger.kills() => [u16::from(side == Enemy && lethal), 0];
            cues.contains(&Cue::Combo { actor: TARGET, hits: count, damage: 264 }) => announced;
        );
        if prior < i32::from(u16::MAX) {
            assert_eq!(
                b.ledger.achievements[party].title_combo,
                if guarded { 0 } else { maximum }
            );
        }
        if side == Enemy {
            assert_eq!(b.ledger.maximum_combo, maximum);
        }
        if lethal && side == Enemy {
            observe!(live.combo_damage => 0, b.ledger.maximum_combo_damage => 264,
                b.ledger.last_party_killer => Some(OWNER),
                b.recognize_result() => Some(crate::BattleResult::Victory));
            b.retire_combat()?;
            b.ledger.elapsed_ticks = 301;
            assert_eq!(
                b.finalize_grade(&[ConditionSet::EMPTY], &[0], 0)?,
                if prior == 3 { 150 } else { 154 }
            );
        }
    }
    Ok(())
}
