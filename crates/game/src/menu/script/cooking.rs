//! Saved chef and recipe queries, explicit assignments and meal transactions.
use super::*;
use resonance_content::{
    cooking::{Key as RecipeKey, Recipe as RecipeAsset},
    menu_data::{Ingredient as RecipeIngredient, MealEffect, MenuData, Recipe},
};
use resonance_events::party::{CookingError, Meal, Party};

const EFFECT: Type = record!("game::cooking::Effect", name: TEXT, recovery);
const SOURCE: Type = variants!("game::cooking::Source", Recipe(I32, I32) = 0, Meal = 1);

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

    fn recipe(&mut self, menu: &Menu, row: i32) -> Reply<&RecipeKey> {
        self.rows(menu)
            .get(row as usize)
            .ok_or_else(|| "invalid recipe row".into())
    }
}

fn meal(menu: &Menu) -> Reply<&Meal> {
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
) -> Reply<(u8, u8, &'a [RecipeIngredient])> {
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

fn recipes_using(data: &MenuData, party: &Party, id: i32) -> Reply<Vec<(RecipeKey, bool)>> {
    let item = items::item_key(data, id)?;
    let cooking = &data.cooking;
    let contains = |ingredient: &RecipeIngredient| match ingredient {
        RecipeIngredient::None => false,
        RecipeIngredient::Item(key) => key == item,
        RecipeIngredient::Any(group) => cooking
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
    fn edit_cooking(&mut self) -> Reply<&mut Menu> {
        self.saved()?;
        self.stage_service(Service::Cooking)
    }
}

menu_reads! {
    cooking::selected() => |h| {
        let (menu, cache) = h.cached_service(Service::Cooking)?;
        let party = &menu.progress().ok_or("no cooking checkpoint")?.party;
        let rows = cache.cooking.rows(menu);
        let chef = index_of(&party.formation, &party.cooking.chef);
        let recipe = party.cooking.recipe.as_ref().map_or(-1, |key| index_of(rows, key));
    } -> Selection {
        chef, recipe, count = rows.len() as i32,
    };
    cooking::meal(with_names: Bool) => |h, t| {
        let meal = meal(h.service(Service::Cooking)?)?;
        let mut effects = [[-1; 2]; MealEffect::ALL.len()];
        // A meal contains at most one entry per effect. Its receipt can be
        // inspected even when the optional captions have not been prepared.
        let captions = if with_names && !meal.effects.is_empty() {
            Some(h.data()?.cooking_text().script()?)
        } else {
            None
        };
        for (slot, (&effect, &amount)) in effects.iter_mut().zip(&meal.effects) {
            let name = match captions {
                Some(c) => t.insert(c.effect(effect).script()?)?,
                None => -1,
            };
            let recovery = match effect {
                MealEffect::HpRecovery | MealEffect::TpRecovery => amount.into(),
                _ => -1,
            };
            *slot = [name, recovery];
        }
    } -> Meal {
        success: Bool = meal.success, ingredients = meal.ingredients.len() as i32,
        effect_count = meal.effects.len() as i32, effects: [EFFECT; MealEffect::ALL.len()],
    };
    cooking::recipe(row, chef_slot) => |h, t| {
        let (menu, cache) = h.cached_service(Service::Cooking)?;
        let key = cache.cooking.recipe(menu, row)?;
        let party = menu.party();
        if !party.cooking.knows(key) {
            let missing: Recipe = [0, 0, -1, -1, -1, 0, 0, 0, 0];
            return values(missing);
        }
        let resources = menu.resources.as_ref().ok_or("missing cooking data")?;
        let data = &resources.data;
        let recipe = data.cooking.recipes.get(key).ok_or("recipe is not prepared")?;
        let (stars, grade, extras) = chef(party, key, recipe, chef_slot)?;
        let text = data.cooking_text().and_then(|c| c.recipe(key)).script()?;
        let icon = resources.session.catalogue::<RecipeAsset>()
            .and_then(|c| c.resolve(key)).script()?;
        let required = recipe.required.len();
    } -> Recipe {
        known: Bool = 1,
        available: Bool = party.has_ingredients(data, key),
        icon = icon as i32,
        name: TEXT = t.insert(&text.name)?,
        description: TEXT = t.insert(&text.description)?, stars, grade,
        required = required as i32,
        ingredients = (required + extras.len()) as i32,
    };
    cooking::ingredient(source: [SOURCE], index: usize) => |h, t| {
        let (menu, cache) = h.cached_service(Service::Cooking)?;
        let data = &menu.resources.as_ref().ok_or("missing cooking data")?.data;
        let party = menu.party();
        // A meal records the actual items consumed, including substitutions for groups.
        let ingredient = if source[0] == 1 {
            let item = meal(menu)?.ingredients.get(index).ok_or("invalid meal ingredient")?;
            &RecipeIngredient::Item(item.clone())
        } else {
            let key = cache.cooking.recipe(menu, source[1])?;
            let recipe = data.cooking.recipes.get(key).ok_or("recipe is not prepared")?;
            let (_, _, extras) = chef(party, key, recipe, source[2])?;
            recipe.required.iter().chain(extras).nth(index).ok_or("invalid recipe ingredient")?
        };
        let (name, category) = match ingredient {
            RecipeIngredient::None => ("", 0),
            RecipeIngredient::Item(id) => {
                let item = data.items.get(id).ok_or("cooking item is not prepared")?;
                let text = data.item_text(id).script()?;
                (text.name.as_str(), item.category.raw())
            }
            RecipeIngredient::Any(id) => {
                let group = data.cooking.groups.get(id).ok_or("ingredient group is not prepared")?;
                let captions = data.cooking_text().script()?;
                let name = captions.groups.get(id).ok_or("ingredient caption was not prepared")?;
                (name.as_str(), group.category)
            }
        };
    } -> Ingredient {
        name: TEXT = t.insert(name)?, category,
        stock = party.ingredient_count(data, ingredient),
    };
    cooking::ingredient_recipe(item_id, row: usize) => |h, t| {
        if h.cache().cooking.uses.as_ref().is_none_or(|(item, _)| *item != item_id) {
            let list = recipes_using(h.data()?, h.party()?, item_id)?;
            h.cache().cooking.uses = Some((item_id, list));
        }
        let (_, list) = h.cache().cooking.uses.as_ref().unwrap();
        // A missing name marks the end, including an empty list.
        let Some((key, required)) = list.get(row).cloned() else {
            reject!(row != list.len(), "invalid recipe index");
            let missing: IngredientRecipe = [-1, 0];
            return values(missing);
        };
        let text = h.data()?.cooking_text().and_then(|c| c.recipe(&key)).script()?;
    } -> IngredientRecipe {
        name: TEXT = t.insert(&text.name)?, required: Bool,
    };
}

menu_api! {
    cooking::set_chef(chef_slot: usize) -> Bool => |h| {
        let menu = h.edit_cooking()?;
        let party = menu.party_mut();
        let Some(chef) = party.formation.get(chef_slot) else { return scalar(false) };
        party.cooking.chef.clone_from(chef);
        menu.party_changed = true;
        true
    };
    cooking::set_recipe(row: usize) -> Bool => |h| {
        let menu = h.edit_cooking()?;
        let Some(recipe) = menu.cooking_recipes().into_iter().nth(row) else { return scalar(false) };
        let party = menu.party_mut();
        reject!(!party.cooking.knows(&recipe));
        party.cooking.recipe = Some(recipe);
        menu.party_changed = true;
        true
    };
    cooking::cook() -> OUTCOME => |h| {
        let menu = h.edit_cooking()?;
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        let data = &menu.resources.as_ref().unwrap().data;
        match progress.cook(data) {
            // The receipt records the ingredients actually consumed and the resulting effects.
            Ok(meal) => {
                menu.drafts_mut().cooked_meal = Some(meal);
                menu.party_changed = true;
                0
            }
            Err(CookingError::UnavailableCook) => 1,
            Err(CookingError::UnknownRecipe) => 2,
            Err(CookingError::MissingIngredients) => 3,
            Err(CookingError::Full) => 4,
        }
    };
}
