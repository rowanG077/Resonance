use super::*;
use crate::{RecoveryKind, conditions::Condition};
use resonance_content::battle_action::EventHpHold;

const HOLD: EventHpHold = EventHpHold {
    hold_ticks: 600,
    hp_floor_percent: 50,
    attack_reduction_percent: 25,
};

#[test]
fn kill_voice_requires_two_surviving_enemies_and_observes_its_cooldown() -> Result<()> {
    let mut actors = vec![killer(Side::Party, BOTH)];
    for index in 1..=5 {
        let mut enemy = target(Side::Enemy, 1);
        enemy.position[0] = 100. * index as f32;
        actors.push(enemy);
    }
    let mut battle = prepare_actors(actors, 1).finish()?;
    // Successive kills leave four, three, two, one and zero enemies available.
    for (index, (updates, expected)) in
        [(0, true), (179, false), (1, true), (180, false), (0, false)]
            .into_iter()
            .enumerate()
    {
        let mut cues = Vec::new();
        for _ in 0..updates {
            battle.advance_actor_common(0, &mut cues)?;
        }
        let victim = ActorId::from_index(index + 1)?;
        let mut contact = contact_fixture(rule(100));
        contact.origin = Origin::World(battle.actors[victim.index()].position);
        let cues = resolve_contact(&mut battle, contact)?;
        assert!(cues.contains(&Cue::Defeated { actor: victim }));
        assert_eq!(
            cues.contains(&Cue::EnemyDefeatedReaction { actor: OWNER }),
            expected
        );
    }
    Ok(())
}

#[test]
fn encounter_health_hold_prevents_kill_credit_until_released() -> Result<()> {
    let mut victim = target(Side::Enemy, 1);
    victim.equipment.max_hp = 1001;
    victim.equipment.stats.slash = 210;
    victim.equipment.stats.thrust = 200;
    let mut battle = battle(killer(Side::Party, BOTH), victim)?;
    battle.update = 181;
    battle.hold_event_boss_hp(Some((TARGET, HOLD)))?;
    battle.hold_event_boss_hp(Some((TARGET, HOLD)))?;
    let stats = battle.actors[1].equipment.stats;
    assert_eq!((stats.slash, stats.thrust), (158, 150));
    assert_eq!(battle.actors[1].hp, 500);
    let cues = strike(&mut battle, rule(700))?;
    assert_eq!(battle.actors[1].hp, 500);
    assert!(battle.actors[1].available());
    assert_eq!(battle.ledger.kills, [0, 0]);
    assert_eq!(battle.ledger.technical_smash_bonus, 0);
    assert_eq!(battle.actors[0].vitals(), (100, 20));
    assert_cue!(not cues, Cue::Defeated { .. });
    battle.hold_event_boss_hp(None)?;
    let stats = battle.actors[1].equipment.stats;
    assert_eq!((stats.slash, stats.thrust), (210, 200));
    battle.actors[1].hit_stop = 0;
    let cues = strike(&mut battle, rule(700))?;
    assert_eq!(battle.actors[1].availability, ActorAvailability::Dead);
    assert_eq!(battle.ledger.kills, [1, 0]);
    assert_eq!(battle.ledger.technical_smash_bonus, 5);
    assert_cue!(cues, Cue::TechnicalSmash { bonuses, total_percent: 5 } if bonuses.no_damage && bonuses.skill);
    assert_cue!(cues, Cue::Defeated { actor: TARGET });
    assert_cue!(not strike(&mut battle, rule(700))?, Cue::TechnicalSmash { .. });
    assert_eq!(battle.ledger.technical_smash_bonus, 5);
    Ok(())
}

#[test]
fn finisher_grade_requires_a_confirmed_enemy_defeat() -> Result<()> {
    for (side, hp, held, bonus) in [
        (Side::Enemy, 1, false, 50),
        (Side::Enemy, 1000, false, 0),
        (Side::Enemy, 1, true, 0),
        (Side::Party, 1, false, 0),
    ] {
        let mut ordinary = battle(killer(opposite(side), BOTH), target(side, hp))?;
        if held {
            ordinary.hold_event_boss_hp(Some((TARGET, HOLD)))?;
        }
        let mut finisher = ordinary.clone();
        let mut hit = rule(700);
        strike(&mut ordinary, hit)?;
        hit.finisher_grade = true;
        strike(&mut finisher, hit)?;
        assert_eq!(finisher.ledger.grade() - ordinary.ledger.grade(), bonus);
        assert_eq!(finisher.actors[1].hp, ordinary.actors[1].hp);
        assert_eq!(
            finisher.actors[1].availability,
            ordinary.actors[1].availability
        );
        assert_eq!(finisher.ledger.kills, ordinary.ledger.kills);
        assert_eq!(finisher.random_state(), ordinary.random_state());
        if bonus != 0 {
            // A contact against the same defeated actor cannot award the bonus again.
            let grade = finisher.ledger.grade();
            strike(&mut finisher, hit)?;
            assert_eq!(finisher.ledger.grade(), grade);
        }
    }
    Ok(())
}

const BOTH: ConditionSet =
    ConditionSet::of(&[Condition::KillHpRecovery, Condition::KillTpRecovery]);

fn target(side: Side, hp: i32) -> Actor {
    contact_target(side, hp, 2.)
}

fn killer(side: Side, conditions: ConditionSet) -> Actor {
    let mut actor = actor(side);
    actor.set_test_vitals((100, 1000), (20, 100));
    actor.conditions = Conditions::from_intrinsic(conditions);
    actor
}

fn battle(owner: Actor, victim: Actor) -> Result<Battle> {
    prepare_actors(vec![owner, victim], 1).finish()
}

#[test]
fn contact_kills_recover_the_owners_equipped_vitals() -> Result<()> {
    for (side, conditions, expected) in [
        (Side::Party, BOTH, (200, 25)),
        (Side::Enemy, Condition::KillHpRecovery.into(), (200, 20)),
        (Side::Party, Condition::KillTpRecovery.into(), (100, 25)),
        (Side::Enemy, ConditionSet::EMPTY, (100, 20)),
    ] {
        let mut battle = battle(killer(side, conditions), target(opposite(side), 1))?;
        battle.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(false));

        let cues = strike(&mut battle, rule(100))?;
        assert_eq!(battle.actors[0].vitals(), expected);
        assert_eq!(battle.actors[1].availability, ActorAvailability::Dead);
        assert!(!battle.is_diagnostic());
        for (kind, condition) in [
            (RecoveryKind::Hp, Condition::KillHpRecovery),
            (RecoveryKind::Tp, Condition::KillTpRecovery),
        ] {
            assert_eq!(
                cues.iter().any(|cue| matches!(cue,
                Cue::Recovered { actor: OWNER, kind: actual, .. } if *actual == kind)),
                conditions.contains(condition)
            );
        }
    }
    Ok(())
}

#[test]
fn contact_kill_recovery_skips_unavailable_killer_nonlethal_and_prevented_defeat() -> Result<()> {
    for availability in [
        ActorAvailability::Absent,
        ActorAvailability::Dead,
        ActorAvailability::Petrified,
    ] {
        let mut owner = killer(Side::Party, BOTH);
        owner.availability = availability;
        if availability == ActorAvailability::Dead {
            owner.hp = 0;
        }
        let original = owner.vitals();
        let mut battle = battle(owner, target(Side::Enemy, 1))?;
        let cues = strike(&mut battle, rule(100))?;
        assert_eq!(battle.actors[1].availability, ActorAvailability::Dead);
        assert_eq!(battle.actors[0].vitals(), original);
        assert_cue!(not cues, Cue::Recovered { .. });
    }
    for (hp, prevents_defeat) in [(1000, false), (1, true)] {
        let mut battle = battle(killer(Side::Party, BOTH), target(Side::Enemy, hp))?;
        let mut hit = rule(100);
        hit.prevents_defeat = prevents_defeat;
        strike(&mut battle, hit)?;
        assert!(battle.actors[1].available());
        assert_eq!(battle.actors[0].vitals(), (100, 20));
        assert_eq!(battle.ledger.kills, [0, 0]);
    }
    Ok(())
}

#[test]
fn contact_kill_recovery_is_not_owned_by_victim_or_generic_death() -> Result<()> {
    let mut victim = target(Side::Enemy, 1);
    victim.conditions = Conditions::from_intrinsic(BOTH);
    let mut actual = battle(killer(Side::Party, ConditionSet::EMPTY), victim)?;
    strike(&mut actual, rule(100))?;
    assert_eq!(actual.actors[0].vitals(), (100, 20));
    assert_eq!(actual.actors[1].hp, 0);
    let mut generic = battle(killer(Side::Party, BOTH), target(Side::Enemy, 0))?;
    generic.enter_death(TARGET, &mut vec![]);
    assert_eq!(generic.actors[0].vitals(), (100, 20));
    assert_eq!(generic.ledger.kills, [0, 0]);
    Ok(())
}

fn last_hit(victim: Actor, ended: bool) -> Result<(HitResult, (i32, i32))> {
    let mut battle = battle(killer(opposite(victim.side), ConditionSet::EMPTY), victim)?;
    battle.runtime[1].recovery.last_hit_damage = 149;
    battle.runtime[1].recovery.last_hit_recovery = 73;
    if ended {
        battle.recognize_escape(false)?;
        battle.recognize_result();
    }
    let cues = strike(&mut battle, rule(101))?;
    let recovery = &battle.runtime[1].recovery;
    Ok((
        hit_result(&cues),
        (recovery.last_hit_damage, recovery.last_hit_recovery),
    ))
}

#[test]
fn last_hit_recovery_tracks_damage_but_ignores_absorption_and_contacts_after_combat() -> Result<()>
{
    for (affinity, ended, track) in [
        (Affinity::Normal, false, true),
        (Affinity::Resistant, false, true),
        (Affinity::Absorb, false, false),
        (Affinity::Immune, false, false),
        (Affinity::Normal, true, false),
    ] {
        let mut victim = target(Side::Enemy, 400);
        victim.equipment.affinities[0] = affinity;
        let (hit, recovery) = last_hit(victim, ended)?;
        let damage = (hit.amount, hit.amount >> 1);
        let expected = if track { damage } else { (149, 73) };
        assert_eq!(recovery, expected, "{affinity:?}, ended={ended}");
    }
    Ok(())
}

#[test]
fn contact_kill_recovery_uses_released_projectile_owner_and_skips_owner_dead_after_emission()
-> Result<()> {
    for (dead_after_emission, expected) in [(false, (200, 25)), (true, (0, 20))] {
        // An ally keeps combat live after the projectile owner dies.
        let killer = killer(Side::Party, BOTH);
        let victim = target(Side::Enemy, 1);
        let mut actual = prepare_actors(vec![killer, victim, actor(Side::Party)], 1).finish()?;
        let mut projectile = contact_projectile(false, false);
        projectile.contact.as_mut().unwrap().hit = rule(100);
        emit_projectile(&mut actual, Arc::new(projectile), ActionId(99))?;
        if dead_after_emission {
            actual.actors[0].hp = 0;
            actual.enter_death(OWNER, &mut vec![]);
        }
        actual.idle()?;
        let cues = actual.idle()?.cues;
        assert_eq!(actual.actors[1].availability, ActorAvailability::Dead);
        assert_eq!(actual.actors[0].vitals(), expected);
        assert_eq!(actual.ledger.kills, [1, 0, 0]);
        assert_cue!(
            cues,
            Cue::Hit {
                source: ContactSource::Projectile(_),
                actor: TARGET,
                ..
            }
        );
    }
    Ok(())
}

#[test]
fn contact_half_damage_budget_updates_guard_and_skips_avoided_contact() -> Result<()> {
    for avoided in [false, true] {
        let mut victim = target(Side::Enemy, 1000);
        if avoided {
            // Party mode4 avoids; enemy mode4 instead takes reduced damage.
            victim.side = Side::Party;
            victim.reaction.protection.mode = crate::ProtectionMode::Recovery;
        } else {
            victim.guard.active = true;
            victim.guard.break_pressure = 10;
            victim.heading = 180.;
            victim.facing_direction = crate::direction_from_heading(180.);
        }
        let (result, recovery) = last_hit(victim, false)?;
        let expected = if avoided {
            assert_eq!(result.protection, crate::HitProtection::Avoided);
            (149, 73)
        } else {
            assert_eq!(result.guard, GuardResult::FIRST_BLOCK);
            assert_eq!(result.amount, 101);
            (101, 50)
        };
        assert_eq!(recovery, expected, "avoided={avoided}");
    }
    Ok(())
}
