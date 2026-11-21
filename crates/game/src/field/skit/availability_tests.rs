use super::*;
use resonance_content::skit::document::{Definition, Key};

#[test]
fn named_fields_and_saved_progress_control_actual_prompts() -> Result<()> {
    let make = |name: &str| -> Result<SkitCatalog> {
        let definition: Definition = serde_json::from_value(serde_json::json!({
            "title":"A conversation", "script":"skits/conversation/scenario.sym", "messages":null,
            "notification":{"trigger":"entry", "location":{"field":name},
            "condition":{"all":[
                {"range":{"value":"story_progress","min":100,"max":200}},
                {"range":{"value":"world_side","min":1,"max":1}}
            ]}}
        }))?;
        Ok(tests::from_definitions(vec![(
            Key::new("skits/conversation")?,
            definition,
        )]))
    };
    let mut events = tests::events();
    events.set_global(16, 100)?;
    events.set_global(20, 1)?;
    for (name, map, expected) in [
        (
            "fields/house-of-salvation",
            "fields/house-of-salvation",
            Some("skits/conversation"),
        ),
        ("fields/palma-costa", "fields/house-of-salvation", None),
        (
            "fields/palma-costa",
            "fields/palma-costa",
            Some("skits/conversation"),
        ),
    ] {
        let mut prompts = Skits::new(Some(Arc::new(make(name)?)));
        prompts.step(
            &events,
            Some(&resonance_content::field::document::Key::new(map)?),
            true,
            None,
        )?;
        assert_eq!(
            tests::open(&mut prompts).as_ref().map(Key::as_str),
            expected
        );
    }
    for (story, side, expected) in [
        (99, 1, false),
        (100, 1, true),
        (200, 1, true),
        (201, 1, false),
        (100, 0, false),
    ] {
        events.set_global(16, story)?;
        events.set_global(20, side)?;
        let mut prompts = Skits::new(Some(Arc::new(make("fields/house-of-salvation")?)));
        prompts.step(
            &events,
            Some(&resonance_content::field::document::Key::new(
                "fields/house-of-salvation",
            )?),
            true,
            None,
        )?;
        assert_eq!(tests::open(&mut prompts).is_some(), expected);
    }
    assert!(
        format!("{:#}", make("missing-place").unwrap_err()).contains("key must be under fields")
    );
    Ok(())
}
