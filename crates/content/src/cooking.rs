//! Recipes and ingredient groups keep their own filesystem resource identities.
use crate::menu_data as runtime;
use crate::prelude::*;
use serde_json::Value;

pub const PATH: &str = "game/cooking.jsonc";
pub type Key = crate::resources::Key<Recipe>;
pub type GroupKey = crate::resources::Key<Group>;

impl Resource for Recipe {
    resource_paths!("recipe", "cooking/recipes");

    fn validate(&self) -> Result<()> {
        (1..=3)
            .contains(&self.required.len())
            .require("recipe needs 1 to 3 required ingredients")?;
        (self.effects.len() <= runtime::MealEffect::ALL.len()).require("too many meal effects")?;
        (!self.cooks.is_empty()).require("recipe needs at least one cook")?;
        for (chef, cook) in &self.cooks {
            (1..=6)
                .contains(&cook.stars)
                .require_with(|| format!("{chef} needs 1 to 6 cooking stars"))?;
            for (index, grade) in cook.grades.iter().enumerate() {
                (grade.recovery <= 100)
                    .require_with(|| format!("{chef} grade {index} recovery exceeds 100%"))?;
                (grade.extras.len() + self.required.len() <= 9)
                    .require_with(|| format!("{chef} grade {index} exceeds 9 ingredients"))?;
            }
        }
        Ok(())
    }
}

impl Resource for Group {
    resource_paths!("ingredient-group", "cooking/groups", "group.jsonc");

    fn validate(&self) -> Result<()> {
        (!self.items.is_empty()).require("ingredient group needs at least one item")
    }
}

#[symphonia_script::asset(omit_none, strict)]
pub struct Recipe {
    pub order: i32,
    pub icon: Option<crate::items::Icon>,
    #[serde(default)]
    #[asset_schema(as = "Value")]
    pub text: crate::menu::Caption<runtime::NamedText>,
    pub effects: Vec<runtime::MealEffect>,
    pub required: Vec<Ingredient>,
    pub cooks: BTreeMap<crate::characters::Key, Cook>,
}
#[symphonia_script::asset(strict)]
pub struct Cook {
    pub stars: u8,
    /// Mastery 0–2, 3–5 and 6–8, in that order.
    pub grades: [Grade; 3],
}
#[symphonia_script::asset(sparse(extras), strict, Default)]
pub struct Grade {
    pub recovery: u8,
    pub extras: Vec<Ingredient>,
}
#[symphonia_script::asset(snake_case, PartialEq, Eq)]
pub enum Ingredient {
    Item(crate::items::Key),
    Any(GroupKey),
}
#[symphonia_script::asset(strict)]
pub struct Group {
    #[serde(default)]
    pub name: Value,
    pub icon: Icon,
    pub items: Vec<crate::items::Key>,
}
#[symphonia_script::asset(sparse, strict, Default)]
pub struct Preferences {
    pub likes: Vec<crate::items::Key>,
    pub dislikes: Vec<crate::items::Key>,
}
#[symphonia_script::asset(strict)]
pub struct Configuration {
    pub preferences: BTreeMap<crate::characters::Key, Preferences>,
    pub bonus_skill: Option<crate::ex_skills::Key>,
    pub affinity_owner: Option<crate::characters::Key>,
    #[serde(default)]
    pub labels: Value,
    #[serde(default)]
    pub effect_names: BTreeMap<runtime::MealEffect, Value>,
}
asset_choices! {
    mapped index -> u8;
    #[serde(rename_all = "snake_case")]
    pub enum Icon {
        Meat => 7,
        Fish => 8,
        Vegetable => 9,
        Fruit => 10,
        Carbs => 11,
        MiscellaneousFood => 12,
        Greens => 49,
    }
}
impl Icon {
    pub fn from_index(index: u8) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|icon| icon.index() == index)
            .with_context(|| format!("unsupported cooking icon {index}"))
    }
}

pub fn prepare(library: &Library) -> Result<runtime::CookingData> {
    let configuration = library.document::<Configuration>(PATH)?;
    Ok(runtime::CookingData {
        recipes: library.catalogue::<Recipe>()?.clone(),
        groups: library.catalogue::<Group>()?.clone(),
        preferences: configuration.preferences.clone(),
        bonus_skill: configuration.bonus_skill.clone(),
        affinity_owner: configuration.affinity_owner.clone(),
    })
}
pub fn captions(
    library: &Library,
    diagnostics: &Diagnostics,
) -> Result<Option<runtime::CookingText>> {
    let configuration = library.document::<Configuration>(PATH)?;
    for (key, raw) in library.catalogue::<Recipe>()?.unavailable() {
        diagnostics.decode::<runtime::NamedText>(&format!("recipe caption {key}"), raw.clone())?;
    }
    diagnostics.attempt(
        "cooking captions",
        (|| {
            for group in library.catalogue::<Group>()?.values() {
                if !group.name.is_string() {
                    serde_json::from_value::<String>(group.name.clone())?;
                }
            }
            Ok(runtime::CookingText {
                labels: serde_json::from_value(configuration.labels.clone())?,
                effects: runtime::MealEffect::ALL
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
            })
        })(),
    )
}
#[cfg(test)]
pub(crate) mod tests;
