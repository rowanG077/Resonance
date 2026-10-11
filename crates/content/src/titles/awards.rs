use super::*;

/// Saved equipment order; these are physical slots, not resource identities.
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
pub enum Slot {
    Weapon,
    Body,
    Head,
    Accessory1,
    Accessory2,
    Arm,
}
impl Slot {
    pub const ALL: [Self; 6] = [
        Self::Weapon,
        Self::Body,
        Self::Head,
        Self::Accessory1,
        Self::Accessory2,
        Self::Arm,
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
// The schema closes this flattened record before Serde decodes its tagged condition.
pub struct Award {
    pub order: i32,
    #[serde(flatten)]
    pub condition: Condition,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    Level {
        minimum: u8,
    },
    Combo {
        minimum: u16,
    },
    Battle {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        manual: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        at_entry: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        formation: Option<crate::battle_rules::FormationKey>,
        check: BattleCheck,
    },
    Equipment {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        check_leader: bool,
        requirements: Vec<menu_data::EquipmentRequirement>,
    },
}

/// One condition on the recipient, party or encounter. Multiple awards on the
/// same title are alternatives, including different qualifying party rosters.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BattleCheck {
    WoodenBladeOnly,
    NoEscape,
    NoDeath,
    NoGel,
    LevelDifferenceAtMost {
        maximum: i8,
    },
    LevelDifferenceAtLeast {
        minimum: i8,
    },
    HardVictories {
        minimum: u16,
    },
    PartyComposition {
        characters: Vec<characters::Key>,
        minimum: u8,
    },
    NormalChain {
        minimum: u8,
    },
    RepeatedTechnique {
        minimum: u16,
    },
    Theft {
        minimum: u16,
    },
    SoleCommand,
    Assists {
        minimum: u8,
    },
    Deaths {
        minimum: u8,
    },
    Survivor {
        minimum_party: u8,
        maximum_alive: u8,
    },
    Items {
        minimum: u8,
    },
    Potions {
        minimum: u8,
    },
    Knockdowns {
        minimum: u8,
    },
    WeaponChanges {
        minimum: u8,
    },
    NullifiedContacts {
        minimum: u8,
    },
    GuardBreaks {
        minimum: u8,
    },
    HuntingStreak {
        minimum: u8,
    },
    StrategyOrders {
        minimum: u8,
    },
    Voices {
        minimum: u8,
    },
    UnisonStarts {
        minimum: u8,
    },
    NoDamageOutsideUnison,
    EscapeCancellations {
        minimum: u8,
    },
    LedEscapes {
        minimum: u8,
    },
    PoisonedAtEntryAndVictory,
    NoArte,
    NoRunning,
    NoAttackOrHit,
    SpellElements {
        mask: u8,
    },
}
