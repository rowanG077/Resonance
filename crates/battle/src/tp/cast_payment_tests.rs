use super::*;
use crate::Side::{Enemy, Party};
use crate::{
    conditions::{ConditionSet, Conditions},
    tests::actor,
};

#[test]
fn casting_traits_respect_probability_boundaries_and_resumed_casts() {
    // Every row specifies its entire RNG stream, including visits without a roll.
    for (quick, random, side, resumed, rolls, expected) in [
        (true, false, Party, false, vec![4], 1),
        (true, false, Party, false, vec![5], 30),
        (false, true, Party, false, vec![4], 1),
        (false, true, Party, false, vec![5, 9], 60),
        (false, true, Party, false, vec![5, 10], 30),
        (true, true, Party, false, vec![4, 5, 9], 2),
        (true, true, Party, true, vec![], 30),
        (true, true, Enemy, false, vec![], 30),
    ] {
        let mut owner = actor(Party);
        owner.side = side;
        owner.equipment.casting.quick = quick;
        owner.equipment.casting.random = random;
        let mut rolls = rolls.into_iter();
        let duration = initialize_random_clock(&owner, resumed, 30, || rolls.next().unwrap());
        assert_eq!(
            (duration, rolls.next()),
            (expected, None),
            "{quick}/{random}/{side:?}/{resumed}"
        );
    }
    let mut owner = actor(Party);
    owner.equipment.casting.random = true;
    let longest = initialize_random_clock(&owner, false, u32::MAX, || 5);
    assert_eq!(longest, u32::MAX);
    owner.equipment.luck = 999;
    assert_eq!(initialize_random_clock(&owner, false, 30, || 99), 30);
}

#[test]
fn lucky_casting_can_waive_the_final_tp_cost() {
    let mut owner = actor(Party);
    owner.equipment.casting.lucky_magic = true;
    owner.equipment.tp_cost_reduction = true;
    let rings = ConditionSet::of(&[Condition::TpHalf, Condition::TpThird]);
    owner.conditions = Conditions::equipped(rings);
    let ordinary = spell_quote(&owner, 13, true);
    for (luck, threshold) in [(0, 5), (100, 15)] {
        owner.equipment.luck = luck;
        let pay = |roll| commit_spell_cost(&owner, ordinary, || roll);
        assert_eq!(pay(threshold - 1), (0, true));
        assert_eq!(pay(threshold), (ordinary, false));
    }
    owner.side = Enemy;
    let raw = spell_quote(&owner, 13, true);
    let result = commit_spell_cost(&owner, raw, || panic!("enemy cast must not roll"));
    assert_eq!(result, (13, false));
}
