//! Damage, guard resolution, and HP application.
//! Equipment and EX parameters are prepared separately from live conditions.
#[cfg(test)]
use crate::Random;
use crate::conditions::{Condition, ConditionSet};
use crate::{Actor, GuardKind, GuardResult, GuardRule, guard};
pub use resonance_content::menu_data::Element;

pub use resonance_content::battle_action::{HitCondition, HitElement, Power};

pub(crate) const MIN_ATTACK_POWER: u16 = 10;
pub(crate) const CHAIN_POWER_REDUCTION: u16 = 15;

#[derive(Clone, Copy, Default)]
pub(crate) struct BattleDamageScale {
    pub divide: bool,
    pub multiply: bool,
}
impl From<bool> for BattleDamageScale {
    fn from(divide: bool) -> Self {
        Self {
            divide,
            multiply: false,
        }
    }
}
impl BattleDamageScale {
    fn apply(self, amount: i64) -> i64 {
        match (self.divide, self.multiply) {
            (true, false) => amount / 2,
            (false, true) => amount * 2,
            _ => amount,
        }
    }
}

/// Independent decisions made while resolving a hit. Ineligible decisions do not draw.
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(crate) enum Draw {
    Variance,
    MagicResistance,
    CriticalChance,
    Critical,
    AutoGuard,
    ElementalReduction,
    Stability,
    Avoidance,
    Ailment,
    AilmentResistance,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AttackElements {
    pub action: Option<Element>,
    pub enchantment: Option<Element>,
}

impl Actor {
    /// Physical accuracy against this target before Accuracy Up and Down.
    pub fn familiarity_percent(&self) -> u8 {
        match self.species_encounters {
            0..=3 => 100,
            4..=11 => 101,
            12..=15 => 102,
            _ => 104,
        }
    }

    pub(crate) fn affinity(&self, element: Option<Element>) -> Affinity {
        self.equipment.affinities[element.map_or(0, |element| element as usize + 1)]
    }

    /// Weapon ribbons use the same live element as an inherited hit.
    pub fn inherited_element(&self) -> Option<Element> {
        self.elements
            .action
            .or(self.elements.enchantment)
            .or(self.equipment.base_element)
    }
}

pub(crate) fn resolve_element(element: HitElement, actor: &Actor) -> Option<Element> {
    match element {
        HitElement::Inherited => actor.inherited_element(),
        HitElement::Neutral => None,
        HitElement::Element(element) => Some(element),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CombatStats {
    pub slash: i32,
    pub thrust: i32,
    pub defense: i32,
    pub intelligence: i32,
    pub accuracy: i32,
    pub evasion: i32,
    pub level: u8,
}

/// Encounter percentages applied after live stat conditions, independently of equipment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CombatAdjustments {
    pub attack: i8,
    pub defense: i8,
    pub intelligence: i8,
    /// Floor bonuses, expressed as signed fractions of the conditioned stat.
    pub attack_quarters: i8,
    pub defense_eighths: i8,
    /// Each active accuracy floor modifier subtracts a quarter of the current stat.
    pub accuracy_quarters: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DamageTraits {
    /// Normal guard also blocks attacks from behind.
    pub rear_guard: bool,
    /// Directly equipped G. Breaker prevents P. Charge from breaking this actor's guard.
    pub charge_guard_break: bool,
    /// Deal 15 percentage points more damage through normal physical guard.
    pub guard_damage_boost: bool,
    /// Special Guard takes 15% damage instead of 20%.
    pub special_guard_reduction: bool,
    /// Special Guard avoids damage when the whole HP percentage is at most 10.
    pub low_hp_special_guard: bool,
    /// Retain one HP while actively using Special Guard.
    pub special_guard_survival: bool,
    /// Physical and elemental stability share one 10% chance.
    pub physical_stability: bool,
    pub elemental_stability: bool,
    /// Prevent hit reactions while chanting.
    pub casting_stability: bool,
    /// Prevent elemental hit reactions while holding a stored spell.
    pub stored_spell_stability: bool,
    /// A 5% chance to halve elemental damage.
    pub elemental_damage_reduction: bool,
    /// Prevent magic hit reactions while running.
    pub run_magic_stability: bool,
    /// Charged stability requires a live physical charge.
    pub charged_neutral_stability: bool,
    pub charged_run_stability: bool,
    /// Prevent ordinary hit reactions.
    pub stability: bool,
    pub alone: bool,
    /// Only the equipped weapon's primary effect selects a species bonus.
    pub weapon_species: Option<crate::Species>,
    /// Combined equipment critical chance bonus, bounded to 100%.
    pub critical_chance_bonus: u16,
    /// Increase physical arte damage.
    pub physical_arte_boost: bool,
    /// Attack Ring increases physical damage.
    pub physical_damage_boost: bool,
    /// Defense Ring reduces physical damage.
    pub physical_damage_reduction: bool,
    /// Magic Ring increases magical damage.
    pub magic_damage_boost: bool,
    /// Reduce incoming damage by 10%.
    pub damage_reduction: bool,
    /// Grant a separate saving throw against physical ailments.
    pub ailment_resistance: bool,
    /// Counter guarantees a physical critical against an attacking opponent.
    pub physical_counter: bool,
    /// E. Plus increases elemental physical damage.
    pub elemental_physical_boost: bool,
    /// Variable increases physical attack as HP falls.
    pub variable_attack: bool,
    /// Suppress hits below 1% of maximum HP after mitigation and battle scaling.
    pub suppress_small_hits: bool,
    /// A 5% chance to avoid damage.
    pub nullify_damage: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Affinity {
    #[default]
    Normal,
    Weak,
    Resistant,
    Absorb,
    Immune,
}

pub use resonance_content::battle_projectile::DamageKind;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitRule {
    pub kind: DamageKind,
    /// Additional artwork emitted at the accepted contact point.
    pub effect: Option<crate::EffectAppearance>,
    /// Permit the contact artwork when the accepted hit is guarded.
    pub effect_on_guard: bool,
    pub sound: Option<crate::Sound>,
    /// Arte contacts do not restore the attacker's TP. The physical damage
    /// branch also uses this classification for the prepared EX bonus.
    pub arte: bool,
    /// Permit attacker pause against the active target, independently of arte cost
    /// classification.
    pub overlimit_pause: bool,
    pub power: Power,
    /// Inherited elements are resolved from the live owner at each contact.
    pub element: HitElement,
    pub prevents_defeat: bool,
    /// Award grade only after this contact confirms an enemy defeat.
    pub finisher_grade: bool,
    /// Restore nominal damage to the attacker on an unguarded, unsuppressed hit.
    pub hp_drain: bool,
    pub guard: GuardRule,
    pub reaction: crate::ReactionRule,
    pub condition: Option<HitCondition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitResult {
    /// Computed damage or absorption amount before the target HP limit.
    pub amount: i32,
    /// Actual HP change: negative for damage, positive for healing.
    pub hp_change: i32,
    pub critical: bool,
    /// Bonus-hit marker, also used by damage-number presentation.
    pub boosted: bool,
    pub affinity: Affinity,
    pub guard: GuardResult,
    pub protection: crate::HitProtection,
    pub reaction_suppressed: bool,
    /// A forced reaction may retain nominal damage while protection prevents HP loss.
    pub reaction_forced: bool,
}

impl HitResult {
    pub fn is_damage(self) -> bool {
        (self.hp_change < 0 || self.reaction_forced)
            && !matches!(self.affinity, Affinity::Absorb | Affinity::Immune)
            && self.protection != crate::HitProtection::Avoided
    }

    /// Damage applied through guard, including a guard break.
    pub fn is_unblocked_damage(self) -> bool {
        self.is_damage() && !matches!(self.guard, GuardResult::Blocked { .. })
    }

    pub fn suppresses_reaction(self) -> bool {
        !self.is_damage()
            || self.protection != crate::HitProtection::None
            || self.reaction_suppressed
    }
}

const BASE_CRITICAL_CHANCE: i32 = 1;
const LUCK_PER_CRITICAL_POINT: i32 = 20;
const CRITICAL_CHANCE_SPREAD: u16 = 4;
const VARIANCE_SPREAD: i16 = 5;

fn percentage(amount: i64, percent: i64) -> i64 {
    amount.saturating_mul(percent) / 100
}

fn adjusted(amount: i64, adjustment: i8) -> i64 {
    amount + percentage(amount, i64::from(adjustment))
}

fn vary(amount: i64, roll: &mut dyn FnMut(Draw) -> u16) -> i64 {
    let variation = (roll(Draw::Variance) as i16) % VARIANCE_SPREAD;
    percentage(amount, 100 + i64::from(variation))
}

fn proficient(stat: i32, bonus: i64) -> i32 {
    (i64::from(stat) * (100 + bonus) / 100).clamp(0, i64::from(i32::MAX)) as i32
}

fn physical_attack(owner: &Actor, kind: DamageKind) -> i32 {
    let stat = match kind {
        DamageKind::Slash => owner.equipment.stats.slash,
        _ => owner.equipment.stats.thrust,
    };
    // Each HP quarter below 75% adds 8%; proficiency applies afterward.
    let variable = if owner.equipment.damage.variable_attack {
        i64::from((3 - owner.hp_percent() / 25).max(0)) * 8
    } else {
        0
    };
    proficient(proficient(stat, variable), i64::from(owner.proficiency))
}

fn physical_accuracy(owner: &Actor, target: &Actor, conditions: ConditionSet) -> i64 {
    let stat = proficient(owner.equipment.stats.accuracy, i64::from(owner.proficiency));
    let mut accuracy = i64::from(owner.conditions.accuracy_with_conditions(stat));
    for _ in 0..owner.combat_adjustments.accuracy_quarters {
        accuracy -= accuracy / 4;
    }
    if conditions.contains(Condition::Acuity) {
        accuracy = percentage(accuracy, 120);
    }
    // Both flags act independently of the stored magnitude. Species familiarity
    // adds percentage points to the same multiplier before truncation.
    let rate = i64::from(target.familiarity_percent())
        + 20 * i64::from(conditions.contains(Condition::AccuracyUp))
        - 20 * i64::from(conditions.contains(Condition::AccuracyDown));
    percentage(accuracy, rate)
}

fn strike_bonus(owner: &Actor, amount: i64) -> i64 {
    if owner.side == crate::Side::Party && owner.equipment.contact.technique_balance >= 100 {
        amount + percentage(amount, 5)
    } else {
        amount
    }
}

fn physical_bonuses(
    owner: &Actor,
    species: crate::Species,
    element: Option<Element>,
    mut amount: i64,
) -> (i64, bool) {
    amount = strike_bonus(owner, amount);
    let charge = match owner.control_ex_state.charge {
        crate::ChargeLevel::None => 0,
        crate::ChargeLevel::Normal => 20,
        crate::ChargeLevel::Strong => 40,
    };
    amount += percentage(amount, charge);
    if owner.equipment.damage.elemental_physical_boost && element.is_some() {
        amount += percentage(amount, 10);
    }
    let species_match = owner.equipment.damage.weapon_species == Some(species);
    if species_match {
        amount += amount >> 3;
    }
    (
        amount,
        owner.control_ex_state.charge.charged() || species_match,
    )
}

/// Calculate magnitude and consume ordinary magic guarding. Damage truncates each integer
/// stage; physical hit power follows accuracy and criticals, while magic hit power
/// precedes resistance. Fixed power skips statistics, criticals and variance, but
/// physical hits still receive progression, charge, elemental and species bonuses.
fn calculate_amount(
    owner: &Actor,
    target: &mut Actor,
    activity: crate::Activity,
    rule: HitRule,
    strength_percent: u16,
    available_counts: [u8; 2],
    roll: &mut dyn FnMut(Draw) -> u16,
) -> (i64, bool, bool) {
    let element = resolve_element(rule.element, owner);
    let physical = rule.kind != DamageKind::Magic;
    let attack_traits = &owner.equipment.damage;
    let defense_traits = &target.equipment.damage;
    let attacking = owner.conditions.effective();
    let defending = target.conditions.effective();

    let mut critical = false;
    let amount = if let Power::Fixed(amount) = rule.power {
        let amount = i64::from(amount);
        if physical {
            amount
        } else {
            let mut mitigation = 100;
            if defending.contains(Condition::MagicDefenseUp) {
                mitigation -= 20;
            }
            if defending.contains(Condition::MagicDefenseDown) {
                mitigation += 20;
            }
            guard::soften_magic(target, (amount * mitigation + 50) / 100)
        }
    } else {
        let mut base = if physical {
            let attack = owner
                .conditions
                .attack_with_conditions(physical_attack(owner, rule.kind));
            let defense = target
                .conditions
                .defense_with_conditions(target.equipment.stats.defense);
            let attack = i64::from(attack)
                + i64::from(attack / 4) * i64::from(owner.combat_adjustments.attack_quarters);
            let defense = i64::from(defense)
                + i64::from(defense / 8) * i64::from(target.combat_adjustments.defense_eighths);
            let attack = adjusted(attack, owner.combat_adjustments.attack);
            let defense = adjusted(defense, target.combat_adjustments.defense);
            let accuracy = physical_accuracy(owner, target, attacking);
            let evasion = target
                .conditions
                .evasion_with_conditions(target.equipment.stats.evasion);
            let accuracy_percent = if activity == crate::Activity::Stunned {
                100
            } else {
                90 + ((accuracy - i64::from(evasion) - 5) >> 1).clamp(-10, 10)
            };
            let base = ((attack >> 1) - defense).max(1);
            let base = percentage(base, i64::from(strength_percent));
            let mut base = vary(base, roll);
            if attacking.contains(Condition::Flare) {
                base = base * 12 / 10;
            }
            if defending.contains(Condition::Guard) {
                base = base * 10 / 12;
            }
            if attacking.intersects(crate::conditions::PROTECTION) {
                base = percentage(base, 80);
            }
            if attack_traits.physical_damage_boost {
                base = percentage(base, 110);
            }
            if defense_traits.physical_damage_reduction {
                base = percentage(base, 90);
            }
            if rule.arte && attack_traits.physical_arte_boost {
                base += percentage(base, 20);
            }
            if attack_traits.alone && available_counts[owner.side as usize] == 1 {
                base = base * 12 / 10;
            }
            if defense_traits.alone && available_counts[target.side as usize] == 1 {
                base = base * 10 / 12;
            }
            percentage(base, accuracy_percent)
        } else {
            let intelligence = proficient(
                owner.equipment.stats.intelligence,
                i64::from(owner.proficiency),
            );
            let intelligence = adjusted(
                i64::from(intelligence),
                owner.combat_adjustments.intelligence,
            );
            let intelligence = match rule.power {
                Power::Percent(percent) => percentage(intelligence, i64::from(percent)),
                _ => intelligence,
            };
            let level = u16::from(target.equipment.stats.level);
            let resistance = (i64::from(target.equipment.stats.intelligence) >> 3)
                + if level == 0 {
                    0
                } else {
                    i64::from(roll(Draw::MagicResistance) % level)
                };
            let resistance = adjusted(resistance, target.combat_adjustments.intelligence);
            let mut base = percentage(intelligence - resistance, i64::from(strength_percent));
            // Steam truncates each multiplier separately before the critical roll.
            if attack_traits.magic_damage_boost {
                base = percentage(base, 110);
            }
            if attacking.contains(Condition::MagicAttackUp) {
                let bonus = match owner.conditions.magnitude(Condition::MagicAttackUp) {
                    // Intrinsic and equipment flags have no timed magnitude.
                    0 => i64::from(resonance_content::battle_conditions::MAGIC_ATTACK_UP_PERCENT),
                    percent => i64::from(percent),
                };
                base = percentage(base, 100 + bonus);
            }
            if attacking.contains(Condition::MagicAttackDown) {
                base = base * 10 / 12;
            }
            if defending.contains(Condition::MagicDefenseDown) {
                base = base * 12 / 10;
            }
            if defending.contains(Condition::MagicDefenseUp) {
                base = base * 10 / 12;
            }
            if attacking.intersects(crate::conditions::PROTECTION) {
                base = percentage(base, 80);
            }
            base
        };
        if physical || owner.equipment.recovery.lucky {
            let chance = (BASE_CRITICAL_CHANCE
                + (i32::from(owner.equipment.luck) - i32::from(target.equipment.luck)).max(0)
                    / LUCK_PER_CRITICAL_POINT
                + i32::from(attack_traits.critical_chance_bonus)
                + i32::from(roll(Draw::CriticalChance) % CRITICAL_CHANCE_SPREAD))
            .clamp(0, 100);
            critical = i32::from(roll(Draw::Critical) % 100) < chance
                || (physical
                    && attack_traits.physical_counter
                    && activity == crate::Activity::Action);
            if critical {
                base += base >> 1;
            }
        }
        if physical {
            if let Power::Percent(percent) = rule.power {
                base = percentage(base, i64::from(percent));
            }
        } else {
            base = vary(strike_bonus(owner, guard::soften_magic(target, base)), roll);
        }
        base
    };
    let (mut amount, boosted) = if physical {
        physical_bonuses(owner, target.species, element, amount)
    } else {
        (amount, false)
    };
    if target.equipment.damage.damage_reduction {
        amount -= percentage(amount, 10);
    }
    (amount.clamp(0, i64::from(i32::MAX)), critical, boosted)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContactMode {
    Ordinary,
    /// The scene's own hits_down contact after it delayed the victim's get-up.
    DeferredGetUp,
    Captured,
    Unison {
        held: bool,
        bonus: bool,
    },
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_contact(
    owner: &Actor,
    target: &mut Actor,
    activity: crate::Activity,
    rule: HitRule,
    strength_percent: u16,
    incoming: [f32; 3],
    roll: &mut dyn FnMut(Draw) -> u16,
    scale: impl Into<BattleDamageScale>,
    available_counts: [u8; 2],
    mode: ContactMode,
) -> (HitResult, Option<crate::conditions::ConditionLabel>) {
    use crate::{HitProtection, conditions::ConditionLabel};
    let scale = scale.into();
    let unison = matches!(mode, ContactMode::Unison { .. });
    let held = matches!(
        mode,
        ContactMode::Captured | ContactMode::Unison { held: true, .. }
    );
    let single_point = target.one_damage_per_hit;
    let contact_amount = |amount: i64| {
        if single_point {
            1
        } else {
            amount.clamp(1, i64::from(i32::MAX)) as i32
        }
    };
    let hp_before = target.hp;
    let element = resolve_element(rule.element, owner);
    let mut affinity = target.affinity(element);
    if unison && affinity == Affinity::Absorb {
        affinity = Affinity::Normal;
    }
    // Physical hits can strip either stance. Magic retains its own ordinary
    // guard mitigation and can still be defended with a special guard.
    if !rule.guard.enabled && rule.kind != DamageKind::Magic {
        target.guard.active = false;
    }
    let (mut amount, critical, boosted) = calculate_amount(
        owner,
        target,
        activity,
        rule,
        strength_percent,
        available_counts,
        roll,
    );
    if !unison {
        let bonus_basis_points = owner
            .equipment
            .combo_damage
            .iter()
            .map(|curve| curve.bonus_basis_points(target.reaction.combo_hits.max(0) as u32))
            .max()
            .unwrap_or(0);
        amount += amount * i64::from(bonus_basis_points) / 10_000;
    }
    amount = match affinity {
        Affinity::Weak => amount * 3 / 2,
        Affinity::Resistant => amount / 2,
        _ => amount,
    };
    let mut hit = HitResult {
        amount: 0,
        hp_change: 0,
        critical: false,
        boosted: false,
        affinity,
        guard: GuardResult::None,
        protection: HitProtection::None,
        reaction_suppressed: rule.reaction.suppress,
        reaction_forced: false,
    };
    if affinity == Affinity::Immune {
        return (hit, None);
    }
    if affinity == Affinity::Absorb {
        hit.amount = contact_amount(scale.apply(amount));
        if hp_before > 0 {
            target.recover_flat_hp(hit.amount);
        }
        hit.hp_change = target.hp - hp_before;
        return (hit, None);
    }

    let overlimit = target.overlimit.is_active();
    let (protection, shift) = target.reaction.protection.hit(
        target.side,
        target.reaction.stagger.window != 0 || mode == ContactMode::DeferredGetUp,
        rule.reaction.hits_down,
    );
    let special_guard = target.guard.active && target.guard.kind == GuardKind::Special;
    let force_reaction = rule.reaction.force && !single_point && !overlimit && !special_guard;
    let avoids = !unison && protection == HitProtection::Avoided;
    let nullified =
        !avoids && target.equipment.damage.nullify_damage && roll(Draw::Avoidance) % 100 < 5;
    if avoids || (nullified && !unison) {
        hit.protection = HitProtection::Avoided;
        if force_reaction {
            hit.amount = contact_amount(scale.apply(amount));
            hit.critical = critical;
            hit.boosted = boosted;
            hit.protection = HitProtection::None;
            hit.reaction_suppressed = false;
            hit.reaction_forced = true;
            target.guard.active = false;
        }
        return (hit, nullified.then_some(ConditionLabel::ExSkillEffect));
    }

    let mut label = nullified.then_some(ConditionLabel::ExSkillEffect);
    if element.is_some()
        && target.equipment.damage.elemental_damage_reduction
        && roll(Draw::ElementalReduction) % 100 < 5
    {
        amount /= 2;
        label = Some(ConditionLabel::ExSkillEffect);
    }
    hit.protection = protection;
    if overlimit {
        // Over Limit uses the stance only for mitigation, skipping pressure and breaks.
        amount = percentage(amount, guard::percentage(owner, target, rule.kind).min(50));
        if hit.protection == HitProtection::None {
            hit.protection = HitProtection::Armored;
        }
    } else {
        amount >>= shift;
    }
    if rule.guard.enabled
        && !target.guard.active
        && hit.protection == HitProtection::None
        && rule.kind != DamageKind::Magic
        && target.time_stop == 0
        && (target.control != crate::Control::Enemy
            || target.reaction.armor.received >= target.reaction.armor.threshold)
    {
        guard::attempt(target, activity, affinity, || roll(Draw::AutoGuard));
    }
    if hit.protection == HitProtection::None && !target.guard.active {
        let (stable, stability_label) =
            conditional_stability(target, activity, rule.kind, element, roll);
        label = stability_label.or(label);
        if stable {
            hit.protection = HitProtection::Armored;
        }
    }
    // Armor takes the contact before guarding; the next hit can interrupt or block.
    let armor = &mut target.reaction.armor;
    if target.time_stop == 0 && armor.received < armor.threshold {
        armor.received = armor
            .received
            .saturating_add(rule.reaction.armor_damage)
            .min(armor.threshold);
        if hit.protection == HitProtection::None {
            hit.protection = HitProtection::Armored;
        }
    }
    if !hit.reaction_suppressed && hit.protection == HitProtection::None {
        hit.guard = guard::resolve_from(
            owner,
            target,
            rule.kind,
            rule.guard,
            affinity,
            incoming,
            &mut amount,
        );
    }
    if matches!(mode, ContactMode::Unison { bonus: true, .. }) {
        amount += amount / 10;
    }
    amount = scale.apply(amount);
    let low_hp_guard = target.equipment.damage.low_hp_special_guard
        && matches!(hit.guard, GuardResult::Blocked { special: true, .. })
        && target.hp_percent() <= 10;
    let small_hit = target.equipment.damage.suppress_small_hits
        && amount < i64::from(target.equipment.max_hp) / 100;
    if !unison && (low_hp_guard || small_hit) {
        hit.protection = HitProtection::Avoided;
        if hit.guard == GuardResult::Broken {
            hit.guard = GuardResult::None;
        }
        return (hit, label);
    }
    hit.amount = contact_amount(amount);
    let survives = rule.prevents_defeat
        || (target.equipment.damage.special_guard_survival
            && target.guard.active
            && target.guard.kind == GuardKind::Special);
    target.hp = target
        .hp
        .saturating_sub(hit.amount)
        .max(i32::from(hp_before > 0 && survives));
    hit.hp_change = target.hp - hp_before;
    // A damaging hit breaks existing sleep before rolling its own ailment.
    if hit.hp_change < 0 {
        target.conditions.wake();
    }
    // Blocking and breaking replace the hit markers after their damage bonuses apply.
    if hit.guard == GuardResult::None {
        hit.critical = critical;
        hit.boosted = boosted;
    }
    if target.hp == 0 {
        target.guard.active = false;
        hit.guard = GuardResult::None;
        hit.protection = HitProtection::None;
        hit.reaction_suppressed = false;
    }
    if unison && affinity != Affinity::Immune {
        hit.guard = GuardResult::None;
        hit.protection = HitProtection::None;
        hit.reaction_suppressed = false;
        hit.reaction_forced = true;
        target.guard.active = false;
    }
    if !held && hit.is_unblocked_damage() && target.hp > 0 {
        if !hit.reaction_suppressed || !target.guard.active {
            label = rule
                .condition
                .and_then(|condition| apply_contact_condition(target, condition, roll))
                .or(label);
        }
        if !hit.suppresses_reaction() && target.time_stop == 0 {
            target.reaction.stagger.received = target
                .reaction
                .stagger
                .received
                .saturating_add(rule.reaction.stagger);
        }
    }
    // Keep HP mitigation, condition eligibility and stagger decisions already made.
    if force_reaction {
        hit.guard = GuardResult::None;
        hit.protection = HitProtection::None;
        hit.reaction_suppressed = false;
        hit.reaction_forced = true;
        target.guard.active = false;
    }
    (hit, label)
}

/// Luck lowers the incoming chance. Only physical ailments allow a separate saving throw.
fn apply_contact_condition(
    target: &mut Actor,
    condition: HitCondition,
    roll: &mut dyn FnMut(Draw) -> u16,
) -> Option<crate::conditions::ConditionLabel> {
    use crate::conditions::ConditionLabel;
    if condition.chance == 0 {
        return None;
    }
    if target.conditions.contact_ailment_guard(condition.condition) {
        return Some(ConditionLabel::ExSkillEffect);
    }
    if target.conditions.rejects(condition.condition)
        || (condition.condition == Condition::Sleep && target.reaction.stun.resistance >= 100)
    {
        return None;
    }
    let luck = i32::from(target.equipment.luck);
    let chance = i32::from(condition.chance) * (100 - luck / 20) / 100;
    if i32::from(roll(Draw::Ailment) % 100) >= chance {
        return None;
    }
    if crate::conditions::PHYSICAL_AILMENTS.contains(condition.condition)
        && let Some(label) = target.resist_ailment(|| roll(Draw::AilmentResistance))
    {
        return Some(label);
    }
    target.apply_rolled_ailment(condition.condition, condition.value, false)
}

/// Deterministic stability wins before the optional physical/elemental skill roll.
fn conditional_stability(
    target: &Actor,
    activity: crate::Activity,
    kind: DamageKind,
    element: Option<Element>,
    roll: &mut dyn FnMut(Draw) -> u16,
) -> (bool, Option<crate::conditions::ConditionLabel>) {
    let traits = &target.equipment.damage;
    let running = target.movement.locomotion == crate::Locomotion::Run;
    let charged = target.control_ex_state.charge.charged();
    if traits.stability
        || (traits.run_magic_stability && kind == DamageKind::Magic && running)
        || (traits.charged_run_stability && charged && running)
        || (traits.charged_neutral_stability && charged && element.is_none())
        || (traits.casting_stability
            && matches!(activity, crate::Activity::Casting { held: false }))
        || (traits.stored_spell_stability && element.is_some() && target.stored_spell.is_some())
    {
        return (true, None);
    }
    let stable = ((traits.physical_stability && kind != DamageKind::Magic)
        || (traits.elemental_stability && element.is_some()))
        && roll(Draw::Stability) % 100 < 10;
    (
        stable,
        stable.then_some(crate::conditions::ConditionLabel::ExSkillEffect),
    )
}

#[cfg(test)]
pub(crate) fn damage_result(amount: i32) -> HitResult {
    HitResult {
        amount,
        hp_change: -amount,
        critical: false,
        boosted: false,
        reaction_suppressed: false,
        reaction_forced: false,
        affinity: Affinity::Normal,
        guard: GuardResult::None,
        protection: crate::HitProtection::None,
    }
}

/// A 100% base chance, before target resistance or immunity.
#[cfg(test)]
pub(crate) fn certain_condition(condition: Condition) -> HitCondition {
    HitCondition {
        condition,
        chance: 100,
        value: 0,
    }
}

#[cfg(test)]
fn neutral_roll(draw: Draw) -> u16 {
    match draw {
        Draw::Variance | Draw::MagicResistance | Draw::CriticalChance => 0,
        _ => 99,
    }
}

#[cfg(test)]
mod ailment_tests;
#[cfg(test)]
pub(crate) mod cases;
#[cfg(test)]
mod conditions_tests;
#[cfg(test)]
mod contact_ex_tests;
#[cfg(test)]
mod item_armor_tests;
#[cfg(test)]
mod overlimit_contract_tests;
#[cfg(test)]
mod protection_ex_tests;
#[cfg(test)]
mod technique_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Activity, Control, HitProtection, Side, conditions::Conditions, tests::actor};
    use DamageKind::{Magic, Slash, Thrust};
    use Power::{Fixed, Normal, Percent};
    use cases::Combat;

    #[test]
    fn element_selection_preserves_explicit_neutral_and_override_priority() {
        use Element::{Fire, Ice, Water, Wind};
        use HitElement::{Inherited, Neutral};
        for side in [Side::Party, Side::Enemy] {
            let mut owner = actor(side);
            assert_eq!(resolve_element(Inherited, &owner), None);
            owner.equipment.base_element = Some(Fire);
            assert_eq!(resolve_element(Inherited, &owner), Some(Fire));
            owner.elements.enchantment = Some(Water);
            assert_eq!(resolve_element(Inherited, &owner), Some(Water));
            owner.elements.action = Some(Wind);
            assert_eq!(resolve_element(Inherited, &owner), Some(Wind));
            assert_eq!(resolve_element(Neutral, &owner), None);
            assert_eq!(resolve_element(HitElement::Element(Ice), &owner), Some(Ice));
            owner.elements.action = None;
            owner.elements.enchantment = None;
            assert_eq!(resolve_element(Inherited, &owner), Some(Fire));
        }
    }

    #[test]
    fn armor_takes_hits_before_guarding_and_exposes_the_following_contact() {
        let mut c = Combat::new(Slash, Fixed(8));
        c.target.guard.reduction = 75;
        c.target.guard.break_pressure = 10;
        c.target.reaction.armor.threshold = 2;
        c.rule.reaction.armor_damage = 1;
        for (guarding, spent, amount, armored) in [
            (true, 1, 8, true),
            (false, 2, 8, true),
            (true, 2, 2, false),
            (false, 2, 8, false),
        ] {
            c.target.guard.active = guarding;
            let hit = c.strike().hit;
            assert_eq!(hit.hp_change, -amount);
            assert_eq!(c.target.reaction.armor.received, spent);
            assert_eq!(hit.protection == HitProtection::Armored, armored);
            assert_eq!(hit.blocked(), guarding && !armored);
        }
        c.target.control = Control::Enemy;
        c.target.guard.enemy_chance = 100;
        c.target.reaction.armor.received = 0;
        c.fallback = |_| 0;
        for armored in [true, true, false] {
            c.target.guard.active = false;
            let impact = c.strike();
            assert!(!armored || !impact.draws.contains(&Draw::AutoGuard));
            assert_eq!(impact.hit.protection == HitProtection::Armored, armored);
            assert_eq!(impact.hit.blocked(), !armored);
        }
    }

    #[test]
    fn armor_budget_saturates_while_time_stopped_and_lethal_hits_keep_their_own_gates() {
        let mut c = Combat::new(Slash, Fixed(8));
        c.rule.reaction.armor_damage = 10;
        for (affinity, armored, spent) in [
            (Affinity::Immune, false, 250),
            (Affinity::Absorb, false, 250),
            (Affinity::Normal, true, 255),
        ] {
            let mut case = c.clone();
            case.target.equipment.affinities[0] = affinity;
            case.target.reaction.armor.threshold = 255;
            case.target.reaction.armor.received = 250;
            for (stop, expected) in [(0, armored), (u16::MAX, false)] {
                case.target.time_stop = stop;
                assert_eq!(
                    case.strike().hit.protection == HitProtection::Armored,
                    expected,
                    "{affinity:?} {stop}"
                );
                assert_eq!(case.target.reaction.armor.received, spent);
            }
        }
        c.target.hp = 8;
        c.target.reaction.armor.threshold = 20;
        assert_ne!(c.strike().hit.protection, HitProtection::Armored);
        assert_eq!((c.target.hp, c.target.reaction.armor.received), (0, 10));
    }

    #[test]
    fn hourglass_stop_keeps_damage_but_prevents_guard_and_reaction() {
        let mut c = Combat::new(Slash, Fixed(8));
        c.target.control = Control::Enemy;
        c.target.guard.enemy_chance = 100;
        c.target.guard.break_pressure = 10;
        c.target.time_stop = u16::MAX;
        c.random = Some(Random::new(1));
        let hit = c.strike().hit;
        assert_eq!(hit.hp_change, -8);
        assert!(!c.target.guard.active);
        assert!(c.respond(hit, &actor(Side::Enemy), [0.; 3]).is_none());
    }

    #[test]
    fn consecutive_hits_apply_feedback_until_defeat() {
        let mut c = Combat::new(Slash, Normal);
        c.owner.equipment.stats.slash = 160;
        c.health(300);
        c.target.equipment.stats.defense = 20;
        c.target.equipment.affinities[Element::Fire as usize + 1] = Affinity::Resistant;
        c.rule.element = HitElement::Element(Element::Fire);
        c.random = Some(Random::new(7));
        for count in 1..=32 {
            let before = c.target.hp;
            let hit = c.strike().hit;
            assert!(hit.amount > 0 && c.target.hp < before);
            assert!((0..=c.target.equipment.max_hp).contains(&c.target.hp));
            assert_eq!(hit.affinity, Affinity::Resistant);
            assert!(hit.is_unblocked_damage());
            assert!(!hit.suppresses_reaction());
            if c.target.hp == 0 {
                assert!(count > 1, "exercise a continuous sequence of hits");
                return;
            }
        }
        panic!("hits must eventually defeat the target");
    }

    #[test]
    fn critical_hits_increase_stat_based_damage_but_fixed_power_stays_fixed() {
        let mut c = Combat::new(Slash, Normal);
        c.owner.casting_state.power_percent = 100;
        c.owner.equipment.stats.slash = 200;
        c.owner.equipment.stats.intelligence = 200;
        c.health(1000);
        for (kind, lucky) in [(Slash, false), (Magic, true), (Magic, false)] {
            c.rule.kind = kind;
            c.owner.equipment.recovery.lucky = lucky;
            for power in [Normal, Percent(150), Fixed(40)] {
                c.rule.power = power;
                let ordinary = c.clone().strike().hit;
                let mut critical = c.clone();
                critical.rolls.push((Draw::Critical, 0));
                let hit = critical.strike().hit;
                if power == Fixed(40) {
                    assert_eq!((hit.amount, hit.critical), (40, false));
                } else if kind == Magic && !lucky {
                    assert_eq!(hit, ordinary);
                } else {
                    assert!(hit.critical && hit.amount > ordinary.amount);
                }
                assert_eq!(hit.hp_change, -hit.amount);
            }
        }
    }

    #[test]
    fn native_rolls_have_explicit_variance_and_critical_boundaries() {
        use Draw::{Critical, CriticalChance, Variance};
        let mut c = Combat::new(Slash, Normal);
        c.owner.casting_state.power_percent = 100;
        c.owner.equipment.stats.slash = 200;
        c.owner.equipment.stats.accuracy = 25;
        c.target.hp = 1000;
        c.check(
            [
                ((0, 0, 0), true),
                ((0, 0, 1), false),
                ((0, 3, 3), true),
                ((0, 3, 4), false),
                ((25, 0, 25), true),
                ((25, 0, 26), false),
                ((100, 0, 99), true),
            ],
            |c, (bonus, chance, roll)| {
                c.owner.equipment.damage.critical_chance_bonus = bonus;
                c.rolls = vec![(Critical, roll), (CriticalChance, chance)];
            },
            |_, i| i.hit.critical,
        );
        c.owner.equipment.stats.intelligence = 100;
        let low = (-4i16) as u16;
        for kind in [Slash, Magic] {
            c.rule.kind = kind;
            c.check(
                [(low, 96), (0, 100), (4, 104)],
                |c, v| c.rolls.push((Variance, v)),
                |_, i| i.hit.amount,
            );
        }

        // Odd attack, chain strength, accuracy and hit power each truncate separately.
        c.owner.equipment.stats.slash = 301;
        c.owner.equipment.stats.accuracy = 100;
        c.target.equipment.stats.defense = 50;
        c.target.equipment.stats.evasion = 85;
        c.rule.kind = Slash;
        c.rule.power = Percent(130);
        c.power = 85;
        c.available = [1; 2];
        c.check(
            [
                ((Activity::Idle, low, 99), 98),
                ((Activity::Stunned, low, 99), 105),
                ((Activity::Idle, 4, 0), 161),
                ((Activity::Stunned, 4, 0), 171),
            ],
            |c, (activity, variance, critical)| {
                c.activity = activity;
                c.rolls = vec![(Variance, variance), (Critical, critical)];
            },
            |_, i| i.hit.amount,
        );
    }

    #[test]
    fn weapon_species_bonus_affects_only_matching_physical_targets() {
        use crate::Species::{Beast, Undead};
        let mut c = Combat::new(Slash, Normal);
        c.owner.casting_state.power_percent = 100;
        c.owner.equipment.stats.accuracy = 25;
        c.target.hp = 1000;
        c.target.species = Undead;
        for (base, power, ordinary, matching) in [
            (7, Normal, 7, 7),
            (8, Normal, 8, 9),
            (9, Normal, 9, 10),
            (9, Percent(150), 13, 14),
            (9, Fixed(9), 9, 10),
        ] {
            c.rule.power = power;
            let stats = &mut c.owner.equipment.stats;
            stats.slash = base * 2;
            stats.thrust = base * 2;
            stats.intelligence = base;
            for kind in [Slash, Thrust, Magic] {
                c.rule.kind = kind;
                let species_match = if kind == Magic {
                    (false, ordinary)
                } else {
                    (true, matching)
                };
                c.check(
                    [
                        (None, (false, ordinary)),
                        (Some(Undead), species_match),
                        (Some(Beast), (false, ordinary)),
                    ],
                    |c, species| c.owner.equipment.damage.weapon_species = species,
                    |_, i| (i.hit.boosted, i.hit.amount),
                );
            }
        }
    }

    #[test]
    fn physical_guard_reduces_damage_and_stagger_until_it_breaks() {
        let mut c = Combat::new(Slash, Fixed(80));
        c.health(500);
        c.target.guard.reduction = 75;
        c.target.guard.break_pressure = 10;
        c.rule.guard.pressure = 1;
        c.rule.reaction.stagger = 5;
        c.check(
            [
                ((false, true, false), (GuardResult::None, 80, 5)),
                ((true, true, false), (GuardResult::FIRST_BLOCK, 20, 0)),
                ((true, true, true), (GuardResult::Broken, 80, 5)),
                ((true, false, false), (GuardResult::None, 80, 5)),
            ],
            |c, row| {
                (
                    c.target.guard.active,
                    c.rule.guard.enabled,
                    c.rule.guard.breaks,
                ) = row
            },
            |c, i| {
                let hit = i.hit;
                assert_eq!(hit.hp_change, -hit.amount);
                assert_eq!(c.target.hp, 500 - hit.amount);
                assert_eq!(c.target.guard.active, hit.blocked());
                assert!(!hit.critical);
                (hit.guard, hit.amount, c.target.reaction.stagger.received)
            },
        );
    }

    #[test]
    fn magic_consumes_normal_guard_but_special_guard_still_blocks() {
        let mut c = Combat::new(Magic, Normal);
        c.owner.casting_state.power_percent = 100;
        c.owner.equipment.stats.intelligence = 200;
        c.target.hp = 1000;
        c.target.guard.active = true;
        c.target.guard.break_pressure = 10;
        for power in [Normal, Fixed(200)] {
            c.rule.power = power;
            c.check(
                [
                    (GuardKind::Normal, (100, false, true, false)),
                    (GuardKind::Special, (40, true, false, true)),
                ],
                |c, kind| c.target.guard.kind = kind,
                |c, i| {
                    let special = matches!(i.hit.guard, GuardResult::Blocked { special: true, .. });
                    (
                        i.hit.amount,
                        c.target.guard.active,
                        i.hit.is_unblocked_damage(),
                        special,
                    )
                },
            );
        }
    }

    #[test]
    fn bypass_guard_distinguishes_physical_hits_from_magic() {
        use GuardKind::{Normal, Special};
        let mut c = Combat::defending(Slash, Fixed(20));
        c.target.control = Control::Auto;
        c.target.equipment.max_hp = 5000;
        c.target.guard.active = true;
        c.target.guard.auto_chance = 100;
        c.rule.guard.enabled = false;
        c.check(
            [
                ((Slash, Normal, false), (20, GuardResult::None, false)),
                ((Slash, Special, false), (20, GuardResult::None, false)),
                ((Slash, Special, true), (0, GuardResult::None, false)),
                ((Magic, Normal, false), (10, GuardResult::None, false)),
                (
                    (Magic, Special, false),
                    (4, GuardResult::SPECIAL_BLOCK, true),
                ),
            ],
            |c, (kind, stance, suppress)| {
                c.rule.kind = kind;
                c.target.guard.kind = stance;
                c.target.equipment.damage.suppress_small_hits = suppress;
            },
            |c, i| (i.hit.amount, i.hit.guard, c.target.guard.active),
        );
    }

    #[test]
    fn magic_uses_live_cast_strength_and_random_current_resistance() {
        let mut c = Combat::new(Magic, Percent(150));
        c.owner.equipment.stats.intelligence = 200;
        c.target.hp = 2000;
        c.target.equipment.stats.intelligence = 80;
        c.target.equipment.stats.level = 10;
        c.rolls.push((Draw::MagicResistance, 29));
        let low = (-4i16) as u16;
        // Strike before variance gives 281 -> 295 -> 283. Reversing them gives 282.
        c.check(
            [
                ((0, 10, 0, 0), 1),
                ((100, 10, 0, 0), 281),
                ((100, 30, 0, 0), 261),
                ((100, 10, 100, low), 283),
            ],
            |c, (casting, level, balance, variance)| {
                c.owner.casting_state.power_percent = casting;
                c.target.equipment.stats.level = level;
                c.owner.equipment.contact.technique_balance = balance;
                c.rolls.push((Draw::Variance, variance));
            },
            |_, i| i.hit.amount,
        );
        c.owner.attack_power = 10;
        c.owner.casting_state.power_percent = 200;
        c.power = 10;
        assert_eq!(c.clone().strike().hit.amount, 281 * 2);
        c.power = 200;
        c.owner.equipment.damage.magic_damage_boost = true;
        let boosted = c.clone().strike().hit;
        assert_eq!(boosted.amount, 618);
        c.scale.divide = true;
        assert_eq!(c.strike().hit.amount, boosted.amount / 2);
        c.scale.divide = false;
        c.owner.conditions = Conditions::from_base(Condition::MagicalProtection.into());
        c.rolls.push((Draw::Variance, low));
        // Magic Ring, protection, then variance: 562 -> 618 -> 494 -> 474.
        assert_eq!(c.strike().hit.amount, 474);
    }

    #[test]
    fn affinity_and_defeat_prevention_bound_large_damage_and_absorption() {
        use Affinity::{Absorb, Immune, Resistant, Weak};
        let mut c = Combat::new(Slash, Fixed(21));
        for (affinity, amount, change) in [
            (Affinity::Normal, 21, -21),
            (Weak, 31, -31),
            (Resistant, 10, -10),
            (Absorb, 21, 21),
            (Immune, 0, 0),
        ] {
            c.target.equipment.affinities[0] = affinity;
            let hit = c.clone().strike().hit;
            assert_eq!((hit.amount, hit.hp_change), (amount, change));
            let mut armored = c.clone();
            armored.target.one_damage_per_hit = true;
            armored.target.reaction.armor.threshold = 5;
            armored.rule.reaction.force = true;
            let hit = armored.strike().hit;
            assert_eq!(
                (hit.amount, hit.hp_change),
                (amount.min(1), change.signum())
            );
            assert!(!hit.reaction_forced);
        }
        let mut c = Combat::new(Slash, Fixed(u16::MAX));
        c.target.hp = 100_000;
        c.target.equipment.max_hp = 200_000;
        let hit = c.strike().hit;
        assert_eq!(
            (hit.amount, hit.hp_change, c.target.hp),
            (65_535, -65_535, 34_465)
        );
        c.target.equipment.affinities[0] = Absorb;
        assert_eq!((c.strike().hit.hp_change, c.target.hp), (65_535, 100_000));
        c.target.conditions = Conditions::from_base(Condition::Weak.into());
        assert_eq!(c.strike().hit.hp_change, 0);
        c.target.hp = 90_000;
        assert_eq!(c.strike().hit.hp_change, 10_000);
        c.target.hp = 100;
        c.target.equipment.affinities[0] = Affinity::Normal;
        for (power, prevents, hp) in [(1000, true, 1), (0, false, 0)] {
            c.rule.power = Fixed(power);
            c.rule.prevents_defeat = prevents;
            let hit = c.strike().hit;
            assert_eq!(c.target.hp, hp);
            if !prevents {
                assert_eq!(hit.amount, 1);
            }
        }
    }

    #[test]
    fn extreme_power_never_reverses_damage_or_overflows() {
        for kind in [Slash, Magic] {
            let mut c = Combat::new(kind, Percent(u16::MAX));
            c.owner.casting_state.power_percent = 100;
            c.owner.equipment.stats.slash = i32::MAX;
            c.owner.equipment.stats.intelligence = i32::MAX;
            c.owner.proficiency = u8::MAX;
            c.owner.attack_power = u16::MAX;
            c.power = u16::MAX;
            c.health(i32::MAX);
            let hit = c.strike().hit;
            assert!(hit.amount > 65_535);
            assert!(hit.hp_change < 0);
            assert_eq!(c.target.hp, i32::MAX - hit.amount);
            assert!(c.target.hp >= 0);
        }
    }

    #[test]
    fn recovery_uses_full_vital_ranges_without_signed_narrowing() {
        let mut target = actor(Side::Party);
        target.set_test_vitals((10, 200_000), (40_000, u16::MAX));
        assert_eq!(target.recovered_hp(50), (100_010, 100_000));
        assert_eq!(target.recovered_tp(50), (u16::MAX, 32_767));
        target.equipment.recovery.boost = true;
        assert_eq!(target.recovered_hp(50), (120_010, 120_000));
        target.equipment.max_hp = i32::MAX;
        assert_eq!(target.recovered_hp(i32::MAX), (i32::MAX, i32::MAX));
        for amount in [i32::MAX, -1] {
            target.recover_flat_hp(amount);
            target.recover_flat_tp(amount);
            assert_eq!(target.vitals(), (i32::MAX, u16::MAX));
        }
    }
}
