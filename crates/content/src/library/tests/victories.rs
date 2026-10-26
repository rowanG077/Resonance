use super::Fixture;
use crate::{
    battle_victory::{Event, document::*},
    diagnostics::Diagnostics,
};
use anyhow::Result;
use serde_json::json;

#[test]
fn shared_choreography_edits_keep_costume_selection_and_selected_failures_local() -> Result<()> {
    let fixture = Fixture::new();
    fixture.publish("base", GROUPS, json!([]));
    fixture.publish(
        "base",
        "characters/hero/character.jsonc",
        json!({"name":"Hero"}),
    );
    let character = crate::characters::Key::new("characters/hero")?;
    let default_key = crate::costumes::Key::new("costumes/hero/default")?;
    let formal_key = crate::costumes::Key::new("costumes/hero/formal")?;
    for key in [&default_key, &formal_key] {
        fixture.publish("base", &key.entry_path(), json!({"character":character}));
    }
    fixture.write("base/default.glb", b"default clip");
    fixture.write("base/formal.glb", b"formal clip");
    let path = "battle/party/hero/victory.jsonc";
    let mut definition = json!({
        "costumes":{
            "default":{"healthy-party":{"motion":"default.glb","timeline":"salute"},
                "injured-leader":{"motion":"default.glb","timeline":"cheer"}},
            "formal":{"healthy-party":{"motion":"formal.glb","timeline":"salute"}}},
        "timelines":{
            "salute":{"events":[[0,{"pose":{"rate":0}}],[20,{"idle":{}}]]},
            "cheer":{"events":[[0,{"expression":[1,0,0,0]}]]}}
    });
    fixture.publish("base", path, definition.clone());
    let library = fixture.open(&[])?;
    let default = Selection {
        file: path.into(),
        costume: "default".into(),
    };
    let formal = Selection {
        file: path.into(),
        costume: "formal".into(),
    };
    let selections = || {
        [
            (character.clone(), default_key.clone(), &default),
            (character.clone(), formal_key.clone(), &formal),
        ]
    };
    let strict = Diagnostics::new(true);
    let mut retained = library.snapshot();
    let before = capture(&mut retained, selections(), &strict, &|| false)?;
    assert_eq!(before.ordinary.len(), 3);
    assert_eq!(before.ordinary[0].timeline, before.ordinary[2].timeline);
    assert_ne!(before.ordinary[0].motion, before.ordinary[2].motion);
    assert!(matches!(
        before.ordinary[0].timeline.as_ref().unwrap()[0].1,
        Event::Pose {
            rate: 0.,
            start: 0.,
            end: None,
            blend: 0,
            repeat: false
        }
    ));
    definition["timelines"]["salute"]["events"][1][0] = 45.into();
    fixture.publish("base", path, definition.clone());
    let edited = capture(
        &mut fixture.open(&[])?.snapshot(),
        selections(),
        &strict,
        &|| false,
    )?;
    for index in [0, 2] {
        assert_eq!(edited.ordinary[index].timeline.as_ref().unwrap()[1].0, 45);
    }
    assert_eq!(edited.ordinary[1].timeline, before.ordinary[1].timeline);
    assert_eq!(
        capture(&mut retained, selections(), &strict, &|| false)?.ordinary[0].timeline,
        before.ordinary[0].timeline
    );
    definition["timelines"]["salute"] = "broken shared timeline".into();
    fixture.publish("base", path, definition.clone());
    assert!(
        fixture.open(&[]).is_err(),
        "malformed typed metadata cannot become an optional diagnostic"
    );
    definition["timelines"]["salute"] = json!({"events":[[0,{"pose":{"rate":0}}]]});
    fixture.publish("base", path, definition);
    std::fs::remove_file(fixture.0.path().join("base/default.glb"))?;
    for diagnostics in [Diagnostics::default(), Diagnostics::new(true)] {
        let current = fixture.open(&[])?;
        assert!(
            capture(&mut current.snapshot(), selections(), &diagnostics, &|| {
                false
            })
            .is_err()
        );
        let unaffected = capture(
            &mut current.snapshot(),
            [(character.clone(), formal_key.clone(), &formal)],
            &diagnostics,
            &|| false,
        )?;
        assert_eq!(unaffected.ordinary.len(), 1);
        assert_eq!(unaffected.ordinary[0].costume, Some(formal_key.clone()));
    }
    assert!(capture(&mut retained, selections(), &strict, &|| true).is_err());
    Ok(())
}
