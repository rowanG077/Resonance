//! Named battle effects shared by prepared profiles and the simulation.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Steam scales magic damage by 12/10 regardless of the stat callback argument.
pub const MAGIC_ATTACK_UP_PERCENT: u8 = 20;

/// Durations supplied by an arte for casters without and with Prolong.
#[symphonia_script::asset(Copy, PartialEq, Eq)]
pub struct Duration {
    pub ticks: u16,
    pub prolonged: u16,
}

impl Duration {
    pub fn for_caster(self, prolong: bool) -> u32 {
        u32::from(if prolong { self.prolonged } else { self.ticks })
    }
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum RecoveryKind {
    Hp,
    Tp,
}

asset_choices! {
    #[derive(PartialOrd, Ord, Hash)]
    #[serde(rename_all = "snake_case")]
    pub enum Condition {
        AccuracyDown,
        AccuracyUp,
        Acuity,
        AilmentResistance,
        AttackDown,
        AttackUp,
        CastingSpeed,
        Curse,
        DefenseDown,
        DefenseHalved,
        DefenseUp,
        Enchanted,
        EvasionDown,
        Flare,
        Guard,
        Heavy,
        HolySong,
        Invulnerable,
        KillHpRecovery,
        KillTpRecovery,
        MagicalBarrier,
        MagicalProtection,
        MagicAttackDown,
        MagicAttackUp,
        MagicDefenseDown,
        MagicDefenseUp,
        MovementBoost,
        Paralysis,
        Petrified,
        PhysicalAffliction,
        PhysicalBarrier,
        PhysicalProtection,
        PoisonMild,
        PoisonSevere,
        Quartz,
        RecoveryDown,
        ReduceItemEffect,
        RegenerateHp,
        RegenerateTp,
        Revive,
        ShortStun,
        ShortChant,
        LongChant,
        Sleep,
        Stun,
        TpHalf,
        TpThird,
        Weak,
    }
}

use crate::menu_data::Element;
use Condition::*;

pub const POISON: ConditionSet = ConditionSet::of(&[PoisonMild, PoisonSevere]);
pub const PHYSICAL_AILMENTS: ConditionSet = ConditionSet::of(&[
    PoisonMild,
    PoisonSevere,
    Paralysis,
    Sleep,
    Petrified,
    Curse,
    PhysicalAffliction,
]);

pub const STAT_PENALTIES: ConditionSet = ConditionSet::of(&[
    LongChant,
    AttackDown,
    DefenseDown,
    AccuracyDown,
    MagicAttackDown,
    MagicDefenseDown,
    EvasionDown,
]);
pub const STAT_CONDITIONS: ConditionSet = STAT_PENALTIES.union(ConditionSet::of(&[
    ShortChant,
    AttackUp,
    DefenseUp,
    AccuracyUp,
    MagicAttackUp,
    MagicDefenseUp,
]));
pub const MAGICAL_AILMENTS: ConditionSet =
    STAT_PENALTIES.union(ConditionSet::of(&[Weak, ReduceItemEffect, Heavy]));
// Anti-Magic also clears buffs, but only magical ailments qualify an item target.
pub const ANTI_MAGIC_REMOVALS: ConditionSet =
    MAGICAL_AILMENTS.union(ConditionSet::of(&[Flare, Guard, Acuity]));

/// Supported condition requests.
#[symphonia_script::asset(snake_case, strict, Copy, PartialEq, Eq)]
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
        duration: Duration,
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
#[symphonia_script::asset(snake_case, strict, Copy, PartialEq, Eq)]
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
    pub fn thaws_petrify(self) -> bool {
        matches!(self, Self::Physical | Self::All | Self::Ailments)
    }

    pub fn eligible_base(self, base: ConditionSet) -> bool {
        base.intersects(self.eligible_conditions())
    }

    pub fn eligible_conditions(self) -> ConditionSet {
        match self {
            Self::Physical => PHYSICAL_AILMENTS,
            Self::AntiMagic => MAGICAL_AILMENTS,
            Self::All => PHYSICAL_AILMENTS.union(MAGICAL_AILMENTS),
            Self::Ailments => PHYSICAL_AILMENTS.union(ANTI_MAGIC_REMOVALS),
        }
    }
}

impl Buff {
    pub fn effect(self, prolong: bool) -> (Condition, Option<u32>, Option<Element>) {
        match self {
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
        }
    }
}

/// Compact storage with a named, order-independent asset representation.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, symphonia_script::AssetSchema)]
#[asset_schema(as = "Vec<Condition>")]
pub struct ConditionSet(u64);

const _: () = assert!(Condition::ALL.len() <= u64::BITS as usize);

impl ConditionSet {
    pub const EMPTY: Self = Self(0);

    pub const fn of(conditions: &[Condition]) -> Self {
        let mut result = 0;
        let mut index = 0;
        while index < conditions.len() {
            result |= 1 << conditions[index] as u8;
            index += 1;
        }
        Self(result)
    }

    pub const fn contains(self, condition: Condition) -> bool {
        self.0 & (1 << condition as u8) != 0
    }

    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn insert(&mut self, conditions: impl Into<Self>) {
        *self = self.union(conditions.into());
    }

    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Condition> {
        Condition::ALL
            .into_iter()
            .filter(move |&condition| self.contains(condition))
    }
}

impl From<Condition> for ConditionSet {
    fn from(condition: Condition) -> Self {
        Self::of(&[condition])
    }
}

impl FromIterator<Condition> for ConditionSet {
    fn from_iter<T: IntoIterator<Item = Condition>>(conditions: T) -> Self {
        conditions
            .into_iter()
            .fold(Self::EMPTY, |set, condition| set.union(condition.into()))
    }
}

impl fmt::Debug for ConditionSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

impl Serialize for ConditionSet {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for ConditionSet {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Vec::<Condition>::deserialize(deserializer)?
            .into_iter()
            .collect())
    }
}
