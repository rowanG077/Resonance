use super::*;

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
        let equipment = Slot::ALL.map(|slot| self.equipment.get(&slot).cloned());
        let shortcuts = Direction::ALL.map(|slot| self.shortcuts.get(&slot).cloned());
        let (mut ex_gems, mut ex_skills) = ([0; 4], std::array::from_fn(|_| None));
        for (slot, gem) in &self.ex_gems {
            ensure!(
                (1..=4).contains(slot),
                "EX gem slots are numbered 1 through 4"
            );
            ex_gems[usize::from(*slot - 1)] = gem.level;
            ex_skills[usize::from(*slot - 1)] = gem.skill.clone();
        }
        let mut titles = self.titles.clone();
        titles.insert(self.title.clone());
        Ok(CharacterDefinition {
            costume: self.costume.clone(),
            title: self.title.clone(),
            titles,
            base_stats: stats,
            equipment,
            shortcuts,
            cooking: self.cooking.clone(),
            ex_gems,
            ex_skills,
            level: self.level,
            luck: self.luck,
            experience: self.experience,
            affinity: self.affinity,
            overlimit: self.overlimit,
            technique_balance: self.technique_balance,
            techniques: self.techniques.iter().cloned().collect(),
            compound_ex_skills: self.compound_ex_skills.iter().cloned().collect(),
            recent_compound_ex_skills: self.recent_compound_ex_skills.iter().cloned().collect(),
            allowed_techniques: vec![],
            level_techniques: BTreeMap::new(),
            growth: std::array::from_fn(|_| StatGrowth {
                base: 0,
                random: 0,
                title_bonus: 0,
            }),
        })
    }
}
