use super::cases::Combat;
use super::*;
use crate::{
    HitProtection, ProtectionMode, Side,
    conditions::{ConditionLabel, Conditions, Layers},
    tests::actor,
};
use Condition::{
    AccuracyDown, AccuracyUp, AttackDown, AttackUp, Curse, DefenseDown, DefenseUp, EvasionDown,
    Flare, Guard, MagicAttackDown, MagicAttackUp, MagicDefenseDown, MagicDefenseUp, MagicalBarrier,
    MagicalProtection, Paralysis, PhysicalBarrier, PhysicalProtection, Weak,
};
use DamageKind::{Magic, Slash, Thrust};
use Power::{Fixed, Normal, Percent};
use resonance_content::observe;

fn encounter() -> Combat {
    let mut c = Combat::new(Slash, Normal);
    c.target = actor(Side::Party);
    c.health(2000);
    c.owner.equipment.stats.slash = 400;
    c
}

#[track_caller]
fn apply_stat(conditions: &mut Conditions, condition: Condition, value: i16) {
    assert!(conditions.apply_stat_condition(condition, value, 900, false));
    assert!(conditions.effective().contains(condition));
}

fn condition_hit(power: Power, condition: Condition) -> Combat {
    let mut c = Combat::new(Slash, power);
    c.context.incoming = [0., 0., 1.];
    c.rule.condition = Some(certain_condition(condition));
    c
}

use resonance_content::scenarios;

scenarios! {
    encounter_adjustments_compose_with_conditions_and_magic_resistance(
        c = encounter(); (kind, power, amount) in [
            (Slash, Normal, 125), (Thrust, Normal, 75), (Magic, Normal, 590),
            (Magic, Percent(150), 890), (Slash, Fixed(40), 40), (Magic, Fixed(40), 40),
        ]
    ) {
        {
            c.rule.kind = kind;
            c.rule.power = power;
            c.attacks(400, 100, 400);
            let owner = &mut c.owner;
            owner.equipment.stats.thrust = 300;
            owner.combat_adjustments.attack = -20;
            owner.combat_adjustments.intelligence = 50;
            owner.apply_test_stat(AttackUp, 25, 100);
            let target = &mut c.target;
            target.equipment.stats.defense = 40;
            target.equipment.stats.intelligence = 80;
            target.equipment.stats.level = 10;
            target.combat_adjustments.defense = 50;
            target.combat_adjustments.intelligence = -50;
            target.apply_test_stat(DefenseUp, 25, 100);
            c.rolls.push((Draw::MagicResistance, 9));
        } => [c.strike().hit.amount => amount, c.owner.equipment.stats.slash => 400,
              c.target.equipment.stats.defense => 40];
    }
    floor_modifiers_reduce_accuracy_once_per_flag(
        c = encounter(); (attack, defense, accuracy, amount) in [
            (0, 0, 0, 104), (1, 0, 0, 147), (-1, 0, 0, 60), (0, 1, 0, 95),
            (0, -1, 0, 113), (0, 0, 1, 98), (0, 0, 2, 96), (1, 1, 1, 131),
        ]
    ) {
        {
            c.owner.equipment.stats.accuracy = 40;
            c.target.equipment.stats.defense = 80;
            c.target.equipment.stats.evasion = 40;
            c.owner.combat_adjustments.attack_quarters = attack;
            c.target.combat_adjustments.defense_eighths = defense;
            c.owner.combat_adjustments.accuracy_quarters = accuracy;
        } => [c.strike().hit.amount => amount];
    }
}

#[test]
fn ink_skips_the_resistance_roll_and_combines_with_species_familiarity() {
    let mut owner = actor(Side::Party);
    owner.equipment.stats.accuracy = 100;
    owner.equipment.damage.ailment_resistance = true;
    let ink = HitCondition {
        condition: AccuracyDown,
        chance: 10,
        value: 0,
    };
    let label = owner.contact_ailment(ink, &mut |draw| {
        assert_eq!(draw, Draw::Ailment);
        0
    });
    assert_eq!(label, Some(ConditionLabel::StatusDown));
    let mut target = actor(Side::Enemy);
    let accuracy = |owner: &Actor, target: &Actor| {
        physical_accuracy(owner, target, owner.conditions.effective())
    };
    for (count, expected) in [(3, 80), (4, 81), (12, 82), (16, 84)] {
        target.species_encounters = count;
        assert_eq!(accuracy(&owner, &target), expected);
    }
    owner.conditions.bless_stat(AccuracyUp, 10);
    // Both flags coexist and cancel, leaving the shared +10 magnitude and 4% familiarity.
    assert_eq!(accuracy(&owner, &target), 114);
}

#[test]
fn stat_conditions_change_damage_in_the_expected_direction_without_changing_base_stats() {
    let mut base = Combat::new(Slash, Normal);
    base.health(2000);
    base.attacks(400, 30, 400);
    base.target.equipment.stats.defense = 40;
    base.target.equipment.stats.intelligence = 80;
    base.target.equipment.stats.evasion = 30;
    let stats = |c: &Combat| (c.owner.equipment.stats, c.target.equipment.stats);
    for (kind, condition, magnitude, on_owner, increases) in [
        (Slash, AttackUp, 10, true, true),
        (Slash, AttackDown, -10, true, false),
        (Slash, DefenseUp, 10, false, false),
        (Slash, DefenseDown, -10, false, true),
        (Slash, AccuracyUp, 10, true, true),
        (Slash, EvasionDown, -10, false, true),
        (Magic, MagicAttackUp, 10, true, true),
        (Magic, MagicAttackUp, 20, true, true),
        (Magic, MagicAttackUp, 80, true, true),
        (Magic, MagicAttackDown, -10, true, false),
        (Magic, MagicDefenseUp, 10, false, false),
        (Magic, MagicDefenseDown, -10, false, true),
    ] {
        base.rule.kind = kind;
        let baseline = base.probe().amount;
        let mut c = base.clone();
        let recipient = if on_owner {
            &mut c.owner
        } else {
            &mut c.target
        };
        apply_stat(&mut recipient.conditions, condition, magnitude);
        let amount = c.strike().hit.amount;
        if condition == MagicAttackUp {
            let expected = percentage(baseline.into(), 100 + i64::from(magnitude));
            assert_eq!(i64::from(amount), expected);
        }
        assert_ne!(amount, baseline, "{condition:?}");
        assert_eq!(amount > baseline, increases, "{condition:?}");
        observe!(c.target.hp => 2000 - amount, stats(&c) => stats(&base));
    }
}

#[test]
fn physical_buffs_and_protection_apply_their_damage_modifiers() {
    for (kind, ring, combined) in [(Slash, 283, 199), (Magic, 151, 120)] {
        let mut c = Combat::new(kind, Percent(150));
        c.attacks(202, 15, 101);
        c.health(2000);
        c.rolls.push((Draw::Critical, 0));
        let baseline = c.probe().amount;
        if kind == Magic {
            let mut equipped = c.clone();
            equipped.owner.conditions = Conditions::equipped(MagicAttackUp.into());
            assert_eq!(equipped.strike().hit.amount, baseline * 12 / 10);
        }
        use std::cmp::Ordering::{Equal, Less};
        for (condition, order) in [
            (PhysicalBarrier, Equal),
            (MagicalBarrier, Equal),
            (PhysicalProtection, Less),
            (MagicalProtection, Less),
        ] {
            c.owner.conditions = Conditions::from_base(condition.into());
            assert_eq!(
                c.probe().amount.cmp(&baseline),
                order,
                "{kind:?} {condition:?}"
            );
        }
        c.owner.conditions = Conditions::default();
        c.owner.equipment.damage.physical_arte_boost = true;
        c.rule.arte = false;
        assert_eq!(c.probe().amount, baseline);
        c.rule.arte = true;
        assert_eq!(c.probe().amount > baseline, kind == Slash);
        c.rule.arte = false;
        c.owner.equipment.damage.physical_arte_boost = false;
        c.owner.conditions = Conditions::from_base(Flare.into());
        assert_eq!(c.probe().amount > baseline, kind == Slash);
        c.owner.equipment.damage.physical_damage_boost = true;
        assert_eq!(c.probe().amount, ring);
        let layers = crate::conditions::PROTECTION.union(Flare.into());
        c.owner.conditions = Conditions::from_base(layers);
        c.owner.equipment.damage.physical_arte_boost = true;
        c.target.conditions = Conditions::from_base(Guard.into());
        c.target.equipment.damage.physical_damage_reduction = true;
        c.rule.arte = true;
        assert_eq!(c.strike().hit.amount, combined);
    }
}

scenarios! {
    zero_chance_leaves_conditions_unchanged_but_guard_break_admits_them(
        c = condition_hit(Normal, Weak)
    ) {
        {
            c.random = Some(Random::new(1));
            let mut plain = c.clone();
            plain.rule.condition = None;
            plain.strike();
            let mut zero = c.clone();
            zero.rule.condition.as_mut().unwrap().chance = 0;
        } => [zero.strike().label => None, zero.target.hp => plain.target.hp,
              zero.target.conditions.effective() => ConditionSet::EMPTY];
        {
            c.target.guard.active = true;
            c.target.guard.break_pressure = 0;
            let i = c.strike();
        } => [i.hit.guard => GuardResult::Broken, !c.target.guard.active,
              c.target.conditions.effective() => Weak.into(), i.label => Some(ConditionLabel::StatusDown)];
    }
    curse_persists_after_contact_and_respects_target_immunity(c = condition_hit(Normal, Curse)) {
        { let i = c.strike(); }
            => [i.label => Some(ConditionLabel::Applied), c.target.conditions.effective() => Curse.into(),
                c.target.conditions.remaining(Curse) => None];
        { c.target.advance_condition_ticks(600); } => [c.target.conditions.effective() => Curse.into()];
        { c.target.conditions = Conditions::immune_to(Curse); }
            => [c.strike().label => None, c.target.conditions.effective() => ConditionSet::EMPTY];
    }
    paralysis_applies_after_guard_break_and_refreshes_until_expiry(
        c = condition_hit(Fixed(1), Paralysis)
    ) {
        {
            c.context.incoming = [0.; 3];
            c.health(1000);
            c.target.guard.active = true;
            c.target.guard.break_pressure = 10;
        } => [c.strike().label => None, c.target.conditions.effective().is_empty()];
        {
            c.rule.breaks_guard = true;
            let i = c.strike();
            let remaining = |c: &Combat| c.target.conditions.remaining(Paralysis);
        } => [i.hit.guard => GuardResult::Broken, i.label => Some(ConditionLabel::Applied),
              remaining(c) => Some(600)];
        { c.target.advance_conditions(true); } => [remaining(c) => Some(599)];
        { c.strike(); } => [remaining(c) => Some(600)];
        { c.target.advance_condition_ticks(601); }
            => [remaining(c) => None, !c.target.conditions.effective().contains(Paralysis)];
    }
    hit_conditions_apply_through_armor_but_skip_defeated_targets(
        c = condition_hit(Fixed(1), Weak)
    ) {
        {
            let mut armored = c.clone();
            armored.target.reaction.protection.mode = ProtectionMode::Armor;
            armored.target.reaction.protection.remaining = 10;
            let i = armored.strike();
        } => [i.hit.protection => HitProtection::Armored, armored.target.conditions.effective() => Weak.into(),
              i.label => Some(ConditionLabel::StatusDown)];
        {
            c.target.hp = 1;
            c.target.equipment.max_hp = 100;
            let i = c.strike();
        } => [c.target.hp => 0, c.target.conditions.effective().is_empty(),
              i.label => None, i.hit.protection => HitProtection::None];
    }
}

#[test]
fn ailment_guards_block_their_own_group_and_explicit_immunity_blocks_both() {
    use crate::conditions::Buff;
    let duration = Some(900);
    for (passive, barrier, blocked, allowed) in [
        (
            Buff::PhysicalAilmentGuard,
            Buff::PhysicalBarrier { duration },
            Curse,
            Weak,
        ),
        (
            Buff::MagicalAilmentGuard,
            Buff::MagicalBarrier { duration },
            Weak,
            Curse,
        ),
    ] {
        for (buff, condition, immune, accepted) in [
            (passive, blocked, false, false),
            (passive, allowed, false, true),
            (passive, allowed, true, false),
            (barrier, blocked, false, false),
            (barrier, allowed, false, true),
        ] {
            let mut c = condition_hit(Fixed(100), condition);
            c.health(1000);
            c.rule.kind = Magic;
            c.target.conditions = if immune {
                Conditions::immune_to(condition)
            } else {
                Conditions::new(Layers::default())
            };
            assert!(c.target.grant(buff).is_some());
            let before = c.target.conditions.clone();
            let i = c.strike();
            observe!(i.hit.amount > 0, c.target.hp => 1000 - i.hit.amount);
            assert_eq!(
                i.label.is_some(),
                accepted,
                "{buff:?}/{condition:?}/{immune}"
            );
            if accepted {
                assert!(c.target.conditions.effective().contains(condition));
            } else {
                assert_eq!(c.target.conditions, before);
            }
        }
    }
}

#[test]
fn defense_halving_affects_physical_damage_but_not_magic() {
    let mut base = Combat::new(Slash, Normal);
    base.health(1000);
    base.context.incoming = [0., 0., 1.];
    base.random = Some(Random::new(1));
    base.target.equipment.stats.defense = 101;
    base.target.conditions = Conditions::equipped(Condition::DefenseHalved.into());
    for kind in [Slash, Thrust, Magic] {
        for (condition, modifier) in [(DefenseUp, 30), (DefenseDown, -10)] {
            let mut c = base.clone();
            c.rule.kind = kind;
            apply_stat(&mut c.target.conditions, condition, modifier);
            let mut reference = c.clone();
            let target = &mut reference.target;
            target.conditions.reload_layers(Layers {
                equipment_overlay: ConditionSet::EMPTY,
                ..target.conditions.layers()
            });
            if kind != Magic {
                target.equipment.stats.defense = 50;
            }
            assert_eq!(
                c.strike().hit,
                reference.strike().hit,
                "{kind:?} {condition:?}"
            );
            assert_eq!(c.target.equipment.stats.defense, 101);
        }
    }
}
