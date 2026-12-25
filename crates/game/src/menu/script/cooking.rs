//! Saved chef and recipe queries, explicit assignments and meal transactions.
use super::*;
use resonance_content::{
    cooking::{Key as RecipeKey, Recipe as RecipeAsset},
    menu_data::{Ingredient, MealEffect, MenuData, Recipe},
};
use resonance_events::party::{CookingError, Meal, Party};

const SELECTION: Type = record!("game::cooking::Selection", chef, recipe, count);
const EFFECT: Type = record!("game::cooking::Effect", name: TEXT, recovery);
const MEAL: Type = record! {
    "game::cooking::Meal", success: Bool, ingredients, effect_count,
    effects: Type::Array { element: &EFFECT, len: MealEffect::ALL.len() as u16 },
};

const RECIPE: Type = record! {
    "game::cooking::Recipe", known: Bool, available: Bool, icon, name: TEXT,
    description: TEXT, stars, grade, required, ingredients,
};
const SOURCE: Type = variants!("game::cooking::Source", Recipe(I32, I32) = 0, Meal = 1);
const INGREDIENT: Type = record!("game::cooking::Ingredient", name: TEXT, category, stock);
const USE: Type = record!("game::cooking::IngredientRecipe", name: TEXT, required: Bool);

const OUTCOME: Type = variants! {
    "game::cooking::Outcome",
    Prepared = 0, UnavailableCook = 1, UnknownRecipe = 2, MissingIngredients = 3, Full = 4,
};

#[derive(Default)]
pub(super) struct Cache {
    rows: Option<Vec<RecipeKey>>,
    uses: Option<(i32, Vec<(RecipeKey, bool)>)>,
}

impl Cache {
    fn rows(&mut self, menu: &Menu) -> &[RecipeKey] {
        self.rows.get_or_insert_with(|| menu.cooking_recipes())
    }

    fn recipe(&mut self, menu: &Menu, row: i32) -> Result<&RecipeKey, String> {
        self.rows(menu)
            .get(row as usize)
            .ok_or_else(|| "invalid recipe row".into())
    }
}

fn meal(menu: &Menu) -> Result<&Meal, String> {
    menu.drafts()
        .cooked_meal
        .as_ref()
        .ok_or_else(|| "no meal".into())
}

fn chef<'a>(
    party: &Party,
    key: &RecipeKey,
    recipe: &'a Recipe,
    slot: i32,
) -> Result<(u8, u8, &'a [Ingredient]), String> {
    let owner = party
        .formation
        .get(slot as usize)
        .ok_or("unknown formation slot")?;
    let member = party.member(owner).ok_or("missing formation member")?;
    let grade = member.cooking.get(key).copied().unwrap_or_default() / 3;
    let cook = recipe.cooks.get(owner);
    let extras = cook
        .and_then(|c| c.grades.get(usize::from(grade)))
        .map_or(&[][..], |g| g.extras.as_slice());
    Ok((cook.map_or(0, |c| c.base_stars), grade, extras))
}

fn recipes_using(
    data: &MenuData,
    party: &Party,
    id: i32,
) -> Result<Vec<(RecipeKey, bool)>, String> {
    let item = items::item_key(data, id)?;
    let cooking = &data.cooking;
    let contains = |ingredient: &Ingredient| match ingredient {
        Ingredient::None => false,
        Ingredient::Item(key) => key == item,
        Ingredient::Any(group) => cooking
            .groups
            .get(group)
            .is_some_and(|g| g.items.contains(item)),
    };
    let mut matches = Vec::new();
    for (key, recipe) in &cooking.recipes {
        if !party.cooking.knows(key) {
            continue;
        }
        if recipe.required.iter().any(contains) {
            matches.push((key.clone(), true));
            continue;
        }
        for owner in &party.formation {
            let Some(cook) = recipe.cooks.get(owner) else {
                continue;
            };
            let member = party
                .member(owner)
                .ok_or("recipe cook is missing from the party")?;
            let grade = usize::from(member.cooking.get(key).copied().unwrap_or(0) / 3);
            let extra = cook.grades.get(grade).ok_or("invalid recipe grade")?;
            if extra.extras.iter().any(contains) {
                matches.push((key.clone(), false));
                break;
            }
        }
    }
    matches.sort_by_key(|(key, _)| cooking.recipes[key].order);
    Ok(matches)
}

impl Host<'_> {
    fn edit_cooking(&mut self) -> Result<(), String> {
        self.saved()?;
        self.stage_service(Service::Cooking)
    }
}

menu_reads! {
    cooking::selected() -> SELECTION => |h, _| {
        let (menu, cache) = h.cached_service(Service::Cooking)?;
        let party = &menu.checkpoint.as_ref().ok_or("no cooking checkpoint")?.progress().party;
        let chef = party
            .formation
            .iter()
            .position(|id| id == &party.cooking.chef)
            .map_or(-1, |slot| slot as i32);
        let rows = cache.cooking.rows(menu);
        let recipe = rows
            .iter()
            .position(|key| Some(key) == party.cooking.recipe.as_ref())
            .map_or(-1, |row| row as i32);
        Ok(NativeResult::Values(vec![
            chef,
            recipe,
            rows.len() as i32,
        ]))
    };
    cooking::meal(with_names: Bool) -> MEAL => |h, a, t| {
        let meal = meal(h.service(Service::Cooking)?)?;
        let mut fields = Vec::with_capacity(MEAL.slots());
        fields.extend([
            meal.success.into(), meal.ingredients.len() as i32, meal.effects.len() as i32,
        ]);
        // A meal contains at most one entry per effect. Its receipt can be
        // inspected even when the optional captions have not been prepared.
        let captions = if a[0] != 0 && !meal.effects.is_empty() {
            Some(h.data()?.cooking_text().map_err(|e| e.to_string())?)
        } else {
            None
        };
        for (&effect, &amount) in &meal.effects {
            let name = match captions {
                Some(c) => t.insert(c.effect(effect).map_err(|e| e.to_string())?)?,
                None => -1,
            };
            let recovery = match effect {
                MealEffect::HpRecovery | MealEffect::TpRecovery => amount.into(),
                _ => -1,
            };
            fields.extend([name, recovery]);
        }
        fields.resize(MEAL.slots(), -1);
        Ok(NativeResult::Values(fields))
    };
    cooking::recipe(row, chef_slot) -> RECIPE => |h, a, t| {
        let (menu, cache) = h.cached_service(Service::Cooking)?;
        let key = cache.cooking.recipe(menu, a[0])?;
        let party = menu.party();
        if !party.cooking.knows(key) {
            return Ok(NativeResult::Values(vec![0, 0, -1, -1, -1, 0, 0, 0, 0]));
        }
        let resources = menu.resources.as_ref().ok_or("missing cooking data")?;
        let data = &resources.data;
        let recipe = data.cooking.recipes.get(key).ok_or("recipe is not prepared")?;
        let (stars, grade, extras) = chef(party, key, recipe, a[1])?;
        let text = data.cooking_text().and_then(|c| c.recipe(key)).map_err(|e| e.to_string())?;
        let icon = resources.session.catalogue::<RecipeAsset>()
            .and_then(|c| c.resolve(key)).map_err(|e| e.to_string())?;
        let required = recipe.required.len();
        Ok(NativeResult::Values(vec![
            1, party.has_ingredients(data, key).into(), icon as i32,
            t.insert(&text.name)?, t.insert(&text.description)?, stars.into(), grade.into(),
            required as i32, (required + extras.len()) as i32,
        ]))
    };
    cooking::ingredient(source: SOURCE, index) -> INGREDIENT => |h, a, t| {
        let (menu, cache) = h.cached_service(Service::Cooking)?;
        let data = &menu.resources.as_ref().ok_or("missing cooking data")?.data;
        let party = menu.party();
        let index = a[3] as usize;
        // A meal records the actual items consumed, including substitutions for groups.
        let ingredient = if a[0] == 1 {
            let item = meal(menu)?.ingredients.get(index).ok_or("invalid meal ingredient")?;
            &Ingredient::Item(item.clone())
        } else {
            let key = cache.cooking.recipe(menu, a[1])?;
            let recipe = data.cooking.recipes.get(key).ok_or("recipe is not prepared")?;
            let (_, _, extras) = chef(party, key, recipe, a[2])?;
            recipe.required.iter().chain(extras).nth(index).ok_or("invalid recipe ingredient")?
        };
        let (name, category) = match ingredient {
            Ingredient::None => ("", 0),
            Ingredient::Item(id) => {
                let item = data.items.get(id).ok_or("cooking item is not prepared")?;
                let text = data.item_text(id).map_err(|e| e.to_string())?;
                (text.name.as_str(), item.category.raw())
            }
            Ingredient::Any(id) => {
                let group = data.cooking.groups.get(id).ok_or("ingredient group is not prepared")?;
                let captions = data.cooking_text().map_err(|e| e.to_string())?;
                let name = captions.groups.get(id).ok_or("ingredient caption was not prepared")?;
                (name.as_str(), group.category)
            }
        };
        Ok(NativeResult::Values(vec![
            t.insert(name)?, category.into(), party.ingredient_count(data, ingredient).into(),
        ]))
    };
    cooking::ingredient_recipe(item_id, row) -> USE => |h, a, t| {
        let id = a[0];
        if h.cache().cooking.uses.as_ref().is_none_or(|(item, _)| *item != id) {
            let list = recipes_using(h.data()?, h.party()?, id)?;
            h.cache().cooking.uses = Some((id, list));
        }
        let (_, list) = h.cache().cooking.uses.as_ref().unwrap();
        let index = a[1] as usize;
        // A missing name marks the end, including an empty list.
        let Some((key, required)) = list.get(index).cloned() else {
            if index != list.len() {
                return Err("invalid recipe index".into());
            }
            return Ok(NativeResult::Values(vec![-1, 0]));
        };
        let text = h.data()?.cooking_text().and_then(|c| c.recipe(&key)).map_err(|e| e.to_string())?;
        Ok(NativeResult::Values(vec![t.insert(&text.name)?, required.into()]))
    };
}

menu_api! {
    cooking::set_chef(chef_slot) -> Bool => |h, a| {
        h.edit_cooking()?;
        scalar(h.menu.set_cooking_chef(a[0] as usize))
    };
    cooking::set_recipe(row) -> Bool => |h, a| {
        h.edit_cooking()?;
        scalar(h.menu.set_cooking_recipe(a[0] as usize))
    };
    cooking::cook() -> OUTCOME => |h, _| {
        h.edit_cooking()?;
        let outcome = match h.menu.cook_selected_meal() {
            Ok(()) => 0,
            Err(CookingError::UnavailableCook) => 1,
            Err(CookingError::UnknownRecipe) => 2,
            Err(CookingError::MissingIngredients) => 3,
            Err(CookingError::Full) => 4,
        };
        scalar(outcome)
    };
}
