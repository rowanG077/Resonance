//! New Game Plus purchases use named benefits and authored prices.
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

pub const UNITS_PER_GRADE: u32 = 100;
pub const MAX_GRADE: u32 = 99_999_999;

const LABELS: [&str; 7] = [
    "heading",
    "grade",
    "finish",
    "confirmation",
    "yes",
    "no",
    "total_cost",
];

asset_choices! {
    #[derive(PartialOrd, Ord)]
    #[serde(rename_all = "snake_case")]
    pub enum Benefit {
        ExSkills,
        ExGems,
        Affection,
        IncreasedTension,
        PlayTime,
        MemoryCircles,
        ThirtyItems,
        Gald,
        Recipes,
        CookingAbility,
        Titles,
        Figurines,
        MonsterList,
        CollectorsBook,
        WorldMap,
        MiniGames,
        BattleInfo,
        Tech,
        TechUsage,
        IncreasedHp,
        MinimumHp,
        ComboExperience,
        HalfExperience,
        DoubleExperience,
        TenfoldExperience,
        IncreasedGrade,
    }
}

#[symphonia_script::asset(PartialEq)]
pub struct Shop {
    pub options: Vec<Purchase>,
    pub labels: BTreeMap<String, String>,
}
#[symphonia_script::asset(PartialEq)]
pub struct Purchase {
    pub benefit: Benefit,
    pub price: u32,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excludes: Vec<Benefit>,
}
#[cfg(any(test, feature = "test-support"))]
pub fn fixture() -> Shop {
    Shop {
        options: Benefit::ALL
            .into_iter()
            .map(|benefit| Purchase {
                benefit,
                price: 1,
                name: format!("{benefit:?}"),
                description: "Description".into(),
                excludes: vec![],
            })
            .collect(),
        labels: LABELS
            .into_iter()
            .map(|label| (label.into(), label.into()))
            .collect(),
    }
}

impl Shop {
    pub fn validate(&self) -> Result<()> {
        let benefits: BTreeSet<_> = self.options.iter().map(|p| p.benefit).collect();
        ensure!(
            self.options.len() == Benefit::ALL.len() && benefits.len() == Benefit::ALL.len(),
            "incomplete Grade Shop"
        );
        for option in &self.options {
            ensure!(
                !option.name.is_empty()
                    && !option.description.is_empty()
                    && option.price <= MAX_GRADE / UNITS_PER_GRADE,
                "invalid Grade Shop purchase"
            );
            ensure!(
                !option.excludes.contains(&option.benefit),
                "Grade Shop purchase excludes itself"
            );
        }
        for label in LABELS {
            ensure!(
                self.labels.get(label).is_some_and(|s| !s.is_empty()),
                "missing Grade Shop label {label}"
            );
        }
        Ok(())
    }
    pub fn cost(&self, selected: &BTreeSet<Benefit>) -> Result<u32> {
        let mut total = 0u32;
        for benefit in selected {
            let option = self
                .options
                .iter()
                .find(|p| p.benefit == *benefit)
                .ok_or_else(|| anyhow::anyhow!("Grade Shop purchase is missing"))?;
            ensure!(
                option.excludes.iter().all(|b| !selected.contains(b)),
                "conflicting Grade Shop purchases"
            );
            total = total
                .checked_add(option.price * UNITS_PER_GRADE)
                .ok_or_else(|| anyhow::anyhow!("Grade Shop total overflow"))?;
        }
        Ok(total)
    }
}
