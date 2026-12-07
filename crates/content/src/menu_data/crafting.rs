//! Equipment customization recipes and vendor labels.
use anyhow::Result;
use std::collections::BTreeMap;
pub mod document;
resource_paths!(Recipe as RecipeKey; "crafting-recipe", "crafting/recipes", "recipe.jsonc");
resource_paths!(Vendor as VendorKey; "crafting-vendor", "crafting/vendors", "vendor.jsonc");

#[symphonia_script::asset(Default)]
pub struct Data {
    pub recipes: BTreeMap<RecipeKey, Recipe>,
    pub vendors: BTreeMap<VendorKey, Vendor>,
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
        requirements!("missing crafting labels" => self.labels.texts().all(|s| !s.is_empty()));
        for (key, recipe) in &self.recipes {
            requirements!("invalid crafting recipe {key}" =>
                items.contains_key(&recipe.result),
                recipe
                    .ingredients
                    .iter()
                    .all(|(item, count)| items.contains_key(item) && *count > 0)
            );
        }
        for (key, vendor) in &self.vendors {
            requirements!("invalid crafting vendor {key}" =>
                !vendor.name.is_empty(),
                vendor
                    .recipes
                    .keys()
                    .all(|recipe| self.recipes.contains_key(recipe))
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
