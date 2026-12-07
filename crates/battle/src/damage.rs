//! Damage, guard resolution, and HP application.
//! Equipment and EX parameters are prepared separately from live conditions.
#[cfg(test)]
use crate::Random;
use crate::conditions::{Condition, ConditionLabel, ConditionSet};
use crate::{Activity, Actor, GuardKind, GuardResult, HitProtection, guard};
pub use resonance_content::menu_data::Element;

pub use resonance_content::battle_action::{HitCondition, HitElement, Power};

pub(crate) const MIN_ATTACK_POWER: u16 = 10;
pub(crate) const CHAIN_POWER_REDUCTION: u16 = 15;

#[derive(Clone, Copy, Default)]
pub(crate) struct BattleDamageScale {
    pub divide: bool,
    pub multiply: bool,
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

ex_traits! {
    pub struct DamageTraits {
        /// Normal guard also blocks attacks from behind.
        pub rear_guard: bool = REAR_GUARD,
        /// Directly equipped G. Breaker prevents P. Charge from breaking this actor's guard.
        pub charge_guard_break: bool,
        /// Deal 15 percentage points more damage through normal physical guard.
        pub guard_damage_boost: bool = GUARD_DAMAGE_BOOST,
        /// Special Guard takes 15% damage instead of 20%.
        pub special_guard_reduction: bool = SPECIAL_GUARD_REDUCTION,
        /// Special Guard avoids damage when the whole HP percentage is at most 10.
        pub low_hp_special_guard: bool = LOW_HP_SPECIAL_GUARD,
        /// Retain one HP while actively using Special Guard.
        pub special_guard_survival: bool = SPECIAL_GUARD_SURVIVAL,
        /// Physical and elemental stability share one 10% chance.
        pub physical_stability: bool = PHYSICAL_STABILITY,
        pub elemental_stability: bool = ELEMENTAL_STABILITY,
        /// Prevent hit reactions while chanting.
        pub casting_stability: bool = CASTING_STABILITY | CASTING_STABILITY_COMPOUND,
        /// Prevent elemental hit reactions while holding a stored spell.
        pub stored_spell_stability: bool = STORED_SPELL_STABILITY,
        /// A 5% chance to halve elemental damage.
        pub elemental_damage_reduction: bool = ELEMENTAL_DAMAGE_REDUCTION,
        /// Prevent magic hit reactions while running.
        pub run_magic_stability: bool = RUN_MAGIC_STABILITY,
        /// Charged stability requires a live physical charge.
        pub charged_neutral_stability: bool = CHARGED_NEUTRAL_STABILITY,
        pub charged_run_stability: bool = CHARGED_RUN_STABILITY,
        /// Prevent ordinary hit reactions.
        pub stability: bool = STABILITY,
        pub alone: bool = ALONE,
        /// Only the equipped weapon's primary effect selects a species bonus.
        pub weapon_species: Option<crate::Species>,
        /// Combined equipment critical chance bonus, bounded to 100%.
        pub critical_chance_bonus: u16,
        /// Increase physical arte damage.
        pub physical_arte_boost: bool = PHYSICAL_ARTE_BOOST,
        /// Attack Ring increases physical damage.
        pub physical_damage_boost: bool,
        /// Defense Ring reduces physical damage.
        pub physical_damage_reduction: bool,
        /// Magic Ring increases magical damage.
        pub magic_damage_boost: bool,
        /// Reduce incoming damage by 10%.
        pub damage_reduction: bool = DAMAGE_REDUCTION,
        /// Grant a separate saving throw against physical ailments.
        pub ailment_resistance: bool = AILMENT_RESISTANCE,
        /// Counter guarantees a physical critical against an attacking opponent.
        pub physical_counter: bool = PHYSICAL_COUNTER,
        /// E. Plus increases elemental physical damage.
        pub elemental_physical_boost: bool = ELEMENTAL_PHYSICAL_BOOST,
        /// Variable increases physical attack as HP falls.
        pub variable_attack: bool = VARIABLE_ATTACK,
        /// Suppress hits below 1% of maximum HP after mitigation and battle scaling.
        pub suppress_small_hits: bool = SUPPRESS_SMALL_HITS,
        /// A 5% chance to avoid damage.
        pub nullify_damage: bool = NULLIFY_DAMAGE | NULLIFY_DAMAGE_COMPOUND,
    }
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

/// The same contact requested by content with resolved artwork, sound, and impulse.
pub type HitRule = resonance_content::battle_action::ActionHit<
    Option<crate::EffectAppearance>,
    Option<crate::Sound>,
    crate::RecoilRule,
>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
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
    pub protection: HitProtection,
    pub reaction_suppressed: bool,
    /// A forced reaction may retain nominal damage while protection prevents HP loss.
    pub reaction_forced: bool,
}

impl HitResult {
    pub(crate) fn clear_protection(&mut self, target: &mut Actor, forced: bool) {
        target.guard.active = false;
        self.guard = GuardResult::None;
        self.protection = HitProtection::None;
        self.reaction_suppressed = false;
        self.reaction_forced |= forced;
    }

    pub(crate) fn nullified(self) -> bool {
        matches!(self.affinity, Affinity::Absorb | Affinity::Immune)
    }

    /// Trail and steal eligibility use nominal contact, independent of actual HP loss.
    pub(crate) fn unprotected(self) -> bool {
        !self.nullified() && self.protection == HitProtection::None && !self.reaction_suppressed
    }

    pub(crate) fn effective(self) -> bool {
        self.amount > 0 && self.unprotected() && self.guard == GuardResult::None
    }

    pub fn is_damage(self) -> bool {
        (self.hp_change < 0 || self.reaction_forced)
            && !self.nullified()
            && self.protection != HitProtection::Avoided
    }

    pub(crate) fn blocked(self) -> bool {
        matches!(self.guard, GuardResult::Blocked { .. })
    }

    /// Damage applied through guard, including a guard break.
    pub fn is_unblocked_damage(self) -> bool {
        self.is_damage() && !self.blocked()
    }

    pub fn suppresses_reaction(self) -> bool {
        !self.is_damage() || self.protection != HitProtection::None || self.reaction_suppressed
    }
}

const BASE_CRITICAL_CHANCE: i32 = 1;
const LUCK_PER_CRITICAL_POINT: i32 = 20;
const CRITICAL_CHANCE_SPREAD: u16 = 4;
const VARIANCE_SPREAD: i16 = 5;

fn percentage(amount: i64, percent: i64) -> i64 {
    amount.saturating_mul(percent) / 100
}

/// Truncate each enabled multiplier separately in the listed order.
fn scaled(mut amount: i64, modifiers: &[(bool, i64, i64)]) -> i64 {
    for &(enabled, numerator, denominator) in modifiers {
        if enabled {
            amount = amount.saturating_mul(numerator) / denominator;
        }
    }
    amount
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
    let strike =
        owner.side == crate::Side::Party && owner.equipment.contact.technique_balance >= 100;
    amount + if strike { percentage(amount, 5) } else { 0 }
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
    (amount, charge != 0 || species_match)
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

/// Inputs captured at contact, before a hit can change the participants' state.
#[derive(Clone, Copy)]
pub(crate) struct HitContext {
    pub activity: Activity,
    pub power: u16,
    pub available: [u8; 2],
    pub incoming: [f32; 3],
    pub mode: ContactMode,
    pub element: Option<Element>,
    pub scale: BattleDamageScale,
}

impl HitContext {
    /// Calculate magnitude and consume ordinary magic guarding. Damage truncates each integer
    /// stage; physical hit power follows accuracy and criticals, while magic hit power
    /// precedes resistance. Fixed power skips statistics, criticals and variance, but
    /// physical hits still receive progression, charge, elemental and species bonuses.
    fn calculate_amount(
        self,
        rule: HitRule,
        owner: &Actor,
        target: &mut Actor,
        roll: &mut dyn FnMut(Draw) -> u16,
    ) -> (i64, bool, bool) {
        use Condition::*;
        let physical = rule.kind != DamageKind::Magic;
        let atk = &owner.equipment.damage;
        let def = &target.equipment.damage;
        let attacking = owner.conditions.effective();
        let defending = target.conditions.effective();
        let protected = attacking.intersects(crate::conditions::PROTECTION);
        let strength = i64::from(self.power);
        let power = |value| match rule.power {
            Power::Percent(percent) => percentage(value, i64::from(percent)),
            _ => value,
        };
        let stats = &target.equipment.stats;
        let attack_adj = owner.combat_adjustments;
        let defense_adj = target.combat_adjustments;
        let mut critical = false;
        let amount = if let Power::Fixed(amount) = rule.power {
            let amount = i64::from(amount);
            if physical {
                amount
            } else {
                let mitigation = 100 - 20 * i64::from(defending.contains(MagicDefenseUp))
                    + 20 * i64::from(defending.contains(MagicDefenseDown));
                guard::soften_magic(target, (amount * mitigation + 50) / 100)
            }
        } else {
            let mut base = if physical {
                let stat = |value: i32, parts: i32, extra: i8, modifier| {
                    adjusted(
                        i64::from(value) + i64::from(value / parts) * i64::from(extra),
                        modifier,
                    )
                };
                let attack = owner
                    .conditions
                    .attack_with_conditions(physical_attack(owner, rule.kind));
                let defense = target.conditions.defense_with_conditions(stats.defense);
                let attack = stat(attack, 4, attack_adj.attack_quarters, attack_adj.attack);
                let defense = stat(defense, 8, defense_adj.defense_eighths, defense_adj.defense);
                let accuracy = physical_accuracy(owner, target, attacking);
                let evasion = target.conditions.evasion_with_conditions(stats.evasion);
                let accuracy_percent = if self.activity == Activity::Stunned {
                    100
                } else {
                    90 + ((accuracy - i64::from(evasion) - 5) >> 1).clamp(-10, 10)
                };
                let base = percentage(((attack >> 1) - defense).max(1), strength);
                let attacking_alone = atk.alone && self.available[owner.side as usize] == 1;
                let defending_alone = def.alone && self.available[target.side as usize] == 1;
                scaled(
                    vary(base, roll),
                    &[
                        (attacking.contains(Flare), 12, 10),
                        (defending.contains(Guard), 10, 12),
                        (protected, 80, 100),
                        (atk.physical_damage_boost, 110, 100),
                        (def.physical_damage_reduction, 90, 100),
                        (rule.arte && atk.physical_arte_boost, 120, 100),
                        (attacking_alone, 12, 10),
                        (defending_alone, 10, 12),
                        (true, accuracy_percent, 100),
                    ],
                )
            } else {
                let intelligence = proficient(
                    owner.equipment.stats.intelligence,
                    i64::from(owner.proficiency),
                );
                let intelligence =
                    power(adjusted(i64::from(intelligence), attack_adj.intelligence));
                let bonus = match stats.level {
                    0 => 0,
                    level => roll(Draw::MagicResistance) % u16::from(level),
                };
                let resistance = (i64::from(stats.intelligence) >> 3) + i64::from(bonus);
                let resistance = adjusted(resistance, defense_adj.intelligence);
                let base = percentage(intelligence - resistance, strength);
                let magic_up = match owner.conditions.magnitude(MagicAttackUp) {
                    // Intrinsic and equipment flags have no timed magnitude.
                    0 => i64::from(resonance_content::battle_conditions::MAGIC_ATTACK_UP_PERCENT),
                    percent => i64::from(percent),
                };
                scaled(
                    base,
                    &[
                        (atk.magic_damage_boost, 110, 100),
                        (attacking.contains(MagicAttackUp), 100 + magic_up, 100),
                        (attacking.contains(MagicAttackDown), 10, 12),
                        (defending.contains(MagicDefenseDown), 12, 10),
                        (defending.contains(MagicDefenseUp), 10, 12),
                        (protected, 80, 100),
                    ],
                )
            };
            if physical || owner.equipment.recovery.lucky {
                let luck = owner.equipment.luck.saturating_sub(target.equipment.luck);
                let chance = (BASE_CRITICAL_CHANCE
                    + i32::from(luck) / LUCK_PER_CRITICAL_POINT
                    + i32::from(atk.critical_chance_bonus)
                    + i32::from(roll(Draw::CriticalChance) % CRITICAL_CHANCE_SPREAD))
                .clamp(0, 100);
                critical = i32::from(roll(Draw::Critical) % 100) < chance
                    || (physical && atk.physical_counter && self.activity == Activity::Action);
                if critical {
                    base += base >> 1;
                }
            }
            if physical {
                power(base)
            } else {
                vary(strike_bonus(owner, guard::soften_magic(target, base)), roll)
            }
        };
        let (mut amount, boosted) = if physical {
            physical_bonuses(owner, target.species, self.element, amount)
        } else {
            (amount, false)
        };
        if target.equipment.damage.damage_reduction {
            amount -= percentage(amount, 10);
        }
        (amount.clamp(0, i64::from(i32::MAX)), critical, boosted)
    }

    pub(crate) fn resolve(
        self,
        rule: HitRule,
        owner: &Actor,
        target: &mut Actor,
        roll: &mut dyn FnMut(Draw) -> u16,
    ) -> (HitResult, Option<ConditionLabel>) {
        let mode = self.mode;
        let element = self.element;
        let unison = matches!(mode, ContactMode::Unison { .. });
        let held = matches!(
            mode,
            ContactMode::Captured | ContactMode::Unison { held: true, .. }
        );
        let single_point = target.one_damage_per_hit;
        let maximum = if single_point { 1 } else { i64::from(i32::MAX) };
        let contact_amount = |amount: i64| amount.clamp(1, maximum) as i32;
        let hp_before = target.hp;
        let mut affinity = target.affinity(element);
        if unison && affinity == Affinity::Absorb {
            affinity = Affinity::Normal;
        }
        // Physical hits can strip either stance. Magic retains its own ordinary
        // guard mitigation and can still be defended with a special guard.
        if rule.bypass_guard && rule.kind != DamageKind::Magic {
            target.guard.active = false;
        }
        let (mut amount, critical, boosted) = self.calculate_amount(rule, owner, target, roll);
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
            affinity,
            reaction_suppressed: rule.suppress_reaction,
            ..Default::default()
        };
        if hit.nullified() {
            if affinity == Affinity::Absorb {
                hit.amount = contact_amount(self.scale.apply(amount));
                if hp_before > 0 {
                    target.recover_flat_hp(hit.amount);
                }
                hit.hp_change = target.hp - hp_before;
            }
            return (hit, None);
        }

        let overlimit = target.overlimit.is_active();
        let (protection, shift) = target.reaction.protection.hit(
            target.side,
            target.reaction.stagger.window != 0 || mode == ContactMode::DeferredGetUp,
            rule.hits_down,
        );
        let special_guard = target.guard.active && target.guard.kind == GuardKind::Special;
        let force_reaction = rule.force_reaction && !single_point && !overlimit && !special_guard;
        let avoids = !unison && protection == HitProtection::Avoided;
        let traits = target.equipment.damage;
        let nullified = !avoids && traits.nullify_damage && roll(Draw::Avoidance) % 100 < 5;
        let mut label = nullified.then_some(ConditionLabel::ExSkillEffect);
        if avoids || (nullified && !unison) {
            hit.protection = HitProtection::Avoided;
            if force_reaction {
                hit.amount = contact_amount(self.scale.apply(amount));
                hit.critical = critical;
                hit.boosted = boosted;
                hit.clear_protection(target, true);
            }
            return (hit, label);
        }

        if element.is_some()
            && traits.elemental_damage_reduction
            && roll(Draw::ElementalReduction) % 100 < 5
        {
            amount /= 2;
            label = Some(ConditionLabel::ExSkillEffect);
        }
        hit.protection = protection;
        amount = if overlimit {
            // Over Limit uses the stance only for mitigation, skipping pressure and breaks.
            percentage(amount, guard::percentage(owner, target, rule.kind).min(50))
        } else {
            amount >> shift
        };
        label = hit
            .defend(rule, owner, target, self, &mut amount, roll)
            .or(label);
        if matches!(mode, ContactMode::Unison { bonus: true, .. }) {
            amount += amount / 10;
        }
        amount = self.scale.apply(amount);
        let low_hp_guard = traits.low_hp_special_guard
            && matches!(hit.guard, GuardResult::Blocked { special: true, .. })
            && target.hp_percent() <= 10;
        let small_hit =
            traits.suppress_small_hits && amount < i64::from(target.equipment.max_hp) / 100;
        if !unison && (low_hp_guard || small_hit) {
            hit.protection = HitProtection::Avoided;
            if hit.guard == GuardResult::Broken {
                hit.guard = GuardResult::None;
            }
            return (hit, label);
        }
        hit.amount = contact_amount(amount);
        let survives = rule.prevents_defeat || (traits.special_guard_survival && special_guard);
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
        if target.hp == 0 || unison {
            hit.clear_protection(target, unison);
        }
        if !held && hit.is_unblocked_damage() && target.hp > 0 {
            if !hit.reaction_suppressed || !target.guard.active {
                label = rule
                    .condition
                    .and_then(|condition| target.contact_ailment(condition, roll))
                    .or(label);
            }
            if !hit.suppresses_reaction() && target.time_stop == 0 {
                let received = &mut target.reaction.stagger.received;
                *received = received.saturating_add(rule.stagger);
            }
        }
        // Keep HP mitigation, condition eligibility and stagger decisions already made.
        if force_reaction {
            hit.clear_protection(target, true);
        }
        (hit, label)
    }
}

impl HitResult {
    /// Defensive checks run before pressure. Party auto-guard and stability can
    /// consume draws even when armor will take the contact instead of the stance.
    fn defend(
        &mut self,
        rule: HitRule,
        owner: &Actor,
        target: &mut Actor,
        context: HitContext,
        amount: &mut i64,
        roll: &mut dyn FnMut(Draw) -> u16,
    ) -> Option<ConditionLabel> {
        let overlimit = target.overlimit.is_active();
        let armor = &target.reaction.armor;
        let armored = target.time_stop == 0 && armor.received < armor.threshold;
        let mut label = None;
        let mut stable = false;
        if !overlimit && self.protection == HitProtection::None && !target.guard.active {
            if !rule.bypass_guard
                && rule.kind != DamageKind::Magic
                && target.time_stop == 0
                && (target.control != crate::Control::Enemy || !armored)
            {
                guard::attempt(target, context.activity, || roll(Draw::AutoGuard));
            }
            stable = !target.guard.active && context.stability(target, rule.kind, roll, &mut label);
        }
        if armored {
            let armor = &mut target.reaction.armor;
            armor.received = armor
                .received
                .saturating_add(rule.armor_damage)
                .min(armor.threshold);
        }
        if (overlimit || stable || armored) && self.protection == HitProtection::None {
            self.protection = HitProtection::Armored;
        }
        if self.unprotected() {
            self.guard =
                guard::resolve_from(owner, target, rule, self.affinity, context.incoming, amount);
        }
        label
    }
}

impl HitContext {
    /// Deterministic stability wins before the optional physical/elemental skill roll.
    fn stability(
        self,
        target: &Actor,
        kind: DamageKind,
        roll: &mut dyn FnMut(Draw) -> u16,
        label: &mut Option<ConditionLabel>,
    ) -> bool {
        let element = self.element;
        let traits = &target.equipment.damage;
        let running = target.movement.locomotion == crate::Locomotion::Run;
        let charged = target.control_ex_state.charge.charged();
        if traits.stability
            || (traits.run_magic_stability && kind == DamageKind::Magic && running)
            || (traits.charged_run_stability && charged && running)
            || (traits.charged_neutral_stability && charged && element.is_none())
            || (traits.casting_stability
                && matches!(self.activity, Activity::Casting { held: false }))
            || (traits.stored_spell_stability && element.is_some() && target.stored_spell.is_some())
        {
            return true;
        }
        let stable = ((traits.physical_stability && kind != DamageKind::Magic)
            || (traits.elemental_stability && element.is_some()))
            && roll(Draw::Stability) % 100 < 10;
        if stable {
            *label = Some(ConditionLabel::ExSkillEffect);
        }
        stable
    }
}

#[cfg(test)]
pub(crate) fn damage_result(amount: i32) -> HitResult {
    HitResult {
        amount,
        hp_change: -amount,
        ..Default::default()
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
    use resonance_content::{observe, scenarios};

    scenarios! {
        element_selection_preserves_explicit_neutral_and_override_priority(
            owner = actor(side); side in [Side::Party, Side::Enemy]
        ) {
            {
                use Element::{Fire, Ice, Water, Wind};
                use HitElement::{Inherited, Neutral};
            } => [resolve_element(Inherited, owner) => None];
            { owner.equipment.base_element = Some(Fire); }
                => [resolve_element(Inherited, owner) => Some(Fire)];
            { owner.elements.enchantment = Some(Water); }
                => [resolve_element(Inherited, owner) => Some(Water)];
            { owner.elements.action = Some(Wind); }
                => [resolve_element(Inherited, owner) => Some(Wind),
                    resolve_element(Neutral, owner) => None,
                    resolve_element(HitElement::Element(Ice), owner) => Some(Ice)];
            {
                owner.elements.action = None;
                owner.elements.enchantment = None;
            } => [resolve_element(Inherited, owner) => Some(Fire)];
        }
        hourglass_stop_keeps_damage_but_prevents_guard_and_reaction(
            c = Combat::new(Slash, Fixed(8))
        ) {
            {
                c.target.control = Control::Enemy;
                c.target.guard.enemy_chance = 100;
                c.target.guard.break_pressure = 10;
                c.target.time_stop = u16::MAX;
                c.random = Some(Random::new(1));
                let hit = c.strike().hit;
            } => [hit.hp_change => -8, !c.target.guard.active,
                  c.respond(hit, &actor(Side::Enemy), [0.; 3]).is_none()];
        }
    }

    #[test]
    fn armor_takes_hits_before_guarding_and_exposes_the_following_contact() {
        let mut c = Combat::new(Slash, Fixed(8));
        c.target.guard.reduction = 75;
        c.target.guard.break_pressure = 10;
        c.target.reaction.armor.threshold = 2;
        c.rule.armor_damage = 1;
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
        c.rule.armor_damage = 10;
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
        c.attacks(200, 0, 200);
        c.health(1000);
        for (kind, lucky) in [(Slash, false), (Magic, true), (Magic, false)] {
            c.rule.kind = kind;
            c.owner.equipment.recovery.lucky = lucky;
            for power in [Normal, Percent(150), Fixed(40)] {
                c.rule.power = power;
                let ordinary = c.probe();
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
        c.attacks(200, 25, 0);
        c.target.hp = 1000;
        for (bonus, chance, roll, critical) in [
            (0, 0, 0, true),
            (0, 0, 1, false),
            (0, 3, 3, true),
            (0, 3, 4, false),
            (25, 0, 25, true),
            (25, 0, 26, false),
            (100, 0, 99, true),
        ] {
            c.owner.equipment.damage.critical_chance_bonus = bonus;
            c.rolls = vec![(Critical, roll), (CriticalChance, chance)];
            assert_eq!(c.probe().critical, critical, "{bonus} {chance} {roll}");
        }
        c.owner.equipment.damage.critical_chance_bonus = 0;
        c.owner.equipment.stats.intelligence = 100;
        let low = (-4i16) as u16;
        for kind in [Slash, Magic] {
            c.rule.kind = kind;
            for (v, amount) in [(low, 96), (0, 100), (4, 104)] {
                c.rolls = vec![(Variance, v)];
                assert_eq!(c.probe().amount, amount, "{kind:?} {v}");
            }
        }

        // Odd attack, chain strength, accuracy and hit power each truncate separately.
        c.attacks(301, 100, 100);
        c.target.equipment.stats.defense = 50;
        c.target.equipment.stats.evasion = 85;
        c.rule.kind = Slash;
        c.rule.power = Percent(130);
        c.context.power = 85;
        c.context.available = [1; 2];
        for (activity, variance, critical, expected) in [
            (Activity::Idle, low, 99, 98),
            (Activity::Stunned, low, 99, 105),
            (Activity::Idle, 4, 0, 161),
            (Activity::Stunned, 4, 0, 171),
        ] {
            c.context.activity = activity;
            c.rolls = vec![(Variance, variance), (Critical, critical)];
            assert_eq!(
                c.probe().amount,
                expected,
                "{activity:?} {variance} {critical}"
            );
        }
    }

    #[test]
    fn weapon_species_bonus_affects_only_matching_physical_targets() {
        use crate::Species::{Beast, Undead};
        let mut c = Combat::new(Slash, Normal);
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
            c.attacks(base * 2, 25, base);
            c.owner.equipment.stats.thrust = base * 2;
            for kind in [Slash, Thrust, Magic] {
                c.rule.kind = kind;
                for species in [None, Some(Undead), Some(Beast)] {
                    c.owner.equipment.damage.weapon_species = species;
                    let boosted = species == Some(Undead) && kind != Magic;
                    let hit = c.probe();
                    observe!(format_args!("{base} {power:?} {kind:?} {species:?}");
                        hit.boosted => boosted;
                        hit.amount => if boosted { matching } else { ordinary };
                    );
                }
            }
        }
    }

    scenarios! {
        physical_guard_reduces_damage_and_stagger_until_it_breaks(
            c = Combat::new(Slash, Fixed(80));
            (active, enabled, breaks, result, amount, stagger) in [
                (false, true, false, GuardResult::None, 80, 5),
                (true, true, false, GuardResult::FIRST_BLOCK, 20, 0),
                (true, true, true, GuardResult::Broken, 80, 5),
                (true, false, false, GuardResult::None, 80, 5),
            ]
        ) {
            {
                c.health(500);
                c.target.guard.reduction = 75;
                c.target.guard.break_pressure = 10;
                c.target.guard.active = active;
                c.rule.bypass_guard = !enabled;
                c.rule.breaks_guard = breaks;
                c.rule.guard_pressure = 1;
                c.rule.stagger = 5;
                let hit = c.strike().hit;
            } => [
                hit.guard => result, hit.amount => amount, hit.hp_change => -amount,
                c.target.hp => 500 - amount, c.target.guard.active => hit.blocked(),
                !hit.critical, c.target.reaction.stagger.received => stagger,
            ];
        }
        magic_consumes_normal_guard_but_special_guard_still_blocks(
            c = Combat::new(Magic, power); power in [Normal, Fixed(200)]
        ) {
            {
                c.attacks(0, 0, 200);
                c.target.hp = 1000;
                c.target.guard.break_pressure = 10;
                c.guard(Some(GuardKind::Normal));
                let mut ordinary = c.clone();
                let hit = ordinary.strike().hit;
            } => [hit.amount => 100, !ordinary.target.guard.active, hit.is_unblocked_damage(),
                  !matches!(hit.guard, GuardResult::Blocked { special: true, .. })];
            {
                c.guard(Some(GuardKind::Special));
                let hit = c.strike().hit;
            } => [hit.amount => 40, c.target.guard.active, !hit.is_unblocked_damage(),
                  matches!(hit.guard, GuardResult::Blocked { special: true, .. })];
        }
        bypass_guard_distinguishes_physical_hits_from_magic(
            c = Combat::defending(kind, Fixed(20));
            (kind, stance, suppress, amount, guard, active) in [
                (Slash, GuardKind::Normal, false, 20, GuardResult::None, false),
                (Slash, GuardKind::Special, false, 20, GuardResult::None, false),
                (Slash, GuardKind::Special, true, 0, GuardResult::None, false),
                (Magic, GuardKind::Normal, false, 10, GuardResult::None, false),
                (Magic, GuardKind::Special, false, 4, GuardResult::SPECIAL_BLOCK, true),
            ]
        ) {
            {
                c.target.control = Control::Auto;
                c.target.equipment.max_hp = 5000;
                c.guard(Some(stance));
                c.target.guard.auto_chance = 100;
                c.target.equipment.damage.suppress_small_hits = suppress;
                c.rule.bypass_guard = true;
                let hit = c.strike().hit;
            } => [hit.amount => amount, hit.guard => guard, c.target.guard.active => active];
        }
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
        for (casting, level, balance, variance, expected) in [
            (0, 10, 0, 0, 1),
            (100, 10, 0, 0, 281),
            (100, 30, 0, 0, 261),
            (100, 10, 100, low, 283),
        ] {
            let mut probe = c.clone();
            probe.owner.casting_state.power_percent = casting;
            probe.target.equipment.stats.level = level;
            probe.owner.equipment.contact.technique_balance = balance;
            probe.rolls.push((Draw::Variance, variance));
            assert_eq!(
                probe.strike().hit.amount,
                expected,
                "{casting} {level} {balance} {variance}"
            );
        }
        c.owner.attack_power = 10;
        c.owner.casting_state.power_percent = 200;
        c.context.power = 10;
        assert_eq!(c.probe().amount, 281 * 2);
        c.context.power = 200;
        c.owner.equipment.damage.magic_damage_boost = true;
        let boosted = c.probe();
        assert_eq!(boosted.amount, 618);
        c.context.scale.divide = true;
        assert_eq!(c.strike().hit.amount, boosted.amount / 2);
        c.context.scale.divide = false;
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
            let hit = c.probe();
            assert_eq!((hit.amount, hit.hp_change), (amount, change));
            let mut armored = c.clone();
            armored.target.one_damage_per_hit = true;
            armored.target.reaction.armor.threshold = 5;
            armored.rule.force_reaction = true;
            let hit = armored.strike().hit;
            observe!(
                (hit.amount, hit.hp_change) => (amount.min(1), change.signum()),
                !hit.reaction_forced,
            );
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
            c.attacks(i32::MAX, 0, i32::MAX);
            c.owner.proficiency = u8::MAX;
            c.owner.attack_power = u16::MAX;
            c.context.power = u16::MAX;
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
        use crate::RecoveryKind::{Hp, Tp};
        let after = |target: &Actor, kind, amount| {
            let mut probe = target.clone();
            let cue = probe.recover_percent(crate::ActorId(0), kind, amount, true);
            let crate::Cue::Recovered { nominal, .. } = cue else {
                panic!("missing recovery cue")
            };
            let value = match kind {
                Hp => probe.hp,
                Tp => i32::from(probe.tp),
            };
            (value, nominal)
        };
        assert_eq!(after(&target, Hp, 50), (100_010, 100_000));
        assert_eq!(after(&target, Tp, 50), (i32::from(u16::MAX), 32_767));
        target.equipment.recovery.boost = true;
        assert_eq!(after(&target, Hp, 50), (120_010, 120_000));
        target.equipment.max_hp = i32::MAX;
        assert_eq!(after(&target, Hp, i32::MAX), (i32::MAX, i32::MAX));
        for amount in [i32::MAX, -1] {
            target.recover_flat_hp(amount);
            target.recover_flat_tp(amount);
            assert_eq!(target.vitals(), (i32::MAX, u16::MAX));
        }
    }
}
