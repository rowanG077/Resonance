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
    write(
        root.path(),
        "battle/artes/strike/action.jsonc",
        json!({"execution":{"kind":"martial","duration":30,"recovery":10,"events":[]}}),
    )?;
    write(
        root.path(),
        "battle/artes/late-strike/action.jsonc",
        json!({"execution":{"kind":"opener","track":{
            "duration":35,"recovery":10,"events":[[4,{"forward":1.5}]]
        }}}),
    )?;
    write(
        root.path(),
        "battle/artes/neutral/action.jsonc",
        json!({"execution":{"kind":"normal","track":{
            "duration":20,"recovery":8,"events":[[1,{"forward":2.0}]]
        }}}),
    )?;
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
        json!({"duration":100,"actions":{
            "1":{"status":"prepared","duration":80,"recovery":0,"events":[]}
        }}),
    )?;
    let action = json!({"source":{"action":"battle/artes/strike"},"visible":true});
    let phase = json!({"source":{"phases":{"characters/second":1}},"visible":true});
    let document = serde_json::from_value(json!({
        "host":{"placement":[[0,0,-1],[-1,0,0],[1,0,0],[0,0,1]],
            "minimum_distance":25,"short_weapon_penalty":40,"restore_height":0.1,
            "windup_rate":0.5,"windup_color":[16,16,16],
            "entry_recovery":30,"combination_recovery":20,
            "prelude":{"duration":76,"first_x":-75,"spacing":150,"camera_eye":[0,200,1500],
                "camera_target":[0,75,0],"color":[64,64,64]}},
        "members":{
            "characters/first":{"opener":"battle/artes/strike","contact_ticks":30},
            "characters/second":{"opener":"battle/artes/neutral","contact_ticks":30},
            "characters/third":{"opener":"battle/artes/late-strike","contact_ticks":45,"voice":"audio/sounds/voice"}},
        "placements":{
            "battle/artes/thrust":{"distance":350,"duration":65},
            "battle/artes/other-thrust":{"matches":"battle/artes/thrust","distance":350,"duration":65},
            "battle/artes/lightning":{"altitude":200,"distance":400,"duration":0}},
        "combinations":[
            {"name":"Duet","scene":"battle/scenes/duet","recipes":[["battle/artes/thrust","battle/artes/lightning"]],"duration":100,
                "execution":{"roles":[action,action],"voices":[{"speaker":0,"sound":"audio/sounds/voice"}]}},
            {"name":"Reverse Duet","scene":"battle/scenes/duet","recipes":[["battle/artes/lightning","battle/artes/thrust"]],"duration":120,
                "execution":{"roles":[phase,action],"voices":[{"characters":["characters/second","characters/first"],"speaker":1,"sound":"audio/sounds/voice"}]}}]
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
fn elemental_placement_can_override_the_base_ingredient_and_timing() -> Result<()> {
    let (mut document, root) = fixture()?;
    let library = admit(root.path(), &document)?;
    let base = arte::document::Key::new("battle/artes/thrust")?;
    let variant = arte::document::Key::new("battle/artes/lightning")?;
    let mut entry: arte::document::Entry = serde_json::from_value(json!({
        "action": "battle/artes/strike", "rules": {}
    }))?;
    let execution = &library
        .catalogue::<action::Definition>()?
        .get(&entry.action)?
        .execution;
    entry.menu.elemental_base = Some(base.clone());
    entry.rules.capabilities.offensive = true;
    entry.rules.capabilities.target = arte::TechniqueTarget::Enemy;
    let (key, placement) = document
        .eligible_ingredient(&variant, &entry, execution)
        .unwrap();
    assert_eq!((key, placement.distance), (&variant, 400));
    document.placements.remove(&variant);
    let (key, placement) = document
        .eligible_ingredient(&variant, &entry, execution)
        .unwrap();
    assert_eq!((key, placement.distance), (&base, 350));
    assert!(
        document
            .eligible_ingredient(&variant, &entry, &action::Execution::Unavailable)
            .is_none()
    );
    entry.rules.capabilities.requires_overlimit = true;
    assert!(
        document
            .eligible_ingredient(&variant, &entry, execution)
            .is_none()
    );
    entry.rules.capabilities.requires_overlimit = false;
    entry.rules.capabilities.hp_below_percent = Some(25);
    assert!(
        document
            .eligible_ingredient(&variant, &entry, execution)
            .is_none()
    );
    Ok(())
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
        [[key("thrust")?, key("lightning")?]]
    );
    let [first, second] = &document.combinations[1].execution.roles;
    assert!(matches!(first.source, RoleSource::Phases(_)));
    assert_eq!(
        second.source.action(),
        Some(&action::Key::new("battle/artes/strike")?)
    );
    assert!(
        document.combinations[0].execution.voices[0]
            .characters
            .is_none()
    );
    assert_eq!(
        document.combinations[1].recipes,
        [[key("lightning")?, key("thrust")?]]
    );
    assert_eq!(document.placements[&key("lightning")?].altitude, 200);
    let first = &document.members[&characters::Key::new("characters/first")?];
    assert_eq!(first.contact_ticks, 30);
    assert!(first.voice.is_none());
    assert_eq!(
        document.members[&characters::Key::new("characters/third")?].opener,
        action::Key::new("battle/artes/late-strike")?
    );
    let third = &document.members[&characters::Key::new("characters/third")?];
    assert_eq!(third.contact_ticks, 45);
    let opener = library
        .catalogue::<action::Definition>()?
        .get(&third.opener)?;
    let action::Execution::Opener { track } = &opener.execution else {
        panic!("expected an opener timeline");
    };
    assert_eq!(track.duration, 35);
    assert_eq!(
        track.events,
        [(4, crate::battle_normal::Event::Forward(1.5))]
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
        |d: &mut Unison| {
            d.combinations[0].execution.roles[0].source =
                RoleSource::Action(action::Key::new("battle/artes/neutral").unwrap())
        },
        |d: &mut Unison| d.combinations[0].execution.roles[0].form_phase = Some(1),
        |d: &mut Unison| {
            d.combinations[0].execution.voices[0].sound =
                sound::Key::new("audio/sounds/missing").unwrap()
        },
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

#[test]
fn recipes_require_two_roles_and_two_ingredients() -> Result<()> {
    let (document, _) = fixture()?;
    let row = serde_json::to_value(&document.combinations[0])?;
    for count in [1, 3, 4] {
        let mut edited = row.clone();
        edited["recipes"][0] = json!(vec!["battle/artes/thrust"; count]);
        assert!(serde_json::from_value::<Combination>(edited).is_err());
        let mut edited = row.clone();
        edited["execution"]["roles"] = json!(vec![&row["execution"]["roles"][0]; count]);
        assert!(serde_json::from_value::<Combination>(edited).is_err());
    }
    let mut edited = row.clone();
    edited["execution"]["roles"][0]["source"]["phases"] = json!({"characters/first":1});
    assert!(serde_json::from_value::<Combination>(edited).is_err());
    Ok(())
}

#[test]
fn scene_tracks_reject_party_only_fields() {
    for field in [
        "skill_effects",
        "pose_sequence",
        "callback_hits",
        "chain_at",
    ] {
        let value = json!({"status":"prepared","duration":90,"recovery":0,"events":[], (field):[]});
        let error = serde_json::from_value::<crate::battle_scene::SceneAction>(value).unwrap_err();
        assert!(error.to_string().contains(field), "{error}");
    }
}

#[test]
fn participant_tracks_accept_new_owners_and_check_scene_links_without_native_bindings() -> Result<()>
{
    let (mut document, root) = fixture()?;
    write(
        root.path(),
        "battle/scenes/pair/scene.jsonc",
        json!({"duration":100,"actions":{
            "2":{"status":"prepared","duration":80,"recovery":0,"events":[]},
            "3":{"status":"unsupported","reason":"missing motion"},
            "4":{"status":"prepared","duration":80,"recovery":0,"events":[[1,{"projectile":{"member":1}}]]},
            "7":{"status":"prepared","duration":90,"recovery":0,"events":[],
                 "manual_trails":true,"shockwaves":[{"at":4,"offset":[0,20,40],"lifetime":2,
                    "size":90,"hit":{"kind":"slash","power":"normal"}}]},
        }}),
    )?;
    let row = &mut document.combinations[0];
    row.scene = crate::battle_scene::document::Key::new("battle/scenes/pair")?;
    row.execution = serde_json::from_value(json!({
        "roles":[
            {"source":{"phases":{"characters/first":7}},"visible":true,"form_phase":7,
             "events":[[8,{"feedback":{"duration":12,"limit":3}}]]},
            {"source":{"phases":{"characters/second":2}},"visible":false}
        ],
        "voices":[{"characters":["characters/first","characters/second"],
                   "speaker":1,"sound":"audio/sounds/voice"}]
    }))?;
    let admitted = admit(root.path(), &document)?;
    let saved = admitted.document::<Unison>(crate::battle_unison::PATH)?;
    assert_eq!(
        saved.combinations[0].execution,
        document.combinations[0].execution
    );
    let mut invalid_pair = document.clone();
    invalid_pair.combinations[0].execution.voices[0]
        .characters
        .as_mut()
        .unwrap()
        .swap(0, 1);
    assert!(admit(root.path(), &invalid_pair).is_err());
    for (phase, reason) in [
        (3, "missing motion"),
        (4, "projectile"),
        (5, "missing Unison"),
    ] {
        document.combinations[0].execution.roles[0].form_phase = Some(phase);
        let error = format!("{:#}", admit(root.path(), &document).unwrap_err());
        assert!(
            error.contains(r#"["roles"][0]["form_phase"]"#) && error.contains(reason),
            "{error}"
        );
    }
    let role = &mut document.combinations[0].execution.roles[0];
    role.form_phase = None;
    role.events.push(serde_json::from_value(
        json!([9,{"ordinary":{"projectile":{"member":1}}}]),
    )?);
    let error = format!("{:#}", admit(root.path(), &document).unwrap_err());
    assert!(
        error.contains(crate::battle_unison::PATH)
            && error.contains(
                r#"$["combinations"][0]["execution"]["roles"][0]["events"][1][1]["ordinary"]"#
            )
            && error.contains("projectile"),
        "{error}"
    );
    Ok(())
}
