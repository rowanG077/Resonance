use super::*;
use crate::conditions::Condition::{TpHalf, TpThird};
use crate::tests::prelude::*;
use crate::tests::{prepared, rejected};
use crate::{
    Rejection,
    Side::{Enemy, Party},
};

const USER: ActorId = ActorId(0);
const ARTE: ActionKey = ActionKey(0);
const HALF: ConditionSet = ConditionSet::of(&[TpHalf]);
const THIRD: ConditionSet = ConditionSet::of(&[TpThird]);
const BOTH: ConditionSet = HALF.union(THIRD);

fn battle(boost: bool, side: Side, tp: u16) -> Battle {
    let mut owner = actor(side);
    owner.tp = tp;
    owner.equipment.ex.set(Ex::PhysicalArteBoost, boost);
    let mut setup = prepared([owner], 8);
    setup.action_mut(0).set_cost(28);
    setup.finish().unwrap()
}

#[test]
fn modified_cost_admission_rejects_insufficient_tp_without_payment() -> Result<()> {
    for (side, boost, tp, cost) in [
        (Party, true, 34, 35),
        (Party, true, 35, 35),
        (Party, false, 28, 28),
        (Enemy, false, 28, 28),
        (Enemy, true, 28, 28),
    ] {
        let mut b = battle(boost, side, tp);
        let admitted = tp >= cost;
        assert_eq!(b.technique_tp_cost(USER, ARTE), Some(cost.into()));
        let frame = b.play(Start(0, 0, 0))?;
        observe!(format_args!("{side:?}, boost {boost}, TP {tp}");
            frame.actions.len() => usize::from(admitted);
            b.actors[USER].tp => if admitted { tp - cost } else { tp };
        );
        if !admitted {
            assert!(frame.cues.contains(&rejected(0, Rejection::InsufficientTp)));
        } else if cost == 35 {
            b.play(Wait(3))?;
            assert_eq!(b.actors[USER].tp, 0);
        }
        assert_eq!(b.prepared.actions.entries[0].cost(), 28);
    }
    let mut battle = battle(false, Party, 40);
    battle.actors[0].equipment.free_arte_chance = 100;
    let mut expected_random = battle.random;
    battle.play(Start(0, 0, 0))?;
    expected_random.next_u16();
    assert_eq!(battle.random, expected_random);
    assert_eq!(battle.actors[0].tp, 12);
    assert!(battle.free_arte_pending(USER));
    // A benefit survives unequipping; previews draw nothing and agree with payment.
    battle.actors[0].equipment.free_arte_chance = 0;
    for _ in 0..3 {
        assert_eq!(battle.technique_tp_cost(USER, ARTE), Some(0));
    }
    assert_eq!(battle.random, expected_random);
    let id = battle.snapshot().actions[0].0;
    battle.interrupt_actor(USER);
    battle.enter_idle(USER);
    expected_random.next_u16(); // The existing idle transition resets automatic guard chance.
    assert_eq!(battle.random, expected_random);
    // Re-equipping before the free arte cannot earn another roll.
    battle.actors[0].equipment.free_arte_chance = 100;
    battle.play(Start(0, 0, 0))?;
    assert_eq!(battle.actors[0].tp, 12);
    assert!(!battle.free_arte_pending(USER));
    assert_eq!(battle.random, expected_random);
    assert_ne!(battle.snapshot().actions[0].0, id);
    Ok(())
}

#[test]
fn technical_and_rings_reduce_cost_without_signed_narrowing() {
    for (raw, technical, boost, overlay, quote, spell) in [
        (9, false, true, ConditionSet::EMPTY, 11, 9),
        (8, true, false, HALF, 3, 4),
        (13, true, false, THIRD, 8, 7),
        (1, true, false, HALF, 0, 0),
        (0, true, false, HALF, 0, 0),
        (28, true, true, BOTH, 15, 13),
        (13, false, false, BOTH, 6, 6),
    ] {
        let mut owner = actor(Party);
        owner.equipment.ex.set(Ex::TpCostReduction, technical);
        owner.equipment.ex.set(Ex::PhysicalArteBoost, boost);
        owner.conditions = Conditions::equipped(overlay);
        observe!(catalogue_quote(&owner, raw) => quote, spell_quote(&owner, raw, false) => spell);
        owner.side = Enemy;
        assert_eq!(catalogue_quote(&owner, raw), u32::from(raw));
        assert_eq!(spell_quote(&owner, raw, false), u32::from(raw));
    }
    let mut owner = actor(Party).with_ex([Ex::PhysicalArteBoost]);
    assert_eq!(catalogue_quote(&owner, u16::MAX), 81_918);
    assert!(catalogue_quote(&owner, u16::MAX) > u32::from(u16::MAX));
    owner.equipment.ex.set(Ex::PhysicalArteBoost, false);
    owner.equip_ex([Ex::TpCostReduction]);
    for raw in [0, 1, 32767, 32768, u16::MAX] {
        assert!(catalogue_quote(&owner, raw) <= u32::from(raw));
        assert!(spell_quote(&owner, raw, false) <= u32::from(raw));
    }
    assert_eq!(spell_quote(&owner, 0, false), 0);
}

crate::tests::scenario::commands! {
    special_guard_uses_its_modified_max_tp_cost_or_catalogue_fallback(
        owner = actor(Party);
        (maximum, rings, technical, boost, expected) in [
            (5, ConditionSet::EMPTY, false, false, 2),
            (10, HALF, false, false, 1),
            (130, HALF, true, false, 6),
            (130, HALF, true, true, 7),
        ]
    ) {
        {
            owner.equipment.max_tp = maximum;
            owner.conditions = Conditions::equipped(rings);
            owner.equipment.ex.set(Ex::TpCostReduction, technical);
            owner.equipment.ex.set(Ex::PhysicalArteBoost, boost);
        } => [special_guard_debit(owner, 2) => expected];
    }

    native_payment_uses_current_modifiers_at_admission(b = battle(true, Party, 35)) {
        {
            b.actors[0].equip_ex([Ex::TpCostReduction]);
            b.actors[0].conditions = Conditions::equipped(HALF);
            let random = b.random.state();
            for _ in 0..2 {
                assert_eq!(b.technique_tp_cost(USER, ARTE), Some(15));
            }
        } => [b.random.state() => random, b.actors[0].tp => 35];
        Start(0, 0, 0) => [b.actors[0].tp => 20];
        {
            b.actors[0].equipment.ex.set(Ex::TpCostReduction, false);
            b.actors[0].conditions = Default::default();
        } => [b.technique_tp_cost(USER, ARTE) => Some(35)];
        Tick => [b.actors[0].tp => 20];
    }
}
