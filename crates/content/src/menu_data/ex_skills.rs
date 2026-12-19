use super::*;
use std::collections::BTreeSet;

/// Authored EX identities used by gameplay projections; these are not saved traits.
macro_rules! ex_effects {
    ($($name:ident => $variant:ident = $id:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, symphonia_script::AssetSchema)]
        #[serde(rename_all = "snake_case")]
        pub enum ExEffect { $($variant),* }
        pub mod ex_effect {
            $(pub const $name: super::ExEffect = super::ExEffect::$variant;)*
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
    STEAL_SUCCESS => StealSuccess = 96,
    TAUNT => Taunt = 3,
    DASH => Dash = 6,
    FIELD_MOBILITY => FieldMobility = 8,
    HOLY_BOTTLE_DURATION => HolyBottleDuration = 18,
    ENCOUNTER_EVASION => EncounterEvasion = 34,
    FIELD_FORAGING => FieldForaging = 44,
    SHOP_DISCOUNT => ShopDiscount = 50,
    FIELD_RECOVERY => FieldRecovery = 53,
    ADDITIONAL_COMBO => AdditionalCombo = 11,
    GUARD_REDUCTION => GuardReduction = 12,
    AILMENT_RESISTANCE => AilmentResistance = 13,
    SKY_COMBO => SkyCombo = 14,
    ABILITY_PLUS => AbilityPlus = 15,
    FOLLOW_UP => FollowUp = 16,
    AERIAL_ARTE => AerialArte = 17,
    RESURRECT => Resurrect = 20,
    BOOST => Boost = 21,
    ANGEL_SONG => AngelSong = 22,
    RHYTHM => Rhythm = 25,
    DAMAGE_REDUCTION => DamageReduction = 26,
    SPEED_CAST => SpeedCast = 27,
    SPELL_SAVE => SpellSave = 28,
    SPELL_CHARGE => SpellCharge = 29,
    NULLIFY_DAMAGE => NullifyDamage = 30,
    QUICK_ITEM => QuickItem = 32,
    HAPPINESS => Happiness = 33,
    PROLONG => Prolong = 35,
    SIX_HIT_COMBO => SixHitCombo = 41,
    SUPER_CHAIN => SuperChain = 42,
    REAR_GUARD => RearGuard = 43,
    ENDURE => Endure = 45,
    CHARGE => Charge = 46,
    STUN_BONUS => StunBonus = 47,
    ALONE => Alone = 48,
    LOW_HP_RECOVERY => LowHpRecovery = 49,
    GUILT => Guilt = 51,
    FLASH => Flash = 52,
    GUARD_DAMAGE_BOOST => GuardDamageBoost = 54,
    PHYSICAL_STABILITY => PhysicalStability = 55,
    RETAIN_UNISON_GAUGE => RetainUnisonGauge = 56,
    COUNTER => Counter = 57,
    PHYSICAL_AILMENT_GUARD => PhysicalAilmentGuard = 58,
    EXTENDED_OVERLIMIT => ExtendedOverlimit = 59,
    REBOUND => Rebound = 60,
    TAUNT_GUARD => TauntGuard = 61,
    HP_GROWTH => HpGrowth = 62,
    TP_GROWTH => TpGrowth = 63,
    TAUNT_CANCEL => TauntCancel = 64,
    QUICK_TURN => QuickTurn = 65,
    BACKSTEP_GUARD => BackstepGuard = 66,
    UNISON_DAMAGE => UnisonDamage = 67,
    IDLE_TP => IdleTp = 68,
    CRITICAL_BONUS => CriticalBonus = 69,
    AERIAL_ARTE_COMPOUND => AerialArteCompound = 70,
    QUICK_ESCAPE => QuickEscape = 71,
    INCREASE_EXPERIENCE => IncreaseExperience = 72,
    JUMP_COMBO => JumpCombo = 73,
    AERIAL_GUARD => AerialGuard = 74,
    TP_COST_REDUCTION => TpCostReduction = 75,
    COUNTER_COMBO => CounterCombo = 76,
    SELF_CURE => SelfCure = 77,
    IDLE_HP_TP => IdleHpTp = 79,
    ITEM_FINDER => ItemFinder = 81,
    GALD_FINDER => GaldFinder = 82,
    LOW_HP_SPECIAL_GUARD => LowHpSpecialGuard = 83,
    REFLECT_DAMAGE => ReflectDamage = 84,
    NULLIFY_DAMAGE_COMPOUND => NullifyDamageCompound = 85,
    COMBO_HP => ComboHp = 87,
    COMBO_TP => ComboTp = 88,
    HAMMER_REVENGE => HammerRevenge = 89,
    PHYSICAL_COUNTER => PhysicalCounter = 90,
    BATTLE_CRY => BattleCry = 91,
    EXPERIENCE_PLUS => ExperiencePlus = 92,
    ANGEL_TEAR => AngelTear = 93,
    PHYSICAL_AILMENT_GUARD_COMPOUND => PhysicalAilmentGuardCompound = 94,
    CASTING_STABILITY => CastingStability = 95,
    LUCKY_RECOVERY => LuckyRecovery = 97,
    ELEMENTAL_STABILITY => ElementalStability = 98,
    MAGICAL_AILMENT_GUARD => MagicalAilmentGuard = 99,
    HARD_HIT => HardHit = 100,
    DOWN_TP => DownTp = 101,
    AIR_BRAKE => AirBrake = 102,
    REDUCER => Reducer = 103,
    RANDOM_CAST => RandomCast = 104,
    NIMBLE => Nimble = 106,
    ROLL => Roll = 107,
    STORED_SPELL_STABILITY => StoredSpellStability = 108,
    DAMAGE_TP => DamageTp = 109,
    SPELL_REVENGE => SpellRevenge = 110,
    CASTING_STABILITY_COMPOUND => CastingStabilityCompound = 111,
    AID_REVENGE => AidRevenge = 113,
    ELEMENTAL_DAMAGE_REDUCTION => ElementalDamageReduction = 114,
    LUCKY_MAGIC => LuckyMagic = 116,
    QUICK_CAST => QuickCast = 117,
    EXTENDED_CONDITIONS => ExtendedConditions = 118,
    SPECIAL_GUARD_REDUCTION => SpecialGuardReduction = 120,
    SPIRIT_HEALER => SpiritHealer = 122,
    ELEMENTAL_PHYSICAL_BOOST => ElementalPhysicalBoost = 129,
    LIFE_DRAIN => LifeDrain = 132,
    SPIRIT_DRAIN => SpiritDrain = 133,
    PHYSICAL_ARTE_BOOST => PhysicalArteBoost = 134,
    TIMED_GUARD => TimedGuard = 135,
    REPRISE => Reprise = 136,
    LANDING => Landing = 137,
    SUPER_BLAST => SuperBlast = 138,
    CHIVALRY => Chivalry = 139,
    IDLE_HP => IdleHp = 140,
    COMBO_FORCE => ComboForce = 142,
    RUN_MAGIC_STABILITY => RunMagicStability = 143,
    AERIAL_SPELL => AerialSpell = 145,
    LUCKY_CHARGE => LuckyCharge = 146,
    CHARGED_NEUTRAL_STABILITY => ChargedNeutralStability = 147,
    TAUNT_HP => TauntHp = 148,
    VARIABLE_ATTACK => VariableAttack = 149,
    CHARGE_GUARD_BREAK => ChargeGuardBreak = 150,
    SUPPRESS_SMALL_HITS => SuppressSmallHits = 151,
    TOUGH_EXPERIENCE => ToughExperience = 152,
    CHARGED_RUN_STABILITY => ChargedRunStability = 153,
    STABILITY => Stability = 154,
    SPECIAL_GUARD_SURVIVAL => SpecialGuardSurvival = 155,
    NORMAL_GUARD => NormalGuard = 156,
    LAST_HIT_RECOVERY => LastHitRecovery = 157,
    TAUNT_VITALS => TauntVitals = 159,
    DOUBLE_JUMP => DoubleJump = 160,
    ADD_COMBO_2 => AddCombo2 = 161,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExTendency {
    Technical,
    Strike,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExActivation {
    Constant,
    Chance,
    BattleEnd,
    Other,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ExStatBonus {
    pub stat: ExStat,
    /// Each bonus is rounded independently from the character's base statistic.
    pub percent: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ExSkill {
    #[serde(default)]
    pub effects: BTreeSet<ExEffect>,
    pub stat_bonuses: Vec<ExStatBonus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_point_tp_cost: Option<u8>,
    pub tendency: Option<ExTendency>,
    pub activation: ExActivation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct CompoundExSkill {
    pub required: Vec<crate::ex_skills::Key>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct CharacterExSkills {
    /// Four choices per gem level, in displayed order. Max gems offer all levels.
    pub levels: [[crate::ex_skills::Key; 4]; 4],
    /// Iterate in the character's declared menu order and resolve saved knowledge by key.
    #[asset_schema(as = "BTreeMap<crate::ex_skills::Key, CompoundExSkill>")]
    pub compounds: indexmap::IndexMap<crate::ex_skills::Key, CompoundExSkill>,
}

impl CharacterExSkills {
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ExSkillData {
    pub skills: BTreeMap<crate::ex_skills::Key, ExSkill>,
    pub characters: BTreeMap<crate::characters::Key, CharacterExSkills>,
    /// Inventory IDs for Lv1 through Lv4, followed by the Max gem.
    pub gem_items: Vec<crate::items::Key>,
    #[serde(default)]
    pub foraging: FieldForaging,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct FieldForaging {
    pub pools: BTreeMap<String, Vec<crate::items::Key>>,
    /// Choose a pool first, then an item within it, preserving category weights.
    pub fields: BTreeMap<crate::field::document::Key, Vec<String>>,
}

impl ExSkillData {
    pub fn validate_rules(&self, items: &super::MenuItems) -> Result<()> {
        ensure!(
            self.foraging
                .pools
                .values()
                .all(|pool| !pool.is_empty() && pool.iter().all(|key| items.contains_key(key)))
                && self
                    .foraging
                    .fields
                    .values()
                    .all(|choices| !choices.is_empty()
                        && choices
                            .iter()
                            .all(|key| self.foraging.pools.contains_key(key))),
            "invalid field foraging pools"
        );
        ensure!(
            !self.skills.is_empty()
                && self.gem_items.len() == 5
                && self.gem_items.iter().all(|key| items.contains_key(key))
                && self.gem_items.iter().collect::<BTreeSet<_>>().len() == 5,
            "invalid EX gem catalogue"
        );
        for (key, skill) in &self.skills {
            ensure!(
                skill.stat_bonuses.iter().all(|bonus| bonus.percent > 0)
                    && skill.save_point_tp_cost.is_none_or(|cost| cost > 0),
                "invalid EX skill {key}"
            );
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
            ensure!(
                allowed.len() == 16 && allowed.iter().all(|key| self.skills.contains_key(*key)),
                "invalid EX choices for {owner}"
            );
            ensure!(
                choices
                    .compounds
                    .iter()
                    .all(|(key, recipe)| self.skills.contains_key(key)
                        && !recipe.required.is_empty()
                        && recipe.required.iter().all(|key| allowed.contains(key))),
                "invalid EX compound for {owner}"
            );
        }
        Ok(())
    }
}
