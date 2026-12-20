//! Recipe previews and exchanges always check the current party.
use super::*;
use resonance_content::menu_data::crafting::Recipe;
use resonance_events::party::CraftError;
use service::{Request, number};

menu_enum! { RESULT = crafting::Result as Check { Ready, MissingMaterials, InventoryFull } }

impl<'a> Vendor<'a> {
    fn crafting_recipe(self, row: i32) -> Reply<(&'a crate::menu::Resources, &'a Recipe, Check)> {
        let vendor = self.activity.crafting().ok_or("not at a crafting vendor")?;
        let resources = &self.activity.resources;
        let recipe = vendor
            .recipe(resources, row as usize)
            .ok_or("unknown crafting recipe")?;
        let status = match self.party.check_recipe(&resources.session, recipe) {
            Ok(()) => Check::Ready,
            Err(CraftError::MissingMaterials) => Check::MissingMaterials,
            Err(CraftError::InventoryFull) => Check::InventoryFull,
        };
        Ok((resources, recipe, status))
    }
}

menu_reads! {
    crafting::recipe(row) =>
        |(resources, recipe, status) = vendor().crafting_recipe(row)| {
        let item = resources.session.rules.item_ui_handle(&recipe.result).script()?;
    } -> Recipe {
        result = item,
        ingredients = number(recipe.ingredients.len())?,
        status: RESULT = status as i32,
    };
    crafting::ingredient(row, index: usize) =>
        |(resources, recipe, _) = vendor().crafting_recipe(row)| {
        let (key, &count) = recipe.ingredients.iter().nth(index)
            .ok_or("unknown crafting ingredient")?;
        let id = resources.session.rules.item_ui_handle(key).script()?;
    } -> Ingredient {
        id, required = count,
    };
}

menu_api! {
    crafting::craft(row) -> RESULT => |h = writable()| {
        let (_, _, status) = h.vendor()?.crafting_recipe(row)?;
        reject!(
            matches!(h.effects.order, Request::Craft(_)),
            "multiple crafting requests in one tick"
        );
        if status == Check::Ready {
            h.effects.order = Request::Craft(row as usize);
        }
        status as i32
    };
}
