use super::*;

pub const RECIPE_COUNT: usize = 24;
pub const RECIPE_ROWS: usize = 14;

asset_choices! {
    #[derive(PartialOrd, Ord)]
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
}

pub use crate::cooking::{
    Group as IngredientGroup, Ingredient, Preferences as FoodPreferences, Recipe,
};
#[derive(Debug, Clone, Default)]
pub struct CookingData {
    pub recipes: crate::resources::Catalogue<Recipe>,
    pub groups: crate::resources::Catalogue<IngredientGroup>,
    pub preferences: BTreeMap<crate::characters::Key, FoodPreferences>,
    /// Genis's personal EX skill increases the meal's recovery.
    pub bonus_skill: Option<crate::ex_skills::Key>,
    pub affinity_owner: Option<crate::characters::Key>,
}
impl CookingData {
    /// Also used for catalogues assembled or edited in memory, where the
    /// library's schema has not checked ingredient references.
    pub fn validate(&self, items: &super::MenuItems) -> Result<()> {
        let valid_item = |key: &crate::items::Key| items.contains_key(key);
        let valid_ingredient = |ingredient: &Ingredient| match ingredient {
            Ingredient::Item(key) => valid_item(key),
            Ingredient::Any(key) => self.groups.contains_key(key),
        };
        for (key, group) in self.groups.iter() {
            group.validate().with_context(|| key.to_string())?;
            group
                .items
                .iter()
                .all(valid_item)
                .require_with(|| format!("invalid ingredient group {key}"))?;
        }
        self.preferences
            .values()
            .all(|preferences| {
                preferences
                    .likes
                    .iter()
                    .chain(&preferences.dislikes)
                    .all(valid_item)
            })
            .require("invalid food preference")?;
        for (key, recipe) in self.recipes.iter() {
            recipe.validate().with_context(|| key.to_string())?;
            let extras = recipe
                .cooks
                .values()
                .flat_map(|cook| &cook.grades)
                .flat_map(|grade| &grade.extras);
            recipe
                .required
                .iter()
                .chain(extras)
                .all(valid_ingredient)
                .require_with(|| format!("invalid ingredient in recipe {key}"))?;
        }
        Ok(())
    }
}
