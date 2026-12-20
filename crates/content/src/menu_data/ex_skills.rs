use super::*;

/// Authored EX identities used by gameplay projections; these are not saved traits.
macro_rules! ex_effects {
    ($($(#[$doc:meta])* $variant:ident = $id:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, symphonia_script::AssetSchema)]
        #[serde(rename_all = "snake_case")]
        pub enum ExEffect { $($(#[$doc])* $variant),* }
        impl ExEffect {
            const ALL: &[Self] = &[$(Self::$variant),*];
        }
        impl TryFrom<u8> for ExEffect {
            type Error = anyhow::Error;
            fn try_from(value: u8) -> Result<Self> {
                match value { $($id => Ok(Self::$variant),)* _ => anyhow::bail!("unknown native EX effect {value}") }
            }
        }
    };
}
ex_effects! {
    StealSuccess = 96,
    Taunt = 3,
    Dash = 6,
    FieldMobility = 8,
    HolyBottleDuration = 18,
    EncounterEvasion = 34,
    FieldForaging = 44,
    ShopDiscount = 50,
    FieldRecovery = 53,
    AdditionalCombo = 11,
    GuardReduction = 12,
    /// Grant a separate saving throw against physical ailments.
    AilmentResistance = 13,
    SkyCombo = 14,
    AbilityPlus = 15,
    FollowUp = 16,
    /// Allows compatible techniques while airborne.
    AerialArte = 17,
    Resurrect = 20,
    Boost = 21,
    AngelSong = 22,
    Rhythm = 25,
    /// Reduce incoming damage by 10%.
    DamageReduction = 26,
    SpeedCast = 27,
    SpellSave = 28,
    SpellCharge = 29,
    /// A 5% chance to avoid damage.
    NullifyDamage = 30,
    QuickItem = 32,
    Happiness = 33,
    Prolong = 35,
    SixHitCombo = 41,
    SuperChain = 42,
    /// Normal guard also blocks attacks from behind.
    RearGuard = 43,
    Endure = 45,
    Charge = 46,
    StunBonus = 47,
    Alone = 48,
    LowHpRecovery = 49,
    Guilt = 51,
    Flash = 52,
    /// Deal 15 percentage points more damage through normal physical guard.
    GuardDamageBoost = 54,
    /// Physical and elemental stability share one 10% chance.
    PhysicalStability = 55,
    RetainUnisonGauge = 56,
    Counter = 57,
    /// Reject physical ailments before the chance roll.
    PhysicalAilmentGuard = 58,
    ExtendedOverlimit = 59,
    Rebound = 60,
    TauntGuard = 61,
    HpGrowth = 62,
    TpGrowth = 63,
    TauntCancel = 64,
    QuickTurn = 65,
    BackstepGuard = 66,
    UnisonDamage = 67,
    IdleTp = 68,
    CriticalBonus = 69,
    AerialArteCompound = 70,
    QuickEscape = 71,
    IncreaseExperience = 72,
    JumpCombo = 73,
    AerialGuard = 74,
    TpCostReduction = 75,
    CounterCombo = 76,
    SelfCure = 77,
    /// Regenerate restores both HP and TP while idle.
    IdleHpTp = 79,
    ItemFinder = 81,
    GaldFinder = 82,
    /// Special Guard avoids damage when the whole HP percentage is at most 10.
    LowHpSpecialGuard = 83,
    ReflectDamage = 84,
    NullifyDamageCompound = 85,
    ComboHp = 87,
    ComboTp = 88,
    HammerRevenge = 89,
    /// Counter guarantees a physical critical against an attacking opponent.
    PhysicalCounter = 90,
    BattleCry = 91,
    ExperiencePlus = 92,
    AngelTear = 93,
    /// Grant both physical and magical ailment guards.
    PhysicalAilmentGuardCompound = 94,
    /// Prevent hit reactions while chanting.
    CastingStability = 95,
    /// EX97 Magic Boost: HP recovery chance and magic-damage critical admission.
    LuckyRecovery = 97,
    ElementalStability = 98,
    /// Reject magical ailments before the chance roll.
    MagicalAilmentGuard = 99,
    HardHit = 100,
    DownTp = 101,
    AirBrake = 102,
    Reducer = 103,
    RandomCast = 104,
    Nimble = 106,
    Roll = 107,
    /// Prevent elemental hit reactions while holding a stored spell.
    StoredSpellStability = 108,
    DamageTp = 109,
    SpellRevenge = 110,
    CastingStabilityCompound = 111,
    AidRevenge = 113,
    /// A 5% chance to halve elemental damage.
    ElementalDamageReduction = 114,
    LuckyMagic = 116,
    QuickCast = 117,
    /// Extend condition duration by 25% on the actual recipient.
    ExtendedConditions = 118,
    /// Special Guard takes 15% damage instead of 20%.
    SpecialGuardReduction = 120,
    SpiritHealer = 122,
    /// E. Plus increases elemental physical damage.
    ElementalPhysicalBoost = 129,
    LifeDrain = 132,
    SpiritDrain = 133,
    /// Increase physical arte damage.
    PhysicalArteBoost = 134,
    TimedGuard = 135,
    Reprise = 136,
    Landing = 137,
    SuperBlast = 138,
    Chivalry = 139,
    IdleHp = 140,
    ComboForce = 142,
    /// Prevent magic hit reactions while running.
    RunMagicStability = 143,
    AerialSpell = 145,
    LuckyCharge = 146,
    /// Charged stability requires a live physical charge.
    ChargedNeutralStability = 147,
    TauntHp = 148,
    /// Variable increases physical attack as HP falls.
    VariableAttack = 149,
    /// Directly equipped G. Breaker prevents P. Charge from breaking this actor's guard.
    ChargeGuardBreak = 150,
    /// Suppress hits below 1% of maximum HP after mitigation and battle scaling.
    SuppressSmallHits = 151,
    ToughExperience = 152,
    ChargedRunStability = 153,
    /// Prevent ordinary hit reactions.
    Stability = 154,
    /// Retain one HP while actively using Special Guard.
    SpecialGuardSurvival = 155,
    NormalGuard = 156,
    LastHitRecovery = 157,
    TauntVitals = 159,
    DoubleJump = 160,
    AddCombo2 = 161,
}

/// Active EX effects, keyed by dense enum ordinals. Native IDs are import data
/// only. Keep compound identities intact for source and discovery lookups.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct ExSet([u64; ExEffect::ALL.len().div_ceil(u64::BITS as usize)]);

impl ExSet {
    fn contains(self, effect: ExEffect) -> bool {
        let index = effect as usize;
        self.0[index / u64::BITS as usize] & (1 << (index % u64::BITS as usize)) != 0
    }

    /// Distinct compounds can grant the same ability as a directly equipped skill.
    pub fn has(self, effect: ExEffect) -> bool {
        use ExEffect::*;
        self.contains(effect)
            || match effect {
                AerialArte => self.contains(AerialArteCompound),
                CastingStability => self.contains(CastingStabilityCompound),
                NullifyDamage => self.contains(NullifyDamageCompound),
                PhysicalAilmentGuard | MagicalAilmentGuard => {
                    self.contains(PhysicalAilmentGuardCompound)
                }
                _ => false,
            }
    }

    pub fn set(&mut self, effect: ExEffect, enabled: bool) {
        let index = effect as usize;
        let word = &mut self.0[index / u64::BITS as usize];
        let bit = 1 << (index % u64::BITS as usize);
        if enabled {
            *word |= bit;
        } else {
            *word &= !bit;
        }
    }

    pub fn insert(&mut self, effect: ExEffect) {
        self.set(effect, true);
    }
}

impl FromIterator<ExEffect> for ExSet {
    fn from_iter<T: IntoIterator<Item = ExEffect>>(iter: T) -> Self {
        let mut result = Self::default();
        for effect in iter {
            result.insert(effect);
        }
        result
    }
}

impl<const N: usize> From<[ExEffect; N]> for ExSet {
    fn from(effects: [ExEffect; N]) -> Self {
        effects.into_iter().collect()
    }
}

impl std::fmt::Debug for ExSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set()
            .entries(
                ExEffect::ALL
                    .iter()
                    .filter(|&&effect| self.contains(effect)),
            )
            .finish()
    }
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum ExTendency {
    Technical,
    Strike,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExActivation {
    Constant,
    Chance,
    BattleEnd,
    Other,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum ExStat {
    Strength,
    Defense,
    Accuracy,
    Evasion,
    MaxHp,
    MaxTp,
    Luck,
    Intelligence,
}

#[symphonia_script::asset(PartialEq, Eq)]
pub struct ExStatBonus {
    pub stat: ExStat,
    /// Each bonus is rounded independently from the character's base statistic.
    pub percent: u8,
}

pub use crate::ex_skills::Skill as ExSkill;

#[symphonia_script::asset(PartialEq)]
pub struct CompoundExSkill {
    pub required: Vec<crate::ex_skills::Key>,
}

#[symphonia_script::asset(PartialEq)]
pub struct CharacterExSkills {
    /// Four choices per gem level, in displayed order. Max gems offer all levels.
    pub levels: [[crate::ex_skills::Key; 4]; 4],
    /// Iterate in the character's declared menu order and resolve saved knowledge by key.
    #[asset_schema(as = "BTreeMap<crate::ex_skills::Key, CompoundExSkill>")]
    pub compounds: indexmap::IndexMap<crate::ex_skills::Key, CompoundExSkill>,
}

impl CharacterExSkills {
    /// The Max gem grants the entire board in display order.
    pub fn choices(&self, level: u8) -> &[crate::ex_skills::Key] {
        match level {
            1..=4 => &self.levels[usize::from(level - 1)],
            5 => self.levels.as_flattened(),
            _ => &[],
        }
    }

    pub fn equipped_compounds<'a>(
        &'a self,
        skills: &'a [Option<crate::ex_skills::Key>; 4],
    ) -> impl Iterator<Item = (&'a crate::ex_skills::Key, &'a CompoundExSkill)> + 'a {
        self.compounds.iter().filter(move |(_, recipe)| {
            recipe
                .required
                .iter()
                .all(|key| skills.iter().flatten().any(|skill| skill == key))
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct ExSkillData {
    pub skills: crate::resources::Catalogue<ExSkill>,
    pub characters: BTreeMap<crate::characters::Key, CharacterExSkills>,
    /// Inventory IDs for Lv1 through Lv4, followed by the Max gem.
    pub gem_items: Vec<crate::items::Key>,
    pub foraging: FieldForaging,
}

#[symphonia_script::asset(Default)]
pub struct FieldForaging {
    pub pools: BTreeMap<String, Vec<crate::items::Key>>,
    /// Choose a pool first, then an item within it, preserving category weights.
    pub fields: BTreeMap<crate::field::document::Key, Vec<String>>,
}

impl ExSkillData {
    pub fn validate_rules(&self, items: &super::MenuItems) -> Result<()> {
        (self
            .foraging
            .pools
            .values()
            .all(|pool| !pool.is_empty() && pool.iter().all(|key| items.contains_key(key)))
            && self.foraging.fields.values().all(|choices| {
                !choices.is_empty()
                    && choices
                        .iter()
                        .all(|key| self.foraging.pools.contains_key(key))
            }))
        .require("invalid field foraging pools")?;
        (!self.skills.is_empty()
            && self.gem_items.len() == 5
            && self.gem_items.iter().all(|key| items.contains_key(key))
            && self.gem_items.iter().collect::<BTreeSet<_>>().len() == 5)
            .require("invalid EX gem catalogue")?;
        for (key, skill) in self.skills.iter() {
            (skill.stat_bonuses.iter().all(|bonus| bonus.percent > 0)
                && skill.save_point_tp_cost.is_none_or(|cost| cost > 0))
            .require_with(|| format!("invalid EX skill {key}"))?;
        }
        for (owner, choices) in self
            .characters
            .iter()
            .map(|(key, board)| (key.to_string(), board))
            .chain(items.iter().filter_map(|(key, item)| {
                Some((
                    key.to_string(),
                    &item.properties.battle_form.as_ref()?.ex_skills.board,
                ))
            }))
        {
            let allowed: BTreeSet<_> = choices.levels.iter().flatten().collect();
            (allowed.len() == 16 && allowed.iter().all(|key| self.skills.contains_key(*key)))
                .require_with(|| format!("invalid EX choices for {owner}"))?;
            choices
                .compounds
                .iter()
                .all(|(key, recipe)| {
                    self.skills.contains_key(key)
                        && !recipe.required.is_empty()
                        && recipe.required.iter().all(|key| allowed.contains(key))
                })
                .require_with(|| format!("invalid EX compound for {owner}"))?;
        }
        Ok(())
    }
}
