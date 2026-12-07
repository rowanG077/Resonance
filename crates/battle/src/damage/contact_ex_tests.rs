use super::cases::Combat;
use super::*;
use crate::{
    Activity, ChargeLevel, Control, HitProtection, ProtectionMode, Side,
    conditions::{ConditionLabel, Conditions},
    tests::actor,
};
use DamageKind::{Magic, Slash};
use Draw::{Avoidance, Critical, CriticalChance, Variance};
use Power::{Fixed, Normal};
use resonance_content::observe;

fn physical(power: Power) -> Combat {
    let mut c = Combat::new(Slash, power);
    c.health(1000);
    c.target.control = Control::Manual;
    c.target.guard.break_pressure = 10;
    c
}

#[test]
fn variable_uses_hp_quarters_before_proficiency() {
    let mut owner = actor(Side::Party);
    owner.equipment.damage.variable_attack = true;
    owner.equipment.max_hp = 2000;
    owner.equipment.stats.slash = 200;
    for (hp, expected) in [
        (2000, 200),
        (1500, 200),
        (1499, 216),
        (1000, 216),
        (999, 232),
        (500, 232),
        (499, 248),
        (1, 248),
    ] {
        owner.hp = hp;
        owner.proficiency = 0;
        assert_eq!(physical_attack(&owner, DamageKind::Slash), expected);
        owner.proficiency = 10;
        assert_eq!(
            physical_attack(&owner, DamageKind::Slash),
            expected * 110 / 100
        );
    }
}

#[test]
fn counter_guarantees_physical_criticals_against_attacking_opponents() {
    let mut c = physical(Normal);
    c.owner.equipment.stats.slash = 200;
    c.owner.equipment.damage.physical_counter = true;
    let baseline = c.probe();
    assert!(!baseline.critical);
    c.context.activity = Activity::Action;
    c.target.guard.pressure = 9;
    c.rule.guard_pressure = 1;
    let counter = baseline.amount * 3 / 2;
    for (kind, power, breaks) in [
        (Slash, Normal, false),
        (Slash, Normal, true),
        (Slash, Fixed(19), false),
        (Magic, Fixed(19), false),
    ] {
        let mut case = c.clone();
        case.target.guard.active = breaks;
        case.rule.kind = kind;
        case.rule.power = power;
        let i = case.strike();
        if power == Normal {
            assert_eq!(i.draws, [Variance, CriticalChance, Critical]);
            assert_eq!(i.hit.guard == GuardResult::Broken, breaks);
            assert_eq!((i.hit.critical, i.hit.amount), (!breaks, counter));
        } else {
            observe!(i.draws.is_empty(), (i.hit.critical, i.hit.amount) => (false, 19));
        }
    }
}

#[test]
fn late_physical_bonuses_compound_without_consuming_charge() {
    let mut c = physical(Normal);
    c.owner.equipment.stats.slash = 200;
    c.owner.equipment.stats.accuracy = 25;
    c.owner.equipment.contact.technique_balance = 100;
    c.owner.control_ex_state.charge = ChargeLevel::Strong;
    c.owner.equipment.damage.elemental_physical_boost = true;
    c.owner.equipment.damage.weapon_species = Some(crate::Species::Human);
    c.target.species = crate::Species::Human;
    c.rule.element = HitElement::Element(Element::Fire);
    // Each stage truncates: 100 -> 105 -> 147 -> 161 -> 181.
    let bonus = |c: &Combat, i: cases::Impact| {
        observe!(c.owner.control_ex_state.charge => ChargeLevel::Strong, !i.hit.critical);
        (i.hit.amount, i.hit.boosted)
    };
    for (reduced, amount) in [(false, 181), (true, 163)] {
        let mut case = c.clone();
        case.target.equipment.damage.damage_reduction = reduced;
        let i = case.strike();
        assert_eq!(bonus(&case, i), (amount, true), "{reduced}");
    }
    c.owner.side = Side::Enemy;
    assert_eq!(c.probe().amount, 173);
    // Fixed physical hits skip early defenses, while the shared reduction still applies.
    c.target.conditions = Conditions::from_base(Condition::Guard.into());
    c.target.equipment.damage.physical_damage_reduction = true;
    for (kind, power, reduced, amount, boosted) in [
        (Slash, 40, false, 68, true),
        (Slash, 40, true, 62, true),
        (Magic, 40, false, 40, false),
        (Magic, 40, true, 36, false),
        (Magic, 9, true, 9, false),
    ] {
        let mut case = c.clone();
        case.rule.kind = kind;
        case.rule.power = Fixed(power);
        case.target.equipment.damage.damage_reduction = reduced;
        let i = case.strike();
        assert_eq!(
            bonus(&case, i),
            (amount, boosted),
            "{kind:?} {power} {reduced}"
        );
    }
}

resonance_content::scenarios! {
    nullification_reports_avoided_hits_and_keeps_failed_hits(
        c = physical(Fixed(8)); (roll, avoided, change, label) in [
            (4, true, 0, Some(ConditionLabel::ExSkillEffect)), (5, false, -8, None),
        ]
    ) {
        {
            c.target.equipment.damage.nullify_damage = true;
            c.rolls.push((Avoidance, roll));
            let i = c.strike();
        } => [(i.hit.protection == HitProtection::Avoided) => avoided,
              i.hit.hp_change => change, i.label => label];
    }
    nullification_preserves_defenses_and_blocks_ailments(c = physical(Fixed(64))) {
        {
            c.target.equipment.damage.nullify_damage = true;
            c.target.reaction.armor.threshold = 10;
            c.target.reaction.protection.mode = ProtectionMode::Down;
            c.target.reaction.stagger.window = 1;
            c.target.guard.active = true;
            c.rule.armor_damage = 3;
            c.rule.condition = Some(certain_condition(Condition::Curse));
            c.rolls.push((Avoidance, 0));
            let i = c.strike();
            let hit = i.hit;
        } => [
            hit.amount => 0, hit.hp_change => 0, c.target.reaction.armor.received => 0,
            hit.protection => HitProtection::Avoided, hit.suppresses_reaction(),
            c.target.guard.active, hit.guard => GuardResult::None, !hit.is_unblocked_damage(),
            c.target.conditions.effective().is_empty(), i.label => Some(ConditionLabel::ExSkillEffect),
        ];
    }
    suppression_checks_damage_after_guard_and_all_divide_before_stagger(
        c = physical(Fixed(0)); (breaks, divide, below, threshold) in [
            (true, false, 9, 10), (true, true, 19, 20),
            // The unscaled guarded sample deliberately falls well below the threshold.
            (false, false, 20, 50), (false, true, 99, 100),
        ]
    ) {
        {
            c.target.equipment.damage.suppress_small_hits = true;
            c.target.guard.active = true;
            c.target.guard.reduction = 80;
            c.rule.guard_pressure = 1;
            c.rule.stagger = 3;
            c.rule.breaks_guard = breaks;
            c.context.scale.divide = divide;
            let sample = |power| {
                let mut case = c.clone();
                case.rule.power = Fixed(power);
                let i = case.strike();
                assert_eq!(case.target.guard.active, !breaks);
                assert_eq!(case.target.guard.pressure, 1);
                assert_eq!(i.label, None);
                (i.hit, case.target.reaction.stagger.received)
            };
            let (hit, stagger) = sample(below);
        } => [
            hit.protection => HitProtection::Avoided, hit.hp_change => 0,
            hit.guard => if breaks { GuardResult::None } else { GuardResult::FIRST_BLOCK },
            !hit.is_unblocked_damage(), stagger => 0,
        ];
        { let (hit, stagger) = sample(threshold); } => [
            hit.protection != HitProtection::Avoided, hit.hp_change => -10,
            hit.guard => if breaks { GuardResult::Broken } else { GuardResult::FIRST_BLOCK },
            hit.is_unblocked_damage() => breaks, stagger => if breaks { 3 } else { 0 },
        ];
    }
}
