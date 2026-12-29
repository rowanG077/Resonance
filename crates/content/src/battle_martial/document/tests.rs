use super::*;
use crate::{action::Definition, resources::Resource};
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
        "callback_hits":{"1":hit},"pose_sequence":[{"start":{"at":0},"pose":pose}],
        "finish_pose":pose,
        "lucky_alternate":{"minimum_uses":17,"luck_divisor":8,"alternate":2},
        "launches":[{"at":5}],
        "shockwaves":[{"at":5,"hit":hit,"offset":[0.0,20.0,40.0],"lifetime":2,"size":90.0}],
        "contact_burst":{"hit":hit,"projectile":{"cylinder":{"lifetime":2,"radius":100.0,"height":50.0}},"effect":108}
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
    let error = format!("{:#}", action(execution)?.validate().unwrap_err());
    assert!(error.contains(expected), "missing {expected:?} in {error}");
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

#[test]
fn native_contacts_keep_main_lucky_and_theft_tracks_and_explicit_overrides() -> Result<()> {
    // Contacts have explicit zero power. Projectiles retain normal power.
    assert_round_trip(technique())
}

#[test]
fn secondary_track_changes_remain_local_without_equal_recipe_aliases() -> Result<()> {
    let mut edited = technique();
    // Main and successful theft contacts must both stay at radius 30.
    edited["variants"][THIEF]["events"][0][1]["contact"]["radius"] = json!(31.0);
    edited["alternates"]["2"]["events"][0][1] =
        json!({"projectile":{"member":"battle/projectiles/rebound"}});
    assert_round_trip(edited)
}

#[test]
fn technique_branches_are_exclusive_and_require_their_events_and_alternates() -> Result<()> {
    let mut missing = technique();
    missing["alternates"] = json!({});
    rejects(missing, "missing lucky alternate 2")?;

    let mut nested = technique();
    nested["alternates"]["2"]["lucky_alternate"] = nested["track"]["lucky_alternate"].clone();
    rejects(nested, "alternate tracks cannot use lucky_alternate")?;

    let mut conflict = technique();
    conflict["track"]["steal"] = conflict["variants"][THIEF]["steal"].clone();
    rejects(conflict, "mutually exclusive")?;

    let mut burst = technique();
    burst["track"]["launches"][0]["offset"] = json!([0, 2, 0]);
    rejects(burst, "execution.track.launches[0].offset")?;

    let mut theft = technique();
    theft["variants"][THIEF]["steal"]["success_events"][0][1] =
        json!({"voice_choice":{"options":[]}});
    rejects(
        theft,
        "execution.variants[battle/profiles/thief].steal.success_events[0]",
    )?;

    let mut conflicting = technique();
    conflicting["track"]["events"][1][1]["projectile"]["member"] =
        json!("battle/projectiles/rebound");
    rejects(conflicting, "set hit and feedback on the named projectile")?;

    for (path, expected) in [
        ("/track/events/1/1", "execution.track.events[1]"),
        (
            "/alternates/2/events/0/1",
            "execution.alternates[2].events[0]",
        ),
    ] {
        let mut missing_hit = technique();
        *missing_hit.pointer_mut(path).unwrap() = json!({"projectile":{"member":3}});
        rejects(
            missing_hit,
            &format!("{expected}: resident projectile requires a hit"),
        )?;
    }
    Ok(())
}

fn hammer_volley() -> Value {
    json!({"member":7,
        "pattern":{"kind":"volley","offset":[0,1,2],"forward":1,"jitter":1},
        "fallback":{"birth_effect":15,"hit":{"kind":"slash","power":"normal"}},
        "impact_effect":0,"impact_sound":9})
}

#[test]
fn hammer_launches_work_on_each_technique_branch() -> Result<()> {
    // The main track already has a contact burst and a lucky alternate.
    let mut execution = technique();
    let add_hammer = |track: &mut Value| {
        track["hammer"] = hammer_volley();
        track["launches"] = json!([{"at":5},{"at":20}]);
    };
    add_hammer(&mut execution["track"]);
    add_hammer(&mut execution["variants"][THIEF]);
    add_hammer(&mut execution["alternates"]["2"]);
    action(execution.clone())?.validate()?;
    let thief = &mut execution["variants"][THIEF];
    thief["steal"] = Value::Null;
    thief["landing"] = json!({"kind":"after_strikes","pose":{"clip":"idle"},"settle":3});
    action(execution.clone())?.validate()?;
    execution["alternates"]["2"]["launches"] = json!([]);
    rejects(execution, "execution.alternates[2].launches")
}

#[test]
fn launch_fields_follow_the_selected_projectile_pattern() -> Result<()> {
    let hit = json!({"kind":"slash","power":"normal"});
    let original = json!({
        "kind":"technique",
        "track":{"duration":12,"recovery":3,"events":[],"launches":[{"at":1},{"at":3}],
            "hammer":hammer_volley()},
        "variants":{(THIEF):{"duration":12,"recovery":3,"events":[],
            "callback_hits":{"0":hit},
            "shots":{"kind":"sweep","member":1,"forward":2,"ground":true},
            "launches":[{"at":2}]}},
        "alternates":{"2":{"duration":12,"recovery":3,"events":[],
            "callback_hits":{"0":hit,"1":hit},
            "shots":{"kind":"rain","opening":1,"opening_lifetime":3,"member":2,
                "position_range":5,"position_step":1},
            "launches":[{"at":2},{"at":4,"secondary":true,"offset":[0,3,4],"heading":0.2}]}}
    });
    action(original.clone())?.validate()?;
    let mut mixed = original.clone();
    mixed["track"]["shots"] = json!({"kind":"volley","member":1});
    rejects(mixed, "hammer cannot share launches")?;
    for (field, value) in [
        ("heading", json!(1)),
        ("offset", json!([0, 2, 0])),
        ("secondary", json!(true)),
    ] {
        let mut hammer = original.clone();
        hammer["track"]["launches"][1][field] = value.clone();
        rejects(hammer, &format!("execution.track.launches[1].{field}"))?;

        let mut sweep = original.clone();
        sweep["variants"][THIEF]["launches"][0][field] = value.clone();
        rejects(
            sweep,
            &format!("execution.variants[{THIEF}].launches[0].{field}"),
        )?;

        if field != "secondary" {
            let mut rain = original.clone();
            rain["alternates"]["2"]["launches"][0][field] = value;
            rejects(
                rain,
                &format!("execution.alternates[2].launches[0].{field}"),
            )?;
        }
    }
    Ok(())
}

#[test]
fn only_timed_volley_bursts_can_be_selected_per_launch() -> Result<()> {
    let launches: Vec<Launch> = serde_json::from_value(json!([
        {"at":1,"offset":[0,1,2],"heading":-0.1},
        {"at":2,"offset":[0,2,4],"heading":0.1,"secondary":true}
    ]))?;
    let validate =
        |launches: &[Launch], shots| validate_launches("track", launches, shots, None, None, false);
    assert!(validate(&launches, None).is_err());
    let volley = |burst| Some(Shots::Volley { member: 1, burst });
    let burst = ShotBurst {
        member: 2,
        effect: 3,
        rebound: false,
    };
    validate(&launches, volley(Some(burst)))?;
    for shots in [
        volley(None),
        volley(Some(ShotBurst {
            rebound: true,
            ..burst
        })),
    ] {
        validate(&launches[..1], shots)?;
        let error = validate(&launches, shots).unwrap_err().to_string();
        assert!(error.contains("track.launches[1].secondary"), "{error}");
    }
    Ok(())
}

#[test]
fn fixed_callbacks_require_exactly_the_launches_they_consume() -> Result<()> {
    let releases: Vec<Launch> = serde_json::from_value(json!([{"at":1},{"at":2},{"at":3}]))?;
    let pinion = serde_json::from_value(json!({
        "kind":"stat","condition":"attack_up","percent":10,"duration":{"ticks":60,"prolonged":90},"effect":1,
        "pinion":{"member":1,"hit":0}
    }))?;
    let ring = serde_json::from_value(json!({
        "kind":"ring","count":3,"jitter_range":1,"offset":[0,0,0],"step":1,
        "radians":1,"speed":1,"speed_jitter":1,"lift":1,"lift_jitter":1,
        "opening_member":1,"opening_hit":{"kind":"slash","power":"normal"}
    }))?;
    for (hammer, seal, burst, expected) in [
        (Some(&ring), None, false, 2),
        (Some(&ring), Some(pinion), true, 2),
        (None, Some(pinion), false, 2),
        (None, None, true, 1),
    ] {
        let check = |pair: &[Launch]| validate_launches("track", pair, None, hammer, seal, burst);
        for count in 0..=releases.len() {
            let result = check(&releases[..count]);
            assert_eq!(
                result.is_ok(),
                count == expected,
                "count {count}: {result:?}"
            );
        }
        if expected == 2 {
            let mut pair = releases[..2].to_vec();
            pair.reverse();
            let error = check(&pair).unwrap_err().to_string();
            assert!(error.contains("launches[1]"), "{error}");
            pair[0].at = pair[1].at;
            check(&pair)?;
        }
    }
    Ok(())
}

#[test]
fn enemy_seals_accept_only_launch_times() -> Result<()> {
    let mut execution = json!({"kind":"enemy","track":{"physical":{
        "callbacks":{"arte":"battle/artes/main","launches":[{"at":10}],
            "seal":{"kind":"drain","vital":"hp","percent":10,"ex_bonus":1},
            "shockwaves":[{"at":10,"hit":{"kind":"slash","power":"normal"},
                "offset":[0,20,40],"lifetime":2,"size":90.0}]},
        "attack":{"duration":10,"recovery_ticks":2,"recovery_pose":{"clip":"idle"},
            "events":[[10,{"sound":8}]]}
    }}});
    action(execution.clone())?.validate()?;
    for path in [
        "/attack/events/0/0",
        "/callbacks/launches/0/at",
        "/callbacks/shockwaves/0/at",
    ] {
        let mut late = execution.clone();
        *late["track"]["physical"].pointer_mut(path).unwrap() = json!(11);
        rejects(late, "exceeds final tick 10")?;
    }
    execution["track"]["physical"]["callbacks"]["launches"][0]["secondary"] = json!(true);
    rejects(execution, "physical.callbacks.launches[0].secondary")
}
