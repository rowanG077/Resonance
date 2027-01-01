use super::*;
use resonance_content::skit::{
    SkitCatalog,
    document::{Definition, Key},
};

#[test]
fn named_fields_and_saved_progress_control_actual_prompts() -> Result<()> {
    let make = |name: &str| -> Result<SkitCatalog> {
        let definition: Definition = serde_json::from_value(serde_json::json!({
            "title":"A conversation", "script":"skits/conversation/scenario.sym",
            "notification":{"trigger":"entry", "condition":{"all":[
                {"fields":[name]},
                {"range":{"value":"story_progress","min":100,"max":200}},
                {"range":{"value":"world_side","min":1,"max":1}}
            ]}}
        }))?;
        Ok(tests::from_definitions(vec![(
            Key::new("skits/conversation")?,
            definition,
        )]))
    };
    const HOUSE: &str = "fields/house-of-salvation";
    const PORT: &str = "fields/palma-costa";
    let mut events = tests::events();
    for (name, map, story, side, expected) in [
        (HOUSE, HOUSE, 100, 1, true),
        (PORT, HOUSE, 100, 1, false),
        (PORT, PORT, 100, 1, true),
        (HOUSE, HOUSE, 99, 1, false),
        (HOUSE, HOUSE, 200, 1, true),
        (HOUSE, HOUSE, 201, 1, false),
        (HOUSE, HOUSE, 100, 0, false),
    ] {
        events.set_global(16, story)?;
        events.set_global(20, side)?;
        tests::install(&mut events, make(name)?);
        let mut prompts = Skits::default();
        let field = resonance_content::field::document::Key::new(map)?;
        prompts.step(&events, Some(&field), true, None)?;
        assert_eq!(
            tests::open(&mut prompts, &mut events)
                .as_ref()
                .map(Key::as_str),
            expected.then_some("skits/conversation"),
            "field={map}, required={name}, story={story}, side={side}"
        );
    }
    assert!(
        format!("{:#}", make("missing-place").unwrap_err()).contains("key must be under fields")
    );
    Ok(())
}
