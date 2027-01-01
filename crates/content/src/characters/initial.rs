use super::*;
use crate::Required;

#[symphonia_script::asset(sparse, strict)]
pub struct Initial {
    #[required]
    pub costume: crate::costumes::Key,
    #[required]
    pub title: crate::titles::Key,
    #[serde(default)]
    pub titles: std::collections::BTreeSet<crate::titles::Key>,
    #[required]
    pub stats: BTreeMap<Statistic, f64>,
    pub equipment: BTreeMap<Slot, crate::items::Key>,
    #[initial(1)]
    pub level: u8,
    #[initial(50)]
    pub luck: u8,
    pub experience: u32,
    pub affinity: i32,
    pub overlimit: u8,
    pub technique_balance: i8,
    pub techniques: Vec<crate::arte::document::Key>,
    pub shortcuts: BTreeMap<Direction, crate::arte::document::Key>,
    /// Named recipes from game/cooking.json; only nonzero mastery is stored.
    pub cooking: BTreeMap<crate::cooking::Key, u8>,
    /// Physical gem slots 1 through 4.
    pub ex_gems: BTreeMap<u8, Gem>,
    pub compound_ex_skills: Vec<crate::ex_skills::Key>,
    pub recent_compound_ex_skills: Vec<crate::ex_skills::Key>,
}

asset_choices! {
    #[derive(PartialOrd, Ord)]
    #[serde(rename_all = "snake_case")]
    pub enum Direction {
        Neutral,
        Up,
        Down,
        Side,
    }
}
impl Direction {
    pub fn from_index(index: usize) -> Result<Self> {
        Self::ALL
            .get(index)
            .copied()
            .context("invalid technique shortcut slot")
    }

    pub const fn index(self) -> usize {
        self as usize
    }

    pub fn from_input([x, y]: [i8; 2]) -> Self {
        const DIRECTION_THRESHOLD: i8 = 48;
        if y > DIRECTION_THRESHOLD {
            Self::Up
        } else if y < -DIRECTION_THRESHOLD {
            Self::Down
        } else if !(-DIRECTION_THRESHOLD..=DIRECTION_THRESHOLD).contains(&x) {
            Self::Side
        } else {
            Self::Neutral
        }
    }
}
#[symphonia_script::asset(omit_none, strict)]
pub struct Gem {
    pub level: u8,
    pub skill: Option<crate::ex_skills::Key>,
}

impl Initial {
    pub(super) fn prepare(&self) -> Result<CharacterDefinition> {
        let mut stats = [0; 7];
        for (i, stat) in Statistic::ALL.into_iter().enumerate() {
            stats[i] = units(
                stat,
                self.stats.get(&stat).copied().unwrap_or_default(),
                32767,
            )?;
        }
        self.ex_gems
            .keys()
            .all(|slot| (1..=4).contains(slot))
            .require("EX gem slots are numbered 1 through 4")?;
        let mut initial = self.clone();
        initial.titles.insert(self.title.clone());
        Ok(CharacterDefinition {
            initial,
            base_stats: stats,
            growth: Default::default(),
            allowed_techniques: Default::default(),
        })
    }

    pub fn equipment(&self) -> [Option<crate::items::Key>; 6] {
        Slot::ALL.map(|slot| self.equipment.get(&slot).cloned())
    }

    pub fn shortcuts(&self) -> [Option<crate::arte::document::Key>; 4] {
        Direction::ALL.map(|slot| self.shortcuts.get(&slot).cloned())
    }

    pub fn gem_slots(&self) -> [Option<&Gem>; 4] {
        [1, 2, 3, 4].map(|slot| self.ex_gems.get(&slot))
    }
}
