use crate::library::tests::Fixture;
use anyhow::Result;
use serde_json::json;

const ACTION: &str = "battle/artes/test/action.jsonc";
const ARTE: &str = "battle/artes/test/arte.jsonc";
const ENEMY: &str = "battle/enemies/test/enemy.jsonc";

#[test]
fn rejected_events_identify_the_action_and_index_at_load() {
    let fixture = Fixture::new();
    let projectile = json!({"projectile":{"member":1}});
    let throw = json!({"throw":{"slot":0,"flight":{"outbound_ticks":4,"speed":1.0,
        "return_speed":1.0,"direction_y":0.0},"radius":3.0,"hit":{"kind":"slash","power":"normal"}}});
    for (kind, event, reason) in [
        ("normal", projectile.clone(), "projectile"),
        ("opener", projectile, "projectile"),
        ("opener", throw.clone(), "throw"),
        ("technique", throw, "throw"),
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

#[test]
fn scene_releases_require_spell_choreography_in_the_final_layer() -> Result<()> {
    let fixture = Fixture::new();
    fixture.publish(
        "base",
        ACTION,
        json!({"execution":{"kind":"cast","release":{"kind":"scene","scene":"battle/scenes/test"}}}),
    );
    let path = "battle/scenes/test/scene.jsonc";
    let scene = json!({
        "duration":100,"effects":"battle/scenes/test/effects.jsonc","stage_color":[64,64,64],
        "camera":{"minimum_distance":10,"minimum_elevation":0},
        "recovery":{"ticks":[1],"duration":2,"origin":"center","targets":{"kind":"caster"},
            "benefit":{"kind":"hp","percent":5,"lucky":false}}
    });
    fixture.publish("base", path, scene.clone());
    fixture.open(&[])?;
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

#[test]
fn ordinary_artes_must_agree_with_their_final_action_kind() {
    let fixture = Fixture::new();
    for (spell, execution) in [
        (
            true,
            json!({"kind":"technique", "track":{"duration":20,"recovery":1,"events":[]}}),
        ),
        (
            false,
            json!({"kind":"spell","cast_ticks":1,"recovery_ticks":2,"duration":5,"origin":{"kind":"caster"}}),
        ),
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
    let spell = json!({"execution":{"kind":"spell","cast_ticks":1,"recovery_ticks":2,
        "duration":5,"origin":{"kind":"caster"}}});
    fixture.publish("mod", ACTION, spell);
    fixture.open(&["mod"])?;
    let cast = json!({"execution":{"kind":"cast","release":{"kind":"support","spell":{
        "duration":10,"at":2,"effect":1,"benefit":{"kind":"hp","percent":5}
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
