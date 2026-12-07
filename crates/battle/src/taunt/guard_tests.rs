use super::*;
use crate::{
    ActorAvailability, Control, DamageKind, GuardResult, HitProtection, HitRule, Power, Protection,
    ProtectionMode, RecoilRule,
};
use crate::{
    tests::scenario::Step::{Pause, Tick, Wait},
    tests::scenario::commands,
};

fn guarded() -> Battle {
    let mut prepared = prepared(0, true);
    prepared.actors[0].equipment.taunt_guard = true;
    prepared.finish().unwrap()
}

fn hit_rule(kind: DamageKind) -> HitRule {
    HitRule {
        kind,
        overlimit_pause: true,
        power: Power::Fixed(8),
        hitstun: 60,
        stagger: 200,
        stun_chance: 255,
        recoil: RecoilRule {
            impulse: [8., 0.],
            ..Default::default()
        },

        ..crate::tests::hit()
    }
}

const REMAINING: u32 = TAUNT_DURATION_TICKS - 1;

fn armor(remaining: u32) -> Protection {
    Protection {
        remaining,
        mode: ProtectionMode::Armor,
    }
}

commands! {
    taunt_and_armor_pause_together_and_complete_during_hit_stop(b[PLAYER] = guarded()) {
        taunt(true), Pause [p] => [
            b.activity(PLAYER) => Taunting, p.reaction.protection.remaining => REMAINING,
        ];
        { b.actors[PLAYER].hit_stop = (TAUNT_DURATION_TICKS + 1) as u8; }
        Wait(REMAINING - 1) [p] => [
            b.activity(PLAYER) => Taunting, p.reaction.protection.mode => ProtectionMode::Armor,
            b.unison_gauge() => 0,
        ];
        Tick [p] => [
            b.activity(PLAYER) => Idle, p.reaction.protection => Protection::default(),
            b.unison_gauge() => TAUNT_GAUGE_GAIN,
        ];
    }

    taunt_guard_contacts_keep_full_damage_without_recoil_stagger_stun_or_interruption(
        b[PLAYER] = guarded(); kind in [DamageKind::Slash, DamageKind::Magic]
    ) {
        {
            b.actors[PLAYER].control = Control::Manual;
            b.actors[1].tp = 0;
            b.step(taunt(true))?;
            let hit = contact(b, hit_rule(kind));
        } => [
            (hit.amount, hit.hp_change) => (8, -8), hit.protection => HitProtection::Armored,
            hit.guard => GuardResult::None, b.activity(PLAYER) => Taunting,
            b.ledger.party_was_hit, b.actors[1].tp => 1, b.unison_gauge() => 0,
        ];
        Wait(REMAINING) => [b.activity(PLAYER) => Idle, b.unison_gauge() => 48];
    }

    taunt_guard_does_not_prevent_lethal_contact_or_clear_a_longer_timer_on_completion(
        b[PLAYER] = guarded()
    ) {
        {
            b.actors[PLAYER].control = Control::Manual;
            b.actors[PLAYER].hp = 1;
            b.step(taunt(true))?;
            let mut rule = hit_rule(DamageKind::Slash);
            rule.stun_chance = 0;
            rule.stagger = 0;
            let hit = contact(b, rule);
        } [p] => [
            hit.hp_change => -1, hit.protection => HitProtection::None, !hit.suppresses_reaction(),
            b.activity(PLAYER) => Defeated, p.availability => ActorAvailability::Dead,
            p.reaction.protection => Protection::default(), b.unison_gauge() => 0,
        ];
        {
            *b = guarded();
            b.actors[PLAYER].reaction.protection = armor(TAUNT_DURATION_TICKS + 30);
        } taunt(true), Wait(REMAINING) [p] => [
            b.activity(PLAYER) => Idle, b.unison_gauge() => 48, p.reaction.protection => armor(30),
        ];
    }

    taunt_guard_is_not_granted_without_actual_taunt_admission(
        b[PLAYER] = guarded();
        (enabled, gauge, availability) in [
            (false, 0, ActorAvailability::Active), (true, 3200, ActorAvailability::Active),
            (true, 0, ActorAvailability::Dead), (true, 0, ActorAvailability::Petrified),
            (true, 0, ActorAvailability::Absent),
        ]
    ) {
        {
            b.actors[PLAYER].equipment.taunt_enabled = enabled;
            b.unison_gauge = gauge;
            b.actors[PLAYER].availability = availability;
            b.actors[PLAYER].hp = if availability == ActorAvailability::Dead { 0 } else { 50 };
        }
        taunt(true) [p] => [b.activity(PLAYER) != Taunting, p.reaction.protection => Protection::default()];
    }
}
