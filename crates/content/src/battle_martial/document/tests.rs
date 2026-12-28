use super::*;
use crate::{action::Execution, battle_scene::SceneAction, resources::Resource};
use serde_json::{Value, json};

type Variants = BTreeMap<u8, SceneAction>;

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
        "status":"prepared",
        "skill_effects":true, "presentation":[],
        "duration":50,"recovery":10,"events":[[0,contact],[0,shot],[3,{"projectile":{"member":3,"hit":hit}}]],
        "callback_hits":{"1":hit},"pose_sequence":[{"start":{"at":0},"pose":pose}],
        "finish_pose":pose,
        "hammer":{"member":7,"birth_effects":[15,16,17],
            "pattern":{"kind":"single","minimum_uses":17,"toss_luck_divisor":8,"toss":2},
            "hits":[hit,hit,hit],"impact_effect":1,"impact_sound":2},
        "launches":[{"at":5}],
        "shockwaves":[{"at":5,"hit":hit,"offset":[0,20,40],"lifetime":2,"size":90.0}],
        "contact_burst":{"hit":hit,"projectile":{"cylinder":{"lifetime":2,"radius":100.0,"height":50.0}},"effect":108}
    });
    Ok(serde_json::from_value(json!({
        "0":attack,
        "1":{"status":"prepared","duration":50,"recovery":10,"events":[[2,contact],[4,shot]],
            "steal":{"attempt_at":10,"bonus_at":15,"success_duration":60,"success_events":[[13,contact]],
                "bonus_member":7,"bonus_effect":14,"bonus_hit":hit,
                "bonus_offset":[0.0,0.0,0.0],"bonus_forward_speed":1.0,"bonus_velocity_jitter":[0.0,0.0,0.0]}},
        "2":{"status":"prepared","duration":55,"recovery":15,"events":[[6,shot]],"launches":[{"at":6}]},
        "3":{"status":"unsupported","reason":"unresolved authored command"}
    }))?)
}

fn action(tracks: &Variants) -> Result<crate::action::Definition> {
    Ok(serde_json::from_value(json!({"execution":{
        "kind":"technique", "track":tracks[&0].prepared()?,
        "variants":{"characters/thief":tracks[&1].prepared()?},
        "alternates":{"2":tracks[&2].prepared()?}
    }}))?)
}

#[test]
fn native_contacts_keep_main_hammer_and_theft_tracks_and_explicit_overrides() -> Result<()> {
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
    let hammer = attack.hammer.as_ref().unwrap();
    let HammerPattern::Single {
        toss,
        minimum_uses: 17,
        ..
    } = &hammer.pattern
    else {
        panic!("expected single hammer pattern")
    };
    let thief = variants.values().next().unwrap();
    let theft = thief.steal.as_ref().unwrap();
    for (events, expected) in [
        (&attack.events, &[(0, None), (0, Some(2)), (3, Some(3))][..]),
        (&thief.events, &[(2, None), (4, Some(2))][..]),
        (&alternates[toss].events, &[(6, Some(2))][..]),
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
    assert_eq!(hammer.hits.len(), 3);
    assert_eq!(theft.success_duration, 60);
    assert!(original[&3].prepared().is_err());
    Ok(())
}

#[test]
fn technique_branches_are_exclusive_and_require_their_events_and_alternates() -> Result<()> {
    let original = serde_json::to_value(action(&variants(json!("normal"), true)?)?)?;
    let mut edited = original.clone();
    edited["execution"]["alternates"] = json!({});
    let mut conflict = original.clone();
    let thief = &original["execution"]["variants"]["characters/thief"];
    conflict["execution"]["track"]["steal"] = thief["steal"].clone();
    let mut theft = original.clone();
    theft["execution"]["variants"]["characters/thief"]["steal"]["success_events"][0][1] =
        json!({"voice_choice":{"options":[]}});
    let mut toss = original.clone();
    toss["execution"]["alternates"]["2"]["events"][0][1] = json!({"projectile":{"member":3}});
    for (document, expected) in [
        (edited, "toss hammer alternate"),
        (conflict, "mutually exclusive"),
        (
            theft,
            "execution.variants[characters/thief].steal.success_events[0]",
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

#[test]
fn secondary_track_changes_remain_local_without_equal_recipe_aliases() -> Result<()> {
    let mut original = variants(json!("normal"), true)?;
    let SceneAction::Prepared(thief) = original.get_mut(&1).unwrap() else {
        panic!()
    };
    let Event::Contact(contact) = &mut thief.events[0].1 else {
        panic!()
    };
    contact.radius += 1.;
    let decoded: Variants = crate::library::decode(&serde_json::to_vec(&original)?)?;
    assert_eq!(
        serde_json::to_value(&decoded)?,
        serde_json::to_value(&original)?
    );
    let attack = decoded[&0].prepared()?;
    let Event::Contact(main) = &attack.events[0].1 else {
        panic!()
    };
    let Event::Contact(alternate) = &decoded[&1].prepared()?.events[0].1 else {
        panic!()
    };
    let Event::Contact(theft) = &decoded[&1]
        .prepared()?
        .steal
        .as_ref()
        .unwrap()
        .success_events[0]
        .1
    else {
        panic!()
    };
    assert_eq!(alternate.radius, main.radius + 1.);
    assert_eq!(theft.radius, main.radius);
    Ok(())
}
