use super::*;
use crate::library::tests::Fixture;
use serde_json::{from_value, json};

#[test]
fn ingredients_resolve_names_and_admit_only_whole_mastery_grades() -> Result<()> {
    let beef = crate::items::Key::new("items/beef")?;
    let greens = GroupKey::new("cooking/groups/greens")?;
    let selection: Ingredient =
        from_value(json!({"any":greens,"from_mastery":3,"through_mastery":5}))?;
    crate::observe!("ingredient group and item selectors";
        selection.prepare()? => (runtime::Ingredient::Any(greens.clone()), 3, 5);
        Ingredient::Item(beef.clone()).prepare()? => (runtime::Ingredient::Item(beef), 0, 8);
    );
    for value in [
        json!({"any":greens,"item":"items/beef"}),
        json!({"any":greens,"from_mastery":1}),
        json!({"any":greens,"through_mastery":3}),
        json!({"any":greens,"from_mastery":6,"through_mastery":5}),
        json!({}),
    ] {
        assert!(from_value::<Ingredient>(value)?.prepare().is_err());
    }
    // Missing ingredient owners now fail in the shared typed metadata admission.
    let recipe = "cooking/recipes/test/recipe.jsonc";
    let missing = |required: serde_json::Value| {
        let row = json!({"order":0,"effects":[],"required":[required],"cooks":{}});
        Fixture::new().admit("base", recipe, row)
    };
    crate::check::cases! { missing;
        json!({"any":"cooking/groups/missing"}) => [];
        json!({"item":"items/missing"}) => [];
    }
    crate::check::unreadable::<Ingredient>(&json!({"any":greens,"from_mastry":3}));
    Ok(())
}
