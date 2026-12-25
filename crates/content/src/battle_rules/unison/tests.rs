use super::*;
use serde_json::json;
use std::{fs, path::Path};
fn write(root: &Path, path: &str, value: serde_json::Value) -> Result<()> {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, serde_json::to_vec(&value)?)?;
    Ok(())
}
fn fixture() -> Result<(Unison, tempfile::TempDir)> {
    let root = tempfile::tempdir()?;
    write(
        root.path(),
        crate::library::DESCRIPTOR,
        json!({"game":crate::library::GAME,"version":crate::library::VERSION}),
    )?;
    for name in ["first", "second", "third"] {
        write(
            root.path(),
            &format!("characters/{name}/character.jsonc"),
            json!({"name":name}),
        )?;
    }
    for name in ["strike", "late-strike"] {
        write(
            root.path(),
            &format!("battle/artes/{name}/action.jsonc"),
            json!({"execution":{"kind":"martial","duration":30,"recovery":10,"events":[]}}),
        )?;
    }
    for name in ["thrust", "other-thrust", "lightning", "no-placement"] {
        write(
            root.path(),
            &format!("battle/artes/{name}/arte.jsonc"),
            json!({"action":"battle/artes/strike","rules":{}}),
        )?;
    }
    write(
        root.path(),
        "audio/sounds/voice/sound.jsonc",
        json!({"kind":"voice","source":{"silence":{"frames":16,"sample_rate":22050,"channels":1}}}),
    )?;
    write(
        root.path(),
        "battle/scenes/duet/scene.jsonc",
        json!({"duration":100,"unison":{"roles":[
            [{"participant":0,"action":"battle/artes/strike","visible":true}],
            [{"participant":1,"action":"battle/artes/strike","visible":true}]
        ]}}),
    )?;
    let document = serde_json::from_value(json!({
        "host":{"placement":[[0,0,-1],[-1,0,0],[1,0,0],[0,0,1]],
            "minimum_distance":25,"short_weapon_penalty":40,"restore_height":0.1,
            "windup_rate":0.5,"windup_color":[16,16,16],
            "entry_recovery":30,"combination_recovery":20,
            "prelude":{"duration":76,"first_x":-75,"spacing":150,"camera_eye":[0,200,1500],
                "camera_target":[0,75,0],"color":[64,64,64]}},
        "members":{
            "characters/first":{"opener":"battle/artes/strike","contact_ticks":30},
            "characters/second":{"opener":"battle/artes/strike","contact_ticks":30},
            "characters/third":{"opener":"battle/artes/late-strike","contact_ticks":45,"voice":"audio/sounds/voice"}},
        "placements":{
            "battle/artes/thrust":{"distance":350,"duration":65},
            "battle/artes/other-thrust":{"matches":"battle/artes/thrust","distance":350,"duration":65},
            "battle/artes/lightning":{"altitude":200,"distance":400,"duration":0}},
        "combinations":[
            {"name":"Duet","scene":"battle/scenes/duet","participants":2,"recipes":[["battle/artes/thrust","battle/artes/lightning"]],"duration":100},
            {"name":"Trio","scene":"battle/scenes/duet","participants":3,"recipes":[["battle/artes/lightning","battle/artes/thrust","battle/artes/thrust"]],"duration":120}]
    }))?;
    Ok((document, root))
}
fn admit(root: &Path, document: &Unison) -> Result<crate::library::Library> {
    write(
        root,
        crate::battle_unison::PATH,
        serde_json::to_value(document)?,
    )?;
    crate::library::Library::open(root, &[])
}
#[test]
fn named_groups_preserve_shared_matching_and_order_without_native_table_sizes() -> Result<()> {
    let (document, root) = fixture()?;
    let library = admit(root.path(), &document)?;
    let document = library.document::<Unison>(crate::battle_unison::PATH)?;
    let key = |name| arte::document::Key::new(format!("battle/artes/{name}"));
    assert_eq!(document.members.len(), 3);
    assert_eq!(document.placements.len(), 3);
    assert!(!document.placements.contains_key(&key("no-placement")?));
    for name in ["thrust", "other-thrust"] {
        let (ingredient, placement) = document.ingredient(&key(name)?).unwrap();
        assert_eq!(ingredient, &key("thrust")?);
        assert_eq!(
            (placement.altitude, placement.distance, placement.duration),
            (0, 350, 65)
        );
    }
    assert_eq!(document.placements[&key("lightning")?].duration, 0);
    assert_eq!(
        document.combinations[0].recipes,
        [vec![key("thrust")?, key("lightning")?]]
    );
    assert_eq!(document.combinations[1].participants, 3);
    assert_eq!(
        document.combinations[1].recipes,
        [vec![key("lightning")?, key("thrust")?, key("thrust")?]]
    );
    assert_eq!(document.placements[&key("lightning")?].altitude, 200);
    let first = &document.members[&characters::Key::new("characters/first")?];
    assert_eq!(first.contact_ticks, 30);
    assert!(first.voice.is_none());
    assert_eq!(
        document.members[&characters::Key::new("characters/third")?].opener,
        action::Key::new("battle/artes/late-strike")?
    );
    assert_eq!(
        document.members[&characters::Key::new("characters/third")?].contact_ticks,
        45
    );
    assert_eq!(
        document.members[&characters::Key::new("characters/third")?].voice,
        Some(sound::Key::new("audio/sounds/voice")?)
    );
    Ok(())
}
#[test]
fn shared_edits_and_renamed_bindings_keep_prepared_values_independent() -> Result<()> {
    let (mut document, root) = fixture()?;
    let previous = admit(root.path(), &document)?;
    document
        .members
        .get_mut(&characters::Key::new("characters/first")?)
        .unwrap()
        .contact_ticks = 32;
    document
        .placements
        .get_mut(&arte::document::Key::new("battle/artes/thrust")?)
        .unwrap()
        .distance = 500;
    let current = admit(root.path(), &document)?;
    assert_eq!(
        current
            .document::<Unison>(crate::battle_unison::PATH)?
            .members[&characters::Key::new("characters/first")?]
            .contact_ticks,
        32
    );
    assert_eq!(
        previous
            .document::<Unison>(crate::battle_unison::PATH)?
            .members[&characters::Key::new("characters/first")?]
            .contact_ticks,
        30
    );
    assert_eq!(
        current
            .document::<Unison>(crate::battle_unison::PATH)?
            .placements[&arte::document::Key::new("battle/artes/thrust")?]
            .distance,
        500
    );
    assert_eq!(
        previous
            .document::<Unison>(crate::battle_unison::PATH)?
            .placements[&arte::document::Key::new("battle/artes/thrust")?]
            .distance,
        350
    );
    let alias = &current
        .document::<Unison>(crate::battle_unison::PATH)?
        .placements[&arte::document::Key::new("battle/artes/other-thrust")?];
    assert_eq!(alias.distance, 350);
    assert_eq!(
        alias.matches,
        Some(arte::document::Key::new("battle/artes/thrust")?)
    );
    assert_eq!(
        current
            .document::<Unison>(crate::battle_unison::PATH)?
            .members[&characters::Key::new("characters/third")?]
            .contact_ticks,
        45
    );
    let member = document
        .members
        .remove(&characters::Key::new("characters/first")?)
        .unwrap();
    write(
        root.path(),
        "characters/renamed/character.jsonc",
        json!({"name":"Renamed"}),
    )?;
    document
        .members
        .insert(characters::Key::new("characters/renamed")?, member);
    let renamed = admit(root.path(), &document)?;
    assert_eq!(
        renamed
            .document::<Unison>(crate::battle_unison::PATH)?
            .members[&characters::Key::new("characters/renamed")?]
            .contact_ticks,
        32
    );
    Ok(())
}
#[test]
fn invalid_named_dependencies_and_recipe_shapes_fail_preparation() -> Result<()> {
    let (document, root) = fixture()?;
    for change in [
        |d: &mut Unison| {
            d.members
                .get_mut(&characters::Key::new("characters/first").unwrap())
                .unwrap()
                .opener = action::Key::new("battle/artes/missing").unwrap()
        },
        |d: &mut Unison| {
            d.placements
                .get_mut(&arte::document::Key::new("battle/artes/thrust").unwrap())
                .unwrap()
                .matches = Some(arte::document::Key::new("battle/artes/missing").unwrap())
        },
        |d: &mut Unison| {
            d.combinations[0].recipes[0][0] =
                arte::document::Key::new("battle/artes/missing").unwrap()
        },
        |d: &mut Unison| d.combinations[0].participants = 3,
        |d: &mut Unison| {
            d.combinations[0].scene =
                crate::battle_scene::document::Key::new("battle/scenes/missing").unwrap()
        },
    ] {
        let mut edited = document.clone();
        change(&mut edited);
        assert!(admit(root.path(), &edited).is_err());
    }
    Ok(())
}
