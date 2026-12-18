use super::*;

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
pub enum Element {
    Water,
    Wind,
    Fire,
    Earth,
    Lightning,
    Ice,
    Light,
    Darkness,
}
impl Element {
    pub const ALL: [Self; 8] = [
        Self::Water,
        Self::Wind,
        Self::Fire,
        Self::Earth,
        Self::Lightning,
        Self::Ice,
        Self::Light,
        Self::Darkness,
    ];
}

/// Ailment groups applied or prevented by equipment.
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
pub enum EquipmentAilment {
    Poison,
    Stun,
    Paralysis,
    Weak,
    Petrify,
    Curse,
    Heavy,
    PhysicalAilments,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TpDiscount {
    #[default]
    None,
    Third,
    Half,
}
impl TpDiscount {
    pub fn apply(self, cost: u32) -> u32 {
        match self {
            Self::None => cost,
            Self::Third => (u64::from(cost) * 2 / 3) as u32,
            Self::Half => cost / 2,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentRescue {
    Chance,
    Consumable,
}

#[derive(
    Debug, Clone, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct EquipmentProperties {
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub combo_damage: ComboDamage,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub free_arte_chance: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub attack_element: Option<Element>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub neutral_resistance: i8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub resistance: BTreeMap<Element, i8>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub critical_chance_bonus: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub technique_drift: i8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub species_bonus: Option<crate::battle_profile::Species>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub stat_bonuses: Vec<ExStatBonus>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub tp_discount: TpDiscount,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub rescue: Option<EquipmentRescue>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub immunities: std::collections::BTreeSet<EquipmentAilment>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub ailments: std::collections::BTreeSet<EquipmentAilment>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub hp_regeneration: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub tp_regeneration: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub movement_bonus: i16,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub experience_percent: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub ailment_resistance: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub short_stun: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub faster_casting: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub kill_hp_recovery: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub kill_tp_recovery: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub physical_damage_boost: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub physical_damage_reduction: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub magic_damage_boost: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub gald_one_and_a_half: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub gald_double: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub defense_halved: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub quick_escape: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub kills_damage: bool,
    /// Named status-page descriptions; these never select gameplay effects.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub descriptions: Vec<crate::items::DescriptionKey>,
    /// A selected item whose behavior is unavailable cannot enter battle.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub unsupported_modifier: bool,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct ComboDamage {
    /// Percent per prior hit, rounded to the nearest hundredth of a percent.
    pub per_hit: f64,
    pub limit: u8,
}
impl ComboDamage {
    pub fn bonus_basis_points(self, previous_hits: u32) -> u32 {
        previous_hits
            .saturating_mul((self.per_hit * 100.0).round() as u32)
            .min(u32::from(self.limit) * 100)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EquipmentEffect {
    pub suppresses: Vec<crate::items::DescriptionKey>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct StatusData {
    pub equipment_effects: BTreeMap<crate::items::DescriptionKey, EquipmentEffect>,
}
impl StatusData {
    pub fn validate(&self, items: &super::MenuItems) -> Result<()> {
        ensure!(
            self.equipment_effects
                .iter()
                .all(|(id, e)| !e.suppresses.contains(id)
                    && e.suppresses
                        .iter()
                        .all(|i| self.equipment_effects.contains_key(i)))
                && items.values().all(|i| i
                    .properties
                    .descriptions
                    .iter()
                    .all(|id| self.equipment_effects.contains_key(id))),
            "invalid equipment effects"
        );
        Ok(())
    }
}
