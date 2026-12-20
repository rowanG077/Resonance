use super::*;
use crate::Required;
use symphonia_constants::PartyCharacterId;

pub use symphonia_constants::ItemCategory as Category;

#[symphonia_script::asset(snake_case, Copy)]
pub enum CharacterGroup {
    All,
}
#[symphonia_script::asset]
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
        (mask <= ALL).require("unknown native item character mask")?;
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

asset_choices! {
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
}
impl GrowthStat {
    /// Flat non-vital attributes use tenths internally. Vitals and percentages use whole units.
    pub fn units(self, amount: f64, percent: bool) -> u16 {
        let scale = if percent || matches!(self, Self::MaxHp | Self::MaxTp) {
            1.0
        } else {
            10.0
        };
        (amount * scale).round() as u16
    }
}
#[symphonia_script::asset(snake_case, Copy)]
#[repr(u8)]
pub enum EncounterAura {
    Holy = 1,
    Dark = 2,
}
#[symphonia_script::asset(sparse(hp, tp, party, percent), kind, strict, Copy)]
pub enum Action {
    Recover {
        hp: u8,
        tp: u8,
        party: bool,
    },
    Revive,
    Cure,
    Transform,
    /// Actual stat points, or a percentage when percent is true.
    Herb {
        stat: GrowthStat,
        amount: f64,
        percent: bool,
    },
    EncounterRate {
        aura: EncounterAura,
    },
}
