use crate::library::tests::Fixture;
use anyhow::Result;
use serde_json::json;

const ACTION: &str = "battle/artes/test/action.jsonc";
const ARTE: &str = "battle/artes/test/arte.jsonc";
const ENEMY: &str = "battle/enemies/test/enemy.jsonc";

#[test]
fn timeline_feedback_must_start_by_the_last_update() -> Result<()> {
    let fixture = Fixture::new();
    for at in [10, 11] {
        fixture.publish(
            "base",
            ACTION,
            json!({"execution":{"kind":"normal","track":{
                "duration":10,"recovery":3,"events":[[at,{"sound":{"cue":7,"priority":1}}]]
            }}}),
        );
        if at == 10 {
            fixture.open(&[])?;
        } else {
            let error = format!("{:#}", fixture.open(&[]).unwrap_err());
            assert!(
                error.contains(
                    "execution.track.events[0] starts at tick 11 after the final tick 10"
                ),
                "{error}"
            );
        }
    }
    Ok(())
}

#[test]
fn local_pose_sequence_checks_explicit_starts() -> Result<()> {
    use crate::resources::Resource;
    for at in [10, 11] {
        let action: super::Definition = serde_json::from_value(json!({
            "motions":{"strike":{"file":"battle/artes/test/strike.glb"}},
            "execution":{"kind":"martial","duration":10,"recovery":3,"events":[],
                "pose_sequence":[{"start":{"at":at},"pose":{"clip":"strike"}}]}
        }))?;
        if at == 10 {
            action.validate()?;
        } else {
            assert!(
                action
                    .validate()
                    .unwrap_err()
                    .to_string()
                    .contains("pose_sequence[0]")
            );
        }
    }
    Ok(())
}

#[test]
fn rejected_events_identify_the_action_and_index_at_load() {
    let fixture = Fixture::new();
    let projectile = json!({"projectile":{"member":1}});
    let throw = json!({"throw":{"slot":0,"flight":{"outbound_ticks":4,"speed":1.0,
        "return_speed":1.0,"direction_y":0.0},"radius":3.0,"hit":{"kind":"slash","power":"normal"}}});
    for (kind, event, reason) in [
        ("normal", projectile.clone(), "projectile"),
        ("opener", projectile, "projectile"),
        ("opener", throw, "throw"),
        (
            "technique",
            json!({"voice_choice":{"options":[]}}),
            "voice_choice",
        ),
    ] {
        fixture.publish(
            "base",
            ACTION,
            json!({"execution":{"kind":kind,"track":{
                "duration":10,"recovery":2,"events":[[0,{"forward":1.0}],[1,event]]
            }}}),
        );
        let error = format!("{:#}", fixture.open(&[]).unwrap_err());
        assert!(
            error.contains(ACTION)
                && error.contains("execution.track.events[1]")
                && error.contains(reason),
            "{error}"
        );
    }
}

fn recovery_scene() -> serde_json::Value {
    json!({
        "duration":100,"effects":"battle/scenes/test/effects.jsonc","stage_color":[64,64,64],
        "camera":{"minimum_distance":10,"minimum_elevation":0},
        "recovery":{"ticks":[1],"duration":2,"origin":"center","targets":{"kind":"caster"},
            "benefits":[{"kind":"hp","percent":5,"lucky":false}]}
    })
}

#[test]
fn scene_releases_require_spell_choreography_in_the_final_layer() -> Result<()> {
    let fixture = Fixture::new();
    fixture.publish(
        "base",
        ACTION,
        json!({"execution":{"kind":"cast","release":{"kind":"scene","scene":"battle/scenes/test"}}}),
    );
    let path = "battle/scenes/test/scene.jsonc";
    let scene = recovery_scene();
    fixture.publish("base", path, scene.clone());
    fixture.open(&[])?;
    for (field, invalid) in [
        ("benefits", json!([])),
        ("ticks", json!([])),
        ("duration", json!(0)),
    ] {
        let mut edited = scene.clone();
        edited["recovery"][field] = invalid;
        fixture.publish("mod", path, edited);
        let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
        assert!(error.contains("recovery"), "{error}");
    }
    for field in ["recovery", "effects", "camera", "stage_color"] {
        let mut edited = scene.clone();
        edited.as_object_mut().unwrap().remove(field);
        fixture.publish("mod", path, edited);
        let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
        assert!(
            error.contains(ACTION)
                && error.contains(r#"$["execution"]["release"]["scene"]"#)
                && error.contains("battle/scenes/test")
                && error.contains(&field.replace('_', " ")),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn spirit_summon_checks_follow_the_linked_scene_in_the_final_layer() -> Result<()> {
    let fixture = Fixture::new();
    let mut enemy = fixture.enemy("test")?;
    let arte = json!({"action":"battle/artes/chant","rules":{"capabilities":{
        "spell":true,"summon":true,"offensive":true
    }}});
    fixture.publish("base", ARTE, arte.clone());
    fixture.publish(
        "base",
        "battle/artes/chant/action.jsonc",
        json!({"execution":{"kind":"cast","release":{"kind":"scene","scene":"battle/scenes/test"}}}),
    );
    fixture.publish(
        "base",
        "audio/sounds/entry/sound.jsonc",
        json!({"kind":"effect","file":"entry.flac"}),
    );
    let path = "battle/scenes/test/scene.jsonc";
    let scene = crate::battle_scene::tests::summon_scene();
    let mut pattern = scene.clone();
    pattern["spell_recipe"] = json!({
        "kind":"fixed_pattern","origin":{"kind":"scene_above_target"},
        "heading_offset":0,"startup_member":1,"startup_deferred":true,
        "contacts":[],"opponent_stop_ticks":5
    });
    fixture.publish("base", path, pattern);
    fixture.publish("spirit", path, scene.clone());
    fixture.open(&["spirit"])?;
    let mut broken = scene.clone();
    broken["spell_recipe"]["contacts"][0]["tick"] = u16::MAX.into();
    fixture.publish("late", path, broken);
    let error = format!("{:#}", fixture.open(&["late"]).unwrap_err());
    assert!(
        error.contains(path) && error.contains("summon contact exceeds lifetime"),
        "{error}"
    );
    let mut ordinary = arte;
    ordinary["rules"]["capabilities"]["summon"] = false.into();
    fixture.publish("ordinary", ARTE, ordinary);
    fixture.open(&["ordinary"])?;
    let error = format!("{:#}", fixture.open(&["ordinary", "spirit"]).unwrap_err());
    assert!(
        error.contains(ARTE) && error.contains("rules.capabilities.summon"),
        "{error}"
    );

    let mut row = enemy.clone();
    row["rules"]["actions"]["rows"][0]["execution"] = json!({"spell":"battle/artes/test"});
    fixture.publish("row", ENEMY, row);
    enemy["rules"]["periodic_spell"] = json!({
        "from_variant":0,"interval_ticks":30,"choices":["battle/artes/test"]
    });
    fixture.publish("periodic", ENEMY, enemy);
    fixture.publish(
        "event",
        ACTION,
        json!({"execution":{"kind":"enemy","track":{"attack":{
            "duration":10,"recovery_ticks":2,"recovery_pose":{"clip":"idle"},
            "events":[[1,{"release_spell":{"technique":"battle/artes/test","slot":"primary"}}]]
        }}}}),
    );
    // A summon flag on a fixed pattern (as on Summon Heart) is harmless
    // for rows and events. Periodic releases cannot open any scene.
    fixture.open(&["row"])?;
    fixture.open(&["event"])?;
    let error = format!("{:#}", fixture.open(&["periodic"]).unwrap_err());
    assert!(error.contains("resident support spell"), "{error}");
    for (layer, property) in [
        ("row", r#"["execution"]["spell"]"#),
        ("periodic", r#"["periodic_spell"]["choices"][0]"#),
        ("event", r#"["release_spell"]["technique"]"#),
    ] {
        let error = format!("{:#}", fixture.open(&[layer, "spirit"]).unwrap_err());
        assert!(
            error.contains(property) && error.contains("party-only spirit summon"),
            "{error}"
        );
    }
    for (field, value) in [
        (
            "recovery",
            json!({"ticks":[1],"duration":2,"origin":"center","targets":{"kind":"caster"},
            "benefits":[{"kind":"hp","percent":5,"lucky":false}]}),
        ),
        ("effect_paths", json!([{"member":1,"positions":[[0,0,0]]}])),
        ("caster_protection", json!({"armor": 60})),
        (
            "spell_reservation",
            json!({"party_protection": 10, "release_at": 20}),
        ),
    ] {
        let mut edited = scene.clone();
        edited[field] = value;
        fixture.publish("mod", path, edited);
        let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
        assert!(
            error.contains(&format!(r#"$["{field}"]"#)) && error.contains("summon scenes"),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn alternate_tracks_cannot_start_another_branch() {
    let fixture = Fixture::new();
    let dive = json!({"duration":12,"recovery":3,"events":[],
        "landing":{"pose":{"clip":"landing"},"settle":3,
            "kind":{"dive":{"sound":7,"airborne":5}}}});
    fixture.publish(
        "base",
        ACTION,
        json!({"execution":{"kind":"technique","track":dive,"alternates":{"5":dive}}}),
    );
    let error = format!("{:#}", fixture.open(&[]).unwrap_err());
    assert!(
        error.contains(ACTION)
            && error.contains("execution.alternates[5]")
            && error.contains("landing"),
        "{error}"
    );
}

fn local_spell() -> serde_json::Value {
    json!({"kind":"spell","cast_ticks":1,"recovery_ticks":2,"duration":5,
        "origin":{"kind":"caster"},"benefits":[[1,{"kind":"hp","percent":5}]]})
}

#[test]
fn periodic_spells_require_resident_support_in_the_final_layer() -> Result<()> {
    let fixture = Fixture::new();
    let mut enemy = fixture.enemy("test")?;
    enemy["rules"]["periodic_spell"] = json!({
        "from_variant":0,"interval_ticks":30,"choices":["battle/artes/test"]
    });
    fixture.publish("base", ENEMY, enemy.clone());
    let action = "battle/artes/chant/action.jsonc";
    let mut arte = json!({"action":"battle/artes/chant","rules":{"capabilities":{
        "spell":true,"target":"ally"
    }}});
    fixture.publish("base", ARTE, arte.clone());
    fixture.publish("base", action, json!({"execution":local_spell()}));
    fixture.open(&[])?;
    let mut cast = json!({"execution":{"kind":"cast","release":{"kind":"support","spell":{
        "duration":10,"at":0,"effect":{"bank":"techniques","member":1},
        "benefit":{"kind":"hp","percent":5}
    }}}});
    fixture.publish("support", action, cast.clone());
    fixture.open(&["support"])?;
    arte["rules"]["capabilities"]["target"] = "enemy".into();
    fixture.publish("hostile", ARTE, arte);
    cast["execution"]["release"]["spell"]["benefit"] =
        json!({"kind":"charge","amount":2,"apex":5,"speed":1});
    fixture.publish("charge", action, cast);
    fixture.open(&["hostile", "charge"])?;

    fixture.publish("scene", "battle/scenes/test/scene.jsonc", recovery_scene());
    fixture.publish(
        "scene",
        action,
        json!({"execution":{"kind":"cast","release":{"kind":"scene","scene":"battle/scenes/test"}}}),
    );
    fixture.publish(
        "resident",
        action,
        json!({"execution":{"kind":"cast","release":{"kind":"resident","spell":{
            "duration":5,"origin":{"kind":"caster"},"contacts":[],"hits":[],
            "startup":{"tick":1,"member":1,"deferred":false}
        }}}}),
    );
    let mut sound = local_spell();
    sound["benefits"] = json!([]);
    sound["sounds"] = json!([[0, "audio/sounds/entry"]]);
    fixture.publish("sound", action, json!({"execution":sound}));
    fixture.publish(
        "sound",
        "audio/sounds/entry/sound.jsonc",
        json!({"kind":"effect","file":"entry.flac"}),
    );
    for layers in [
        &["hostile"][..],
        &["hostile", "support"],
        &["scene"],
        &["resident"],
        &["sound"],
    ] {
        let error = format!("{:#}", fixture.open(layers).unwrap_err());
        assert!(
            error.contains(ENEMY)
                && error.contains(r#"["periodic_spell"]["choices"][0]"#)
                && error.contains("resident support spell"),
            "{layers:?}: {error}"
        );
    }

    for (field, invalid) in [("interval_ticks", json!(0)), ("choices", json!([]))] {
        let mut edited = enemy.clone();
        edited["rules"]["periodic_spell"][field] = invalid;
        fixture.publish("mod", ENEMY, edited);
        let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
        assert!(
            error.contains(ENEMY) && error.contains(&format!(r#"["periodic_spell"]["{field}"]"#)),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn local_spells_validate_release_order_before_battle() -> Result<()> {
    let fixture = Fixture::new();
    let mut spell = local_spell();
    for (ticks, reason) in [
        (vec![2, 1], "execution.benefits[1] precedes"),
        (vec![5], "execution.benefits[0] exceeds"),
        (vec![], "at release"),
        (vec![0, 0, 4], ""),
    ] {
        spell["benefits"] = ticks
            .into_iter()
            .map(|tick| json!([tick,{"kind":"hp","percent":5}]))
            .collect();
        fixture.publish("base", ACTION, json!({"execution":spell}));
        if reason.is_empty() {
            fixture.open(&[])?;
        } else {
            let error = format!("{:#}", fixture.open(&[]).unwrap_err());
            assert!(error.contains(reason), "{error}");
        }
    }
    Ok(())
}

#[test]
fn ordinary_artes_must_agree_with_their_final_action_kind() {
    let fixture = Fixture::new();
    for (spell, execution) in [
        (
            true,
            json!({"kind":"technique", "track":{"duration":20,"recovery":1,"events":[]}}),
        ),
        (false, local_spell()),
    ] {
        fixture.publish(
            "base",
            ARTE,
            json!({"action":"battle/artes/test","rules":{"capabilities":{"spell":spell}}}),
        );
        fixture.publish("mod", ACTION, json!({"execution":execution}));
        let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
        assert!(
            error.contains(ARTE) && error.contains("rules.capabilities.spell"),
            "{error}"
        );
    }
}

#[test]
fn consumers_check_the_final_action_kind() -> Result<()> {
    let fixture = Fixture::new();
    let arte = json!({"action":"battle/artes/test","rules":{"capabilities":{"spell":true}}});
    fixture.publish("base", ARTE, arte);
    fixture.publish("base", ACTION, json!({"execution":{"kind":"unavailable"}}));
    fixture.open(&[])?;
    fixture.publish(
        "mod",
        ACTION,
        json!({"execution":{"kind":"normal","track":{
            "duration":10,"recovery":2,"events":[]
        }}}),
    );
    let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
    assert!(
        error.contains(ARTE) && error.contains(r#"$["action"]"#),
        "{error}"
    );

    let mut enemy = fixture.enemy("test")?;
    let spell = json!({"execution":local_spell()});
    fixture.publish("mod", ACTION, spell);
    fixture.open(&["mod"])?;
    let cast = json!({"execution":{"kind":"cast","release":{"kind":"support","spell":{
        "duration":10,"at":2,"effect":{"bank":"techniques","member":1},"benefit":{"kind":"hp","percent":5}
    }}}});
    fixture.publish("mod", ACTION, cast);
    let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
    assert!(
        error.contains(ENEMY)
            && error.contains(r#"["rows"][0]["execution"]"#)
            && error.contains("direct enemy action"),
        "{error}"
    );
    for row in enemy["rules"]["actions"]["rows"].as_array_mut().unwrap() {
        row["execution"] = json!({"spell":"battle/artes/test"});
    }
    fixture.publish("base", ENEMY, enemy);
    fixture.open(&["mod"])?;
    // A valid martial arte still cannot serve as an enemy spell.
    fixture.publish(
        "base",
        ARTE,
        json!({"action":"battle/artes/test","rules":{}}),
    );
    let error = format!("{:#}", fixture.open(&[]).unwrap_err());
    assert!(
        error.contains(ENEMY)
            && error.contains(r#"["execution"]["spell"]"#)
            && error.contains("cast or spell"),
        "{error}"
    );
    Ok(())
}

#[test]
fn enemy_releases_check_the_arte_even_without_a_casting_row() -> Result<()> {
    let fixture = Fixture::new();
    let mut enemy = fixture.enemy("test")?;
    fixture.publish(
        "base",
        ARTE,
        json!({"action":"battle/artes/test","rules":{}}),
    );
    enemy["rules"]["periodic_spell"] = json!({
        "from_variant":0,"interval_ticks":30,"choices":["battle/artes/test"]
    });
    fixture.publish("periodic", ENEMY, enemy);
    let error = format!("{:#}", fixture.open(&["periodic"]).unwrap_err());
    assert!(
        error.contains(r#"["periodic_spell"]["choices"][0]"#) && error.contains("cast or spell"),
        "{error}"
    );

    for (event, expected) in [
        (
            json!({"release_spell":{"technique":"battle/artes/test","slot":"primary"}}),
            "cast or spell",
        ),
        (
            json!({"authored_callback":{"skill":"battle/artes/test","event":{"effect":2}}}),
            "authored_callback",
        ),
        (
            json!({"skill_presentation":{"skill":"battle/artes/test","event":"equip_skill_weapon"}}),
            "equip_skill_weapon",
        ),
        (
            json!({"skill_presentation":{"event":{"cutin":{"duration":2}}}}),
            "explicit skill",
        ),
        (
            json!({"skill_presentation":{"event":{"skill_effect":{"member":1}}}}),
            "explicit skill",
        ),
    ] {
        fixture.publish(
            "base",
            "battle/artes/trigger/action.jsonc",
            json!({
                "execution":{"kind":"enemy","track":{"attack":{
                    "duration":10,"recovery_ticks":2,"recovery_pose":{"clip":"idle"},
                    "events":[[0,{"sound":8}],[1,event]]
                }}}
            }),
        );
        let error = format!("{:#}", fixture.open(&[]).unwrap_err());
        assert!(
            error.contains(r#"["attack"]["events"][1]"#) && error.contains(expected),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn enemy_events_only_require_the_skill_artwork_they_use() -> Result<()> {
    let fixture = Fixture::new();
    let shot = json!({
        "velocity":[0,0,1],"motion":{},
        "contact":{"shape":{"kind":"sphere"},"recoil_direction":"travel","radius":2,"height":2},
        "birth_effect":{"bank":1,"member":5},"ground_effect":{"bank":0,"member":1},
        "trail_effect":{"bank":2,"member":0},"trail_interval":2
    });
    let publish = |definition: &serde_json::Value| {
        fixture.publish("base", ACTION, json!({"execution":{"kind":"enemy","track":{"attack":{
            "duration":10,"recovery_ticks":2,"recovery_pose":{"clip":"idle"},
            "events":[
                [0,{"skill_presentation":{"event":{"notice":{"text":"Incoming","duration":5}}}}],
                [0,{"skill_presentation":{"event":{"stage_tint":{"color":[60,50,40],"duration":4}}}}],
                [0,{"skill_presentation":{"event":{"camera":{"bounds":{"minimum_distance":10,"minimum_elevation":1},"duration":5}}}}],
                [0,{"skill_presentation":{"event":{"weapon_visibility":{"slot":0,"visible":false}}}}],
                [1,{"authored_callback":{"event":{"emit_projectile":{
                    "definition":definition,"hit":{"kind":"magic","power":"normal"}
                }}}}]
            ]
        }}}}));
    };
    publish(&shot);
    fixture.open(&[])?;
    for field in ["birth_effect", "trail_effect", "ground_effect"] {
        let mut edited = shot.clone();
        edited[field] = json!({"bank":2,"member":1});
        publish(&edited);
        let error = format!("{:#}", fixture.open(&[]).unwrap_err());
        assert!(
            error.contains(r#"["attack"]["events"][4]"#) && error.contains("explicit skill"),
            "{field}: {error}"
        );
    }
    Ok(())
}

#[test]
fn enemy_skill_overrides_are_local_to_their_event() -> Result<()> {
    let track: super::EnemyExecution = serde_json::from_value(json!({"physical":{
        "callbacks":{"arte":"battle/artes/main","skill_effects":true,"effect":1},
        "attack":{"duration":10,"recovery_ticks":2,"recovery_pose":{"clip":"idle"},
            "events":[
                [0,{"authored_callback":{"skill":"battle/artes/other","event":{"forward":1.0}}}],
                [0,{"skill_presentation":{"skill":"battle/artes/other","event":{"cutin":{"duration":2}}}}],
                [1,{"skill_presentation":{"event":{"skill_effect":{"member":2}}}}],
                [2,{"skill_presentation":{"event":{"notice":{"text":"Incoming","duration":5}}}}]
            ]}
    }}))?;
    let events = track.events();
    assert_eq!(track.effect_skill().unwrap().as_str(), "battle/artes/main");
    assert_eq!(track.event_skill(&events[0].1)?, None);
    assert_eq!(
        track.event_skill(&events[1].1)?.unwrap().as_str(),
        "battle/artes/other"
    );
    assert_eq!(track.event_skill(&events[2].1)?, track.effect_skill());
    assert_eq!(track.event_skill(&events[3].1)?, None);
    Ok(())
}

#[test]
fn technique_audio_is_captured_and_cues_require_effects_on_every_branch() -> Result<()> {
    let fixture = Fixture::new();
    fixture.publish(
        "base",
        "characters/thief/character.jsonc",
        json!({"name":"Thief"}),
    );
    let cues = [
        ("start", r#"["track"]["events"]"#),
        ("swap", r#"["variants"]["characters/thief"]["events"]"#),
        ("lucky", r#"["alternates"]["2"]["events"]"#),
        (
            "loot",
            r#"["variants"]["characters/thief"]["steal"]["success_events"]"#,
        ),
    ];
    let voices = ["call", "take", "short", "chance", "success", "failure"];
    let voice =
        json!({"kind":"voice","source":{"silence":{"frames":16,"sample_rate":22050,"channels":1}}});
    for (name, _) in cues {
        fixture.publish(
            "base",
            &format!("audio/sounds/{name}/sound.jsonc"),
            json!({"kind":"effect","file":"cue.flac"}),
        );
    }
    for name in voices.into_iter().chain(["unused"]) {
        fixture.publish(
            "base",
            &format!("audio/sounds/{name}/sound.jsonc"),
            voice.clone(),
        );
    }
    fixture.publish(
        "base",
        ACTION,
        json!({"execution":{
            "kind":"technique",
            "track":{"duration":10,"recovery":2,"events":[
                [0,{"sound":{"cue":"audio/sounds/start","priority":1}}],
                [1,{"voice":"audio/sounds/call"}],[2,{"voice":null}]
            ]},
            "variants":{"characters/thief":{"duration":10,"recovery":2,"events":[
                [0,{"sound":{"cue":"audio/sounds/swap","priority":2}}],
                [1,{"voice_choice":{"options":["audio/sounds/take","audio/sounds/start"],
                    "short_if_delayed":"audio/sounds/short"}}]
            ],"steal":{"attempt_at":2,"luck_divisor":4,"success_duration":10,
                "success_voice":"audio/sounds/success","failure_voice":"audio/sounds/failure",
                "success_events":[[3,{"sound":{"cue":"audio/sounds/loot","priority":1}}]]}}},
            "alternates":{"2":{"duration":10,"recovery":2,"events":[
                [0,{"sound":{"cue":"audio/sounds/lucky","priority":1}}],
                [1,{"weighted_voice":{"sounds":[null,"audio/sounds/chance"],"first_chance":25}}]
            ]}}
        }}),
    );
    let mut snapshot = fixture.open(&[])?.snapshot();
    let key = super::Key::new("battle/artes/test")?;
    let captured = super::capture(&mut snapshot, &key, &|| false)?;
    assert_eq!(captured.sounds.len(), cues.len() + voices.len());
    for name in cues.into_iter().map(|(name, _)| name).chain(voices) {
        let sound = crate::sound::Key::new(format!("audio/sounds/{name}"))?;
        assert!(captured.sounds.contains(&sound), "{sound}");
        assert!(snapshot.contains_key(&sound.entry_path()), "{sound}");
    }

    for (name, path) in cues {
        fixture.publish(
            name,
            &format!("audio/sounds/{name}/sound.jsonc"),
            voice.clone(),
        );
        let error = format!("{:#}", fixture.open(&[name]).unwrap_err());
        let cue = format!(r#"$["execution"]{path}[0][1]["sound"]["cue"]"#);
        assert!(
            error.contains(ACTION) && error.contains(&cue) && error.contains("Effect"),
            "{error}"
        );
    }
    Ok(())
}
