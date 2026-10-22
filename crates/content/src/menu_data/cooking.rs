use super::*;

pub const RECIPE_COUNT: usize = 24;
pub const RECIPE_ROWS: usize = 14;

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
pub enum MealEffect {
    HpRecovery,
    TpRecovery,
    CurePoison,
    CureParalysis,
    CurePetrify,
    CureCurse,
    Revive,
    AttackBoost,
    DefenseBoost,
    AccuracyBoost,
    MagicAttackBoost,
    MagicDefenseBoost,
}
impl MealEffect {
    pub const ALL: [Self; 12] = [
        Self::HpRecovery,
        Self::TpRecovery,
        Self::CurePoison,
        Self::CureParalysis,
        Self::CurePetrify,
        Self::CureCurse,
        Self::Revive,
        Self::AttackBoost,
        Self::DefenseBoost,
        Self::AccuracyBoost,
        Self::MagicAttackBoost,
        Self::MagicDefenseBoost,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum Ingredient {
    None,
    Item(crate::items::Key),
    Any(crate::cooking::GroupKey),
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct IngredientGroup {
    pub category: u8,
    pub items: Vec<crate::items::Key>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct RecipeGrade {
    pub effects: Vec<MealEffect>,
    pub recovery: u8,
    pub extras: Vec<Ingredient>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct RecipeCook {
    pub base_stars: u8,
    pub grades: [RecipeGrade; 3],
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Recipe {
    pub order: i32,
    pub required: Vec<Ingredient>,
    pub cooks: BTreeMap<crate::characters::Key, RecipeCook>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct FoodPreferences {
    pub likes: Vec<crate::items::Key>,
    pub dislikes: Vec<crate::items::Key>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct CookingData {
    pub recipes: BTreeMap<crate::cooking::Key, Recipe>,
    pub groups: BTreeMap<crate::cooking::GroupKey, IngredientGroup>,
    pub preferences: BTreeMap<crate::characters::Key, FoodPreferences>,
    /// Genis's personal EX skill increases the meal's recovery.
    pub bonus_skill: Option<crate::ex_skills::Key>,
    #[serde(default)]
    pub affinity_owner: Option<crate::characters::Key>,
}
impl CookingData {
    pub fn validate(&self, items: &super::MenuItems) -> Result<()> {
        let valid_item = |key: &crate::items::Key| items.contains_key(key);
        let valid_ingredient = |ingredient: &Ingredient| match ingredient {
            Ingredient::None => true,
            Ingredient::Item(key) => valid_item(key),
            Ingredient::Any(key) => self.groups.contains_key(key),
        };
        ensure!(
            self.groups.values().all(|group| group.category <= 49
                && !group.items.is_empty()
                && group.items.iter().all(valid_item)),
            "invalid ingredient group"
        );
        ensure!(
            self.preferences.values().all(|preferences| preferences
                .likes
                .iter()
                .chain(&preferences.dislikes)
                .all(valid_item)),
            "invalid food preference"
        );
        for (key, recipe) in &self.recipes {
            ensure!(
                !recipe.required.is_empty()
                    && recipe.required.len() <= 3
                    && recipe.required.iter().all(valid_ingredient)
                    && !recipe.cooks.is_empty()
                    && recipe
                        .cooks
                        .values()
                        .all(|cook| (1..=6).contains(&cook.base_stars)
                            && cook.grades.iter().all(|grade| grade.effects.len()
                                <= MealEffect::ALL.len()
                                && grade.recovery <= 100
                                && grade.extras.len() <= 9 - recipe.required.len()
                                && grade.extras.iter().all(valid_ingredient))),
                "invalid recipe {key}"
            );
        }
        Ok(())
    }
}
