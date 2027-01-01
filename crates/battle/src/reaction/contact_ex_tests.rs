use super::*;
use crate::tests::actor;

#[test]
fn hitstun_modifiers_adjust_recovery_with_a_positive_floor() {
    let mut owner = actor(Side::Party);
    let mut target = actor(Side::Enemy);
    let base = hitstun(&owner, &target, 20);
    owner.equip_ex([Ex::FollowUp]);
    assert_eq!(hitstun(&owner, &target, 20), base);
    owner.equipment.technique_balance = -100;
    assert_eq!(hitstun(&owner, &target, 20), base + 4);
    owner.equipment.technique_balance = 0;
    target.equip_ex([Ex::Endure]);
    assert_eq!(hitstun(&owner, &target, 20), base - 5);
    target.equipment.ex.set(Ex::Endure, false);
    owner.equipment.ex.set(Ex::FollowUp, false);
    target.equip_ex([Ex::FollowUp]);
    assert_eq!(hitstun(&owner, &target, 20), base);
    owner.equip_ex([Ex::HardHit]);
    assert!(hitstun(&owner, &target, 20) > base);
    owner.equipment.ex = Default::default();
    owner.equip_ex([Ex::AirBrake]);
    assert_eq!(hitstun(&owner, &target, 20), base);
    owner.movement.airborne_action = true;
    assert!(hitstun(&owner, &target, 20) > base);
    owner.equipment.ex = Default::default();
    target.equip_ex([Ex::Endure]);
    assert!(hitstun(&owner, &target, 20) < base);
    target.reaction.combo_hits = i32::MAX;
    assert!(hitstun(&owner, &target, 20) > 0);
}
