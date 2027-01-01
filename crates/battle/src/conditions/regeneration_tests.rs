use super::*;
use crate::RecoveryKind;
use crate::damage::certain_condition;
use crate::tests::prelude::*;

fn regenerating() -> crate::Actor {
    let mut owner = actor(Side::Party);
    owner.set_test_vitals((20, 1000), (5, 200));
    owner.conditions = Conditions::from_intrinsic(REGENERATION);
    owner.conditions.reload_gear_regeneration(GearRegeneration {
        hp_percent: 3,
        tp_percent: 1,
    });
    owner
}

fn battle() -> Battle {
    crate::tests::prepare_actors([regenerating(), actor(Side::Enemy)], 17)
        .finish()
        .unwrap()
}

#[test]
fn status_timers_and_reaction_feedback_observe_different_holds() -> Result<()> {
    use ActorAvailability::*;
    let id = ActorId(0);
    // Keep an ally active while the subject is temporarily unavailable.
    let mut owner = regenerating();
    owner.set_test_vitals((300, 328), (5, 200));
    owner.reload_layers(Layers {
        base: PoisonMild.into(),
        intrinsic: REGENERATION,
        ..Default::default()
    });
    owner.grant(Buff::Flare);
    let mut b = crate::tests::prepare_actors([owner, actor(Side::Party), actor(Side::Enemy)], 17)
        .finish()?;
    let before = b.actors[0].conditions.clone();
    b.advance_condition_callbacks(id, false);
    assert_eq!(b.actors[0].conditions, before);
    for unavailable in [Dead, Absent, Petrified] {
        b.actors[0].availability = unavailable;
        b.advance_condition_callbacks(id, true);
        assert_eq!(b.actors[0].conditions, before);
    }
    b.actors[0].availability = Active;
    b.play(Wait(30))?;
    let owner = &mut b.actors[0];
    assert_eq!(owner.hp, 300);
    owner.hit_stop = 10;
    owner.guard.recent_hurt_ticks = 3;
    owner.reaction.hit_shake_ticks = 3;
    let held = owner.conditions.clone();
    for (step, availability, hurt, poison, age) in [
        (Pause, Active, 3, 0, 30),
        (Pause, Active, 3, 0, 30),
        (Tick, Active, 2, 1, 31),
        (Tick, Petrified, 1, 0, 31),
        (Wait(3), Active, 0, 0, 34),
    ] {
        b.actors[id].availability = availability;
        let f = b.play(step)?;
        let a = &f.actors[id];
        let pulses = f.count_cues(|c| {
            matches!(
                c,
                Cue::PoisonPulse {
                    actor: ActorId(0),
                    amount: 3
                }
            )
        });
        observe!(format_args!("status visit {age}");
            a.conditions.remaining(Flare) => Some(1200 - age);
            (a.guard.recent_hurt_ticks, a.reaction.hit_shake_ticks) => (hurt, hurt);
            pulses => poison;
            f.models.is_empty();
            a.hp => if age == 30 { 300 } else { 297 };
        );
        if age == 30 {
            assert_eq!(a.conditions, held);
        }
        for effect in a.conditions.periodic_effects() {
            if REGENERATION.contains(effect.condition) {
                assert_eq!(effect.remaining, REGENERATION_INTERVAL - age);
            }
        }
    }
    assert_eq!(b.actors[0].hit_stop, 5);
    Ok(())
}

#[test]
fn periodic_effects_share_a_visit_and_rearm_without_duplicate_feedback() -> Result<()> {
    for poisoned in [false, true] {
        let mut b = battle();
        if poisoned {
            b.actors[0].reload_layers(Layers {
                base: AttackUp.into(),
                intrinsic: REGENERATION.union(PoisonMild.into()),
                ..Default::default()
            });
        }
        let seed = b.random_state();
        let hp = if poisoned { &[31][..] } else { &[50, 80][..] };
        for (i, &hp) in hp.iter().enumerate() {
            let notices = b.timeline([Wait(REGENERATION_INTERVAL)], |cue| match cue {
                Cue::Recovered { .. } => Some(cue),
                _ => None,
            })?;
            let expected = [
                Cue::recovered(ActorId(0), RecoveryKind::Hp, (30, 30), false),
                Cue::recovered(ActorId(0), RecoveryKind::Tp, (2, 2), false),
            ];
            assert_eq!(notices, expected.map(|cue| (REGENERATION_INTERVAL, cue)));
            assert_eq!(b.actors[0].vitals(), (hp, 7 + 2 * i as u16));
            let c = &b.actors[0].conditions;
            if poisoned {
                assert_eq!(
                    c.remaining(AttackUp),
                    Some(DEFAULT_STAT_CONDITION_DURATION - REGENERATION_INTERVAL)
                );
                b.idle()?;
                assert_eq!(b.actors[0].vitals(), (31, 7));
            } else {
                assert!(c.periodic_effects().iter().all(|e| e.remaining == e.period));
            }
        }
        observe!(b.random_state() => seed, !b.is_diagnostic());
    }
    Ok(())
}

#[test]
fn regeneration_respects_recovery_boost_weak_caps_and_tp_maximum() -> Result<()> {
    for (hp, percent, boost, weak, expected) in [
        (20, 5, true, false, 80),
        (490, 3, false, true, 500),
        (800, 3, false, true, 800),
    ] {
        let mut battle = battle();
        let owner = &mut battle.actors[0];
        owner.hp = hp;
        owner.tp = 195;
        owner.equipment.ex.set(Ex::Boost, boost);
        owner.equip_ex([Ex::LuckyRecovery]);
        owner.conditions.reload_gear_regeneration(GearRegeneration {
            hp_percent: percent,
            tp_percent: 5,
        });
        if weak {
            owner.conditions.apply_hit(certain_condition(Weak));
        }
        let seed = battle.random_state();
        battle.play(Wait(REGENERATION_INTERVAL))?;
        observe!(battle.actors[0].vitals() => (expected, 200), battle.random_state() => seed);
    }
    Ok(())
}

#[test]
fn cure_and_equipment_refresh_preserve_live_grants_but_unequipping_removes_them() -> Result<()> {
    let mut battle = battle();
    battle.play(Wait(17))?;
    let conditions = &mut battle.actors[0].conditions;
    let periodic = conditions.periodic_effects().to_vec();
    for cure in [Cure::Physical, Cure::AntiMagic, Cure::All] {
        conditions.apply_hit(certain_condition(Paralysis));
        conditions.cure(cure);
        assert_eq!(conditions.periodic_effects(), periodic);
        assert!(!conditions.base().intersects(REGENERATION));
    }
    conditions.reload_layers(conditions.layers(), Default::default());
    assert_eq!(conditions.periodic_effects(), periodic);
    conditions.reload_layers(Layers::default(), Default::default());
    assert!(conditions.periodic_effects().is_empty());
    assert!(battle.record([Wait(REGENERATION_INTERVAL)])?.is_empty());
    assert_eq!(battle.actors[0].vitals(), (20, 5));
    battle.actors[0].reload_layers(Layers {
        intrinsic: RegenerateHp.into(),
        ..Default::default()
    });
    assert_eq!(
        battle.actors[0].conditions.periodic_effects()[0].remaining,
        REGENERATION_INTERVAL
    );
    Ok(())
}
