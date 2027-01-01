//! Live condition layers, stat modifiers, and expiry clocks.
//! Save-format conversion belongs to the game. Availability and enchantment remain actor state.
use crate::{Actor, ActorId, Battle, Cue, Element, Ex, ExSet, HitCondition, damage::Draw};

use Condition::*;
use resonance_content::battle_conditions::{
    ANTI_MAGIC_REMOVALS, MAGIC_ATTACK_UP_PERCENT, STAT_PENALTIES,
};
pub use resonance_content::battle_conditions::{
    Buff, Condition, ConditionSet, Cure, MAGICAL_AILMENTS, PHYSICAL_AILMENTS, POISON,
    STAT_CONDITIONS,
};

pub(crate) const PROTECTION: ConditionSet =
    ConditionSet::of(&[PhysicalProtection, MagicalProtection]);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Layers {
    pub base: ConditionSet,
    pub intrinsic: ConditionSet,
    pub equipment_overlay: ConditionSet,
    pub immunity: ConditionSet,
}

/// Percentages rebuilt from equipped properties, independently of condition layers and
/// clocks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GearRegeneration {
    pub hp_percent: u8,
    pub tp_percent: u8,
}

/// Mutable conditions own their complete lifetime and magnitude.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ActiveEffect {
    pub condition: Condition,
    pub remaining: Option<u32>,
    pub magnitude: i16,
}

/// Persistent poison keeps its clock while cured, but only pulses when active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct PeriodicEffect {
    pub condition: Condition,
    pub remaining: u32,
    pub period: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Conditions {
    effects: Vec<ActiveEffect>,
    periodic: Vec<PeriodicEffect>,
    // Poison has no expiry. Persistent applications rearm on a longer cycle.
    persistent_poison: ConditionSet,
    // Keep hot membership tests independent of clock scans. Only set_effect
    // and remove change the base mask and its corresponding ordered records.
    layers: Layers,
    profile_intrinsic: ConditionSet,
    profile_immunity: ConditionSet,
    gear_regeneration: GearRegeneration,
}

const POISON_INTERVAL: u32 = 30;
const POISON_CYCLE: u32 = 300;
const PERSISTENT_POISON_CYCLE: u32 = 360;
const REGENERATION_INTERVAL: u32 = 361;
const REGENERATION: ConditionSet = ConditionSet::of(&[RegenerateHp, RegenerateTp]);
const PERIODIC: ConditionSet = POISON.union(REGENERATION);
const DEFAULT_STAT_CONDITION_DURATION: u32 = 1800;
const DEFAULT_STAT_PERCENT: i16 = 10;
const ACCURACY_CONDITIONS: ConditionSet = ConditionSet::of(&[AccuracyUp, AccuracyDown]);
/// Check paralysis before admitting grounded controls.
///
/// Grounded paralysis uses a percentage chance reduced by luck.
/// Airborne actors and actors without paralysis keep control.
pub(crate) fn paralysis_controller_roll(actor: &Actor, random: &mut crate::state::Random) -> bool {
    if !actor.conditions.effective().contains(Paralysis) || actor.airborne() {
        return false;
    }
    let chance = 100 - (i32::from(actor.equipment.luck) >> 2);
    let roll = i32::from(random.next_u16() % 100);
    roll < chance
}

/// Condition labels last 45 updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionLabel {
    StatUp(Condition),
    Drain(crate::RecoveryKind),
    RecoverDown,
    StatusCancel,
    StatusUp,
    SpeedUp,
    StatusSet,
    SummonAccuracyUp,
    SummonMagicUp,
    Applied,
    StatusDown,
    /// An EX skill activated.
    ExSkillEffect,
    /// Equipment supplied the effect without an equivalent EX skill.
    EquipmentEffect,
    /// Revive rescued the actor from a lethal hit.
    Revive,
    /// A one-use revival has been granted.
    RevivalEffect,
}

pub(crate) enum AilmentRoll {
    Apply,
    Resisted(ConditionLabel),
    Miss,
}

impl Actor {
    /// Only newly installed effects use the recipient's current EX duration.
    pub fn reload_layers(&mut self, layers: Layers) {
        self.conditions.reload_layers(layers, self.equipment.ex);
    }

    /// Scripted changes and seals use the specified strength even with Boost.
    pub(crate) fn apply_script_stat(
        &mut self,
        condition: Condition,
        value: i16,
        duration: u32,
    ) -> bool {
        self.conditions
            .apply_stat_condition(condition, value, duration, false, self.equipment.ex)
    }

    pub(crate) fn condition_label(&self, actor: ActorId, kind: ConditionLabel) -> Cue {
        Cue::ConditionLabel {
            actor,
            kind,
            position: self.condition_label_origin(),
        }
    }

    /// EX guards precede the chance roll. Contact checks ordinary immunity up front
    /// and adjusts for luck; direct attacks check immunity when applying the effect.
    fn ailment_roll(
        &self,
        condition: Condition,
        chance: u8,
        contact: bool,
        roll: &mut dyn FnMut(Draw) -> u16,
    ) -> AilmentRoll {
        use AilmentRoll::*;
        if contact && chance == 0 {
            return Miss;
        }
        if (self.has_ex(Ex::PhysicalAilmentGuard) && PHYSICAL_AILMENTS.contains(condition))
            || (self.has_ex(Ex::MagicalAilmentGuard) && MAGICAL_AILMENTS.contains(condition))
        {
            return Resisted(ConditionLabel::ExSkillEffect);
        }
        let mut chance = i32::from(chance);
        if contact {
            if self.conditions.rejects(condition, self.equipment.ex)
                || (condition == Sleep && self.reaction.stun.resistance >= 100)
            {
                return Miss;
            }
            chance = chance * (100 - i32::from(self.equipment.luck) / 20) / 100;
        }
        if i32::from(roll(Draw::Ailment) % 100) >= chance {
            return Miss;
        }
        if PHYSICAL_AILMENTS.contains(condition) {
            let label = if self.has_ex(Ex::AilmentResistance) {
                ConditionLabel::ExSkillEffect
            } else if self.conditions.effective().contains(AilmentResistance) {
                ConditionLabel::EquipmentEffect
            } else {
                return Apply;
            };
            if roll(Draw::AilmentResistance) % 100 < 20 + self.equipment.luck / 10 {
                return Resisted(label);
            }
        }
        Apply
    }
    pub(crate) fn contact_ailment(
        &mut self,
        hit: HitCondition,
        roll: &mut dyn FnMut(Draw) -> u16,
    ) -> Option<ConditionLabel> {
        match self.ailment_roll(hit.condition, hit.chance, true, roll) {
            AilmentRoll::Miss => None,
            AilmentRoll::Resisted(label) => Some(label),
            AilmentRoll::Apply => self.apply_rolled_ailment(hit.condition, hit.value, false),
        }
    }
}

impl Battle {
    /// Mithos and Acid Rain use a fixed chance.
    pub(crate) fn roll_direct_ailment(
        &mut self,
        target: ActorId,
        condition: Condition,
        chance: u8,
    ) -> AilmentRoll {
        if self.is_captured(target) {
            return AilmentRoll::Miss;
        }
        self.actors[target].ailment_roll(condition, chance, false, &mut |_| self.random.next_u16())
    }
}

// Cancelling pairs consume the existing effect instead of applying the opposite.
// Accuracy keeps both lifetimes. Magic modifiers stack independently.
const OPPOSING_STATS: [ConditionSet; 3] = [
    ConditionSet::of(&[AttackUp, AttackDown]),
    ConditionSet::of(&[DefenseUp, DefenseDown]),
    ConditionSet::of(&[ShortChant, LongChant]),
];
const ENCHANTMENT: ConditionSet = ConditionSet::of(&[Quartz, Enchanted]);

impl Conditions {
    /// Imported conditions and successful hits enter through the same clock policy.
    fn apply_initial(&mut self, condition: Condition, persistent: bool, resistance: u8, ex: ExSet) {
        let (ticks, magnitude) = match condition {
            Sleep => (Some(crate::stun::duration(self)), 0),
            Paralysis | Heavy => (Some(600), 0),
            Flare | Guard | Acuity | Quartz => (Some(1200), 0),
            PhysicalBarrier | MagicalBarrier | RecoveryDown => (Some(900), 0),
            c if c == HolySong || STAT_CONDITIONS.contains(c) => {
                let strength = match c {
                    MagicAttackUp => i16::from(MAGIC_ATTACK_UP_PERCENT),
                    c if STAT_PENALTIES.contains(c) => -DEFAULT_STAT_PERCENT,
                    _ => DEFAULT_STAT_PERCENT,
                };
                (Some(DEFAULT_STAT_CONDITION_DURATION), strength)
            }
            _ => (None, 0),
        };
        if persistent && POISON.contains(condition) {
            self.persistent_poison.insert(condition);
        }
        let remaining = match condition {
            // Sleep is always timed. Resistance applies after duration extension.
            Sleep => ticks.map(|n| {
                let n = Self::duration(n, ex);
                n - n * u32::from(resistance) / 100
            }),
            _ if persistent => None,
            _ => ticks.map(|n| Self::duration(n, ex)),
        };
        self.set_effect(ActiveEffect {
            condition,
            remaining,
            magnitude,
        });
    }

    pub fn new(layers: Layers) -> Self {
        let mut conditions = Self::default();
        conditions.reload_layers(layers, ExSet::default());
        conditions
    }

    pub fn active_effects(&self) -> &[ActiveEffect] {
        &self.effects
    }
    pub fn periodic_effects(&self) -> &[PeriodicEffect] {
        &self.periodic
    }
    fn effect(&self, conditions: ConditionSet) -> Option<&ActiveEffect> {
        self.effects
            .iter()
            .find(|e| conditions.contains(e.condition))
    }
    pub fn remaining(&self, condition: Condition) -> Option<u32> {
        self.effect(condition.into())?.remaining
    }
    pub fn magnitude(&self, condition: Condition) -> i16 {
        self.magnitude_of(condition.into())
    }
    fn magnitude_of(&self, flags: ConditionSet) -> i16 {
        self.effect(flags).map_or(0, |e| e.magnitude)
    }
    pub fn base(&self) -> ConditionSet {
        self.layers.base
    }
    /// Item hints inspect removable ailments, never equipment or forced layers.
    pub fn needs_cure(&self, cure: Cure) -> bool {
        cure.eligible_base(self.base())
    }
    pub(crate) fn needs_buff(&self, buff: Buff) -> bool {
        let (condition, _, _) = buff.effect(false);
        !self.immunity().contains(condition) && !self.effective().contains(condition)
    }
    fn permanent(&self) -> ConditionSet {
        self.profile_intrinsic
            .union(self.layers.intrinsic)
            .union(self.layers.equipment_overlay)
    }
    pub fn effective(&self) -> ConditionSet {
        self.base().union(self.permanent())
    }
    pub fn immunity(&self) -> ConditionSet {
        self.profile_immunity.union(self.layers.immunity)
    }
    /// Mutable ailments and gear-owned layers. Profile traits survive their replacement.
    pub fn layers(&self) -> Layers {
        self.layers
    }
    pub fn arte_queue_allowed(&self) -> bool {
        !self.effective().contains(Curse)
    }
    pub fn gear_regeneration(&self) -> GearRegeneration {
        self.gear_regeneration
    }
    pub fn reload_gear_regeneration(&mut self, value: GearRegeneration) {
        self.gear_regeneration = value;
    }
    /// Install the actor's profile once during preparation. Initial ailments are mutable;
    /// intrinsic traits and immunities remain independent of equipment changes.
    pub fn initialize_profile(
        &mut self,
        initial: ConditionSet,
        intrinsic: ConditionSet,
        immunity: ConditionSet,
        ex: ExSet,
    ) {
        self.profile_intrinsic = intrinsic;
        self.profile_immunity = immunity;
        self.reload_layers(
            Layers {
                base: self.base().union(initial),
                ..self.layers
            },
            ex,
        );
    }

    /// Keep retained mutable effects intact; equipment never becomes mutable state.
    pub fn reload_layers(&mut self, layers: Layers, ex: ExSet) {
        let base = self.base();
        let removed = base.without(layers.base);
        if !removed.is_empty() {
            self.persistent_poison = self.persistent_poison.without(removed);
            self.remove(removed);
        }
        for condition in layers.base.without(base).iter() {
            self.apply_initial(condition, false, 0, ex);
        }
        debug_assert_eq!(self.layers.base, layers.base);
        self.layers = layers;
        self.sync_periodic();
    }

    // Accuracy's two flags have independent lifetimes but one signed amount.
    fn share_accuracy(&mut self, changed: ConditionSet, value: i16) {
        if !changed.intersects(ACCURACY_CONDITIONS) {
            return;
        }
        for e in &mut self.effects {
            if ACCURACY_CONDITIONS.contains(e.condition) {
                e.magnitude = value;
            }
        }
    }

    fn install(&mut self, condition: Condition, duration: Option<u32>, magnitude: i16, ex: ExSet) {
        self.set_effect(ActiveEffect {
            condition,
            remaining: duration.map(|ticks| Self::duration(ticks, ex)),
            magnitude,
        });
    }
    fn set_effect(&mut self, mut effect: ActiveEffect) {
        match self
            .effects
            .binary_search_by_key(&effect.condition, |e| e.condition)
        {
            Ok(index) => {
                // A timed refresh cannot end a blessing or persistent ailment.
                effect.remaining = self.effects[index].remaining.and(effect.remaining);
                self.effects[index] = effect;
            }
            Err(index) => {
                self.layers.base.insert(effect.condition);
                self.effects.insert(index, effect);
            }
        }
        self.share_accuracy(effect.condition.into(), effect.magnitude);
        if PERIODIC.contains(effect.condition) {
            self.sync_periodic();
        }
    }
    fn remove(&mut self, conditions: ConditionSet) -> bool {
        let removed = self.base().intersection(conditions);
        self.layers.base = self.layers.base.without(removed);
        self.effects.retain(|e| !removed.contains(e.condition));
        self.share_accuracy(removed, 0);
        // A cured persistent poison can still have a clock when clear_base runs.
        self.sync_periodic();
        removed.intersects(ENCHANTMENT) && !self.effective().intersects(ENCHANTMENT)
    }
    pub(crate) fn clear_stat_changes(&mut self) {
        self.remove(STAT_CONDITIONS);
    }
    pub(crate) fn sleeping(&self) -> bool {
        self.effective().contains(Sleep)
    }
    pub(crate) fn wake(&mut self) {
        if self.base().contains(Sleep) {
            self.remove(Sleep.into());
        }
    }
    pub(crate) fn clear_base(&mut self, keep_petrified: bool) -> bool {
        self.persistent_poison = ConditionSet::EMPTY;
        let retained = if keep_petrified {
            Petrified.into()
        } else {
            ConditionSet::EMPTY
        };
        self.remove(self.base().without(retained))
    }
    pub(crate) fn consume_revive(&mut self) {
        self.remove(Revive.into());
        self.layers.intrinsic = self.layers.intrinsic.without(Revive.into());
        self.profile_intrinsic = self.profile_intrinsic.without(Revive.into());
    }

    pub(crate) fn rejects(&self, condition: Condition, ex: ExSet) -> bool {
        let active = self.effective();
        self.immunity().contains(condition)
            || (condition == Sleep && self.immunity().contains(Stun))
            || ((active.contains(PhysicalProtection) || active.contains(PhysicalBarrier))
                && PHYSICAL_AILMENTS.contains(condition))
            || ((active.contains(MagicalProtection)
                || active.contains(MagicalBarrier)
                || ex.has(Ex::MagicalAilmentGuard))
                && MAGICAL_AILMENTS.contains(condition))
    }
    fn duration(ticks: u32, ex: ExSet) -> u32 {
        if ex.has(Ex::ExtendedConditions) {
            ticks.saturating_add(ticks / 4)
        } else {
            ticks
        }
    }
    #[cfg(test)]
    pub(crate) fn apply_hit(&mut self, hit: HitCondition) -> Option<ConditionLabel> {
        self.apply_ailment(hit.condition, hit.value, false, 0, ExSet::default())
    }

    fn apply_ailment(
        &mut self,
        condition: Condition,
        value: i8,
        persistent: bool,
        resistance: u8,
        ex: ExSet,
    ) -> Option<ConditionLabel> {
        if STAT_CONDITIONS.contains(condition) {
            let duration = (!persistent).then_some(DEFAULT_STAT_CONDITION_DURATION);
            return self
                .apply_stat(condition, value.into(), duration, false, ex)
                .then_some(ConditionLabel::StatusDown);
        }
        if self.rejects(condition, ex) || (condition == Sleep && resistance >= 100) {
            return None;
        }
        self.apply_initial(condition, persistent, resistance, ex);
        Some(if matches!(condition, Weak | Heavy | ReduceItemEffect) {
            ConditionLabel::StatusDown
        } else {
            ConditionLabel::Applied
        })
    }

    pub(crate) fn apply_recovery_down(&mut self, ticks: u32, ex: ExSet) -> bool {
        if self.rejects(RecoveryDown, ex) {
            return false;
        }
        self.install(RecoveryDown, Some(ticks), 0, ex);
        true
    }

    pub fn apply_stat_condition(
        &mut self,
        condition: Condition,
        value: i16,
        duration: u32,
        strength_boost: bool,
        ex: ExSet,
    ) -> bool {
        let duration = if duration == 0 {
            DEFAULT_STAT_CONDITION_DURATION
        } else {
            duration
        };
        self.apply_stat(condition, value, Some(duration), strength_boost, ex)
    }

    pub(crate) fn apply_stat(
        &mut self,
        condition: Condition,
        value: i16,
        duration: Option<u32>,
        strength_boost: bool,
        ex: ExSet,
    ) -> bool {
        if !STAT_CONDITIONS.contains(condition) || self.rejects(condition, ex) {
            return false;
        }
        if let Some(pair) = OPPOSING_STATS
            .into_iter()
            .find(|pair| pair.contains(condition))
        {
            let opposite = pair.without(condition.into());
            if self.effective().intersects(opposite) {
                self.remove(opposite);
                return false;
            }
        }
        let sign = if STAT_PENALTIES.contains(condition) {
            -1
        } else {
            1
        };
        let strength = value.saturating_abs();
        let boost = if strength_boost { strength / 5 } else { 0 };
        let boosted = strength.saturating_add(boost);
        // Accuracy compares the signed unboosted request against the shared amount.
        let magnitude = if ACCURACY_CONDITIONS.contains(condition) {
            let previous = self.magnitude_of(ACCURACY_CONDITIONS);
            if previous.saturating_mul(sign) >= strength {
                previous
            } else {
                sign * boosted
            }
        } else {
            sign * boosted.max(self.magnitude(condition).saturating_abs())
        };
        self.install(condition, duration, magnitude, ex);
        true
    }

    pub(crate) fn bless_stat(&mut self, condition: Condition, amount: u8, ex: ExSet) {
        self.apply_stat(condition, i16::from(amount), None, false, ex);
    }

    pub(crate) fn bless_speed(&mut self) {
        if !self.immunity().contains(MovementBoost) {
            self.install(MovementBoost, None, 0, ExSet::default());
        }
    }

    fn adjusted_stat(&self, base: i32, percent: i32, physical: bool) -> i32 {
        let base = i64::from(base);
        let mut value = (base + base * i64::from(percent) / 100).max(0);
        if physical && self.effective().contains(HolySong) {
            // Equipment and intrinsic status bits have no timed effect carrying a magnitude.
            let bonus = self
                .effect(HolySong.into())
                .map_or(DEFAULT_STAT_PERCENT, |effect| effect.magnitude);
            value += value * i64::from(bonus) / 100;
        }
        value.min(i64::from(i32::MAX)) as i32
    }
    fn physical_stat(&self, base: i32, up: Condition, down: Condition) -> i32 {
        let percent = i32::from(self.magnitude(up)) + i32::from(self.magnitude(down));
        self.adjusted_stat(base, percent, true)
    }
    pub(crate) fn attack_with_conditions(&self, base: i32) -> i32 {
        self.physical_stat(base, AttackUp, AttackDown)
    }
    pub(crate) fn defense_with_conditions(&self, base: i32) -> i32 {
        let halved = self.effective().contains(DefenseHalved);
        self.physical_stat(base >> i32::from(halved), DefenseUp, DefenseDown)
    }
    pub(crate) fn accuracy_with_conditions(&self, base: i32) -> i32 {
        let change = self.magnitude_of(ACCURACY_CONDITIONS);
        self.adjusted_stat(base, i32::from(change), false)
    }
    pub(crate) fn evasion_with_conditions(&self, base: i32) -> i32 {
        self.adjusted_stat(base, i32::from(self.magnitude(EvasionDown)), false)
    }
    /// A spell can remove bonuses that would not justify spending a cure item.
    pub(crate) fn cure_targets(&self, cure: Cure) -> ConditionSet {
        let base = self.base();
        match cure {
            Cure::AntiMagic => base.intersection(ANTI_MAGIC_REMOVALS),
            Cure::All => base.without(ConditionSet::of(&[
                ShortStun,
                AilmentResistance,
                KillHpRecovery,
                KillTpRecovery,
                TpThird,
                TpHalf,
                CastingSpeed,
                MovementBoost,
            ])),
            Cure::Physical | Cure::Ailments => base.intersection(cure.eligible_conditions()),
        }
    }

    /// Remove curable mutable effects. Return whether their enchantment also needs clearing.
    pub(crate) fn cure(&mut self, cure: Cure) -> bool {
        self.remove(self.cure_targets(cure))
    }

    fn sync_periodic(&mut self) {
        let ticking = self
            .effective()
            .union(self.persistent_poison)
            .intersection(PERIODIC);
        // Both existing clocks and the set iterator follow Condition order.
        // Insert only missing grants so retained clocks keep their phase.
        self.periodic.retain(|e| ticking.contains(e.condition));
        for (i, condition) in ticking.iter().enumerate() {
            if self
                .periodic
                .get(i)
                .is_some_and(|e| e.condition == condition)
            {
                continue;
            }
            let (remaining, period) = if POISON.contains(condition) {
                (0, POISON_INTERVAL)
            } else {
                (REGENERATION_INTERVAL, REGENERATION_INTERVAL)
            };
            let clock = PeriodicEffect {
                condition,
                remaining,
                period,
            };
            self.periodic.insert(i, clock);
        }
    }
    fn advance(&mut self, enchantment: &mut Option<Element>) -> ConditionSet {
        let mut expired = ConditionSet::EMPTY;
        for effect in &mut self.effects {
            if let Some(remaining) = &mut effect.remaining {
                if *remaining == 0 {
                    expired.insert(effect.condition);
                } else {
                    *remaining -= 1;
                }
            }
        }
        if expired.contains(Quartz) {
            expired.insert(Enchanted);
        }
        if !expired.is_empty() && self.remove(expired) {
            *enchantment = None;
        }
        if self.periodic.is_empty() {
            return ConditionSet::EMPTY;
        }
        let active = self.effective();
        let persistent = self.permanent().union(self.persistent_poison);
        let mut tick = ConditionSet::EMPTY;
        for effect in &mut self.periodic {
            // Starting and rearming a poison cycle each take one actor visit.
            if effect.remaining == 0 {
                effect.remaining = if persistent.contains(effect.condition) {
                    PERSISTENT_POISON_CYCLE
                } else {
                    POISON_CYCLE
                };
                continue;
            }
            effect.remaining -= 1;
            if !effect.remaining.is_multiple_of(effect.period) || !active.contains(effect.condition)
            {
                continue;
            }
            if !POISON.contains(effect.condition) {
                effect.remaining = effect.period;
            }
            tick.insert(effect.condition);
        }
        // Severe poison suppresses mild poison even between its own pulses.
        if active.contains(PoisonSevere) {
            tick.without(PoisonMild.into())
        } else {
            tick
        }
    }
}

impl Actor {
    pub(crate) fn apply_buff(&mut self, buff: Buff, prolong: bool) -> Option<ConditionLabel> {
        let (condition, duration, element) = buff.effect(prolong);
        if self.conditions.immunity().contains(condition) {
            return None;
        }
        let magnitude = match buff {
            Buff::PhysicalBoost { percent, .. } => i16::from(percent),
            _ => 0,
        };
        self.conditions
            .install(condition, duration, magnitude, self.equipment.ex);
        if let Some(element) = element {
            self.elements.enchantment = Some(element);
            self.conditions
                .install(Enchanted, None, 0, self.equipment.ex);
        }
        Some(if condition == Revive {
            ConditionLabel::RevivalEffect
        } else {
            ConditionLabel::Applied
        })
    }

    pub(crate) fn buff_cue(&mut self, target: ActorId, buff: Buff, prolong: bool) -> Option<Cue> {
        self.apply_buff(buff, prolong)
            .map(|kind| self.condition_label(target, kind))
    }

    pub(crate) fn apply_rolled_ailment(
        &mut self,
        condition: Condition,
        value: i8,
        persistent: bool,
    ) -> Option<ConditionLabel> {
        self.conditions.apply_ailment(
            condition,
            value,
            persistent,
            self.reaction.stun.resistance,
            self.equipment.ex,
        )
    }

    fn tick_conditions(&mut self, combat: bool) -> ConditionSet {
        if !combat || !self.available() {
            return ConditionSet::EMPTY;
        }
        let tick = self.conditions.advance(&mut self.elements.enchantment);
        if tick.intersects(POISON) {
            let percent = if tick.contains(PoisonSevere) { 2 } else { 1 };
            let damage = (i64::from(self.equipment.max_hp) * percent / 100).max(1);
            self.hp = (i64::from(self.hp) - damage).max(1) as i32;
        }
        tick
    }

    #[cfg(test)]
    pub(crate) fn advance_conditions(&mut self, combat: bool) -> bool {
        self.tick_conditions(combat).intersects(POISON)
    }
}

#[cfg(test)]
mod poison_tests;
mod regeneration;
#[cfg(test)]
mod regeneration_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod petrify_tests;
