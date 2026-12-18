mod common;
use anyhow::Result;
use common::gameplay;
use resonance_content::session::SessionData;
use resonance_events::party::Party;

#[test]
#[ignore = "requires current cooking library; metadata-only mod"]
fn named_recipe_group_and_starting_mastery_mods_are_used_without_recooking() -> Result<()> {
    use resonance_content::{
        cooking::{Ingredient, Selection},
        menu_data::MealEffect,
        resources::Key,
    };
    let retained = gameplay(&common::library(), true)?;
    let original = SessionData::load(&retained)?;
    let sandwich = Key::<resonance_content::cooking::Recipe>::new("cooking/recipes/sandwich")?;
    let bread = Key::<resonance_content::cooking::Group>::new("cooking/groups/bread")?;
    let lloyd = common::original::<resonance_content::characters::Entry>(1);
    let beef = Key::<resonance_content::items::Entry>::new("items/beef")?;
    let lemon = Key::<resonance_content::items::Entry>::new("items/lemon")?;
    let mut character = retained
        .catalogue::<resonance_content::characters::Entry>()?
        .get(&lloyd)?
        .clone();
    character
        .initial
        .as_mut()
        .unwrap()
        .cooking
        .insert(sandwich.clone(), 6);
    let mut group = retained
        .catalogue::<resonance_content::cooking::Group>()?
        .get(&bread)?
        .clone();
    group.items = vec![beef.clone()];
    let mut recipe = retained
        .catalogue::<resonance_content::cooking::Recipe>()?
        .get(&sandwich)?
        .clone();
    recipe.text["name"] = "Modded Sandwich".into();
    recipe.effects = vec![MealEffect::TpRecovery];
    let cook = recipe.cooks.get_mut(&lloyd).unwrap();
    cook.recovery = [10, 20, 30];
    cook.extras = vec![Ingredient::Selection(Selection {
        item: Some(lemon.clone()),
        any: None,
        from_mastery: 6,
        through_mastery: 8,
    })];
    let output = tempfile::tempdir()?;
    common::write_mod(output.path(), &sandwich.entry_path(), &recipe)?;
    common::write_mod(output.path(), &bread.entry_path(), &group)?;
    common::write_mod(output.path(), &lloyd.entry_path(), &character)?;
    let files = gameplay(&common::mod_library("cooking edits", output.path())?, true)?;
    let data = SessionData::load(&files)?;
    let menu = data.rules.as_ref().unwrap();
    assert_eq!(
        menu.cooking_text()?.recipe(&sandwich)?.name,
        "Modded Sandwich"
    );
    let mut party = Party::new(&data, Default::default())?;
    assert_eq!(party.members[0].cooking[&sandwich], 6);
    party.items.insert(beef.clone(), 1);
    party.items.insert(lemon.clone(), 1);
    let meal = party.cook(menu, || 0).unwrap();
    assert_eq!(meal.ingredients, [beef, lemon]);
    assert_eq!(meal.effects[&MealEffect::TpRecovery], 33);
    assert_eq!(meal.effects[&MealEffect::HpRecovery], 8);
    let mut saved: Party = serde_json::from_slice(&serde_json::to_vec(&Party::new(
        &original,
        Default::default(),
    )?)?)?;
    saved.bind_rules(&data);
    saved.validate(&data)?;
    assert_eq!(saved.cooking.recipe, Some(sandwich.clone()));
    assert_eq!(
        saved.members[0]
            .cooking
            .get(&sandwich)
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(
        SessionData::load(&retained)?
            .rules
            .unwrap()
            .cooking_text()?
            .recipe(&sandwich)?
            .name,
        "Sandwich"
    );
    Ok(())
}

#[test]
#[ignore = "requires current cooking library; added recipes, menu order and save reload"]
fn added_recipe_beyond_the_native_bitset_keeps_its_mastery_after_reordering() -> Result<()> {
    use resonance_content::{
        cooking,
        resources::NativeBindings,
        session::{PARTY_RULES, PartyRules},
    };
    use resonance_game::menu::{Menu, Page};

    let base = common::library();
    let dish = cooking::Key::new("cooking/recipes/added-32")?;
    let mut recipe = base
        .catalogue::<cooking::Recipe>()?
        .get(&base.native_key(0)?)?
        .clone();
    let edits = tempfile::tempdir()?;
    for number in 0..33 {
        recipe.order = 10_000 + number;
        let key = cooking::Key::new(format!("cooking/recipes/added-{number:02}"))?;
        common::write_mod(edits.path(), &key.entry_path(), &recipe)?;
    }
    let mut rules = base.document::<PartyRules>(PARTY_RULES)?.clone();
    rules.initial.recipes = [dish.clone()].into();
    rules
        .initial
        .items
        .insert(resonance_content::items::Key::new("items/bread")?, 1);
    common::write_mod(edits.path(), PARTY_RULES, &rules)?;
    let open = || -> Result<Menu> {
        let library = common::mod_library("added meals", edits.path())?;
        let mut menu = Menu::new(Page::Cooking, None, false);
        menu.resources = Some(common::menu_resources(gameplay(&library, true)?)?);
        Ok(menu)
    };
    let menu = open()?;
    let resources = menu.resources.as_ref().unwrap();
    let rows = menu.cooking_recipes();
    assert_eq!(rows.len(), 57);
    assert_eq!(rows[56], dish);
    assert!(
        resources
            .files
            .document::<NativeBindings<cooking::Recipe>>("bindings/recipes.jsonc")?
            .original(&dish)
            .is_err()
    );
    let mut party = Party::new(&resources.session, Default::default())?;
    assert!(party.cook(&resources.data, || 0).unwrap().success);
    let bytes = serde_json::to_vec(&party)?;

    recipe.order = -1;
    common::write_mod(edits.path(), &dish.entry_path(), &recipe)?;
    let reordered = open()?;
    assert_eq!(reordered.cooking_recipes()[0], dish);
    let mut saved: Party = serde_json::from_slice(&bytes)?;
    saved.recover(&reordered.resources.as_ref().unwrap().session)?;
    assert_eq!(saved.cooking.recipe.as_ref(), Some(&dish));
    assert!(saved.cooking.knows(&dish));
    assert_eq!(saved.members[0].cooking[&dish], 1);
    assert!(saved.cooking.full);
    Ok(())
}
