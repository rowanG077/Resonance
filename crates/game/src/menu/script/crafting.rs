//! Recipe previews and exchanges always check the current party.
use super::*;
use resonance_content::menu_data::crafting::Recipe;
use resonance_events::party::CraftError;
use service::{Request, number};

menu_enum!(
    RESULT,
    "game::crafting::Result",
    Check {
        Ready,
        MissingMaterials,
        InventoryFull
    }
);

impl<'a> ServiceView<'a> {
    fn crafting_recipe(
        self,
        row: i32,
    ) -> Result<(&'a crate::menu::Resources, &'a Recipe, Check), String> {
        let Self::Crafting(vendor, party) = self else {
            return Err("not at a crafting vendor".into());
        };
        let recipe = vendor
            .recipe(row as usize)
            .ok_or("unknown crafting recipe")?;
        let status = match party.check_recipe(&vendor.resources.session, recipe) {
            Ok(()) => Check::Ready,
            Err(CraftError::MissingMaterials) => Check::MissingMaterials,
            Err(CraftError::InventoryFull) => Check::InventoryFull,
        };
        Ok((&vendor.resources, recipe, status))
    }
}

menu_reads! {
    crafting::recipe(row) => |h| {
        let (resources, recipe, status) = h.service_view()?.crafting_recipe(row)?;
        let item = resources.data.item_ui_handle(&recipe.result).script()?;
    } -> Recipe {
        result = item,
        ingredients = number(recipe.ingredients.len())?,
        status: RESULT = status as i32,
    };
    crafting::ingredient(row, index: usize) => |h| {
        let (resources, recipe, _) = h.service_view()?.crafting_recipe(row)?;
        let (key, &count) = recipe.ingredients.iter().nth(index)
            .ok_or("unknown crafting ingredient")?;
        let id = resources.data.item_ui_handle(key).script()?;
    } -> Ingredient {
        id, required = count,
    };
}

menu_api! {
    crafting::craft(row) -> RESULT => |h| {
        h.require_writable()?;
        let (_, _, status) = h.service_view()?.crafting_recipe(row)?;
        if matches!(h.menu.scripts.field_request, Request::Craft(_)) {
            return Err("multiple crafting requests in one tick".into());
        }
        if status == Check::Ready {
            h.menu.scripts.field_request = Request::Craft(row as usize);
        }
        scalar(status as i32)
    };
}
