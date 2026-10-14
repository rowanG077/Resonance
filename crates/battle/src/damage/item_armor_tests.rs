use super::cases::Combat;
use super::*;
use crate::{Control, HitProtection, ProtectionMode, Side, tests::actor};

fn armored() -> Combat {
    let mut c = Combat::stunning(8);
    std::mem::swap(&mut c.owner, &mut c.target);
    c.target.reaction.protection.item();
    c
}

#[test]
fn item_armor_blocks_reaction_and_stun_while_preserving_damage() {
    for control in [Control::Manual, Control::SemiAuto, Control::Auto] {
        let mut c = armored();
        c.target.control = control;
        c.target.guard.reduction = 75;
        c.target.guard.break_pressure = 10;
        c.target.reaction.stagger.received = 9;
        c.target.reaction.stagger.threshold = 10;
        let before = c.target.reaction.clone();
        let movement = c.target.movement;
        let hit = c.strike().hit;
        assert_eq!((hit.amount, hit.hp_change), (8, -8));
        assert_eq!(hit.protection, HitProtection::Armored);
        assert_eq!(hit.guard, GuardResult::None);
        assert!(!c.target.guard.active);
        assert!(c.respond(hit, &actor(Side::Enemy), c.incoming).is_none());
        c.expect_no_stun(hit);
        assert_eq!(c.target.reaction, before);
        assert_eq!(c.target.movement, movement);
    }
}

#[test]
fn lethal_item_hit_replaces_the_protection_result_before_later_contact_processing() {
    let mut c = armored();
    c.target.hp = 8;
    let hit = c.strike().hit;
    assert_eq!((c.target.hp, hit.hp_change), (0, -8));
    assert_eq!(hit.protection, HitProtection::None);
    assert_eq!(c.target.reaction.protection.mode, ProtectionMode::Armor);
}
