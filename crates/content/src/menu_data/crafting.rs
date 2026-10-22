//! Equipment customization recipes and vendor labels.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub mod document;
pub type RecipeKey = crate::resources::Key<Recipe>;
pub type VendorKey = crate::resources::Key<Vendor>;
impl crate::resources::Resource for Recipe {
    const FAMILY: &'static str = "crafting-recipe";
    const ROOT: &'static str = "crafting/recipes";
    const ENTRY: &'static str = "recipe.jsonc";
}
impl crate::resources::Resource for Vendor {
    const FAMILY: &'static str = "crafting-vendor";
    const ROOT: &'static str = "crafting/vendors";
    const ENTRY: &'static str = "vendor.jsonc";
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Data {
    pub recipes: BTreeMap<RecipeKey, Recipe>,
    pub vendors: BTreeMap<VendorKey, Vendor>,
    pub labels: Labels,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Labels {
    pub heading: String,
    pub confirmation: String,
    pub yes: String,
    pub no: String,
    pub missing_materials: String,
    pub inventory_full: String,
}
impl Labels {
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        [
            &self.heading,
            &self.confirmation,
            &self.yes,
            &self.no,
            &self.missing_materials,
            &self.inventory_full,
        ]
        .into_iter()
        .map(String::as_str)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Recipe {
    pub result: crate::items::Key,
    pub ingredients: BTreeMap<crate::items::Key, u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Vendor {
    pub name: String,
    pub recipes: BTreeMap<String, Offer>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub recipe: RecipeKey,
    pub order: i32,
}
impl Vendor {
    pub fn recipes(&self) -> Vec<RecipeKey> {
        let mut rows: Vec<_> = self.recipes.iter().collect();
        rows.sort_by_key(|(key, offer)| (offer.order, *key));
        rows.into_iter()
            .map(|(_, offer)| offer.recipe.clone())
            .collect()
    }
}
impl Data {
    pub fn validate(&self, items: &super::MenuItems) -> Result<()> {
        ensure!(
            self.labels.texts().all(|s| !s.is_empty()),
            "missing crafting labels"
        );
        for (key, recipe) in &self.recipes {
            ensure!(
                items.contains_key(&recipe.result)
                    && recipe
                        .ingredients
                        .iter()
                        .all(|(item, count)| items.contains_key(item) && *count > 0),
                "invalid crafting recipe {key}"
            );
        }
        for (key, vendor) in &self.vendors {
            ensure!(
                !vendor.name.is_empty()
                    && vendor
                        .recipes
                        .values()
                        .all(|offer| self.recipes.contains_key(&offer.recipe)),
                "invalid crafting vendor {key}"
            );
        }
        Ok(())
    }
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.labels
            .texts()
            .chain(self.vendors.values().map(|vendor| vendor.name.as_str()))
    }
}
