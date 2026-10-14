use super::cases::Combat;
use super::*;
use crate::{Control, HitProtection, ProtectionMode, Side, tests::actor};
use DamageKind::{Magic, Slash};
use GuardKind::{Normal, Special};

fn active() -> Combat {
    let mut c = Combat::stunning(100);
    c.health(1000);
    c.target.overlimit = crate::OverLimit::active(1000).unwrap();
    c
}

#[test]
fn overlimit_caps_guard_damage_and_skips_pressure_breaks_and_down_reduction() {
    let mut c = active();
    c.random = None;
    c.target.guard.break_pressure = 10;
    c.target.guard.pressure = 9;
    c.target.reaction.armor.threshold = 3;
    c.rule.guard.pressure = 1;
    c.check(
        [
            ((Slash, Some(Normal), false, false, 75), (25, true)),
            ((Slash, Some(Normal), false, false, 255), (1, true)),
            ((Magic, Some(Normal), false, false, 75), (50, true)),
            ((Magic, Some(Special), false, false, 75), (20, true)),
            ((Slash, Some(Normal), false, true, 75), (25, true)),
            ((Slash, None, true, false, 75), (50, false)),
        ],
        |c, (kind, guard, down, breaks, reduction)| {
            c.guard(guard);
            c.rule.kind = kind;
            c.rule.guard.breaks = breaks;
            c.target.guard.reduction = reduction;
            if down {
                c.target.reaction.protection.mode = ProtectionMode::Down;
            }
        },
        |c, i| {
            assert_eq!(c.target.guard.pressure, 9);
            assert_eq!(i.hit.guard, GuardResult::None);
            assert!(i.hit.suppresses_reaction());
            assert_eq!(c.target.reaction.armor.received, 0);
            (-i.hit.hp_change, c.target.guard.active)
        },
    );
}

#[test]
fn active_contact_suppresses_automatic_guard_stagger_reaction_and_stun() {
    let mut c = active();
    c.target.control = Control::Auto;
    c.target.guard.auto_chance = 100;
    c.target.reaction.stagger.received = 3;
    c.incoming = [0., 0., -1.];
    let hit = c.strike().hit;
    assert_eq!((hit.amount, c.target.hp), (50, 950));
    assert_eq!(hit.guard, GuardResult::None);
    assert_eq!(c.target.reaction.stagger.received, 3);
    assert!(c.respond(hit, &actor(Side::Enemy), c.incoming).is_none());
    c.expect_no_stun(hit);
    assert_eq!(c.target.time_stop, 0);
}

#[test]
fn active_lethal_damage_keeps_lifecycle_for_the_contact_death_owner() {
    let mut c = active();
    c.random = None;
    c.target.hp = 10;
    c.incoming = [0., 0., -1.];
    let hit = c.strike().hit;
    assert_eq!((hit.amount, hit.hp_change, c.target.hp), (50, -10, 0));
    assert_eq!(
        (hit.guard, hit.protection),
        (GuardResult::None, HitProtection::None)
    );
    assert!(c.target.overlimit.is_active());
    assert_eq!(c.target.overlimit.remaining(), 1000);
}

#[test]
fn large_absorption_heals_to_capacity_without_reaction_or_stun() {
    let mut c = active();
    c.rule.power = Power::Fixed(u16::MAX);
    c.target.hp = 500;
    c.target.equipment.affinities[0] = Affinity::Absorb;
    let hit = c.strike().hit;
    assert!(hit.amount > 30_000);
    assert_eq!((hit.hp_change, c.target.hp), (500, 1000));
    assert_eq!(hit.affinity, Affinity::Absorb);
    assert!(c.target.overlimit.is_active());
    assert!(hit.suppresses_reaction());
    let before = c.target.reaction.clone();
    assert!(c.respond(hit, &actor(Side::Party), c.incoming).is_none());
    assert_eq!(c.target.reaction, before);
    c.expect_no_stun(hit);
}
