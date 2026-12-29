//! Named battle effects shared by prepared profiles and the simulation.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Steam scales magic damage by 12/10 regardless of the stat callback argument.
pub const MAGIC_ATTACK_UP_PERCENT: u8 = 20;

/// Durations supplied by an arte for casters without and with Prolong.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct Duration {
    pub ticks: u16,
    pub prolonged: u16,
}

impl Duration {
    pub fn for_caster(self, prolong: bool) -> u32 {
        u32::from(if prolong { self.prolonged } else { self.ticks })
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryKind {
    Hp,
    Tp,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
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

const ALL: &[Condition] = &[
    Condition::AccuracyDown,
    Condition::AccuracyUp,
    Condition::Acuity,
    Condition::AilmentResistance,
    Condition::AttackDown,
    Condition::AttackUp,
    Condition::CastingSpeed,
    Condition::Curse,
    Condition::DefenseDown,
    Condition::DefenseHalved,
    Condition::DefenseUp,
    Condition::Enchanted,
    Condition::EvasionDown,
    Condition::Flare,
    Condition::Guard,
    Condition::Heavy,
    Condition::HolySong,
    Condition::Invulnerable,
    Condition::KillHpRecovery,
    Condition::KillTpRecovery,
    Condition::MagicalBarrier,
    Condition::MagicalProtection,
    Condition::MagicAttackDown,
    Condition::MagicAttackUp,
    Condition::MagicDefenseDown,
    Condition::MagicDefenseUp,
    Condition::MovementBoost,
    Condition::Paralysis,
    Condition::Petrified,
    Condition::PhysicalAffliction,
    Condition::PhysicalBarrier,
    Condition::PhysicalProtection,
    Condition::PoisonMild,
    Condition::PoisonSevere,
    Condition::Quartz,
    Condition::RecoveryDown,
    Condition::ReduceItemEffect,
    Condition::RegenerateHp,
    Condition::RegenerateTp,
    Condition::Revive,
    Condition::ShortStun,
    Condition::ShortChant,
    Condition::LongChant,
    Condition::Sleep,
    Condition::Stun,
    Condition::TpHalf,
    Condition::TpThird,
    Condition::Weak,
];

/// Compact storage with a named, order-independent asset representation.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, symphonia_script::AssetSchema)]
#[asset_schema(as = "Vec<Condition>")]
pub struct ConditionSet(u64);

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
        ALL.iter()
            .copied()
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
