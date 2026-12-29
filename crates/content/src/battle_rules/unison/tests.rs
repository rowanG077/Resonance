use super::*;
use crate::{
    arte::document::{Entry, Key},
    battle_normal::Event,
    battle_unison::PATH,
    library::{Library, tests::Fixture},
};
use serde_json::{Value, json};

fn fixture() -> Fixture {
    let files = Fixture::new();
    let publish = |path: &str, value| files.publish("base", path, value);
    for name in ["first", "second", "third"] {
        publish(
            &format!("characters/{name}/character.jsonc"),
            json!({"name":name}),
        );
    }
    publish(
        "battle/artes/strike/action.jsonc",
        json!({"execution":{"kind":"martial","duration":30,"recovery":10,"events":[]}}),
    );
    for (name, kind, duration, recovery, events) in [
        (
            "late-strike",
            "opener",
            35,
            10,
            json!([[4,{"forward":1.5}]]),
        ),
        ("neutral", "normal", 20, 8, json!([[1,{"forward":2.0}]])),
    ] {
        publish(
            &format!("battle/artes/{name}/action.jsonc"),
            json!({"execution":{"kind":kind,"track":{
                "duration":duration,"recovery":recovery,"events":events
            }}}),
        );
    }
    for name in ["thrust", "other-thrust", "lightning", "no-placement"] {
        publish(
            &format!("battle/artes/{name}/arte.jsonc"),
            json!({"action":"battle/artes/strike","rules":{}}),
        );
    }
    publish(
        "audio/sounds/voice/sound.jsonc",
        json!({"kind":"voice","source":{"silence":{"frames":16,"sample_rate":22050,"channels":1}}}),
    );
    publish(
        "battle/scenes/duet/scene.jsonc",
        json!({"duration":100,"actions":{
            "1":{"status":"prepared","duration":80,"recovery":0,"events":[]}
        }}),
    );
    files
}

fn document() -> Result<Unison> {
    let action = json!({"source":{"action":"battle/artes/strike"},"visible":true});
    let phase = json!({"source":{"phases":{"characters/second":1}},"visible":true});
    Ok(serde_json::from_value(json!({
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
            "battle/artes/other-thrust":{"matches":"battle/artes/thrust","distance":350,"duration":65,"draw_resolved_start":true},
            "battle/artes/lightning":{"altitude":200,"distance":400,"duration":0}},
        "combinations":[
            {"name":"Duet","scene":"battle/scenes/duet","recipes":[["battle/artes/thrust","battle/artes/lightning"]],"duration":100,
                "execution":{"roles":[action,action],"voices":[{"speaker":0,"sound":"audio/sounds/voice"}]}},
            {"name":"Reverse Duet","scene":"battle/scenes/duet","recipes":[["battle/artes/lightning","battle/artes/thrust"]],"duration":120,
                "execution":{"roles":[phase,action],"voices":[{"characters":["characters/second","characters/first"],"speaker":1,"sound":"audio/sounds/voice"}]}}]
    }))?)
}

fn admit(files: &Fixture, document: &Unison) -> Result<Library> {
    files.publish("base", PATH, serde_json::to_value(document)?);
    files.open(&[])
}

#[test]
fn elemental_placement_can_override_the_base_ingredient_and_timing() -> Result<()> {
    let files = fixture();
    let mut doc = document()?;
    let library = admit(&files, &doc)?;
    let base = Key::new("battle/artes/thrust")?;
    let variant = Key::new("battle/artes/lightning")?;
    let mut entry = library.catalogue::<Entry>()?.get(&variant)?.clone();
    let actions = library.catalogue::<action::Definition>()?;
    let execution = &actions.get(&entry.action)?.execution;
    entry.menu.elemental_base = Some(base.clone());
    entry.rules.capabilities.offensive = true;
    entry.rules.capabilities.target = arte::TechniqueTarget::Enemy;
    let eligible = |doc: &Unison, entry: &Entry, action: &action::Execution| {
        doc.eligible_ingredient(&variant, entry, action)
            .map(|(key, placement)| (key.clone(), placement.distance))
    };
    assert_eq!(
        eligible(&doc, &entry, execution),
        Some((variant.clone(), 400))
    );
    doc.placements.remove(&variant);
    assert_eq!(eligible(&doc, &entry, execution), Some((base, 350)));
    assert_eq!(
        eligible(&doc, &entry, &action::Execution::Unavailable),
        None
    );
    entry.rules.capabilities.requires_overlimit = true;
    assert_eq!(eligible(&doc, &entry, execution), None);
    entry.rules.capabilities.requires_overlimit = false;
    entry.rules.capabilities.hp_below_percent = Some(25);
    assert_eq!(eligible(&doc, &entry, execution), None);
    Ok(())
}

#[test]
fn named_groups_preserve_shared_matching_and_order_without_native_table_sizes() -> Result<()> {
    let files = fixture();
    let library = admit(&files, &document()?)?;
    let doc = library.document::<Unison>(PATH)?;
    let thrust = Key::new("battle/artes/thrust")?;
    let lightning = Key::new("battle/artes/lightning")?;
    assert_eq!(doc.members.len(), 3);
    assert_eq!(doc.placements.len(), 3);
    assert!(
        !doc.placements
            .contains_key(&Key::new("battle/artes/no-placement")?)
    );
    for key in [&thrust, &Key::new("battle/artes/other-thrust")?] {
        let (ingredient, placement) = doc.ingredient(key).unwrap();
        assert_eq!(ingredient, &thrust);
        assert_eq!(placement.draw_resolved_start, key != &thrust);
        assert_eq!(
            (placement.altitude, placement.distance, placement.duration),
            (0, 350, 65)
        );
    }
    let placement = &doc.placements[&lightning];
    assert_eq!((placement.duration, placement.altitude), (0, 200));
    let [duet, reverse] = doc.combinations.as_slice() else {
        panic!("expected two combinations");
    };
    assert_eq!(duet.recipes, [[thrust.clone(), lightning.clone()]]);
    assert_eq!(reverse.recipes, [[lightning, thrust]]);
    assert!(duet.execution.voices[0].characters.is_none());
    let [first, second] = &reverse.execution.roles;
    assert!(matches!(first.source, RoleSource::Phases(_)));
    assert_eq!(
        second.source.action(),
        Some(&action::Key::new("battle/artes/strike")?)
    );

    let first = &doc.members[&characters::Key::new("characters/first")?];
    assert_eq!(first.contact_ticks, 30);
    assert!(first.voice.is_none());
    let third = &doc.members[&characters::Key::new("characters/third")?];
    assert_eq!(third.opener, action::Key::new("battle/artes/late-strike")?);
    assert_eq!(third.contact_ticks, 45);
    assert_eq!(third.voice, Some(sound::Key::new("audio/sounds/voice")?));
    let opener = library
        .catalogue::<action::Definition>()?
        .get(&third.opener)?;
    let action::Execution::Opener { track } = &opener.execution else {
        panic!("expected an opener timeline");
    };
    assert_eq!(track.duration, 35);
    assert_eq!(track.events, [(4, Event::Forward(1.5))]);
    Ok(())
}

#[test]
fn shared_edits_and_renamed_bindings_keep_prepared_values_independent() -> Result<()> {
    let files = fixture();
    let mut doc = document()?;
    let first = characters::Key::new("characters/first")?;
    let thrust = Key::new("battle/artes/thrust")?;
    let previous = admit(&files, &doc)?;
    doc.members.get_mut(&first).unwrap().contact_ticks = 32;
    doc.placements.get_mut(&thrust).unwrap().distance = 500;
    let current = admit(&files, &doc)?;
    let previous = previous.document::<Unison>(PATH)?;
    let current = current.document::<Unison>(PATH)?;
    assert_eq!(current.members[&first].contact_ticks, 32);
    assert_eq!(previous.members[&first].contact_ticks, 30);
    assert_eq!(current.placements[&thrust].distance, 500);
    assert_eq!(previous.placements[&thrust].distance, 350);
    let alias = &current.placements[&Key::new("battle/artes/other-thrust")?];
    assert_eq!(alias.distance, 350);
    assert_eq!(alias.matches, Some(thrust));
    let third = characters::Key::new("characters/third")?;
    assert_eq!(current.members[&third].contact_ticks, 45);

    let renamed = characters::Key::new("characters/renamed")?;
    files.publish("base", &renamed.entry_path(), json!({"name":"Renamed"}));
    let member = doc.members.remove(&first).unwrap();
    doc.members.insert(renamed.clone(), member);
    let library = admit(&files, &doc)?;
    let saved = library.document::<Unison>(PATH)?;
    assert_eq!(saved.members[&renamed].contact_ticks, 32);
    Ok(())
}

#[test]
fn invalid_named_dependencies_and_recipe_shapes_fail_preparation() -> Result<()> {
    let files = fixture();
    let doc = document()?;
    admit(&files, &doc)?;
    let original = serde_json::to_value(doc)?;
    let changes: [fn(&mut Value); 9] = [
        |d| d["host"]["placement"][0] = json!([0, 0, 0]),
        |d| {
            d["combinations"][0]["execution"]["roles"][0]["placement"] =
                json!({"direction":[0,1,0],"distance":1})
        },
        |d| d["members"]["characters/first"]["opener"] = json!("battle/artes/missing"),
        |d| d["placements"]["battle/artes/thrust"]["matches"] = json!("battle/artes/missing"),
        |d| d["combinations"][0]["recipes"][0][0] = json!("battle/artes/missing"),
        |d| {
            d["combinations"][0]["execution"]["roles"][0]["source"]["action"] =
                json!("battle/artes/neutral")
        },
        |d| d["combinations"][0]["execution"]["roles"][0]["form_phase"] = json!(1),
        |d| d["combinations"][0]["execution"]["voices"][0]["sound"] = json!("audio/sounds/missing"),
        |d| d["combinations"][0]["scene"] = json!("battle/scenes/missing"),
    ];
    for change in changes {
        let mut edited = original.clone();
        change(&mut edited);
        let document = serde_json::from_value(edited)?;
        assert!(admit(&files, &document).is_err(), "{document:?}");
    }
    Ok(())
}

#[test]
fn recipes_require_two_roles_and_two_ingredients() -> Result<()> {
    let row = serde_json::to_value(&document()?.combinations[0])?;
    for count in [1, 3, 4] {
        let mut edited = row.clone();
        edited["recipes"][0] = json!(vec!["battle/artes/thrust"; count]);
        assert!(serde_json::from_value::<Combination>(edited).is_err());
        let mut edited = row.clone();
        edited["execution"]["roles"] = json!(vec![&row["execution"]["roles"][0]; count]);
        assert!(serde_json::from_value::<Combination>(edited).is_err());
    }
    let mut edited = row;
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
    let files = fixture();
    let mut doc = document()?;
    files.publish(
        "base",
        "battle/scenes/pair/scene.jsonc",
        json!({"duration":100,"actions":{
            "2":{"status":"prepared","duration":80,"recovery":0,"events":[]},
            "3":{"status":"unsupported","reason":"missing motion"},
            "4":{"status":"prepared","duration":80,"recovery":0,"events":[[1,{"projectile":{"member":1}}]]},
            "7":{"status":"prepared","duration":90,"recovery":0,"events":[],
                 "manual_trails":true,"shockwaves":[{"at":4,"offset":[0,20,40],"lifetime":2,
                    "size":90,"hit":{"kind":"slash","power":"normal"}}]},
        }}),
    );
    let row = &mut doc.combinations[0];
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
    let admitted = admit(&files, &doc)?;
    let saved = admitted.document::<Unison>(PATH)?;
    assert_eq!(
        saved.combinations[0].execution,
        doc.combinations[0].execution
    );
    let mut invalid_pair = doc.clone();
    let voice = &mut invalid_pair.combinations[0].execution.voices[0];
    voice.characters.as_mut().unwrap().swap(0, 1);
    assert!(admit(&files, &invalid_pair).is_err());
    for (phase, reason) in [
        (3, "missing motion"),
        (4, "projectile"),
        (5, "missing Unison"),
    ] {
        doc.combinations[0].execution.roles[0].form_phase = Some(phase);
        let error = format!("{:#}", admit(&files, &doc).unwrap_err());
        assert!(
            error.contains(r#"["roles"][0]["form_phase"]"#) && error.contains(reason),
            "{error}"
        );
    }
    let role = &mut doc.combinations[0].execution.roles[0];
    role.form_phase = None;
    role.events.push(serde_json::from_value(
        json!([9,{"ordinary":{"projectile":{"member":1}}}]),
    )?);
    let error = format!("{:#}", admit(&files, &doc).unwrap_err());
    assert!(
        error.contains(PATH)
            && error.contains(
                r#"$["combinations"][0]["execution"]["roles"][0]["events"][1][1]["ordinary"]"#
            )
            && error.contains("projectile"),
        "{error}"
    );
    Ok(())
}
