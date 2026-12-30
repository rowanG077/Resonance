use crate::library::tests::Fixture;
use anyhow::Result;
use serde_json::{Value, json};

const TEST: &str = "battle/artes/test";
const CHANT: &str = "battle/artes/chant";
const ACTION: &str = "battle/artes/test/action.jsonc";
const ARTE: &str = "battle/artes/test/arte.jsonc";
const ENEMY: &str = "battle/enemies/test/enemy.jsonc";
const SCENE: &str = "battle/scenes/test/scene.jsonc";
const PERIODIC_CHOICE: &str = r#"["periodic_spell"]["choices"][0]"#;

impl Fixture {
    fn action(&self, layer: &str, key: &str, execution: Value) {
        self.publish(
            layer,
            &format!("{key}/action.jsonc"),
            json!({"execution":execution}),
        );
    }

    fn arte(&self, layer: &str, action: &str, capabilities: Value) {
        self.publish(
            layer,
            ARTE,
            json!({"action":action,"rules":{"capabilities":capabilities}}),
        );
    }

    fn sound(&self, layer: &str, name: &str, sound: Value) {
        self.publish(layer, &format!("audio/sounds/{name}/sound.jsonc"), sound);
    }

    #[track_caller]
    fn rejects(&self, layers: &[&str], expected: &[&str]) {
        let Err(error) = self.open(layers) else {
            panic!("layers {layers:?} loaded despite expected error {expected:?}");
        };
        let error = format!("{error:#}");
        for part in expected {
            assert!(
                error.contains(*part),
                "layers {layers:?} missing {part:?} in {error}"
            );
        }
    }
}

fn track(kind: &str, events: Value) -> Value {
    json!({"kind":kind,"track":{"duration":10,"recovery":2,"events":events}})
}

#[test]
fn timeline_feedback_must_start_by_the_last_update() -> Result<()> {
    let fixture = Fixture::new();
    let feedback = |at| track("normal", json!([[at,{"sound":{"cue":7,"priority":1}}]]));
    fixture.action("base", TEST, feedback(10));
    fixture.open(&[])?;
    fixture.action("base", TEST, feedback(11));
    fixture.rejects(
        &[],
        &["execution.track.events[0] starts at tick 11 after the final tick 10"],
    );
    Ok(())
}

#[test]
fn camera_shot_errors_identify_the_key_in_the_authored_action() -> Result<()> {
    let fixture = Fixture::new();
    let key = |tick, pitch| json!({"tick":tick,"focus_offset":[0,85,0],"distance":950,"yaw":20,"pitch":pitch});
    let shot = |tick, pitch| json!({"camera_shot":{"vertical_fov_degrees":40,"keys":[key(0,10),key(tick,pitch)]}});
    let publish = |kind, tick, pitch| {
        fixture.action("base", TEST, track(kind, json!([[2, shot(tick, pitch)]])));
    };
    publish("normal", 8, 5);
    fixture.open(&[])?;
    let callback = |tick| enemy_event(json!({"authored_callback":{"event":shot(tick,5)}}));
    fixture.action("base", TEST, callback(9));
    fixture.open(&[])?;
    fixture.action("base", TEST, callback(10));
    fixture.rejects(&[], &[ACTION, r#"["attack"]["events"][1]"#, "camera_shot"]);
    // The blend extends the ten-tick source track to thirteen gameplay ticks.
    let mut blended = track("technique", json!([[0, shot(12, 5)]]));
    blended["track"]["blend_timing"] = true.into();
    blended["track"]["pose_sequence"] =
        json!([{"start":{"at":2}, "pose":{"clip":"slot-34", "blend":4, "rate":0.5}}]);
    fixture.action("base", TEST, blended);
    fixture.open(&[])?;
    publish("opener", 8, 5);
    fixture.rejects(&[], &[ACTION, "Unison", "camera_shot"]);
    for (tick, pitch, reason) in [
        (0, 5, "keys[1].tick"),
        (8, 90, "keys[1].pitch"),
        (9, 5, "tick 10"),
    ] {
        publish("normal", tick, pitch);
        fixture.rejects(
            &[],
            &[ACTION, "execution.track.events[0]", "camera_shot", reason],
        );
    }
    Ok(())
}

#[test]
fn local_pose_sequence_checks_explicit_starts() -> Result<()> {
    let fixture = Fixture::new();
    let martial = |at| {
        json!({
            "motions":{"strike":{"file":"battle/artes/test/strike.glb"}},
            "execution":{"kind":"martial","duration":10,"recovery":3,"events":[],
                "pose_sequence":[{"start":{"at":at},"pose":{"clip":"strike"}}]}
        })
    };
    fixture.publish("base", ACTION, martial(10));
    fixture.open(&[])?;
    fixture.publish("base", ACTION, martial(11));
    fixture.rejects(&[], &["pose_sequence[0]"]);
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
        ("technique", json!({"animation_rate":5.0}), "animation_rate"),
        ("opener", json!({"animation_rate":0.001}), "animation_rate"),
        (
            "technique",
            json!({"voice_choice":{"options":[]}}),
            "voice_choice",
        ),
    ] {
        let events = json!([[0,{"forward":1.0}],[1,event]]);
        fixture.action("base", TEST, track(kind, events));
        fixture.rejects(&[], &[ACTION, "execution.track.events[1]", reason]);
    }
}

#[test]
fn alternate_tracks_cannot_start_another_branch() {
    let fixture = Fixture::new();
    let dive = json!({"duration":12,"recovery":3,"events":[],
        "landing":{"pose":{"clip":"landing"},"settle":3,
            "kind":{"dive":{"sound":7,"airborne":5}}}});
    fixture.action(
        "base",
        TEST,
        json!({"kind":"technique","track":dive,"alternates":{"5":dive}}),
    );
    fixture.rejects(&[], &[ACTION, "execution.alternates[5]", "landing"]);
}

fn scene_cast() -> Value {
    json!({"kind":"cast","release":{"kind":"scene","scene":"battle/scenes/test"}})
}

fn recovery_scene() -> Value {
    json!({
        "duration":100,"effects":"battle/scenes/test/effects.jsonc","stage_color":[64,64,64],
        "camera":{"minimum_distance":10,"minimum_elevation":0},
        "recovery":[{"ticks":[1],"duration":2,"origin":"center","targets":{"kind":"caster"},
            "benefits":[{"kind":"hp","percent":5,"lucky":false}]}]
    })
}

#[test]
fn scene_releases_require_spell_choreography_in_the_final_layer() -> Result<()> {
    let fixture = Fixture::new();
    fixture.action("base", TEST, scene_cast());
    fixture.publish("base", SCENE, recovery_scene());
    fixture.open(&[])?;
    for (field, invalid) in [
        ("benefits", json!([])),
        ("ticks", json!([])),
        ("duration", json!(0)),
    ] {
        let mut scene = recovery_scene();
        scene["recovery"][0][field] = invalid;
        fixture.publish("mod", SCENE, scene);
        fixture.rejects(&["mod"], &["recovery"]);
    }
    for field in ["recovery", "effects", "camera", "stage_color"] {
        let mut scene = recovery_scene();
        scene.as_object_mut().unwrap().remove(field);
        fixture.publish("mod", SCENE, scene);
        fixture.rejects(
            &["mod"],
            &[
                ACTION,
                r#"$["execution"]["release"]["scene"]"#,
                "battle/scenes/test",
                &field.replace('_', " "),
            ],
        );
    }
    Ok(())
}

fn periodic(mut enemy: Value) -> Value {
    enemy["rules"]["periodic_spell"] =
        json!({"from_variant":0,"interval_ticks":30,"choices":[TEST]});
    enemy
}

fn enemy_attack(events: Value) -> Value {
    json!({"duration":10,"recovery_ticks":2,"recovery_pose":{"clip":"idle"},"events":events})
}

fn enemy_event(event: Value) -> Value {
    let attack = enemy_attack(json!([[0,{"sound":8}],[1,event]]));
    json!({"kind":"enemy","track":{"attack":attack}})
}

fn release_spell() -> Value {
    json!({"release_spell":{"technique":TEST,"slot":"primary"}})
}

fn effect() -> Value {
    json!({"kind":"effect","file":"cue.flac"})
}

#[test]
fn spirit_summon_checks_follow_the_linked_scene_in_the_final_layer() -> Result<()> {
    let fixture = Fixture::new();
    let mut enemy = fixture.enemy("test")?;
    let capabilities = |summon| json!({"spell":true,"summon":summon,"offensive":true});
    fixture.arte("base", CHANT, capabilities(true));
    fixture.arte("ordinary", CHANT, capabilities(false));
    fixture.action("base", CHANT, scene_cast());
    fixture.sound("base", "entry", effect());
    let scene = crate::battle_scene::tests::summon_scene();
    let mut pattern = scene.clone();
    pattern["spell_recipe"] = json!({
        "kind":"fixed_pattern","origin":{"kind":"scene_above_target"},
        "heading_offset":0,"startup_member":1,"startup_deferred":true,
        "contacts":[]
    });
    fixture.publish("base", SCENE, pattern);
    fixture.publish("spirit", SCENE, scene.clone());
    fixture.open(&["spirit"])?;
    fixture.open(&["ordinary"])?;
    fixture.rejects(
        &["ordinary", "spirit"],
        &[ARTE, "rules.capabilities.summon"],
    );

    // Summon Heart has the summon flag but uses a fixed pattern. Periodic
    // releases cannot open even that scene.
    fixture.publish("periodic", ENEMY, periodic(enemy.clone()));
    enemy["rules"]["actions"]["rows"][0]["execution"] = json!({"spell":TEST});
    fixture.publish("row", ENEMY, enemy);
    fixture.action("event", TEST, enemy_event(release_spell()));
    fixture.open(&["row"])?;
    fixture.open(&["event"])?;
    fixture.rejects(&["periodic"], &[PERIODIC_CHOICE, "resident support spell"]);
    for (layer, property) in [
        ("row", r#"["execution"]["spell"]"#),
        ("periodic", PERIODIC_CHOICE),
        ("event", r#"["release_spell"]["technique"]"#),
    ] {
        fixture.rejects(&[layer, "spirit"], &[property, "party-only spirit summon"]);
    }

    let mut late = scene.clone();
    late["spell_recipe"]["contacts"][0]["tick"] = u16::MAX.into();
    fixture.publish("late", SCENE, late);
    fixture.rejects(&["late"], &[SCENE, "summon contact exceeds lifetime"]);
    for (field, value) in [
        ("recovery", recovery_scene()["recovery"].clone()),
        ("effect_paths", json!([{"member":1,"positions":[[0,0,0]]}])),
        ("caster_protection", json!({"armor":60})),
        (
            "spell_reservation",
            json!({"party_protection":10,"release_at":20}),
        ),
    ] {
        let mut edited = scene.clone();
        edited[field] = value;
        fixture.publish("mod", SCENE, edited);
        fixture.rejects(&["mod"], &[&format!(r#"$["{field}"]"#), "summon scenes"]);
    }
    Ok(())
}

fn timeline(ticks: &[u16]) -> Value {
    let benefits: Vec<_> = ticks
        .iter()
        .map(|tick| json!([tick,{"kind":"hp","percent":5}]))
        .collect();
    json!({"kind":"cast","release":{"kind":"timeline","cast_ticks":1,"recovery_ticks":2,
        "duration":5,"origin":{"kind":"caster"},"benefits":benefits}})
}

fn sound_only_timeline(sound: &str) -> Value {
    let mut cast = timeline(&[]);
    cast["release"]["sounds"] = json!([[0, sound]]);
    cast
}

fn support(benefit: Value) -> Value {
    json!({"kind":"cast","release":{"kind":"support","spell":{
        "duration":10,"at":0,"effect":{"bank":"techniques","member":1},"benefit":benefit
    }}})
}

#[test]
fn periodic_spells_require_resident_support_in_the_final_layer() -> Result<()> {
    let fixture = Fixture::new();
    let enemy = periodic(fixture.enemy("test")?);
    fixture.publish("base", ENEMY, enemy.clone());
    fixture.arte("base", CHANT, json!({"spell":true,"target":"ally"}));
    fixture.arte("hostile", CHANT, json!({"spell":true,"target":"enemy"}));
    fixture.action("base", CHANT, timeline(&[1]));
    fixture.action("support", CHANT, support(json!({"kind":"hp","percent":5})));
    let charge = json!({"kind":"charge","amount":2,"apex":5,"speed":1});
    fixture.action("charge", CHANT, support(charge));
    fixture.open(&[])?;
    fixture.open(&["support"])?;
    fixture.open(&["hostile", "charge"])?;

    fixture.publish("scene", SCENE, recovery_scene());
    fixture.action("scene", CHANT, scene_cast());
    fixture.action(
        "resident",
        CHANT,
        json!({"kind":"cast","release":{"kind":"resident","spell":{
            "duration":5,"origin":{"kind":"caster"},"contacts":[],"hits":[],
            "startup":{"tick":1,"member":1,"deferred":false}
        }}}),
    );
    fixture.action("sound", CHANT, sound_only_timeline("audio/sounds/entry"));
    fixture.sound("sound", "entry", effect());
    for layers in [
        &["hostile"][..],
        &["hostile", "support"],
        &["scene"],
        &["resident"],
        &["sound"],
    ] {
        fixture.rejects(layers, &[ENEMY, PERIODIC_CHOICE, "resident support spell"]);
    }

    for (field, invalid) in [("interval_ticks", json!(0)), ("choices", json!([]))] {
        let mut edited = enemy.clone();
        edited["rules"]["periodic_spell"][field] = invalid;
        fixture.publish("mod", ENEMY, edited);
        fixture.rejects(
            &["mod"],
            &[ENEMY, &format!(r#"["periodic_spell"]["{field}"]"#)],
        );
    }
    Ok(())
}

#[test]
fn local_spells_validate_release_order_before_battle() -> Result<()> {
    let fixture = Fixture::new();
    fixture.action("base", TEST, timeline(&[0, 0, 4]));
    fixture.open(&[])?;
    for (ticks, reason) in [
        (&[2, 1][..], "execution.release.benefits[1] precedes"),
        (&[5], "execution.release.benefits[0] exceeds"),
        (&[], "at release"),
    ] {
        fixture.action("base", TEST, timeline(ticks));
        fixture.rejects(&[], &[reason]);
    }
    Ok(())
}

#[test]
fn all_release_formats_validate_the_edited_benefit() -> Result<()> {
    let fixture = Fixture::new();
    let mut cast = timeline(&[0, 3]);
    cast["release"]["benefits"][1][1] = json!({"kind":"restore","percent":100});
    fixture.action("base", TEST, cast.clone());
    fixture.open(&[])?;
    cast["release"]["benefits"][1][1]["percent"] = json!(101);
    fixture.action("mod", TEST, cast);
    fixture.rejects(
        &["mod"],
        &[ACTION, r#"["benefits"][1][1]"#, "restore percent"],
    );

    fixture.action("mod", TEST, support(json!({"kind":"stop","duration":0})));
    fixture.rejects(&["mod"], &[ACTION, r#"["spell"]["benefit"]"#, "duration"]);

    let mut scene = recovery_scene();
    scene["recovery"][0]["benefits"][0] = json!({"kind":"stat","condition":"sleep","percent":10});
    fixture.publish("mod", SCENE, scene);
    fixture.action("mod", TEST, scene_cast());
    fixture.rejects(
        &["mod"],
        &[SCENE, r#"["recovery"][0]["benefits"][0]"#, "stat condition"],
    );
    Ok(())
}

#[test]
fn enchantment_checks_the_element_on_each_linked_arte() -> Result<()> {
    let fixture = Fixture::new();
    fixture.action(
        "base",
        CHANT,
        support(json!({"kind":"enchant","duration":{"ticks":60,"prolonged":90}})),
    );
    fixture.publish(
        "base",
        ARTE,
        json!({"action":CHANT,"rules":{"element":"fire","capabilities":{"spell":true}}}),
    );
    fixture.open(&[])?;
    fixture.arte("mod", CHANT, json!({"spell":true}));
    fixture.rejects(&["mod"], &[ARTE, r#"$["rules"]["element"]"#, CHANT]);
    Ok(())
}

#[test]
fn skill_effects_need_a_bank_only_on_reachable_tracks() -> Result<()> {
    let fixture = Fixture::new();
    let mut action = track("technique", json!([]));
    action["track"]["skill_effects"] = json!(true);
    fixture.action("base", TEST, action.clone());
    fixture.arte("base", TEST, json!({}));
    let missing = [ARTE, r#"$["skill"]"#, "effects bank"];
    fixture.rejects(&[], &missing);

    fixture.publish(
        "base",
        ARTE,
        json!({"action":TEST,"skill":"battle/scenes/test","rules":{}}),
    );
    fixture.publish(
        "base",
        SCENE,
        json!({"duration":10,"cutin":{"images":[{"image":"portrait.ktx2","size":[4,4]}]}}),
    );
    fixture.rejects(&[], &missing);
    fixture.publish("bank", SCENE, recovery_scene());
    fixture.open(&["bank"])?;

    action["alternates"] = json!({"2":action["track"]});
    action["track"]["skill_effects"] = json!(false);
    action["track"]["presentation"] = json!([[0,{"cutin":{"duration":4}}]]);
    fixture.action("base", TEST, action.clone());
    fixture.open(&[])?;
    action["track"]["lucky_alternate"] = json!({"minimum_uses":0,"luck_divisor":8,"alternate":2});
    fixture.action("mod", TEST, action);
    fixture.rejects(&["mod"], &missing);
    Ok(())
}

#[test]
fn ordinary_artes_must_agree_with_their_final_action_kind() -> Result<()> {
    let fixture = Fixture::new();
    let technique = track("technique", json!([]));
    let cast = timeline(&[1]);
    fixture.action("base", TEST, technique.clone());
    fixture.action("base", CHANT, cast.clone());
    for (spell, original, other, replacement) in
        [(true, CHANT, TEST, technique), (false, TEST, CHANT, cast)]
    {
        fixture.arte("base", original, json!({"spell":spell}));
        fixture.open(&[])?;
        fixture.arte("redirect", other, json!({"spell":spell}));
        fixture.action("replace", original, replacement);
        for layer in ["redirect", "replace"] {
            fixture.rejects(
                &[layer],
                &[ARTE, r#"$["action"]"#, "rules.capabilities.spell"],
            );
        }
    }
    Ok(())
}

#[test]
fn consumers_check_the_final_action_kind() -> Result<()> {
    let fixture = Fixture::new();
    fixture.arte("base", TEST, json!({"spell":true}));
    fixture.action("base", TEST, json!({"kind":"unavailable"}));
    fixture.open(&[])?;
    fixture.action("mod", TEST, track("normal", json!([])));
    fixture.rejects(&["mod"], &[ARTE, r#"$["action"]"#]);

    let mut enemy = fixture.enemy("test")?;
    fixture.action("mod", TEST, timeline(&[1]));
    fixture.open(&["mod"])?;
    fixture.action("mod", TEST, support(json!({"kind":"hp","percent":5})));
    fixture.rejects(
        &["mod"],
        &[ENEMY, r#"["rows"][0]["execution"]"#, "direct enemy action"],
    );
    for row in enemy["rules"]["actions"]["rows"].as_array_mut().unwrap() {
        row["execution"] = json!({"spell":TEST});
    }
    fixture.publish("base", ENEMY, enemy);
    fixture.open(&["mod"])?;
    // A valid martial arte still cannot serve as an enemy spell.
    fixture.arte("base", TEST, json!({}));
    fixture.rejects(&[], &[ENEMY, r#"["execution"]["spell"]"#, "cast action"]);
    Ok(())
}

#[test]
fn enemy_releases_check_the_arte_even_without_a_casting_row() -> Result<()> {
    let fixture = Fixture::new();
    let enemy = fixture.enemy("test")?;
    fixture.arte("base", TEST, json!({}));
    fixture.publish("periodic", ENEMY, periodic(enemy));
    fixture.rejects(&["periodic"], &[PERIODIC_CHOICE, "cast action"]);

    for (event, expected) in [
        (release_spell(), "cast action"),
        (
            json!({"authored_callback":{"skill":TEST,"event":{"effect":2}}}),
            "authored_callback",
        ),
        (
            json!({"skill_presentation":{"skill":TEST,"event":"equip_skill_weapon"}}),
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
        fixture.action("base", "battle/artes/trigger", enemy_event(event));
        fixture.rejects(&[], &[r#"["attack"]["events"][1]"#, expected]);
    }
    Ok(())
}

#[test]
fn projectiles_only_require_the_skill_artwork_they_use() -> Result<()> {
    let fixture = Fixture::new();
    let shot = json!({
        "velocity":[0,0,1],"motion":{},
        "contact":{"shape":{"kind":"sphere"},"recoil_direction":"travel","radius":2,"height":2},
        "birth_effect":{"bank":1,"member":5},"ground_effect":{"bank":0,"member":1},
        "trail_effect":{"bank":2,"member":0},"trail_interval":2
    });
    let projectile = |definition: &Value| {
        let attack = enemy_attack(json!([
            [0,{"skill_presentation":{"event":{"notice":{"text":"Incoming","duration":5}}}}],
            [0,{"skill_presentation":{"event":{"stage_tint":{"color":[60,50,40],"duration":4}}}}],
            [0,{"skill_presentation":{"event":{"camera":{"bounds":{"minimum_distance":10,"minimum_elevation":1},"duration":5}}}}],
            [0,{"skill_presentation":{"event":{"weapon_visibility":{"slot":0,"visible":false}}}}],
            [1,{"authored_callback":{"event":{"emit_projectile":{
                "definition":definition,"hit":{"kind":"magic","power":"normal"}
            }}}}]
        ]));
        json!({"kind":"enemy","track":{"attack":attack}})
    };
    let technique = |definition: &Value| {
        track(
            "technique",
            json!([[0,{"emit_projectile":{
                "definition":definition,"hit":{"kind":"magic","power":"normal"}
            }}]]),
        )
    };
    fixture.action("base", TEST, projectile(&shot));
    fixture.action("base", CHANT, technique(&shot));
    fixture.arte("base", CHANT, json!({}));
    fixture.open(&[])?;
    for field in ["birth_effect", "trail_effect", "ground_effect"] {
        let mut edited = shot.clone();
        edited[field] = json!({"bank":2,"member":1});
        fixture.action(field, TEST, projectile(&edited));
        fixture.rejects(&[field], &[r#"["attack"]["events"][4]"#, "explicit skill"]);
        fixture.action("party", CHANT, technique(&edited));
        fixture.rejects(&["party"], &[ARTE, "requires a skill effects bank"]);
    }
    Ok(())
}

#[test]
fn enemy_skill_overrides_are_local_to_their_event() -> Result<()> {
    let attack = enemy_attack(json!([
        [0,{"authored_callback":{"skill":"battle/artes/other","event":{"forward":1.0}}}],
        [0,{"skill_presentation":{"skill":"battle/artes/other","event":{"cutin":{"duration":2}}}}],
        [1,{"skill_presentation":{"event":{"skill_effect":{"member":2}}}}],
        [2,{"skill_presentation":{"event":{"notice":{"text":"Incoming","duration":5}}}}]
    ]));
    let track: super::EnemyExecution = serde_json::from_value(json!({"physical":{
        "callbacks":{"arte":"battle/artes/main","skill_effects":true,"effect":1},
        "attack":attack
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
fn technique_audio_is_captured_and_cues_require_effects_on_alternates_and_steal() -> Result<()> {
    let fixture = Fixture::new();
    let cues = [
        ("start", r#"["track"]["events"]"#),
        ("lucky", r#"["alternates"]["2"]["events"]"#),
        ("loot", r#"["track"]["steal"]["success_events"]"#),
    ];
    let voices = ["call", "take", "short", "chance", "success", "failure"];
    let voice =
        json!({"kind":"voice","source":{"silence":{"frames":16,"sample_rate":22050,"channels":1}}});
    for (name, _) in cues {
        fixture.sound("base", name, effect());
    }
    for name in voices.into_iter().chain(["unused"]) {
        fixture.sound("base", name, voice.clone());
    }
    fixture.action(
        "base",
        TEST,
        json!({
            "kind":"technique",
            "track":{"duration":10,"recovery":2,"events":[
                [0,{"sound":{"cue":"audio/sounds/start","priority":1}}],
                [1,{"voice":"audio/sounds/call"}],[1,{"voice":null}],
                [1,{"voice_choice":{"options":["audio/sounds/take","audio/sounds/start"],
                    "short_if_delayed":"audio/sounds/short"}}]
            ],"steal":{"attempt_at":2,"luck_divisor":4,"success_duration":10,
                "success_voice":"audio/sounds/success","failure_voice":"audio/sounds/failure",
                "success_events":[[3,{"sound":{"cue":"audio/sounds/loot","priority":1}}]]}},
            "alternates":{"2":{"duration":10,"recovery":2,"events":[
                [0,{"sound":{"cue":"audio/sounds/lucky","priority":1}}],
                [1,{"weighted_voice":{"sounds":[null,"audio/sounds/chance"],"first_chance":25}}]
            ]}}
        }),
    );
    let mut snapshot = fixture.open(&[])?.snapshot();
    let key = super::Key::new(TEST)?;
    let captured = super::capture(&mut snapshot, &key, &|| false)?;
    assert_eq!(captured.sounds.len(), cues.len() + voices.len());
    for name in cues.into_iter().map(|(name, _)| name).chain(voices) {
        let sound = crate::sound::Key::new(format!("audio/sounds/{name}"))?;
        assert!(captured.sounds.contains(&sound), "{sound}");
        assert!(snapshot.contains_key(&sound.entry_path()), "{sound}");
    }

    for (name, path) in cues {
        fixture.sound(name, name, voice.clone());
        let cue = format!(r#"$["execution"]{path}[0][1]["sound"]["cue"]"#);
        fixture.rejects(&[name], &[ACTION, &cue, "Effect"]);
    }
    fixture.action("timeline", TEST, sound_only_timeline("audio/sounds/call"));
    let cue = r#"$["execution"]["release"]["sounds"][0][1]"#;
    fixture.rejects(&["timeline"], &[ACTION, cue, "Effect"]);

    let call = "audio/sounds/call";
    let contact = json!({"contact":{"duration":1,"groups":[0],"shape":{"kind":"box"},
        "radius":3,"height":3,"hit":{"kind":"slash","power":"normal","sound":call}}});
    fixture.action(
        "martial",
        TEST,
        json!({"kind":"martial","duration":5,"recovery":2,
        "events":[[0,{"voice":call}],[1,contact]]}),
    );
    let hit = r#"$["execution"]["events"][1][1]["contact"]["hit"]["sound"]"#;
    fixture.rejects(&["martial"], &[ACTION, hit, "Effect"]);
    Ok(())
}
