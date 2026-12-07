use super::*;
use crate::{
    Element,
    conditions::{Buff, Layers},
};
use Condition::{
    Enchanted, Flare, Heavy, Petrified, PhysicalProtection, PoisonSevere, Quartz, Weak,
};

use ActorAvailability::{Absent, Active, Dead, Petrified as Stone};
use resonance_content::{observe, scenarios};

const EMPTY: ConditionSet = ConditionSet::EMPTY;
fn layers(
    base: ConditionSet,
    intrinsic: ConditionSet,
    equipment_overlay: ConditionSet,
) -> Conditions {
    Conditions::new(Layers {
        base,
        intrinsic,
        equipment_overlay,
        immunity: EMPTY,
    })
}

/// Finish an admitted cure after any changes made while the bottle was in hand.
#[track_caller]
fn release(battle: &mut Battle, order: Release, before: impl FnOnce(&mut Actor)) -> Storage {
    let mut storage = stage(battle, order, 2);
    before(&mut battle.actors[order.target]);
    let vitals = battle.actors[order.target].vitals();
    let frame = storage.tick(battle);
    assert_cue!(not frame.cues, Cue::Recovered { .. } | Cue::ConditionLabel { .. });
    storage.assert_spent(order.item, 1);
    observe!(format_args!("cure {order:?}");
        battle.actors[order.target].vitals() => vitals;
        battle.ledger.items[order.user.index()] => 1;
        battle.item_cooldown() => 120;
        battle.pending_item().is_none();
    );
    storage
}

pub(super) fn stone_battle(target: usize) -> Battle {
    let mut actors = party_and_foe();
    actors[target].availability = Stone;
    actors[target].conditions = Conditions::from_base(Petrified.into());
    prepared(actors).finish().unwrap()
}

scenarios! {
    poison_cure_prevents_further_damage_and_spends_once(b = battle(); item in [10, 12]) {
        {
            b.actors[PARTNER].conditions = Conditions::from_base(PoisonSevere.into());
            let mut storage = release(b, request(item, 1), |_| {});
        } => [b.actors[PARTNER].conditions.base().is_empty()];
        {
            let hp = b.actors[PARTNER].hp;
            storage.advance(b, 300);
            storage.assert_spent(item, 1);
        } => [b.actors[PARTNER].hp => hp, b.ledger.items[0] => 1, !b.is_diagnostic()];
    }
    cures_require_mutable_ailments_and_a_present_living_party_target(b = battle()) {
        {
            for (base, expected) in [
                (EMPTY, [false; 3]), (PoisonSevere.into(), [true, false, true]),
                (Weak.into(), [false, true, true]), (Flare.into(), [false; 3]),
            ] {
                b.actors[PARTNER].conditions = Conditions::from_base(base);
                let actual = [10, 13, 12].map(|id| b.item_target_eligible(id, PARTNER).unwrap());
                assert_eq!(actual, expected, "{base:?}");
            }
            // Inherent and equipped effects remain independent of mutable ailments.
            b.actors[PARTNER].conditions = layers(EMPTY, Petrified.into(), Weak.into());
            for item in [10, 13, 12] {
                assert!(b.queue_item(request(item, 1)).is_err());
                assert!(b.pending_item().is_none());
            }
            b.actors[PARTNER].conditions = Conditions::from_base(Petrified.into());
            for (state, valid) in [(Active, true), (Stone, true), (Dead, false), (Absent, false)] {
                b.actors[PARTNER].availability = state;
                assert_eq!(b.item_target_eligible(12, PARTNER)?, valid, "{state:?}");
            }
            b.actors[FOE].conditions = Conditions::from_base(Petrified.into());
        } => [!b.item_target_eligible(12, FOE)?];
        { b.actors[USER].availability = Stone; } => [!b.can_queue_item(USER)?];
    }
    stale_cure_targets_cancel_before_hand_feedback_or_inventory_acquisition(
        b = battle(); (item, dead) in [(10, false), (10, true), (12, false), (12, true)]
    ) {
        {
            let stone = Petrified.into();
            b.actors[PARTNER].conditions = Conditions::from_base(stone);
            let mut storage = stage(b, request(item, 1), 2);
            let target = &mut b.actors[PARTNER];
            if dead {
                target.availability = Dead;
                target.hp = 0;
            } else {
                target.conditions = layers(EMPTY, stone, stone);
            }
            let base = target.conditions.base();
            let grade = b.ledger.grade();
            let random = b.random_state();
            let frame = storage.tick(b);
            storage.assert_cancelled(b, item, 2);
            assert_cue!(not frame.cues, Cue::ItemReleased { .. } | Cue::ItemNotice { .. });
        } => [b.actors[PARTNER].conditions.base() => base, b.ledger.grade() => grade,
              !b.ledger.party_item_effect_used, b.item_cooldown() => 0,
              b.random_state() => random, !b.is_diagnostic()];
        { storage.advance(b, 3); } => [storage.acquisitions => 0];
    }
    cures_remove_matching_effects_without_promoting_gear_or_intrinsic_conditions(
        b = battle(); (item, ailment, retained, enchanted) in [
            (10, Petrified, &[Flare, PhysicalProtection, Quartz, Enchanted][..], true),
            (13, Weak, &[PhysicalProtection, Quartz, Enchanted], true),
            (12, Petrified, &[], false),
        ]
    ) {
        {
            let base = ConditionSet::of(retained);
            let intrinsic = ailment.into();
            let overlay = Heavy.into();
            b.actors[PARTNER].conditions = layers(intrinsic, intrinsic, overlay);
            release(b, request(item, 1), |actor| {
                actor.grant(Buff::Flare);
                actor.grant(Buff::PhysicalAilmentGuard);
                actor.grant(Buff::Quartz(Element::Ice));
            });
            let actor = &b.actors[PARTNER];
        } => [
            actor.conditions.layers() => Layers { base, intrinsic, equipment_overlay: overlay, immunity: EMPTY },
            actor.conditions.effective() => base.union(intrinsic).union(overlay),
            actor.elements.enchantment => enchanted.then_some(Element::Ice),
            actor.availability => Active, !b.item_target_eligible(item, PARTNER)?,
        ];
    }
    anti_magic_bottle_clears_weak_without_thawing_stone_or_touching_vitals(b = stone_battle(1)) {
        {
            let initial = ConditionSet::of(&[Petrified, Weak]);
            b.actors[PARTNER].conditions = Conditions::from_base(initial);
        } => [b.actors[PARTNER].availability => Stone];
        {
            let vitals = b.actors[PARTNER].vitals();
            let activity = b.activity(PARTNER);
            let random = b.random_state();
            release(b, request(13, 1), |_| {});
            let target = &b.actors[PARTNER];
        } => [target.conditions.base() => Petrified.into(), target.availability => Stone,
              b.activity(PARTNER) => activity, target.vitals() => vitals, b.random_state() => random];
    }
    stone_cures_restore_control_and_spend_once(
        b = stone_battle(target.index()); (item, user, target) in [(10, USER, PARTNER), (12, PARTNER, USER)]
    ) {
        { let mut storage = release(b, Release { item, user, target }, |_| {}); }
            => [b.actors[target].available(), b.actors[target].conditions.base().is_empty()];
        {
            storage.advance(b, 12);
            storage.assert_spent(item, 1);
        } => [b.actor_command_ready(target), b.ledger.items[user.index()] => 1, !b.is_diagnostic()];
    }
}
