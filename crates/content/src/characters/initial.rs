use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Initial {
    pub costume: crate::costumes::Key,
    pub title: crate::titles::Key,
    #[serde(default)]
    pub titles: std::collections::BTreeSet<crate::titles::Key>,
    pub stats: BTreeMap<Statistic, f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub equipment: BTreeMap<Slot, crate::items::Key>,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub level: u8,
    #[serde(default = "luck", skip_serializing_if = "default_luck")]
    pub luck: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub experience: u32,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub affinity: i32,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub overlimit: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub technique_balance: i8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub techniques: Vec<crate::arte::document::Key>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shortcuts: BTreeMap<Direction, crate::arte::document::Key>,
    /// Named recipes from game/cooking.json; only nonzero mastery is stored.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cooking: BTreeMap<crate::cooking::Key, u8>,
    /// Physical gem slots 1 through 4.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ex_gems: BTreeMap<u8, Gem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compound_ex_skills: Vec<crate::ex_skills::Key>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_compound_ex_skills: Vec<crate::ex_skills::Key>,
}
fn one() -> u8 {
    1
}
fn is_one(v: &u8) -> bool {
    *v == 1
}
fn luck() -> u8 {
    50
}
fn default_luck(v: &u8) -> bool {
    *v == 50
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
pub enum Direction {
    Neutral,
    Up,
    Down,
    Side,
}
impl Direction {
    pub const ALL: [Self; 4] = [Self::Neutral, Self::Up, Self::Down, Self::Side];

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
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Gem {
    pub level: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
        let mut equipment = std::array::from_fn(|_| None);
        for (slot, key) in &self.equipment {
            equipment[*slot as usize] = Some(key.clone());
        }
        let mut shortcuts = std::array::from_fn(|_| None);
        for (direction, key) in &self.shortcuts {
            shortcuts[*direction as usize] = Some(key.clone());
        }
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
