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
const RECIPE: Type = record!("game::crafting::Recipe", result, ingredients, status: RESULT);

const INGREDIENT: Type = record!("game::crafting::Ingredient", id, required);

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
    crafting::recipe(row) -> RECIPE => |h, a| {
        let (resources, recipe, status) = h.service_view()?.crafting_recipe(a[0])?;
        let item = resources.data.item_ui_handle(&recipe.result).map_err(|e| e.to_string())?;
        Ok(NativeResult::Values(vec![item.into(), number(recipe.ingredients.len())?, status as i32]))
    };
    crafting::ingredient(row, index) -> INGREDIENT => |h, a| {
        let (resources, recipe, _) = h.service_view()?.crafting_recipe(a[0])?;
        let (key, &count) = recipe.ingredients.iter().nth(a[1] as usize)
            .ok_or("unknown crafting ingredient")?;
        let id = resources.data.item_ui_handle(key).map_err(|e| e.to_string())?;
        Ok(NativeResult::Values(vec![id.into(), count.into()]))
    };
}

menu_api! {
    crafting::craft(row) -> RESULT => |h, a| {
        h.require_writable()?;
        let (_, _, status) = h.service_view()?.crafting_recipe(a[0])?;
        if matches!(h.menu.scripts.field_request, Request::Craft(_)) {
            return Err("multiple crafting requests in one tick".into());
        }
        if status == Check::Ready {
            h.menu.scripts.field_request = Request::Craft(a[0] as usize);
        }
        scalar(status as i32)
    };
}
