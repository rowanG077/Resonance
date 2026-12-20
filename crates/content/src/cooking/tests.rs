use super::*;
use crate::library::tests::Fixture;
use serde_json::{from_value, json};

pub(crate) fn recipe(ingredient: Value, icon: Value) -> Value {
    json!({
        "order":0, "required":[ingredient], "effects":[], "icon":icon,
        "cooks":{"characters/00-lloyd":{"stars":1,"grades":vec![json!({"recovery":8});3]}}
    })
}

#[test]
fn ingredients_resolve_names_and_admit_only_whole_mastery_grades() -> Result<()> {
    let beef = crate::items::Key::new("items/beef")?;
    let greens = GroupKey::new("cooking/groups/greens")?;
    let selections: Vec<Ingredient> = from_value(json!([{"any":greens},{"item":beef}]))?;
    assert_eq!(
        selections,
        [Ingredient::Any(greens.clone()), Ingredient::Item(beef)]
    );
    for invalid in [
        json!({"any":greens,"item":"items/beef"}),
        json!({"any":greens,"from_mastery":1}),
        json!({}),
    ] {
        assert!(from_value::<Ingredient>(invalid).is_err());
    }
    let grade = json!({"recovery":8});
    for count in [0, 1, 2, 4] {
        crate::check::unreadable::<Cook>(&json!({"stars":1,"grades":vec![&grade; count]}));
    }
    let f = Fixture::new();
    crate::check::install! { f, "base";
        "characters/00-lloyd/character.jsonc" => json {"name":"Lloyd"};
        "items/beef/item.jsonc" => json {"category":"meat"};
    }
    let path = "cooking/recipes/test/recipe.jsonc";
    crate::check::cases! { |ingredient| f.admit("base", path, recipe(ingredient, Value::Null));
        json!({"any":"cooking/groups/missing"}) => ["cooking/groups/missing"];
        json!({"item":"items/missing"}) => ["items/missing"];
        json!({"item":"items/beef"}) => ok;
    }
    let patch = "cooking/recipes/test/recipe.patch.sym";
    f.change(
        "empty",
        patch,
        "Recipe",
        "value.required = std::list::remove(value.required, 0);",
    );
    f.rejects(&["empty"], &[patch, "required ingredients"]);
    crate::check::unreadable::<Ingredient>(&json!({"any":greens,"from_mastry":3}));
    Ok(())
}
