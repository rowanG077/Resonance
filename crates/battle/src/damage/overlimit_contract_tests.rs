use super::cases::Combat;
use super::*;
use crate::{Control, HitProtection, ProtectionMode, Side};
use DamageKind::{Magic, Slash};
use GuardKind::{Normal, Special};

fn active() -> Combat {
    let mut c = Combat::stunning(100);
    c.health(1000);
    c.target.overlimit = crate::OverLimit::active(1000).unwrap();
    c
}

resonance_content::scenarios! {
    overlimit_caps_guard_damage_and_skips_pressure_breaks_and_down_reduction(
        c = active(); (kind, guard, down, breaks, reduction, amount) in [
            (Slash, Some(Normal), false, false, 75, 25),
            (Slash, Some(Normal), false, false, 255, 1),
            (Magic, Some(Normal), false, false, 75, 50),
            (Magic, Some(Special), false, false, 75, 20),
            (Slash, Some(Normal), false, true, 75, 25),
            (Slash, None, true, false, 75, 50),
        ]
    ) {
        {
            c.random = None;
            c.target.guard.break_pressure = 10;
            c.target.guard.pressure = 9;
            c.target.reaction.armor.threshold = 3;
            c.rule.guard_pressure = 1;
            c.guard(guard);
            c.rule.kind = kind;
            c.rule.breaks_guard = breaks;
            c.target.guard.reduction = reduction;
            if down {
                c.target.reaction.protection.mode = ProtectionMode::Down;
            }
            let hit = c.strike().hit;
        } => [
            c.target.guard.pressure => 9, hit.guard => GuardResult::None, hit.suppresses_reaction(),
            c.target.reaction.armor.received => 0, hit.hp_change => -amount,
            c.target.guard.active => guard.is_some(),
        ];
    }
    active_contact_suppresses_automatic_guard_stagger_reaction_and_stun(c = active()) {
        {
            c.target.control = Control::Auto;
            c.target.guard.auto_chance = 100;
            c.target.reaction.stagger.received = 3;
            c.context.incoming = [0., 0., -1.];
            let hit = c.strike().hit;
        } => [hit.amount => 50, c.target.hp => 950, hit.guard => GuardResult::None,
              c.target.reaction.stagger.received => 3];
        { c.expect_no_response(hit, Side::Enemy); } => [c.target.time_stop => 0];
    }
    active_lethal_damage_keeps_lifecycle_for_the_contact_death_owner(c = active()) {
        {
            c.random = None;
            c.target.hp = 10;
            c.context.incoming = [0., 0., -1.];
            let hit = c.strike().hit;
        } => [
            hit.amount => 50, hit.hp_change => -10, c.target.hp => 0,
            hit.guard => GuardResult::None, hit.protection => HitProtection::None,
            c.target.overlimit.is_active(), c.target.overlimit.remaining() => 1000,
        ];
    }
    large_absorption_heals_to_capacity_without_reaction_or_stun(c = active()) {
        {
            c.rule.power = Power::Fixed(u16::MAX);
            c.target.hp = 500;
            c.target.equipment.affinities[0] = Affinity::Absorb;
            let hit = c.strike().hit;
        } => [hit.amount > 30_000, hit.hp_change => 500, c.target.hp => 1000,
              hit.affinity => Affinity::Absorb, c.target.overlimit.is_active(), hit.suppresses_reaction()];
        {
            let before = c.target.reaction.clone();
            c.expect_no_response(hit, Side::Party);
        } => [c.target.reaction => before];
    }
}
