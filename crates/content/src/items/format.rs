use super::*;
use symphonia_constants::PartyCharacterId;

pub use symphonia_constants::ItemCategory as Category;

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
#[repr(usize)]
pub enum Statistic {
    Slash,
    Thrust,
    Defense,
    Intelligence,
    Accuracy,
    Evasion,
    Luck,
}
impl Statistic {
    pub const ALL: [Self; 7] = [
        Self::Slash,
        Self::Thrust,
        Self::Defense,
        Self::Intelligence,
        Self::Accuracy,
        Self::Evasion,
        Self::Luck,
    ];
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum CharacterGroup {
    All,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub enum Characters {
    Group(CharacterGroup),
    Named(Vec<crate::characters::Key>),
}
impl Default for Characters {
    fn default() -> Self {
        Self::Named(Vec::new())
    }
}
impl Characters {
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Named(names) if names.is_empty())
    }
    pub fn contains(&self, character: &crate::characters::Key) -> bool {
        match self {
            Self::Group(CharacterGroup::All) => true,
            Self::Named(owners) => owners.contains(character),
        }
    }
    pub fn from_mask(
        mask: u16,
        bindings: &crate::resources::NativeBindings<crate::characters::Entry>,
    ) -> Result<Self> {
        const ALL: u16 = (1 << PartyCharacterId::ALL.len()) - 1;
        ensure!(mask <= ALL, "unknown native item character mask");
        if mask == ALL {
            return Ok(Self::Group(CharacterGroup::All));
        }
        Ok(Self::Named(
            PartyCharacterId::ALL
                .into_iter()
                .filter(|id| mask & (1 << id.index()) != 0)
                .map(|id| bindings.target(id.into()).cloned())
                .collect::<Result<_>>()?,
        ))
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
#[repr(usize)]
pub enum GrowthStat {
    MaxHp,
    MaxTp,
    Strength,
    Defense,
    Intelligence,
    Evasion,
    Accuracy,
}
impl GrowthStat {
    const ALL: [Self; 7] = [
        Self::MaxHp,
        Self::MaxTp,
        Self::Strength,
        Self::Defense,
        Self::Intelligence,
        Self::Evasion,
        Self::Accuracy,
    ];
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum EncounterAura {
    Holy,
    Dark,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Recover {
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        hp: u8,
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        tp: u8,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        party: bool,
    },
    Revive,
    Cure,
    Transform,
    /// Actual stat points, or a percentage when percent is true.
    Herb {
        stat: GrowthStat,
        amount: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        percent: bool,
    },
    EncounterRate {
        aura: EncounterAura,
    },
}
impl TryFrom<ItemUse> for Action {
    type Error = anyhow::Error;
    fn try_from(action: ItemUse) -> Result<Self> {
        Ok(match action {
            ItemUse::Recover { hp, tp, party } => Self::Recover { hp, tp, party },
            ItemUse::Revive => Self::Revive,
            ItemUse::Cure => Self::Cure,
            ItemUse::Transform => Self::Transform,
            ItemUse::Herb {
                stat,
                amount,
                percent,
            } => Self::Herb {
                stat: *GrowthStat::ALL
                    .get(stat)
                    .context("unknown herb statistic")?,
                amount: f64::from(amount) / if percent { 1.0 } else { 10.0 },
                percent,
            },
            ItemUse::EncounterRate { rate } => Self::EncounterRate {
                aura: match rate {
                    1 => EncounterAura::Holy,
                    2 => EncounterAura::Dark,
                    _ => anyhow::bail!("unknown encounter aura"),
                },
            },
        })
    }
}
impl TryFrom<Action> for ItemUse {
    type Error = anyhow::Error;
    fn try_from(action: Action) -> Result<Self> {
        Ok(match action {
            Action::Recover { hp, tp, party } => Self::Recover { hp, tp, party },
            Action::Revive => Self::Revive,
            Action::Cure => Self::Cure,
            Action::Transform => Self::Transform,
            Action::Herb {
                stat,
                amount,
                percent,
            } => {
                let value = amount * if percent { 1.0 } else { 10.0 };
                ensure!(
                    value.is_finite()
                        && (0.0..=f64::from(u16::MAX)).contains(&value)
                        && (value - value.round()).abs() < 1e-8,
                    "herb amounts require whole percentages or tenths of a stat point"
                );
                Self::Herb {
                    stat: stat as usize,
                    amount: value.round() as u16,
                    percent,
                }
            }
            Action::EncounterRate { aura } => Self::EncounterRate {
                rate: match aura {
                    EncounterAura::Holy => 1,
                    EncounterAura::Dark => 2,
                },
            },
        })
    }
}
