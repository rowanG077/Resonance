use super::*;
use crate::tests::scenario::Step::Pause;
use crate::{
    ActorAvailability, ActorId, Cue, Side,
    tests::{actor, prepare_actors},
};
use anyhow::Result;

fn poisoned(base: ConditionSet, equipment: ConditionSet) -> Actor {
    let mut owner = actor(Side::Party);
    owner.equipment.max_hp = 328;
    owner.hp = 300;
    owner.conditions = Conditions::new(Layers {
        base,
        equipment_overlay: equipment,
        ..Default::default()
    });
    owner
}

#[test]
fn poison_pulses_follow_initialization_and_rearming_and_severe_takes_precedence() {
    for (base, equipment, damage) in [
        (PoisonMild.into(), ConditionSet::EMPTY, 3),
        (PoisonSevere.into(), ConditionSet::EMPTY, 6),
        (POISON, ConditionSet::EMPTY, 6),
        (PoisonMild.into(), PoisonSevere.into(), 6),
    ] {
        let mut owner = poisoned(base, equipment);
        let mut pulses = vec![];
        for update in 1..=400 {
            if owner.advance_conditions(true) {
                pulses.push(update);
            }
        }
        let persistent = !equipment.is_empty();
        assert_eq!(
            pulses,
            if persistent {
                vec![31, 61, 91, 121, 151, 181, 211, 241, 271, 301, 331, 361, 392]
            } else {
                vec![31, 61, 91, 121, 151, 181, 211, 241, 271, 301, 332, 362, 392]
            }
        );
        assert_eq!(owner.hp, 300 - 13 * damage);
    }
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
        owner.equipment.max_hp = maximum;
        owner.hp = hp;
        owner.equipment.recovery.boost = true;
        owner.equipment.recovery.lucky = true;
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
        owner.conditions.reload_layers(Layers::default());
        assert!(owner.conditions.periodic_effects().is_empty());
        owner.conditions.reload_layers(Layers {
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

#[test]
fn phase_and_unavailable_actors_hold_poison() {
    let mut owner = poisoned(PoisonMild.into(), ConditionSet::EMPTY);
    let before = owner.conditions.clone();
    owner.check_condition_hold([
        ActorAvailability::Dead,
        ActorAvailability::Absent,
        ActorAvailability::Petrified,
    ]);
    owner.advance_conditions(true);
    assert_ne!(owner.conditions, before);
    assert_eq!(owner.hp, 300);
}

#[test]
fn global_pauses_hold_a_due_poison_pulse_but_hit_stop_does_not() -> Result<()> {
    let owner = poisoned(PoisonMild.into(), ConditionSet::EMPTY);
    let mut battle = prepare_actors([owner, actor(Side::Enemy)], 17).finish()?;
    battle.condition_visits(30);
    let before = battle.actors[0].conditions.clone();
    battle.play(Pause)?;
    assert_eq!(battle.actors[0].conditions, before);
    battle.actors[0].hit_stop = 9;
    let frame = battle.idle()?;
    let pulses = frame.count_cues(|cue| matches!(cue, Cue::PoisonPulse { actor: ActorId(0) }));
    assert_eq!(pulses, 1);
    assert!(frame.models.is_empty());
    assert_eq!(battle.actors[0].hp, 297);
    Ok(())
}
