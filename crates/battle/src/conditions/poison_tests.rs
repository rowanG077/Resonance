use super::*;
use crate::{Ex, Side, tests::actor};

fn poisoned(base: ConditionSet, equipment: ConditionSet) -> Actor {
    let mut owner = actor(Side::Party);
    owner.set_test_hp(300, 328);
    owner.conditions = Conditions::new(Layers {
        base,
        equipment_overlay: equipment,
        ..Default::default()
    });
    owner
}

#[test]
fn poison_pulses_follow_initialization_and_rearming_and_severe_takes_precedence()
-> anyhow::Result<()> {
    use crate::{ActorId, Cue, tests::scenario::Step::Wait};
    for (base, equipment, damage) in [
        (PoisonMild.into(), ConditionSet::EMPTY, 3),
        (PoisonSevere.into(), ConditionSet::EMPTY, 6),
        (POISON, ConditionSet::EMPTY, 6),
        (PoisonMild.into(), PoisonSevere.into(), 6),
    ] {
        let owner = poisoned(base, equipment);
        let mut b = crate::tests::prepare_actors([owner, actor(Side::Enemy)], 17).finish()?;
        let pulses = b.timeline([Wait(400)], |cue| match cue {
            Cue::PoisonPulse { actor, amount } => Some((actor, amount)),
            _ => None,
        })?;
        let ticks = if equipment.is_empty() {
            [31, 61, 91, 121, 151, 181, 211, 241, 271, 301, 332, 362, 392]
        } else {
            [31, 61, 91, 121, 151, 181, 211, 241, 271, 301, 331, 361, 392]
        };
        assert_eq!(pulses, ticks.map(|tick| (tick, (ActorId(0), damage))));
        assert_eq!(b.actors[0].hp, 300 - 13 * damage);
    }
    Ok(())
}

#[test]
fn poison_is_nonlethal_and_uses_full_hp_without_recovery_or_contact_modifiers() {
    for (maximum, hp, mask, expected) in [
        (328, 300, PoisonMild.into(), 297),
        (328, 300, PoisonSevere.into(), 294),
        (328, 164, ConditionSet::of(&[PoisonMild, Weak]), 161),
        (99, 1, PoisonSevere.into(), 1),
        (i32::MAX, 100_000, PoisonMild.into(), 1),
    ] {
        let mut owner = poisoned(mask, ConditionSet::EMPTY);
        owner.set_test_hp(hp, maximum);
        owner.equip_ex([Ex::Boost, Ex::LuckyRecovery]);
        owner.guard.active = true;
        let tp = owner.tp;
        owner.advance_condition_ticks(31);
        assert_eq!(owner.vitals(), (expected, tp));
        assert!(owner.available());
    }
}

#[test]
fn cure_removes_poison_and_its_clock_without_removing_equipment_poison() {
    for equipment in [ConditionSet::EMPTY, PoisonMild.into()] {
        let mut owner = poisoned(PoisonMild.into(), equipment);
        owner.advance_condition_ticks(30);
        owner.conditions.cure(Cure::Physical);
        assert_eq!(owner.conditions.base(), ConditionSet::EMPTY);
        assert_eq!(owner.advance_conditions(true), !equipment.is_empty());
        assert_eq!(owner.hp, if equipment.is_empty() { 300 } else { 297 });
        owner.reload_layers(Layers::default());
        assert!(owner.conditions.periodic_effects().is_empty());
        owner.reload_layers(Layers {
            base: PoisonMild.into(),
            ..Default::default()
        });
        for _ in 0..30 {
            assert!(!owner.advance_conditions(true));
        }
        assert!(owner.advance_conditions(true));
    }

    let mut owner = poisoned(ConditionSet::EMPTY, ConditionSet::EMPTY);
    owner.apply_rolled_ailment(PoisonMild, 0, true);
    owner.conditions.cure(Cure::Physical);
    assert_eq!(owner.conditions.periodic_effects().len(), 1);
    owner.conditions.clear_base(false);
    assert!(owner.conditions.periodic_effects().is_empty());
}
