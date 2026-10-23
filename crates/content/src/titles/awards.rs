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
    Equipment {
        requirements: Vec<menu_data::EquipmentRequirement>,
    },
}
