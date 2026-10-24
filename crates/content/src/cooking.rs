//! Recipes and ingredient groups keep their own filesystem resource identities.
use crate::{diagnostics::Diagnostics, menu_data as runtime};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const PATH: &str = "game/cooking.jsonc";
pub type Key = crate::resources::Key<Recipe>;
pub type GroupKey = crate::resources::Key<Group>;
impl crate::resources::Resource for Recipe {
    const FAMILY: &'static str = "recipe";
    const ROOT: &'static str = "cooking/recipes";
    const ENTRY: &'static str = "recipe.jsonc";
}
impl crate::resources::Resource for Group {
    const FAMILY: &'static str = "ingredient-group";
    const ROOT: &'static str = "cooking/groups";
    const ENTRY: &'static str = "group.jsonc";
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub order: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<crate::items::Icon>,
    #[serde(default)]
    pub text: Value,
    pub effects: Vec<runtime::MealEffect>,
    pub required: Vec<Ingredient>,
    pub cooks: BTreeMap<crate::characters::Key, Cook>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Cook {
    pub stars: u8,
    pub recovery: [u8; 3],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extras: Vec<Ingredient>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub enum Ingredient {
    Item(crate::items::Key),
    Selection(Selection),
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<crate::items::Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub any: Option<GroupKey>,
    #[serde(default, skip_serializing_if = "zero")]
    pub from_mastery: u8,
    #[serde(default = "eight", skip_serializing_if = "is_eight")]
    pub through_mastery: u8,
}
fn zero(value: &u8) -> bool {
    *value == 0
}
fn eight() -> u8 {
    8
}
fn is_eight(value: &u8) -> bool {
    *value == 8
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Group {
    #[serde(default)]
    pub name: Value,
    pub icon: Icon,
    pub items: Vec<crate::items::Key>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub likes: Vec<crate::items::Key>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dislikes: Vec<crate::items::Key>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub preferences: BTreeMap<crate::characters::Key, Preferences>,
    pub bonus_skill: Option<crate::ex_skills::Key>,
    pub affinity_owner: Option<crate::characters::Key>,
    #[serde(default)]
    pub labels: Value,
    #[serde(default)]
    pub effect_names: BTreeMap<runtime::MealEffect, Value>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    Meat,
    Fish,
    Vegetable,
    Fruit,
    Carbs,
    MiscellaneousFood,
    Greens,
}
impl Icon {
    pub fn from_index(index: u8) -> Result<Self> {
        Ok(match index {
            7 => Self::Meat,
            8 => Self::Fish,
            9 => Self::Vegetable,
            10 => Self::Fruit,
            11 => Self::Carbs,
            12 => Self::MiscellaneousFood,
            49 => Self::Greens,
            _ => anyhow::bail!("unsupported cooking icon {index}"),
        })
    }
    pub fn index(self) -> u8 {
        match self {
            Self::Meat => 7,
            Self::Fish => 8,
            Self::Vegetable => 9,
            Self::Fruit => 10,
            Self::Carbs => 11,
            Self::MiscellaneousFood => 12,
            Self::Greens => 49,
        }
    }
}

impl Ingredient {
    fn prepare(&self) -> Result<(runtime::Ingredient, u8, u8)> {
        Ok(match self {
            Self::Item(key) => (runtime::Ingredient::Item(key.clone()), 0, 8),
            Self::Selection(rule) => {
                ensure!(
                    matches!(rule.from_mastery, 0 | 3 | 6)
                        && matches!(rule.through_mastery, 2 | 5 | 8)
                        && rule.from_mastery <= rule.through_mastery,
                    "ingredient mastery bounds must cover complete grades"
                );
                let ingredient = match (&rule.item, &rule.any) {
                    (Some(key), None) => runtime::Ingredient::Item(key.clone()),
                    (None, Some(key)) => runtime::Ingredient::Any(key.clone()),
                    _ => anyhow::bail!("ingredient needs exactly one of item or any"),
                };
                (ingredient, rule.from_mastery, rule.through_mastery)
            }
        })
    }
}
pub fn prepare(files: &crate::prepared::Files) -> Result<runtime::CookingData> {
    let configuration = files.document::<Configuration>(PATH)?;
    let mut recipes = BTreeMap::new();
    for (key, recipe) in files.catalogue::<Recipe>()?.iter() {
        let required = recipe
            .required
            .iter()
            .map(|ingredient| {
                let (ingredient, from, through) = ingredient.prepare()?;
                ensure!(
                    from == 0 && through == 8,
                    "required ingredients cannot depend on mastery"
                );
                Ok(ingredient)
            })
            .collect::<Result<_>>()?;
        let cooks = recipe
            .cooks
            .iter()
            .map(|(owner, cook)| {
                let extras = cook
                    .extras
                    .iter()
                    .map(Ingredient::prepare)
                    .collect::<Result<Vec<_>>>()?;
                Ok((
                    owner.clone(),
                    runtime::RecipeCook {
                        base_stars: cook.stars,
                        grades: std::array::from_fn(|grade| runtime::RecipeGrade {
                            effects: recipe.effects.clone(),
                            recovery: cook.recovery[grade],
                            extras: extras
                                .iter()
                                .filter(|(_, from, through)| {
                                    *from <= grade as u8 * 3 && *through >= grade as u8 * 3
                                })
                                .map(|(ingredient, _, _)| ingredient.clone())
                                .collect(),
                        }),
                    },
                ))
            })
            .collect::<Result<_>>()?;
        recipes.insert(
            key.clone(),
            runtime::Recipe {
                order: recipe.order,
                required,
                cooks,
            },
        );
    }
    Ok(runtime::CookingData {
        recipes,
        groups: files
            .catalogue::<Group>()?
            .iter()
            .map(|(key, group)| {
                (
                    key.clone(),
                    runtime::IngredientGroup {
                        category: group.icon.index(),
                        items: group.items.clone(),
                    },
                )
            })
            .collect(),
        preferences: configuration
            .preferences
            .iter()
            .map(|(key, preference)| {
                (
                    key.clone(),
                    runtime::FoodPreferences {
                        likes: preference.likes.clone(),
                        dislikes: preference.dislikes.clone(),
                    },
                )
            })
            .collect(),
        bonus_skill: configuration.bonus_skill.clone(),
        affinity_owner: configuration.affinity_owner.clone(),
    })
}
pub fn captions(
    files: &crate::prepared::Files,
    diagnostics: &Diagnostics,
) -> Result<Option<runtime::CookingText>> {
    let configuration = files.document::<Configuration>(PATH)?;
    let recipes = files
        .catalogue::<Recipe>()?
        .iter()
        .map(|(key, recipe)| {
            Ok((
                key.clone(),
                diagnostics.attempt(
                    &format!("recipe caption {key}"),
                    serde_json::from_value(recipe.text.clone()).map_err(Into::into),
                )?,
            ))
        })
        .collect::<Result<_>>()?;
    diagnostics.attempt(
        "cooking captions",
        (|| {
            Ok(runtime::CookingText {
                recipes,
                groups: files
                    .catalogue::<Group>()?
                    .iter()
                    .map(|(key, group)| {
                        Ok((key.clone(), serde_json::from_value(group.name.clone())?))
                    })
                    .collect::<Result<_>>()?,
                labels: serde_json::from_value(configuration.labels.clone())?,
                effects: Some(
                    runtime::MealEffect::ALL
                        .into_iter()
                        .map(|effect| {
                            serde_json::from_value(
                                configuration
                                    .effect_names
                                    .get(&effect)
                                    .context("missing cooking effect name")?
                                    .clone(),
                            )
                            .map_err(anyhow::Error::from)
                        })
                        .collect::<Result<Vec<_>>>()?
                        .try_into()
                        .unwrap(),
                ),
            })
        })(),
    )
}
#[cfg(test)]
mod tests;
