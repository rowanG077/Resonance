use super::*;
use crate::{Element, conditions::Buff};
use Condition::{
    Enchanted, Flare, Heavy, Petrified, PhysicalProtection, PoisonSevere, Quartz, Weak,
};

const EMPTY: ConditionSet = ConditionSet::EMPTY;
fn layers(
    actor: &mut Actor,
    base: ConditionSet,
    intrinsic: ConditionSet,
    equipment_overlay: ConditionSet,
) {
    actor.conditions = Conditions::new(Layers {
        base,
        intrinsic,
        equipment_overlay,
        immunity: EMPTY,
    });
}

#[track_caller]
fn assert_no_recovery_or_revival(cues: &[Cue]) {
    assert_cue!(not cues, Cue::Recovered { .. } | Cue::ConditionLabel { .. });
}

#[test]
fn poison_cure_prevents_further_damage_and_spends_once() {
    for item in [10, 12] {
        let mut battle = battle();
        layers(&mut battle.actors[1], PoisonSevere.into(), EMPTY, EMPTY);
        let (frame, mut storage) = consume(&mut battle, request(item, 1), 2);
        assert!(battle.actors[1].conditions.base().is_empty());
        let cured_hp = battle.actors[1].hp;
        advance(&mut battle, &mut storage, 300);
        assert_eq!(battle.actors[1].hp, cured_hp);
        storage.assert_spent(item, 1);
        assert_eq!(battle.ledger.items[0], 1);
        assert_no_recovery_or_revival(&frame.cues);
        assert!(!battle.is_diagnostic());
    }
}

#[test]
fn cures_require_mutable_ailments_and_a_present_living_party_target() {
    let mut battle = battle();
    for (base, expected) in [
        (EMPTY, [false; 3]),
        (PoisonSevere.into(), [true, false, true]),
        (Weak.into(), [false, true, true]),
        (Flare.into(), [false; 3]),
    ] {
        layers(&mut battle.actors[1], base, EMPTY, EMPTY);
        for (item, eligible) in [10, 13, 12].into_iter().zip(expected) {
            assert_eq!(
                battle.item_target_eligible(item, PARTNER).unwrap(),
                eligible
            );
        }
    }
    // Inherent and equipped conditions cannot be cured as mutable ailments.
    layers(&mut battle.actors[1], EMPTY, Petrified.into(), Weak.into());
    for item in [10, 13, 12] {
        assert!(battle.queue_item(request(item, 1)).is_err());
        assert!(battle.pending_item().is_none());
    }
    layers(&mut battle.actors[1], Petrified.into(), EMPTY, EMPTY);
    for (availability, expected) in [
        (ActorAvailability::Active, true),
        (ActorAvailability::Petrified, true),
        (ActorAvailability::Dead, false),
        (ActorAvailability::Absent, false),
    ] {
        battle.actors[1].availability = availability;
        assert_eq!(battle.item_target_eligible(12, PARTNER).unwrap(), expected);
    }
    layers(&mut battle.actors[2], Petrified.into(), EMPTY, EMPTY);
    assert!(!battle.item_target_eligible(12, FOE).unwrap());
    battle.actors[0].availability = ActorAvailability::Petrified;
    assert!(!battle.can_queue_item(USER).unwrap());
}

#[test]
fn stale_cure_targets_cancel_before_hand_feedback_or_inventory_acquisition() {
    for item in [10, 12] {
        for dead in [false, true] {
            let mut battle = battle();
            layers(&mut battle.actors[1], Petrified.into(), EMPTY, EMPTY);
            let mut storage = stage(&mut battle, request(item, 1), 2);
            if dead {
                battle.actors[1].availability = ActorAvailability::Dead;
                battle.actors[1].hp = 0;
            } else {
                layers(
                    &mut battle.actors[1],
                    EMPTY,
                    Petrified.into(),
                    Petrified.into(),
                );
            }
            let state = battle.actors[1].conditions.clone();
            let grade = battle.ledger.grade();
            let random = battle.random_state();
            let frame = step(&mut battle, &mut storage);
            storage.assert_cancelled(&battle, item, 2);
            assert_eq!(battle.actors[1].conditions.base(), state.base());
            assert_eq!(battle.ledger.grade(), grade);
            assert!(!battle.ledger.party_item_effect_used);
            assert_eq!(battle.item_cooldown(), 0);
            assert_eq!(battle.random_state(), random);
            assert!(!battle.is_diagnostic());
            assert_cue!(not frame.cues, Cue::ItemReleased { .. } | Cue::ItemNotice { .. });
            advance(&mut battle, &mut storage, 3);
            assert_eq!(storage.acquisitions, 0);
        }
    }
}

#[test]
fn cures_remove_matching_effects_without_promoting_gear_or_intrinsic_conditions() {
    for (item, ailment, retained, enchanted) in [
        (
            10,
            Petrified,
            &[Flare, PhysicalProtection, Quartz, Enchanted][..],
            true,
        ),
        (13, Weak, &[PhysicalProtection, Quartz, Enchanted], true),
        (12, Petrified, &[], false),
    ] {
        let retained_buffs = ConditionSet::of(retained);
        let ailment = ConditionSet::from(ailment);
        let overlay = ConditionSet::from(Heavy);
        let mut battle = battle();
        layers(&mut battle.actors[1], ailment, ailment, overlay);
        let mut storage = stage(&mut battle, request(item, 1), 2);
        for buff in [
            Buff::Flare,
            Buff::PhysicalAilmentGuard,
            Buff::Quartz(Element::Ice),
        ] {
            battle.actors[1]
                .conditions
                .prepare_buff(buff, false)
                .commit(&mut battle.actors[1]);
        }
        let before = battle.actors[1].clone();
        let cues = step(&mut battle, &mut storage).cues;
        let target = &battle.actors[1];
        assert_eq!(target.conditions.base(), retained_buffs);
        assert_eq!(
            target.conditions.effective(),
            retained_buffs.union(ailment).union(overlay)
        );
        assert_eq!(target.conditions.layers().intrinsic, ailment);
        assert_eq!(target.conditions.layers().equipment_overlay, overlay);
        assert_eq!(
            target.elements.enchantment,
            enchanted.then_some(Element::Ice)
        );
        assert_eq!((target.hp, target.tp), (before.hp, before.tp));
        assert_eq!(target.availability, ActorAvailability::Active);
        assert!(!battle.item_target_eligible(item, PARTNER).unwrap());
        storage.assert_spent(item, 1);
        assert_eq!(battle.ledger.items[0], 1);
        assert_eq!(battle.item_cooldown(), 120);
        assert_no_recovery_or_revival(&cues);
    }
}

#[test]
fn anti_magic_bottle_clears_weak_without_thawing_stone_or_touching_vitals() {
    let mut battle = stone_battle(1);
    layers(
        &mut battle.actors[1],
        ConditionSet::of(&[Petrified, Weak]),
        EMPTY,
        EMPTY,
    );
    assert_eq!(battle.actors[1].availability, ActorAvailability::Petrified);
    let hp_tp = (battle.actors[1].hp, battle.actors[1].tp);
    let activity = battle.activity(PARTNER);
    let random = battle.random_state();
    let (frame, _) = consume(&mut battle, request(13, 1), 2);
    let target = &battle.actors[1];
    assert_eq!(target.conditions.base(), ConditionSet::from(Petrified));
    assert_eq!(target.availability, ActorAvailability::Petrified);
    assert_eq!(battle.activity(PARTNER), activity);
    assert_eq!((target.hp, target.tp), hp_tp);
    assert_eq!(battle.random_state(), random);
    assert!(battle.pending_item().is_none());
    assert_eq!(battle.item_cooldown(), 120);
    assert_no_recovery_or_revival(&frame.cues);
}

#[test]
fn stone_cures_restore_control_and_spend_once() {
    for (item, user, target) in [(10, 0, 1), (12, 1, 0)] {
        let mut battle = stone_battle(target);
        let request = Release {
            user: ActorId(user),
            target: ActorId(target as u8),
            item,
        };
        let mut storage = stage(&mut battle, request, 2);
        let vitals = (battle.actors[target].hp, battle.actors[target].tp);
        let frame = step(&mut battle, &mut storage);
        let recipient = &battle.actors[target];
        assert!(recipient.available());
        assert!(recipient.conditions.base().is_empty());
        assert_eq!((recipient.hp, recipient.tp), vitals);
        assert_no_recovery_or_revival(&frame.cues);
        advance(&mut battle, &mut storage, 12);
        assert!(battle.actor_command_ready(request.target));
        storage.assert_spent(item, 1);
        assert_eq!(battle.ledger.items[usize::from(user)], 1);
        assert!(!battle.is_diagnostic());
    }
}

pub(super) fn stone_battle(target: usize) -> Battle {
    let mut actors = party_and_foe();
    actors[target].availability = ActorAvailability::Petrified;
    layers(&mut actors[target], Petrified.into(), EMPTY, EMPTY);
    prepared(actors).finish().unwrap()
}
