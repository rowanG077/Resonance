use super::*;
use crate::library::tests::Fixture;

#[test]
fn ingredients_resolve_names_and_admit_only_whole_mastery_grades() -> Result<()> {
    let beef = crate::items::Key::new("items/beef")?;
    let greens = GroupKey::new("cooking/groups/greens")?;
    let selection: Ingredient = serde_json::from_value(
        serde_json::json!({"any":greens,"from_mastery":3,"through_mastery":5}),
    )?;
    assert_eq!(
        selection.prepare()?,
        (runtime::Ingredient::Any(greens.clone()), 3, 5)
    );
    assert_eq!(
        Ingredient::Item(beef.clone()).prepare()?,
        (runtime::Ingredient::Item(beef), 0, 8)
    );
    for value in [
        serde_json::json!({"any":greens,"item":"items/beef"}),
        serde_json::json!({"any":greens,"from_mastery":1}),
        serde_json::json!({"any":greens,"through_mastery":3}),
        serde_json::json!({"any":greens,"from_mastery":6,"through_mastery":5}),
        serde_json::json!({}),
    ] {
        assert!(
            serde_json::from_value::<Ingredient>(value)?
                .prepare()
                .is_err()
        );
    }
    // Missing ingredient owners now fail in the shared typed metadata admission.
    for value in [
        serde_json::json!({"any":"cooking/groups/missing"}),
        serde_json::json!({"item":"items/missing"}),
    ] {
        let f = Fixture::new();
        f.publish(
            "base",
            "cooking/recipes/test/recipe.jsonc",
            serde_json::json!({
                "order":0,"effects":[],"required":[value],"cooks":{}
            }),
        );
        assert!(f.open(&[]).is_err());
    }
    assert!(
        serde_json::from_value::<Ingredient>(serde_json::json!({"any":greens,"from_mastry":3}))
            .is_err()
    );
    Ok(())
}
