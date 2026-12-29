//! Live condition layers, stat modifiers, and expiry clocks.
//! Save-format conversion belongs to the game. Availability and enchantment remain actor state.
use crate::{Actor, Element};

use Condition::*;
use resonance_content::battle_conditions::MAGIC_ATTACK_UP_PERCENT;
pub use resonance_content::battle_conditions::{Condition, ConditionSet};

pub const POISON: ConditionSet = ConditionSet::of(&[PoisonMild, PoisonSevere]);
pub const STAT_CONDITIONS: ConditionSet = ConditionSet::of(&[
    ShortChant,
    LongChant,
    AttackUp,
    DefenseUp,
    AccuracyUp,
    MagicAttackUp,
    MagicDefenseUp,
    AttackDown,
    DefenseDown,
    AccuracyDown,
    MagicAttackDown,
    MagicDefenseDown,
    EvasionDown,
]);
pub const PHYSICAL_AILMENTS: ConditionSet = ConditionSet::of(&[
    PoisonMild,
    PoisonSevere,
    Paralysis,
    Sleep,
    Petrified,
    Curse,
    PhysicalAffliction,
]);
pub const MAGICAL_AILMENTS: ConditionSet = ConditionSet::of(&[
    LongChant,
    Weak,
    ReduceItemEffect,
    Heavy,
    AttackDown,
    DefenseDown,
    AccuracyDown,
    MagicAttackDown,
    MagicDefenseDown,
    EvasionDown,
]);
// Anti-Magic also clears buffs, but only magical ailments qualify an item target.
const ANTI_MAGIC_REMOVALS: ConditionSet =
    MAGICAL_AILMENTS.union(ConditionSet::of(&[Flare, Guard, Acuity]));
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

/// Active EX recipes, independent of mutable condition layers and clocks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Traits {
    /// EX58/94 reject physical ailments before the chance roll.
    pub physical_ailment_guard: bool,
    /// EX99/94 reject magical ailments before the chance roll.
    pub magical_ailment_guard: bool,
    /// Extend condition duration by 25% on the actual recipient.
    pub extended_duration: bool,
}

/// Mutable conditions own their complete lifetime and magnitude.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveEffect {
    pub condition: Condition,
    pub remaining: Option<u32>,
    pub magnitude: i16,
}

/// Persistent poison keeps its clock while cured, but only pulses when active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    intrinsic: ConditionSet,
    equipment_overlay: ConditionSet,
    immunity: ConditionSet,
    profile_intrinsic: ConditionSet,
    profile_immunity: ConditionSet,
    traits: Traits,
    gear_regeneration: GearRegeneration,
}

#[derive(Default)]
struct ConditionTick {
    poison_percent: u8,
    regenerate_hp: bool,
    regenerate_tp: bool,
}

const POISON_INTERVAL: u32 = 30;
const POISON_CYCLE: u32 = 300;
const PERSISTENT_POISON_CYCLE: u32 = 360;
const REGENERATION_INTERVAL: u32 = 361;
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

impl crate::Battle {
    /// Mithos and Acid Rain use a fixed chance. Check EX guards before
    /// the roll and ordinary immunity afterward.
    pub(crate) fn roll_direct_ailment(
        &mut self,
        target: crate::ActorId,
        condition: Condition,
        chance: u8,
    ) -> AilmentRoll {
        if self.is_captured(target) {
            return AilmentRoll::Miss;
        }
        let actor = &self.actors[target.index()];
        if actor.conditions.contact_ailment_guard(condition) {
            return AilmentRoll::Resisted(ConditionLabel::ExSkillEffect);
        }
        if self.random.next_u16() % 100 >= u16::from(chance) {
            return AilmentRoll::Miss;
        }
        if PHYSICAL_AILMENTS.contains(condition)
            && let Some(label) = actor.resist_ailment(|| self.random.next_u16())
        {
            return AilmentRoll::Resisted(label);
        }
        AilmentRoll::Apply
    }
}

/// Supported condition requests.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Buff {
    Flare,
    Guard,
    Acuity,
    PhysicalAilmentGuard,
    MagicalAilmentGuard,
    PhysicalBarrier {
        duration: Option<u16>,
    },
    MagicalBarrier {
        duration: Option<u16>,
    },
    Quartz(Element),
    Enchant {
        element: Element,
        duration: resonance_content::battle_conditions::Duration,
    },
    Revive,
    Invulnerable {
        duration: u16,
    },
    PhysicalBoost {
        percent: u8,
        duration: u16,
    },
}

/// Cure requests inspect mutable ailments independently of equipment layers and availability.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cure {
    /// Panacea Bottle.
    Physical,
    /// Anti-Magic (Remedy) Bottle.
    AntiMagic,
    /// Miracle Bottle.
    All,
    /// Clear ailments and consumable stat boosts, retaining persistent blessings.
    Ailments,
}

impl Cure {
    /// Panacea and Miracle thaw petrified actors. Anti-Magic changes ailments while retaining
    /// petrification.
    pub(crate) fn thaws_petrify(self) -> bool {
        matches!(self, Self::Physical | Self::All | Self::Ailments)
    }

    pub(crate) fn eligible_base(self, base: ConditionSet) -> bool {
        base.intersects(self.eligible_conditions())
    }

    pub(crate) fn eligible_conditions(self) -> ConditionSet {
        match self {
            Self::Physical => PHYSICAL_AILMENTS,
            Self::AntiMagic => MAGICAL_AILMENTS,
            Self::All => PHYSICAL_AILMENTS.union(MAGICAL_AILMENTS),
            Self::Ailments => PHYSICAL_AILMENTS.union(ANTI_MAGIC_REMOVALS),
        }
    }
}

pub(crate) struct PreparedBuff {
    effect: Option<ActiveEffect>,
    element: Option<Element>,
}

fn stat_sign(condition: Condition) -> Option<i16> {
    match condition {
        ShortChant | AttackUp | DefenseUp | AccuracyUp | MagicAttackUp | MagicDefenseUp => Some(1),
        AttackDown | DefenseDown | AccuracyDown | MagicAttackDown | MagicDefenseDown
        | EvasionDown | LongChant => Some(-1),
        _ => None,
    }
}

fn opposing_stat_condition(condition: Condition) -> Option<Condition> {
    Some(match condition {
        AttackUp => AttackDown,
        AttackDown => AttackUp,
        DefenseUp => DefenseDown,
        DefenseDown => DefenseUp,
        ShortChant => LongChant,
        LongChant => ShortChant,
        _ => return None,
    })
}

impl Conditions {
    fn initial_effect(&self, condition: Condition) -> ActiveEffect {
        let remaining = match condition {
            Sleep => Some(crate::stun::duration(self)),
            Paralysis | Heavy => Some(600),
            Flare | Guard | Acuity | Quartz => Some(1200),
            PhysicalBarrier | MagicalBarrier | RecoveryDown => Some(900),
            HolySong => Some(DEFAULT_STAT_CONDITION_DURATION),
            condition if STAT_CONDITIONS.contains(condition) => {
                Some(DEFAULT_STAT_CONDITION_DURATION)
            }
            _ => None,
        };
        ActiveEffect {
            condition,
            remaining: remaining.map(|ticks| self.duration(ticks)),
            magnitude: match condition {
                HolySong => DEFAULT_STAT_PERCENT,
                MagicAttackUp => i16::from(MAGIC_ATTACK_UP_PERCENT),
                _ => stat_sign(condition).unwrap_or(0) * DEFAULT_STAT_PERCENT,
            },
        }
    }
    pub fn new(layers: Layers) -> Self {
        let mut conditions = Self::default();
        conditions.reload(layers);
        conditions
    }

    pub fn traits(&self) -> Traits {
        self.traits
    }
    pub fn with_traits(mut self, traits: Traits) -> Self {
        self.traits = traits;
        self
    }
    pub fn active_effects(&self) -> &[ActiveEffect] {
        &self.effects
    }
    pub fn periodic_effects(&self) -> &[PeriodicEffect] {
        &self.periodic
    }
    pub fn remaining(&self, condition: Condition) -> Option<u32> {
        self.effects
            .iter()
            .find(|effect| effect.condition == condition)
            .and_then(|effect| effect.remaining)
    }
    pub fn magnitude(&self, condition: Condition) -> i16 {
        self.effects
            .iter()
            .find(|effect| effect.condition == condition)
            .map_or(0, |effect| effect.magnitude)
    }
    pub fn base(&self) -> ConditionSet {
        self.effects.iter().map(|effect| effect.condition).collect()
    }
    /// Item hints inspect removable ailments, never equipment or forced layers.
    pub fn needs_cure(&self, cure: Cure) -> bool {
        cure.eligible_base(self.base())
    }
    pub(crate) fn needs_buff(&self, buff: Buff) -> bool {
        self.prepare_buff(buff, false)
            .effect
            .is_some_and(|effect| !self.effective().contains(effect.condition))
    }
    pub fn effective(&self) -> ConditionSet {
        self.base()
            .union(self.profile_intrinsic)
            .union(self.intrinsic)
            .union(self.equipment_overlay)
    }
    pub fn immunity(&self) -> ConditionSet {
        self.profile_immunity.union(self.immunity)
    }
    /// Mutable ailments and gear-owned layers. Profile traits survive their replacement.
    pub fn layers(&self) -> Layers {
        Layers {
            base: self.base(),
            intrinsic: self.intrinsic,
            equipment_overlay: self.equipment_overlay,
            immunity: self.immunity,
        }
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
    ) {
        let layers = Layers {
            base: self.base().union(initial),
            ..self.layers()
        };
        self.profile_intrinsic = intrinsic;
        self.profile_immunity = immunity;
        self.reload(layers);
    }

    /// Keep retained mutable effects intact; equipment never becomes mutable state.
    pub(crate) fn reload(&mut self, layers: Layers) {
        let removed = self.base().without(layers.base);
        self.persistent_poison = self.persistent_poison.without(removed);
        self.remove(removed);
        for condition in layers.base.without(self.base()).iter() {
            self.set_effect(self.initial_effect(condition));
        }
        self.effects.sort_by_key(|effect| effect.condition);
        self.intrinsic = layers.intrinsic;
        self.equipment_overlay = layers.equipment_overlay;
        self.immunity = layers.immunity;
        self.sync_periodic();
    }
    pub fn reload_layers(&mut self, layers: Layers) {
        self.reload(layers);
    }

    fn set_effect(&mut self, mut effect: ActiveEffect) {
        if let Some(current) = self
            .effects
            .iter_mut()
            .find(|current| current.condition == effect.condition)
        {
            // A timed refresh cannot end a blessing or persistent ailment.
            if current.remaining.is_none() {
                effect.remaining = None;
            }
            *current = effect;
        } else {
            self.effects.push(effect);
            self.effects.sort_by_key(|effect| effect.condition);
        }
        // Accuracy's two flags have independent lifetimes but one signed amount.
        if ACCURACY_CONDITIONS.contains(effect.condition) {
            for current in &mut self.effects {
                if ACCURACY_CONDITIONS.contains(current.condition) {
                    current.magnitude = effect.magnitude;
                }
            }
        }
        self.sync_periodic();
    }
    fn remove(&mut self, removed_conditions: ConditionSet) -> bool {
        let removed = self.base().intersection(removed_conditions);
        self.effects
            .retain(|effect| !removed_conditions.contains(effect.condition));
        if removed.intersects(ACCURACY_CONDITIONS) {
            for effect in &mut self.effects {
                if ACCURACY_CONDITIONS.contains(effect.condition) {
                    effect.magnitude = 0;
                }
            }
        }
        self.sync_periodic();
        removed.intersects(ConditionSet::of(&[Quartz, Enchanted]))
            && !self
                .effective()
                .intersects(ConditionSet::of(&[Quartz, Enchanted]))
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
    pub(crate) fn clear_base(&mut self) -> bool {
        self.persistent_poison = ConditionSet::EMPTY;
        self.remove(self.base())
    }
    pub(crate) fn retain_petrified(&mut self) -> bool {
        self.persistent_poison = ConditionSet::EMPTY;
        self.remove(self.base().without(Petrified.into()))
    }
    pub(crate) fn consume_revive(&mut self) {
        self.remove(Revive.into());
        self.intrinsic = self.intrinsic.without(Revive.into());
        self.profile_intrinsic = self.profile_intrinsic.without(Revive.into());
    }

    pub(crate) fn contact_ailment_guard(&self, condition: Condition) -> bool {
        (self.traits.physical_ailment_guard && PHYSICAL_AILMENTS.contains(condition))
            || (self.traits.magical_ailment_guard && MAGICAL_AILMENTS.contains(condition))
    }
    pub(crate) fn rejects(&self, condition: Condition) -> bool {
        let active = self.effective();
        self.immunity().contains(condition)
            || (condition == Sleep && self.immunity().contains(Stun))
            || ((active.contains(PhysicalProtection) || active.contains(PhysicalBarrier))
                && PHYSICAL_AILMENTS.contains(condition))
            || ((active.contains(MagicalProtection)
                || active.contains(MagicalBarrier)
                || self.traits.magical_ailment_guard)
                && MAGICAL_AILMENTS.contains(condition))
    }
    fn duration(&self, ticks: u32) -> u32 {
        if self.traits.extended_duration {
            ticks.saturating_add(ticks / 4)
        } else {
            ticks
        }
    }
    #[cfg(test)]
    pub(crate) fn apply_hit(&mut self, hit: crate::HitCondition) -> Option<ConditionLabel> {
        self.apply_ailment(hit.condition, hit.value, false)
    }

    fn apply_ailment(
        &mut self,
        condition: Condition,
        value: i8,
        persistent: bool,
    ) -> Option<ConditionLabel> {
        if STAT_CONDITIONS.contains(condition) {
            return self
                .apply_stat(
                    condition,
                    i16::from(value),
                    (!persistent).then_some(DEFAULT_STAT_CONDITION_DURATION),
                    false,
                )
                .then_some(ConditionLabel::StatusDown);
        }
        if self.rejects(condition) {
            return None;
        }
        let mut effect = self.initial_effect(condition);
        if persistent {
            effect.remaining = None;
            if POISON.contains(condition) {
                self.persistent_poison = self.persistent_poison.union(condition.into());
            }
        }
        self.set_effect(effect);
        Some(if matches!(condition, Weak | Heavy | ReduceItemEffect) {
            ConditionLabel::StatusDown
        } else {
            ConditionLabel::Applied
        })
    }

    pub(crate) fn apply_recovery_down(&mut self, ticks: u32) -> bool {
        if self.rejects(RecoveryDown) {
            return false;
        }
        self.set_effect(ActiveEffect {
            condition: RecoveryDown,
            remaining: Some(self.duration(ticks)),
            magnitude: 0,
        });
        true
    }

    pub fn apply_stat_condition(
        &mut self,
        condition: Condition,
        value: i16,
        duration: u32,
        strength_boost: bool,
    ) -> bool {
        let duration = if duration == 0 {
            DEFAULT_STAT_CONDITION_DURATION
        } else {
            duration
        };
        self.apply_stat(condition, value, Some(duration), strength_boost)
    }

    pub(crate) fn apply_stat(
        &mut self,
        condition: Condition,
        value: i16,
        duration: Option<u32>,
        strength_boost: bool,
    ) -> bool {
        let Some(sign) = stat_sign(condition) else {
            return false;
        };
        if self.rejects(condition) {
            return false;
        }
        if let Some(opposite) = opposing_stat_condition(condition)
            && self.effective().contains(opposite)
        {
            self.remove(opposite.into());
            return false;
        }
        let strength = i32::from(value).abs();
        let requested = (strength.min(i32::from(i16::MAX)) as i16) * sign;
        let strength = if strength_boost {
            strength * 120 / 100
        } else {
            strength
        };
        let magnitude = (strength.min(i32::from(i16::MAX)) as i16) * sign;
        let accuracy = ACCURACY_CONDITIONS.contains(condition);
        let retained = if accuracy {
            self.effects
                .iter()
                .find(|effect| ACCURACY_CONDITIONS.contains(effect.condition))
                .map_or(0, |effect| effect.magnitude)
        } else {
            self.magnitude(condition)
        };
        let keep_retained = if accuracy {
            if sign > 0 {
                retained >= requested
            } else {
                retained <= requested
            }
        } else {
            retained.unsigned_abs() > magnitude.unsigned_abs()
        };
        self.set_effect(ActiveEffect {
            condition,
            remaining: duration.map(|ticks| self.duration(ticks)),
            magnitude: if keep_retained { retained } else { magnitude },
        });
        true
    }

    pub(crate) fn bless_stat(&mut self, condition: Condition, amount: u8) {
        self.apply_stat(condition, i16::from(amount), None, false);
    }

    pub(crate) fn bless_speed(&mut self) {
        if !self.immunity().contains(MovementBoost) {
            self.set_effect(ActiveEffect {
                condition: MovementBoost,
                remaining: None,
                magnitude: 0,
            });
        }
    }

    fn stat_with_conditions(
        &self,
        base: i32,
        positive: Option<Condition>,
        negative: Condition,
    ) -> i32 {
        let percent = i32::from(positive.map_or(0, |condition| self.magnitude(condition)))
            + i32::from(self.magnitude(negative));
        let value = (i64::from(base) + i64::from(base) * i64::from(percent) / 100).max(0);
        let value = if matches!(positive, Some(AttackUp | DefenseUp))
            && self.effective().contains(HolySong)
        {
            // Equipment and intrinsic status bits have no timed effect carrying a magnitude.
            let percent = self
                .effects
                .iter()
                .find(|e| e.condition == HolySong)
                .map_or(DEFAULT_STAT_PERCENT, |effect| effect.magnitude);
            value + value * i64::from(percent) / 100
        } else {
            value
        };
        value.min(i64::from(i32::MAX)) as i32
    }
    pub(crate) fn attack_with_conditions(&self, base: i32) -> i32 {
        self.stat_with_conditions(base, Some(AttackUp), AttackDown)
    }
    pub(crate) fn defense_with_conditions(&self, base: i32) -> i32 {
        let base = if self.effective().contains(DefenseHalved) {
            base >> 1
        } else {
            base
        };
        self.stat_with_conditions(base, Some(DefenseUp), DefenseDown)
    }
    pub(crate) fn accuracy_with_conditions(&self, base: i32) -> i32 {
        let condition = if self.base().contains(AccuracyUp) {
            AccuracyUp
        } else {
            AccuracyDown
        };
        self.stat_with_conditions(base, None, condition)
    }
    pub(crate) fn evasion_with_conditions(&self, base: i32) -> i32 {
        self.stat_with_conditions(base, None, EvasionDown)
    }
    pub(crate) fn prepare_buff(&self, buff: Buff, prolong: bool) -> PreparedBuff {
        let (condition, duration, element) = match buff {
            Buff::Flare => (Flare, Some(1200), None),
            Buff::Guard => (Guard, Some(1200), None),
            Buff::Acuity => (Acuity, Some(1200), None),
            Buff::PhysicalAilmentGuard => (PhysicalProtection, None, None),
            Buff::MagicalAilmentGuard => (MagicalProtection, None, None),
            Buff::PhysicalBarrier { duration } => (PhysicalBarrier, duration.map(u32::from), None),
            Buff::MagicalBarrier { duration } => (MagicalBarrier, duration.map(u32::from), None),
            Buff::Quartz(element) => (Quartz, Some(1200), Some(element)),
            Buff::Enchant { element, duration } => {
                (Quartz, Some(duration.for_caster(prolong)), Some(element))
            }
            Buff::Revive => (Revive, None, None),
            Buff::Invulnerable { duration } => (Invulnerable, Some(u32::from(duration)), None),
            Buff::PhysicalBoost { duration, .. } => (HolySong, Some(u32::from(duration)), None),
        };
        PreparedBuff {
            effect: (!self.immunity().contains(condition)).then(|| ActiveEffect {
                condition,
                remaining: duration.map(|ticks| self.duration(ticks)),
                magnitude: match buff {
                    Buff::PhysicalBoost { percent, .. } => i16::from(percent),
                    _ => 0,
                },
            }),
            element,
        }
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
        let ticking = self.effective().union(self.persistent_poison);
        self.periodic
            .retain(|effect| ticking.contains(effect.condition));
        for (condition, period) in [
            (PoisonMild, POISON_INTERVAL),
            (PoisonSevere, POISON_INTERVAL),
            (RegenerateHp, REGENERATION_INTERVAL),
            (RegenerateTp, REGENERATION_INTERVAL),
        ] {
            if ticking.contains(condition)
                && !self
                    .periodic
                    .iter()
                    .any(|effect| effect.condition == condition)
            {
                self.periodic.push(PeriodicEffect {
                    condition,
                    remaining: if POISON.contains(condition) {
                        0
                    } else {
                        period
                    },
                    period,
                });
            }
        }
        self.periodic.sort_by_key(|effect| effect.condition);
    }
    fn advance(&mut self, enchantment: &mut Option<Element>) -> ConditionTick {
        let mut expired = ConditionSet::EMPTY;
        for effect in &mut self.effects {
            if let Some(remaining) = &mut effect.remaining {
                if *remaining == 0 {
                    expired = expired.union(effect.condition.into());
                } else {
                    *remaining -= 1;
                }
            }
        }
        if expired.contains(Quartz) {
            expired = expired.union(Enchanted.into());
        }
        if self.remove(expired) {
            *enchantment = None;
        }
        let active = self.effective();
        let persistent = self
            .intrinsic
            .union(self.profile_intrinsic)
            .union(self.equipment_overlay)
            .union(self.persistent_poison);
        let mut tick = ConditionTick::default();
        for effect in &mut self.periodic {
            if POISON.contains(effect.condition) {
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
                if !effect.remaining.is_multiple_of(effect.period)
                    || !active.contains(effect.condition)
                {
                    continue;
                }
            } else {
                effect.remaining -= 1;
                if effect.remaining != 0 {
                    continue;
                }
                effect.remaining = effect.period;
            }
            match effect.condition {
                PoisonMild if !active.contains(PoisonSevere) => tick.poison_percent = 1,
                PoisonSevere => tick.poison_percent = 2,
                RegenerateHp => tick.regenerate_hp = true,
                RegenerateTp => tick.regenerate_tp = true,
                _ => {}
            }
        }
        tick
    }
}

impl PreparedBuff {
    pub(crate) fn commit(self, actor: &mut Actor) -> Option<ConditionLabel> {
        let effect = self.effect?;
        actor.conditions.set_effect(effect);
        if let Some(element) = self.element {
            actor.elements.enchantment = Some(element);
            actor.conditions.set_effect(ActiveEffect {
                condition: Enchanted,
                remaining: None,
                magnitude: 0,
            });
        }
        Some(if effect.condition == Revive {
            ConditionLabel::RevivalEffect
        } else {
            ConditionLabel::Applied
        })
    }
}

impl Actor {
    pub(crate) fn apply_rolled_ailment(
        &mut self,
        condition: Condition,
        value: i8,
        persistent: bool,
    ) -> Option<ConditionLabel> {
        if condition != Sleep {
            return self.conditions.apply_ailment(condition, value, persistent);
        }
        // Sleep always uses the stun clock, even on otherwise persistent afflictions.
        let resistance = self.reaction.stun.resistance;
        if resistance >= 100 || self.conditions.rejects(Sleep) {
            return None;
        }
        let mut effect = self.conditions.initial_effect(Sleep);
        effect.remaining = effect
            .remaining
            .map(|ticks| ticks - ticks * u32::from(resistance) / 100);
        self.conditions.set_effect(effect);
        Some(ConditionLabel::Applied)
    }

    pub(crate) fn resist_ailment(&self, roll: impl FnOnce() -> u16) -> Option<ConditionLabel> {
        let label = if self.equipment.damage.ailment_resistance {
            ConditionLabel::ExSkillEffect
        } else if self.conditions.effective().contains(AilmentResistance) {
            ConditionLabel::EquipmentEffect
        } else {
            return None;
        };
        (roll() % 100 < 20 + self.equipment.luck / 10).then_some(label)
    }

    fn tick_conditions(&mut self, combat: bool) -> ConditionTick {
        if !combat || !self.available() {
            return ConditionTick::default();
        }
        let tick = self.conditions.advance(&mut self.elements.enchantment);
        if tick.poison_percent != 0 {
            let damage =
                (i64::from(self.equipment.max_hp) * i64::from(tick.poison_percent) / 100).max(1);
            self.hp = (i64::from(self.hp) - damage).max(1) as i32;
        }
        tick
    }

    #[cfg(test)]
    pub(crate) fn advance_conditions(&mut self, combat: bool) -> bool {
        self.tick_conditions(combat).poison_percent != 0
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
