//! Equipment customization recipes and vendor labels.
use crate::prelude::*;
pub mod document;
resource_paths!(Recipe as RecipeKey; "crafting-recipe", "crafting/recipes", "recipe.jsonc");
resource_paths!(Vendor as VendorKey; "crafting-vendor", "crafting/vendors", "vendor.jsonc");

#[derive(Debug, Clone, Default)]
pub struct Data {
    pub recipes: crate::resources::Catalogue<Recipe>,
    pub vendors: crate::resources::Catalogue<Vendor>,
    pub labels: Labels,
}

#[symphonia_script::asset(Default)]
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

#[symphonia_script::asset]
pub struct Recipe {
    pub result: crate::items::Key,
    pub ingredients: BTreeMap<crate::items::Key, u16>,
}

#[symphonia_script::asset]
pub struct Vendor {
    pub name: String,
    pub recipes: BTreeMap<RecipeKey, i32>,
}

impl Vendor {
    pub fn recipes(&self) -> Vec<RecipeKey> {
        crate::resources::ordered_keys(&self.recipes)
    }
}
impl Data {
    pub fn validate(&self, items: &super::MenuItems) -> Result<()> {
        self.labels
            .texts()
            .all(|s| !s.is_empty())
            .require("missing crafting labels")?;
        for (key, recipe) in self.recipes.iter() {
            (items.contains_key(&recipe.result)
                && recipe
                    .ingredients
                    .iter()
                    .all(|(item, count)| items.contains_key(item) && *count > 0))
            .require_with(|| format!("invalid crafting recipe {key}"))?;
        }
        for (key, vendor) in self.vendors.iter() {
            (!vendor.name.is_empty()
                && vendor
                    .recipes
                    .keys()
                    .all(|recipe| self.recipes.contains_key(recipe)))
            .require_with(|| format!("invalid crafting vendor {key}"))?;
        }
        Ok(())
    }
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.labels
            .texts()
            .chain(self.vendors.values().map(|vendor| vendor.name.as_str()))
    }
}
