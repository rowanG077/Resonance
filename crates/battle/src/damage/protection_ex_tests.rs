//! Defensive skill interactions.
use super::cases::Combat;
use super::*;
use crate::{
    Activity, ChargeLevel, Control, HitProtection, Locomotion, ProtectionMode, Side,
    conditions::ConditionLabel, tests::actor,
};
use DamageKind::{Magic, Slash};
use Draw::{ElementalReduction, Stability};
use GuardKind::{Normal, Special};
use HitElement::{Inherited, Neutral};
use Locomotion::{Idle, Run};
use resonance_content::observe;

const FIRE: HitElement = HitElement::Element(Element::Fire);
const FIRE_SLOT: usize = Element::Fire as usize + 1;

fn defense(kind: DamageKind, element: HitElement) -> Combat {
    let mut c = Combat::defending(kind, Power::Fixed(201));
    c.rule.element = element;
    c.rule.hitstun = 60;
    c.rule.armor_damage = 2;
    c.rule.stagger = 7;
    c.health(1000);
    c.target.guard.break_pressure = 10;
    c.context.incoming = [0., 0., -1.];
    c
}

fn defender() -> Actor {
    defense(Slash, Neutral).target
}

use resonance_content::scenarios;

scenarios! {
    stability_checks_contact_kind_element_guard_and_probability(
        c = defense(kind, element); (kind, element, guard, roll, stable) in [
            (Slash, Neutral, None, 9, true),
            (Slash, Neutral, None, 10, false),
            (Magic, Neutral, None, 0, false),
            (Magic, FIRE, None, 9, true),
            (Slash, Neutral, Some(Normal), 0, false),
            (Magic, FIRE, Some(Normal), 9, true),
            (Magic, FIRE, Some(Special), 9, false),
        ]
    ) {
        {
            c.target.equipment.damage.physical_stability = true;
            c.target.equipment.damage.elemental_stability = true;
            c.guard(guard);
            c.rolls.push((Stability, roll));
            let i = c.strike();
        } => [i.label.is_some() => stable, i.hit.suppresses_reaction() => stable];
    }
    inherited_stability_prevents_stagger_but_consumes_armor(c = defense(Magic, Inherited)) {
        {
            c.context.incoming = [0.; 3];
            c.owner.equipment.base_element = Some(Element::Fire);
            c.target.equipment.damage.elemental_stability = true;
            c.target.reaction.armor.threshold = 3;
            c.rolls.push((Stability, 0));
        } => [c.strike().hit.protection => HitProtection::Armored,
              c.target.reaction.armor.received => 2, c.target.reaction.stagger.received => 0];
    }
}

#[test]
fn elemental_reduction_and_stability_have_independent_probability_boundaries() {
    let mut c = defense(Magic, FIRE);
    c.target.equipment.affinities[FIRE_SLOT] = Affinity::Weak;
    let full = c.probe().amount;
    c.target.equipment.damage.elemental_damage_reduction = true;
    c.target.equipment.damage.elemental_stability = true;
    for (reduction, stability, amount, stable, label) in [
        (4, 10, full / 2, false, true),
        (5, 9, full, true, true),
        (4, 9, full / 2, true, true),
        (5, 10, full, false, false),
    ] {
        let mut probe = c.clone();
        probe.rolls = vec![(ElementalReduction, reduction), (Stability, stability)];
        let i = probe.strike();
        resonance_content::observe!(format_args!("reduction {reduction} stability {stability}");
            i.hit.amount => amount; i.hit.suppresses_reaction() => stable; i.label.is_some() => label;
        );
    }
    for affinity in [Affinity::Absorb, Affinity::Immune] {
        let mut c = defense(Magic, FIRE);
        c.target.hp = 500;
        c.target.equipment.affinities[FIRE_SLOT] = affinity;
        let baseline = c.probe();
        c.target.equipment.damage.elemental_damage_reduction = true;
        c.rolls.push((ElementalReduction, 0));
        assert_eq!(c.strike().hit.hp_change, baseline.hp_change);
    }
}

#[test]
fn casting_and_dash_stability_follow_gameplay_state_independently_of_portraits() {
    let mut c = defense(Slash, Neutral);
    c.target.equipment.damage.run_magic_stability = true;
    c.target.movement.locomotion = Run;
    assert!(!c.strike().hit.suppresses_reaction());
    let mut target = defender();
    target.equipment.damage.casting_stability = true;
    target.equipment.damage.run_magic_stability = true;
    for (activity, motion, expected) in [
        (Activity::Casting { held: false }, Idle, true),
        (Activity::Casting { held: true }, Idle, false),
        (Activity::Recovering, Idle, false),
        (Activity::Idle, Run, true),
        (Activity::Idle, Idle, false),
    ] {
        target.movement.locomotion = motion;
        c.context.activity = activity;
        let stable = c
            .context
            .stability(&target, Magic, &mut neutral_roll, &mut None);
        assert_eq!(stable, expected, "{activity:?} {motion:?}");
    }
}

#[test]
fn stored_spell_and_charge_protection_require_live_state_and_contact_element() {
    use ChargeLevel::{Normal, Strong};
    for charged in [false, true] {
        let mut stored = defense(Slash, Neutral);
        stored.target.equipment.damage.stored_spell_stability = true;
        stored.target.stored_spell = charged.then_some(crate::ActionKey(102));
        let mut neutral = defense(Magic, Neutral);
        neutral.target.equipment.damage.charged_neutral_stability = true;
        if charged {
            neutral.target.control_ex_state.charge = Strong;
        }
        for element in [Neutral, FIRE] {
            stored.rule.element = element;
            neutral.rule.element = element;
            observe!(
                stored.probe().suppresses_reaction() => charged && element != Neutral,
                neutral.probe().suppresses_reaction() => charged && element == Neutral,
            );
        }
    }
    let mut c = defense(Slash, FIRE);
    c.target.equipment.damage.charged_run_stability = true;
    for (charge, motion, expected) in [
        (ChargeLevel::None, Run, false),
        (Normal, Idle, false),
        (Normal, Run, true),
        (Strong, Run, true),
    ] {
        c.target.control_ex_state.charge = charge;
        c.target.movement.locomotion = motion;
        assert_eq!(
            c.probe().suppresses_reaction(),
            expected,
            "{charge:?} {motion:?}"
        );
    }
}

scenarios! {
    stability_keeps_down_shift_ailment_admission_and_lethal_normalization(
        c = defense(Slash, Neutral)
    ) {
        {
            c.target.equipment.damage.stability = true;
            let mut down = c.clone();
            down.target.reaction.protection.mode = ProtectionMode::Down;
            down.target.reaction.stagger.window = 5;
            down.rule.condition = Some(certain_condition(Condition::Weak));
            let i = down.strike();
        } => [
            i.hit.amount => 25, i.hit.protection => HitProtection::Reduced,
            down.target.conditions.base() => Condition::Weak.into(),
            i.label => Some(ConditionLabel::StatusDown),
        ];
        {
            c.target.hp = 1;
            let hit = c.strike().hit;
        } => [c.target.hp => 0, hit.protection => HitProtection::None,
              !hit.suppresses_reaction(), hit.is_unblocked_damage()];
    }
}

#[test]
fn forced_reaction_preserves_mitigation_rng_and_earlier_condition_decisions() {
    use crate::reaction::ContactReaction::Hurt;
    let mut base = defense(Slash, Neutral);
    base.target.hp = 500;
    base.rule.guard_pressure = 2;
    base.rule.condition = Some(certain_condition(Condition::Weak));
    base.fallback = |_| 0;
    use super::cases::ContactCase::*;
    for (defense, allowed) in [
        (Guard(Normal), true),
        (HitArmor, true),
        (Protected(ProtectionMode::Recovery), true),
        (Nullified, true),
        (Suppressed, true),
        (Active(90), false),
        (Guard(Special), false),
        (Immune, false),
        (Absorb, false),
    ] {
        let mut case = base.clone();
        defense.apply(&mut case.target, &mut case.rule);
        if matches!(defense, Guard(_)) {
            case.target.guard.pressure = 3;
        }
        let [ordinary, forced] = [false, true].map(|force| {
            let mut c = case.clone();
            c.rule.force_reaction = force;
            let i = c.strike();
            let hit = i.hit;
            assert_eq!(hit.reaction_forced, force && allowed, "{defense:?}");
            if hit.reaction_forced {
                observe!(hit.guard => GuardResult::None, !hit.suppresses_reaction());
                let response = c.respond(hit, &actor(Side::Enemy), [1., 0., 0.]);
                assert!(matches!(response, Some(Hurt { .. })));
                if matches!(defense, Protected(_) | Nullified) {
                    assert_eq!((hit.amount, hit.hp_change), (201, 0));
                }
            }
            let t = c.target;
            (
                t.hp,
                t.guard.pressure,
                t.reaction.armor.received,
                t.reaction.stagger.received,
                t.conditions.base(),
                i.draws,
            )
        });
        assert_eq!(ordinary, forced, "{defense:?}");
    }
}

scenarios! {
    low_health_special_guard_avoids_damage_without_building_gauges(
        c = defense(Slash, Neutral);
        (hp, amount, avoided) in [(100, 0, true), (101, 0, true), (109, 0, true), (110, 40, false)]
    ) {
        {
            c.target.equipment.damage.low_hp_special_guard = true;
            c.guard(Some(Special));
            c.target.hp = hp;
            let i = c.strike();
            let hit = i.hit;
        } => [
            hit.amount => amount, hit.hp_change => -amount, c.target.guard.active,
            hit.guard => GuardResult::SPECIAL_BLOCK, !hit.is_unblocked_damage(),
            i.label => None, (hit.protection == HitProtection::Avoided) => avoided,
        ];
    }
    special_guard_survival_requires_an_active_stance(
        c = defense(Magic, Neutral);
        (kind, active, hp) in [(Normal, true, 0), (Special, true, 1), (Special, false, 0)]
    ) {
        {
            c.target.hp = 1;
            c.target.equipment.damage.special_guard_survival = true;
            c.target.guard.kind = kind;
            c.target.guard.active = active;
            let hit = c.strike().hit;
        } => [c.target.hp => hp, hp != 1 || hit.guard == GuardResult::SPECIAL_BLOCK,
              hp != 1 || !hit.is_unblocked_damage()];
    }
    guard_modifiers_compose_with_bounded_reduction_and_overlimit(
        c = defense(Slash, Neutral);
        (kind, reduction, amount) in [(Normal, 75, 70), (Normal, 40, 100), (Special, 75, 30)]
    ) {
        {
            c.context.incoming = [0.; 3];
            c.owner.equipment.damage.guard_damage_boost = true;
            c.target.overlimit = crate::OverLimit::active(1000)?;
            c.guard(Some(kind));
            c.target.guard.reduction = reduction;
            c.target.equipment.damage.special_guard_reduction = true;
            c.target.control_ex_state.guard_ready = true;
        } => [c.strike().hit.amount => amount];
    }
}

#[test]
fn rear_guard_blocks_direction_and_direct_g_breaker_blocks_charge() {
    let mut owner = actor(Side::Enemy);
    for (rear, charge, charge_guard, pressure, unbreakable, forced, blocked) in [
        (false, false, false, 0, false, false, false),
        (true, false, false, 0, false, false, true),
        (true, false, false, 10, false, false, false),
        (true, true, false, 0, false, false, false),
        (true, true, true, 0, false, false, true),
        (true, false, true, 0, false, false, true),
        (false, true, false, 10, true, false, true),
        (true, true, true, 0, true, true, false),
    ] {
        let mut target = defender();
        target.guard.active = true;
        target.guard.reduction = 75;
        target.equipment.damage.rear_guard = rear;
        target.equipment.damage.charge_guard_break = charge_guard;
        owner.control_ex_state.charge = if charge {
            ChargeLevel::Normal
        } else {
            ChargeLevel::None
        };
        let rule = HitRule {
            kind: Slash,
            guard_pressure: pressure,
            unbreakable_guard: unbreakable,
            breaks_guard: forced,
            ..Default::default()
        };
        let mut amount = 201;
        let result = guard::resolve_from(
            &owner,
            &mut target,
            rule,
            Affinity::Normal,
            [0., 0., 1.],
            &mut amount,
        );
        assert_eq!(matches!(result, GuardResult::Blocked { .. }), blocked);
        assert_eq!(amount, if blocked { 50 } else { 201 });
    }
}

#[test]
fn aerial_guard_requires_airborne_guard_intent_and_uses_random_policy_for_auto() {
    use crate::action_selection::{GroundMotion, InputIntent};
    for (height, guarding, attack, jump, face_target, expected) in [
        (0.1, true, false, false, false, false),
        (0.10001, true, false, false, false, true),
        (10., true, true, false, false, false),
        (10., true, false, true, false, false),
        (10., false, false, false, false, false),
        (10., true, false, false, true, true),
    ] {
        let mut target = defender();
        target.equipment.control_ex.aerial_guard = true;
        target.position[1] = height;
        target.input = InputIntent {
            motion: if guarding {
                GroundMotion::Guard
            } else {
                GroundMotion::Idle
            },
            action: attack.then_some(crate::action_selection::ActionCandidate {
                action: crate::ActionKey(0),
                range: [0., 100.],
            }),
            jump,
            face_target,
        };
        assert_eq!(
            guard::attempt(&mut target, Activity::Jumping, || 0),
            expected
        );
    }
    for control in [Control::SemiAuto, Control::Auto] {
        for enabled in [false, true] {
            let mut target = defender();
            target.control = control;
            target.equipment.control_ex.aerial_guard = enabled;
            target.guard.auto_chance = 58;
            assert_eq!(
                guard::attempt(&mut target, Activity::Jumping, || 0),
                enabled
            );
        }
    }
}
