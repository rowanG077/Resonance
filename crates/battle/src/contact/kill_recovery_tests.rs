use super::*;
use crate::{RecoveryKind, conditions::Condition};
use resonance_content::battle_action::EventHpHold;
use resonance_content::observe;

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
        for _ in 0..updates {
            battle.advance_actor_common(crate::ActorId(0))?;
        }
        let victim = ActorId::from_index(index + 1)?;
        let mut contact = contact_fixture(rule(100));
        contact.origin = Origin::World(battle.actors[victim].position);
        let cues = resolve_contact(&mut battle, contact)?;
        observe!(
            cues.contains(&Cue::Defeated { actor: victim }),
            cues.contains(&Cue::EnemyDefeatedReaction { actor: OWNER }) => expected,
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
    observe!((stats.slash, stats.thrust) => (158, 150), battle.actors[1].hp => 500);
    let cues = strike(&mut battle, rule(700))?;
    assert_eq!(battle.actors[1].hp, 500);
    assert!(battle.actors[1].available());
    assert_eq!(battle.ledger.kills(), [0, 0]);
    assert_eq!(battle.ledger.technical_smash_bonus, 0);
    assert_eq!(battle.actors[0].vitals(), (100, 20));
    assert_cue!(not cues, Cue::Defeated { .. });
    battle.hold_event_boss_hp(None)?;
    let stats = battle.actors[1].equipment.stats;
    assert_eq!((stats.slash, stats.thrust), (210, 200));
    battle.actors[1].hit_stop = 0;
    let cues = strike(&mut battle, rule(700))?;
    assert_eq!(battle.actors[1].availability, ActorAvailability::Dead);
    assert_eq!(battle.ledger.kills(), [1, 0]);
    assert_eq!(battle.ledger.technical_smash_bonus, 5);
    assert_cue!(cues, Cue::TechnicalSmash { bonuses, total_percent: 5 }
        if bonuses.no_damage && bonuses.skill);
    assert_cue!(cues, Cue::Defeated { actor: TARGET });
    assert_cue!(not strike(&mut battle, rule(700))?, Cue::TechnicalSmash { .. });
    assert_eq!(battle.ledger.technical_smash_bonus, 5);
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
    prepare_actors([owner, victim], 1).finish()
}

#[test]
fn only_confirmed_defeats_award_finisher_grade_and_the_owners_equipped_recovery() -> Result<()> {
    use ActorAvailability::*;
    use Condition::{KillHpRecovery, KillTpRecovery};
    let none = ConditionSet::EMPTY;
    for (side, hp, prevent, held, defeat, grade) in [
        (Party, 1, false, false, true, 50),
        (Party, 1000, false, false, false, 0),
        (Party, 1, false, true, false, 0),
        (Party, 1, true, false, false, 0),
        (Enemy, 1, false, false, true, 0),
    ] {
        for (state, perks, reward) in [
            (Active, BOTH, (200, 25)),
            (Active, KillHpRecovery.into(), (200, 20)),
            (Active, KillTpRecovery.into(), (100, 25)),
            (Active, none, (100, 20)),
            (Absent, BOTH, (100, 20)),
            (Petrified, BOTH, (100, 20)),
            (Dead, BOTH, (0, 20)),
        ] {
            let mut owner = killer(side, perks);
            owner.availability = state;
            if state == Dead {
                owner.hp = 0;
            }
            let initial = owner.vitals();
            // The defeated actor's own traits must never benefit the attacker.
            let mut victim = target(opposite(side), hp);
            victim.conditions = Conditions::from_intrinsic(BOTH);
            let mut b = battle(owner, victim)?;
            b.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(false));
            if held {
                b.hold_event_boss_hp(Some((TARGET, HOLD)))?;
            }
            let mut ordinary = b.clone();
            let mut hit = rule(700);
            hit.prevents_defeat = prevent;
            strike(&mut ordinary, hit)?;
            hit.finisher_grade = true;
            let cues = strike(&mut b, hit)?;
            let expected = if defeat { reward } else { initial };
            let mut rewards = cues
                .iter()
                .filter(|cue| matches!(cue, Cue::Recovered { .. }));
            for (gained, kind, amount) in [
                (expected.0 != initial.0, RecoveryKind::Hp, 100),
                (expected.1 != initial.1, RecoveryKind::Tp, 5),
            ] {
                if gained {
                    let cue = Cue::recovered(OWNER, kind, (amount, amount), false);
                    assert_eq!(rewards.next(), Some(&cue));
                }
            }
            observe!(format_args!("{side:?} {state:?} {perks:?}, hp={hp}, prevent={prevent}, held={held}");
                b.actors[OWNER].vitals() => expected;
                rewards.next() => None;
                b.actors[TARGET].available() => !defeat;
                cues.contains(&Cue::Defeated { actor: TARGET }) => defeat;
                b.ledger.grade() - ordinary.ledger.grade() => grade;
                b.actors => ordinary.actors;
                b.ledger.kills() => ordinary.ledger.kills();
                b.ledger.kills() => [u16::from(defeat && side == Party), 0];
                b.random_state() => ordinary.random_state();
                !b.is_diagnostic();
            );
            if defeat {
                let credited = b.ledger.grade();
                assert!(strike(&mut b, hit)?.is_empty());
                assert_eq!(b.ledger.grade(), credited);
            }
        }
    }
    let mut generic = battle(killer(Party, BOTH), target(Enemy, 0))?;
    generic.enter_death(TARGET);
    observe!(generic.actors[0].vitals() => (100, 20), generic.ledger.kills() => [0, 0]);
    Ok(())
}

#[test]
fn contact_kill_recovery_uses_released_projectile_owner_and_skips_owner_dead_after_emission()
-> Result<()> {
    for (dead_after_emission, expected) in [(false, (200, 25)), (true, (0, 20))] {
        // An ally keeps combat live after the projectile owner dies.
        let killer = killer(Side::Party, BOTH);
        let victim = target(Side::Enemy, 1);
        let mut actual = prepare_actors([killer, victim, actor(Side::Party)], 1).finish()?;
        let mut projectile = contact_projectile(false, false);
        projectile.volume().hit = HitRule {
            cooldown: 120,
            ..rule(100)
        };
        tests::fire(&mut actual, projectile, 99, 0, [0.; 3])?;
        if dead_after_emission {
            actual.actors[0].hp = 0;
            actual.enter_death(OWNER);
        }
        actual.idle()?;
        let cues = actual.idle()?.cues;
        assert_eq!(actual.actors[1].availability, ActorAvailability::Dead);
        assert_eq!(actual.actors[0].vitals(), expected);
        assert_eq!(actual.ledger.kills(), [1, 0, 0]);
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
