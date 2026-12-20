use super::*;
use crate::{
    action::Definition,
    check::{cases, changed},
    library::tests::expect_failure,
    resources::Resource,
};
use serde_json::{Value, json};

const THIEF: &str = "battle/profiles/thief";

fn technique() -> Value {
    let hit = json!({"kind":"slash","power":"normal","hitstun":30,"cooldown":60,"stun_chance":0,"stagger":2});
    let contact = json!({"contact":{"duration":10,"groups":[0],"shape":{"kind":"box"},
        "radius":30.0,"height":40.0,"hit":{"kind":"slash","power":{"fixed":0}}}});
    let shot = json!({"projectile":{"member":2,"hit":hit,"feedback":{"effect":3,"sound":0,"on_guard":false}}});
    let pose = json!({"clip":"idle","blend":0,"rate":0.0});
    let track = json!({
        "skill_effects":true,"presentation":[],
        "duration":50,"recovery":10,"events":[[0,contact],[0,shot],[3,{"projectile":{"member":3,"hit":hit}}]],
        "pose_sequence":[{"start":{"at":0},"pose":pose}],
        "finish_pose":pose,
        "lucky_alternate":{"minimum_uses":17,"luck_divisor":8,"alternate":2},
        "shockwaves":[{"at":5,"hit":hit,"offset":[0.0,20.0,40.0],"lifetime":2,"size":90.0}],
        "contact_burst":{"at":5,"hit":hit,"projectile":{"cylinder":{"lifetime":2,"radius":100.0,"height":50.0}},"effect":108}
    });
    let thief = json!({
        "duration":50,"recovery":10,"events":[[2,contact],[4,shot]],
        "steal":{"attempt_at":10,"luck_divisor":5,"success_duration":60,"success_events":[[13,contact]],
            "bonus":{"at":15,"member":7,"effect":14,"hit":hit,
                "odds":{"minimum_uses":8,"base_percent":24,"luck_divisor":2,"max_count":4},
                "offset":[0.0,0.0,0.0],"forward_speed":1.0,"velocity_jitter":[0.0,0.0,0.0]}}
    });
    json!({"kind":"technique","track":track,"variants":{(THIEF):thief},
        "alternates":{"2":{"duration":55,"recovery":15,"events":[[6,shot]]}}})
}

fn action(execution: Value) -> Result<Definition> {
    Ok(serde_json::from_value(json!({"execution":execution}))?)
}

#[track_caller]
fn rejects(execution: Value, expected: &str) -> Result<()> {
    expect_failure(action(execution)?.validate(), &[expected]);
    Ok(())
}

#[track_caller]
fn assert_round_trip(source: Value) -> Result<()> {
    let original = action(source.clone())?;
    let decoded: Definition = crate::library::decode(&serde_json::to_vec(&original)?)?;
    decoded.validate()?;
    let saved = serde_json::to_value(decoded.execution)?;
    for branch in ["track", "variants", "alternates"] {
        assert_eq!(saved[branch], source[branch], "{branch}");
    }
    Ok(())
}

crate::scenarios! {
    setup { let source = technique(); }

    native_contacts_keep_main_lucky_and_theft_tracks_and_explicit_overrides {
        // Contacts have explicit zero power. Projectiles retain normal power.
        assert_round_trip(source)?;
    }

    secondary_track_changes_remain_local_without_equal_recipe_aliases {
        let mut edited = source;
        // Main and successful theft contacts must both stay at radius 30.
        edited["variants"][THIEF]["events"][0][1]["contact"]["radius"] = json!(31.0);
        edited["alternates"]["2"]["events"][0][1] =
            json!({"projectile":{"member":"battle/projectiles/rebound"}});
        assert_round_trip(edited)?;
    }

    technique_branches_are_exclusive_and_require_their_events_and_alternates {
        let rebound = json!("battle/projectiles/rebound");
        let empty = json!({"voice_choice":{"options":[]}});
        let lucky = source["track"]["lucky_alternate"].clone();
        let steal = source["variants"][THIEF]["steal"].clone();
        let validate = |(path, value)| {
            action(changed(&source, path, value))
                .expect("decode edited action")
                .validate()
        };
        cases! { validate;
            ("/alternates",json!({})) => ["missing lucky alternate 2"];
            ("/alternates/2/lucky_alternate",lucky) => ["alternate tracks cannot use lucky_alternate"];
            ("/track/steal",steal) => ["mutually exclusive"];
            ("/variants/battle~1profiles~1thief/steal/success_events/0/1",empty) =>
                ["execution.variants[battle/profiles/thief].steal.success_events[0]"];
            ("/track/events/1/1/projectile/member",rebound) =>
                ["set hit and feedback on the named projectile"];
        }
        for (path, expected) in [
            ("/track/events/1/1", "execution.track.events[1]"),
            (
                "/alternates/2/events/0/1",
                "execution.alternates[2].events[0]",
            ),
        ] {
            let missing = changed(&source, path, json!({"projectile":{"member":3}}));
            rejects(
                missing,
                &format!("{expected}: resident projectile requires a hit"),
            )?;
        }
    }
}

fn hammer_volley() -> Value {
    json!({"member":7,"times":[5,20],
        "pattern":{"kind":"volley","offset":[0,1,2],"forward":1,"jitter":1},
        "fallback":{"birth_effect":15,"hit":{"kind":"slash","power":"normal"}},
        "impact_effect":0,"impact_sound":9})
}

#[test]
fn hammer_launches_work_on_each_technique_branch() -> Result<()> {
    // The main track already has a contact burst and a lucky alternate.
    let mut execution = technique();
    for path in [
        "/track",
        "/variants/battle~1profiles~1thief",
        "/alternates/2",
    ] {
        execution.pointer_mut(path).unwrap()["hammer"] = hammer_volley();
    }
    action(execution.clone())?.validate()?;
    let thief = &mut execution["variants"][THIEF];
    thief["steal"] = Value::Null;
    thief["landing"] = json!({"kind":"after_strikes","pose":{"clip":"idle"},"settle":3});
    action(execution.clone())?.validate()?;
    execution["alternates"]["2"]["hammer"]["times"] = json!([]);
    rejects(execution, "execution.alternates[2].hammer")
}

#[test]
fn launch_fields_follow_the_selected_projectile_pattern() -> Result<()> {
    let projectile = json!({"member":1,"hit":{"kind":"slash","power":"normal"}});
    let mut original = technique();
    original["track"]["hammer"] = hammer_volley();
    original["track"]["shots"] =
        json!([{"projectile":projectile,"fire":"volley","launches":[{"at":3}]}]);
    original["variants"][THIEF]["shots"] = json!([{"projectile":projectile,
        "fire":{"sweep":{"forward":2,"ground":true}},"launches":[{"at":2}]}]);
    original["alternates"]["2"]["shots"] = json!([
        {"projectile":projectile,"fire":{"opening":{"lifetime":3}},"launches":[{"at":2}]},
        {"projectile":projectile,"fire":{"scatter":{"position_range":5,"position_step":1}},
            "launches":[{"at":4,"offset":[0,3,4],"heading":0.2}]}]);
    action(original.clone())?.validate()?;
    for (field, value) in [("heading", json!(1)), ("offset", json!([0, 2, 0]))] {
        for (path, branch) in [
            (
                "/variants/battle~1profiles~1thief",
                "variants[battle/profiles/thief]",
            ),
            ("/alternates/2", "alternates[2]"),
        ] {
            let edited = changed(
                &original,
                &format!("{path}/shots/0/launches/0/{field}"),
                value.clone(),
            );
            rejects(edited, &format!("execution.{branch}.shots[0].launches[0]"))?;
        }
        let mut edited = original.clone();
        edited["track"]["contact_burst"][field] = value;
        assert!(action(edited).is_err());
    }
    for field in ["launches", "callback_hits"] {
        let mut edited = original.clone();
        edited["track"][field] = json!([]);
        assert!(action(edited).is_err());
    }
    Ok(())
}

#[test]
fn only_timed_volley_bursts_can_be_selected_per_launch() -> Result<()> {
    let shot = json!({"member":1,"hit":{"kind":"slash","power":"normal"}});
    let mut execution = technique();
    execution["track"]["shots"] = json!([
        {"projectile":shot, "fire":{"rebound":{"projectile":shot,"effect":2}},
            "launches":[{"at":1,"offset":[0,1,2],"heading":-0.1}]},
        {"projectile":shot,"fire":{"burst":{"effect":3}},
            "launches":[{"at":2,"offset":[0,2,4],"heading":0.1}]}]);
    action(execution.clone())?.validate()?;
    for launches in [json!([]), json!([{"at":3},{"at":2}])] {
        let invalid = changed(&execution, "/track/shots/1/launches", launches);
        rejects(invalid, "track.shots[1].launches")?;
    }
    for slot in [0, 1] {
        let mut invalid = execution.clone();
        invalid["track"]["shots"][slot]["launches"][0]["secondary"] = json!(true);
        assert!(action(invalid).is_err());
    }
    Ok(())
}

#[test]
fn fixed_callbacks_require_exactly_the_launches_they_consume() -> Result<()> {
    let mut execution = technique();
    execution["track"]["seal"] = json!({
        "kind":"stat","at":1,"condition":"attack_up","percent":10,
        "duration":{"ticks":60,"prolonged":90},"effect":1,
        "pinion":[2,{"member":1,"hit":{"kind":"slash","power":"normal"}}]
    });
    let mut hammer = hammer_volley();
    hammer["pattern"] = json!({
        "kind":"ring","count":3,"jitter_range":1,"offset":[0,0,0],"step":1,
        "radians":1,"speed":1,"speed_jitter":1,"lift":1,"lift_jitter":1,
        "opening_member":1,"opening_hit":{"kind":"slash","power":"normal"}
    });
    execution["track"]["hammer"] = hammer;
    action(execution.clone())?.validate()?;
    for times in [json!([]), json!([1]), json!([1, 2, 3]), json!([2, 1])] {
        rejects(
            changed(&execution, "/track/hammer/times", times),
            "track.hammer",
        )?;
    }
    rejects(
        changed(&execution, "/track/seal/pinion/0", json!(0)),
        "track.seal",
    )?;
    execution["track"]["seal"]["pinion"][0] = json!(1);
    execution["track"]["hammer"]["times"] = json!([3, 3]);
    action(execution.clone())?.validate()?;
    for field in ["seal", "contact_burst"] {
        let mut invalid = execution.clone();
        invalid["track"][field]
            .as_object_mut()
            .unwrap()
            .remove("at");
        assert!(action(invalid).is_err());
    }
    Ok(())
}

#[test]
fn enemy_seals_accept_only_launch_times() -> Result<()> {
    let mut execution = json!({"kind":"enemy","track":{"attack":{
        "physical":{"arte":"battle/artes/main",
            "seal":{"kind":"drain","vital":"hp","percent":10,"ex_bonus":1,"at":10},
            "shockwaves":[{"at":10,"hit":{"kind":"slash","power":"normal"},
                "offset":[0,20,40],"lifetime":2,"size":90.0}]},
        "duration":10,"recovery_ticks":2,"recovery_pose":{"clip":"idle"},
        "events":[[10,{"sound":8}]]
    }}});
    action(execution.clone())?.validate()?;
    for path in [
        "/events/0/0",
        "/physical/seal/at",
        "/physical/shockwaves/0/at",
    ] {
        let mut late = execution.clone();
        *late["track"]["attack"].pointer_mut(path).unwrap() = json!(11);
        rejects(late, "exceeds final tick 10")?;
    }
    execution["track"]["attack"]["physical"]["seal"]["secondary"] = json!(true);
    assert!(action(execution).is_err());
    Ok(())
}
