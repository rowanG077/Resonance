use super::*;
use crate::{action::Execution, resources::Resource};
use serde_json::{Value, json};

type Variants = BTreeMap<u8, Attack>;

fn variants(contact_power: Value, projectile_override: bool) -> Result<Variants> {
    let hit = json!({"kind":"slash","power":"normal","element":"inherited","guard_pressure":1,
        "hitstun":30,"cooldown":60,"stun_chance":0,"stagger":2,"recoil":1});
    let mut contact_hit = hit.clone();
    contact_hit["power"] = contact_power;
    let contact = json!({"contact":{"duration":10,"groups":[0],"shape":{"kind":"box"},"radius":30.0,"height":40.0,"hit":contact_hit}});
    let mut shot =
        json!({"projectile":{"member":2,"feedback":{"effect":3,"sound":0,"on_guard":false}}});
    if projectile_override {
        shot["projectile"]["hit"] = hit.clone();
    }
    let pose = json!({"clip":"idle","blend":0,"rate":0.0});
    let attack = json!({

        "skill_effects":true, "presentation":[],
        "duration":50,"recovery":10,"events":[[0,contact],[0,shot],[3,{"projectile":{"member":3,"hit":hit}}]],
        "callback_hits":{"1":hit},"pose_sequence":[{"start":{"at":0},"pose":pose}],
        "finish_pose":pose,
        "lucky_alternate":{"minimum_uses":17,"luck_divisor":8,"alternate":2},
        "launches":[{"at":5}],
        "shockwaves":[{"at":5,"hit":hit,"offset":[0,20,40],"lifetime":2,"size":90.0}],
        "contact_burst":{"hit":hit,"projectile":{"cylinder":{"lifetime":2,"radius":100.0,"height":50.0}},"effect":108}
    });
    Ok(serde_json::from_value(json!({
        "0":attack,
        "1":{"duration":50,"recovery":10,"events":[[2,contact],[4,shot]],
            "steal":{"attempt_at":10,"luck_divisor":5,"success_duration":60,"success_events":[[13,contact]],
                "bonus":{"at":15,"member":7,"effect":14,"hit":hit,
                    "odds":{"minimum_uses":8,"base_percent":24,"luck_divisor":2,"max_count":4},
                    "offset":[0.0,0.0,0.0],"forward_speed":1.0,"velocity_jitter":[0.0,0.0,0.0]}}},
        "2":{"duration":55,"recovery":15,"events":[[6,shot]]},
    }))?)
}

fn action(tracks: &Variants) -> Result<crate::action::Definition> {
    Ok(serde_json::from_value(json!({"execution":{
        "kind":"technique", "track":tracks[&0],
        "variants":{"battle/profiles/thief":tracks[&1]},
        "alternates":{"2":tracks[&2]}
    }}))?)
}

#[test]
fn native_contacts_keep_main_lucky_and_theft_tracks_and_explicit_overrides() -> Result<()> {
    use crate::battle_action::Power;

    let original = variants(json!("normal"), true)?;
    let decoded: Variants = crate::library::decode(&serde_json::to_vec(&original)?)?;
    assert_eq!(
        serde_json::to_value(&decoded)?,
        serde_json::to_value(&original)?
    );

    let definition = action(&variants(json!({"fixed":0}), true)?)?;
    definition.validate()?;
    let Execution::Technique {
        track: attack,
        variants,
        alternates,
        ..
    } = &definition.execution
    else {
        unreachable!()
    };
    let choice = attack.lucky_alternate.unwrap();
    assert_eq!(choice.minimum_uses, 17);
    assert_eq!(choice.luck_divisor.get(), 8);
    let thief = variants.values().next().unwrap();
    let theft = thief.steal.as_ref().unwrap();
    for (events, expected) in [
        (&attack.events, &[(0, None), (0, Some(2)), (3, Some(3))][..]),
        (&thief.events, &[(2, None), (4, Some(2))][..]),
        (&alternates[&choice.alternate].events, &[(6, Some(2))][..]),
        (&theft.success_events, &[(13, None)][..]),
    ] {
        let observed: Vec<_> = events
            .iter()
            .map(|(tick, event)| {
                let projectile = match event {
                    Event::Contact(contact) => {
                        assert_eq!(contact.hit.power, Power::Fixed(0));
                        None
                    }
                    Event::Projectile { member, hit, .. } => {
                        assert_eq!(hit.as_ref().unwrap().power, Power::Normal);
                        Some(*member)
                    }
                    other => panic!("unexpected event at tick {tick}: {other:?}"),
                };
                (*tick, projectile)
            })
            .collect();
        assert_eq!(observed, expected);
    }
    assert_eq!(attack.callback_hits[&1].power, Power::Normal);
    assert_eq!(attack.duration, 50);
    assert!(attack.skill_effects);
    assert!(attack.presentation.as_ref().is_some_and(Vec::is_empty));
    assert_eq!(theft.success_duration, 60);
    assert_eq!(theft.luck_divisor.get(), 5);
    assert_eq!(theft.bonus.as_ref().unwrap().odds.max_count.get(), 4);
    Ok(())
}

#[test]
fn technique_branches_are_exclusive_and_require_their_events_and_alternates() -> Result<()> {
    let original = serde_json::to_value(action(&variants(json!("normal"), true)?)?)?;
    let mut edited = original.clone();
    edited["execution"]["alternates"] = json!({});
    let mut conflict = original.clone();
    let thief = &original["execution"]["variants"]["battle/profiles/thief"];
    conflict["execution"]["track"]["steal"] = thief["steal"].clone();
    let mut theft = original.clone();
    theft["execution"]["variants"]["battle/profiles/thief"]["steal"]["success_events"][0][1] =
        json!({"voice_choice":{"options":[]}});
    let mut toss = original.clone();
    toss["execution"]["alternates"]["2"]["events"][0][1] = json!({"projectile":{"member":3}});
    let mut nested = original.clone();
    nested["execution"]["alternates"]["2"]["lucky_alternate"] =
        original["execution"]["track"]["lucky_alternate"].clone();
    let mut burst = original.clone();
    burst["execution"]["track"]["launches"][0]["offset"] = json!([0, 2, 0]);
    for (document, expected) in [
        (edited, "missing lucky alternate 2"),
        (nested, "alternate tracks cannot use lucky_alternate"),
        (conflict, "mutually exclusive"),
        (burst, "execution.track.launches[0].offset"),
        (
            theft,
            "execution.variants[battle/profiles/thief].steal.success_events[0]",
        ),
        (toss, "execution.alternates[2].events[0]"),
    ] {
        let definition: crate::action::Definition = serde_json::from_value(document)?;
        let error = format!("{:#}", definition.validate().unwrap_err());
        assert!(error.contains(expected), "{error}");
    }
    let missing_hit = action(&variants(json!("normal"), false)?)?;
    let error = format!("{:#}", missing_hit.validate().unwrap_err());
    assert!(
        error.contains("execution.track.events[1]") && error.contains("requires a hit"),
        "{error}"
    );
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
    let mut tracks = variants(json!("normal"), true)?;
    for track in tracks.values_mut() {
        track.hammer = Some(serde_json::from_value(hammer_volley())?);
        track.launches = serde_json::from_value(json!([{"at":5},{"at":20}]))?;
    }
    action(&tracks)?.validate()?;
    let thief = tracks.get_mut(&1).unwrap();
    thief.steal = None;
    thief.landing = Some(serde_json::from_value(json!({
        "kind":"after_strikes","pose":{"clip":"idle"},"settle":3
    }))?);
    action(&tracks)?.validate()?;
    tracks.get_mut(&2).unwrap().launches.clear();
    let error = action(&tracks)?.validate().unwrap_err().to_string();
    assert!(
        error.contains("execution.alternates[2].launches"),
        "{error}"
    );
    Ok(())
}

#[test]
fn launch_fields_follow_the_selected_projectile_pattern() -> Result<()> {
    let hit = json!({"kind":"slash","power":"normal"});
    let original = json!({"execution":{
        "kind":"technique",
        "track":{"duration":12,"recovery":3,"events":[],"launches":[{"at":1},{"at":3}],
            "hammer":hammer_volley()},
        "variants":{"battle/profiles/thief":{"duration":12,"recovery":3,"events":[],
            "callback_hits":{"0":hit},
            "shots":{"kind":"sweep","member":1,"forward":2,"ground":true},
            "launches":[{"at":2}]}},
        "alternates":{"2":{"duration":12,"recovery":3,"events":[],
            "callback_hits":{"0":hit,"1":hit},
            "shots":{"kind":"rain","opening":1,"opening_lifetime":3,"member":2,
                "position_range":5,"position_step":1},
            "launches":[{"at":2},{"at":4,"secondary":true,"offset":[0,3,4],"heading":0.2}]}}
    }});
    let validate =
        |document| serde_json::from_value::<crate::action::Definition>(document)?.validate();
    validate(original.clone())?;
    let mut mixed = original.clone();
    mixed["execution"]["track"]["shots"] = json!({"kind":"volley","member":1});
    let error = validate(mixed).unwrap_err().to_string();
    assert!(error.contains("hammer cannot share launches"), "{error}");
    for (field, value) in [
        ("heading", json!(1)),
        ("offset", json!([0, 2, 0])),
        ("secondary", json!(true)),
    ] {
        let mut hammer = original.clone();
        hammer["execution"]["track"]["launches"][1][field] = value.clone();
        let error = validate(hammer).unwrap_err().to_string();
        assert!(
            error.contains(&format!("execution.track.launches[1].{field}")),
            "{error}"
        );

        let mut sweep = original.clone();
        sweep["execution"]["variants"]["battle/profiles/thief"]["launches"][0][field] =
            value.clone();
        let error = validate(sweep).unwrap_err().to_string();
        assert!(
            error.contains(&format!(
                "execution.variants[battle/profiles/thief].launches[0].{field}"
            )),
            "{error}"
        );

        if field != "secondary" {
            let mut rain = original.clone();
            rain["execution"]["alternates"]["2"]["launches"][0][field] = value;
            let error = validate(rain).unwrap_err().to_string();
            assert!(
                error.contains(&format!("execution.alternates[2].launches[0].{field}")),
                "{error}"
            );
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
    let volley = |burst| Some(Shots::Volley { member: 1, burst });
    let burst = |rebound| {
        Some(ShotBurst {
            member: 2,
            effect: 3,
            rebound,
        })
    };
    let validate =
        |launches: &[Launch], shots| validate_launches("track", launches, shots, None, None, false);
    assert!(validate(&launches, None).is_err());
    validate(&launches, volley(burst(false)))?;
    for shots in [volley(None), volley(burst(true))] {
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
        for count in 0..=releases.len() {
            let result = validate_launches("track", &releases[..count], None, hammer, seal, burst);
            assert_eq!(result.is_ok(), count == expected, "{result:?}");
        }
        if expected == 2 {
            let mut pair = releases[..2].to_vec();
            pair.reverse();
            let check =
                |pair: &[Launch]| validate_launches("track", pair, None, hammer, seal, burst);
            assert!(
                check(&pair)
                    .unwrap_err()
                    .to_string()
                    .contains("launches[1]")
            );
            pair[0].at = pair[1].at;
            check(&pair)?;
        }
    }
    Ok(())
}

#[test]
fn enemy_seals_accept_only_launch_times() -> Result<()> {
    let mut document = json!({"execution":{"kind":"enemy","track":{"physical":{
        "callbacks":{"arte":"battle/artes/main","launches":[{"at":1}],
            "seal":{"kind":"drain","vital":"hp","percent":10,"ex_bonus":1}},
        "attack":{"duration":10,"recovery_ticks":2,"recovery_pose":{"clip":"idle"},"events":[]}
    }}}});
    let validate =
        |document| serde_json::from_value::<crate::action::Definition>(document)?.validate();
    validate(document.clone())?;
    let physical = &mut document["execution"]["track"]["physical"];
    physical["attack"]["events"] = json!([[10,{"sound":8}]]);
    physical["callbacks"]["launches"][0]["at"] = json!(10);
    physical["callbacks"]["shockwaves"] = json!([{
        "at":10,"hit":{"kind":"slash","power":"normal"},
        "offset":[0,20,40],"lifetime":2,"size":90.0
    }]);
    validate(document.clone())?;
    for path in [
        "/attack/events/0/0",
        "/callbacks/launches/0/at",
        "/callbacks/shockwaves/0/at",
    ] {
        let mut late = document.clone();
        *late["execution"]["track"]["physical"]
            .pointer_mut(path)
            .unwrap() = json!(11);
        assert!(
            validate(late)
                .unwrap_err()
                .to_string()
                .contains("exceeds final tick 10")
        );
    }
    document["execution"]["track"]["physical"]["callbacks"]["launches"][0]["secondary"] =
        json!(true);
    let error = validate(document).unwrap_err().to_string();
    assert!(
        error.contains("physical.callbacks.launches[0].secondary"),
        "{error}"
    );
    Ok(())
}

#[test]
fn secondary_track_changes_remain_local_without_equal_recipe_aliases() -> Result<()> {
    let mut original = variants(json!("normal"), true)?;
    let thief = original.get_mut(&1).unwrap();
    let Event::Contact(contact) = &mut thief.events[0].1 else {
        panic!()
    };
    contact.radius += 1.;
    let decoded: Variants = crate::library::decode(&serde_json::to_vec(&original)?)?;
    assert_eq!(
        serde_json::to_value(&decoded)?,
        serde_json::to_value(&original)?
    );
    let attack = &decoded[&0];
    let Event::Contact(main) = &attack.events[0].1 else {
        panic!()
    };
    let Event::Contact(alternate) = &decoded[&1].events[0].1 else {
        panic!()
    };
    let Event::Contact(theft) = &decoded[&1].steal.as_ref().unwrap().success_events[0].1 else {
        panic!()
    };
    assert_eq!(alternate.radius, main.radius + 1.);
    assert_eq!(theft.radius, main.radius);
    Ok(())
}
