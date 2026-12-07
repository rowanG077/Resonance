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
    fixture.base(GROUPS, json!([]));
    fixture.base("characters/hero/character.jsonc", json!({"name":"Hero"}));
    let character = crate::characters::Key::new("characters/hero")?;
    let default_key = crate::costumes::Key::new("costumes/hero/default")?;
    let formal_key = crate::costumes::Key::new("costumes/hero/formal")?;
    for key in [&default_key, &formal_key] {
        fixture.base(&key.entry_path(), json!({"character":character}));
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
    fixture.base(path, definition.clone());
    let library = fixture.open(&[])?;
    let [default, formal] = ["default", "formal"].map(|costume| Selection {
        file: path.into(),
        costume: costume.into(),
    });
    let selected = [
        (character.clone(), default_key, &default),
        (character, formal_key.clone(), &formal),
    ];
    let read = |snapshot: &mut crate::library::Snapshot, diagnostics: &Diagnostics| {
        capture(snapshot, selected.clone(), diagnostics, &|| false)
    };
    let strict = Diagnostics::new(true);
    let mut retained = library.snapshot();
    let before = read(&mut retained, &strict)?;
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
    fixture.base(path, definition.clone());
    let edited = read(&mut fixture.snapshot(&[])?, &strict)?;
    for index in [0, 2] {
        assert_eq!(edited.ordinary[index].timeline.as_ref().unwrap()[1].0, 45);
    }
    crate::observe!("victory timeline versions";
        edited.ordinary[1].timeline => before.ordinary[1].timeline;
        read(&mut retained, &strict)?.ordinary[0].timeline => before.ordinary[0].timeline;
    );
    definition["timelines"]["salute"] = "broken shared timeline".into();
    fixture.base(path, definition.clone());
    assert!(
        fixture.open(&[]).is_err(),
        "malformed typed metadata cannot become an optional diagnostic"
    );
    definition["timelines"]["salute"] = json!({"events":[[0,{"pose":{"rate":0}}]]});
    fixture.base(path, definition);
    std::fs::remove_file(fixture.path("base/default.glb"))?;
    for diagnostics in [Diagnostics::default(), Diagnostics::new(true)] {
        let current = fixture.open(&[])?;
        assert!(read(&mut current.snapshot(), &diagnostics).is_err());
        let unaffected = capture(
            &mut current.snapshot(),
            [selected[1].clone()],
            &diagnostics,
            &|| false,
        )?;
        assert_eq!(unaffected.ordinary.len(), 1);
        assert_eq!(unaffected.ordinary[0].costume, Some(formal_key.clone()));
    }
    assert!(capture(&mut retained, selected, &strict, &|| true).is_err());
    Ok(())
}
