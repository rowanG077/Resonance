use super::*;
use crate::battle_scene::SceneAction;
use serde_json::{Value, json};

fn member_document(contact_power: Value, projectile_override: bool) -> Value {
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
        "duration":50,"recovery":10,"events":[[0,contact],[0,shot],[3,{"projectile":{"member":3}}]],
        "callback_hits":{"1":hit},"pose_sequence":[{"start":{"at":0},"pose":pose}],
        "finish_pose":pose,
        "hammer":{"member":7,"birth_effects":[15,16,17],"pattern":{"kind":"single","toss_luck_divisor":8,
            "ice":{"member":17,"variant":1},"toss":{"member":17,"variant":2}},
            "hits":[hit,hit,hit],"impact_effect":1,"impact_sound":2},
        "steal":{"attempt_at":10,"bonus_at":15,"success_duration":60,"success_events":[[3,contact]],
            "bonus_member":7,"bonus_effect":14,"bonus_hit":hit,
            "bonus_offset":[0.0,0.0,0.0],"bonus_forward_speed":1.0,"bonus_velocity_jitter":[0.0,0.0,0.0]},
        "fierce_fang":{"hits":[hit,hit],"earth_projectile":9,"earth_effect":11,"finisher_recoil":7,"lifetime":2,"size":90.0},
        "contact_burst":{"hit":hit,"projectile":{"cylinder":{"lifetime":2,"radius":100.0,"height":50.0}},"effect":108}
    });
    json!({"variants":{
        "0":attack,
        "1":{"status":"prepared","duration":50,"recovery":10,"events":[[2,contact],[4,shot]]},
        "2":{"status":"prepared","duration":55,"recovery":15,"events":[[6,shot]]},
        "3":{"status":"unsupported","reason":"unresolved authored command"}
    }})
}

fn member() -> Result<Member> {
    Ok(serde_json::from_value(member_document(
        json!("normal"),
        true,
    ))?)
}

#[test]
fn native_contacts_keep_main_hammer_and_theft_tracks_and_explicit_overrides() -> Result<()> {
    use crate::battle_action::Power;
    use crate::battle_rules::MARTIAL_ATTACKS;

    let original = member()?;
    let decoded: Member = crate::library::decode(&serde_json::to_vec(&original)?)?;
    assert_eq!(
        serde_json::to_value(&decoded)?,
        serde_json::to_value(&original)?
    );

    let f = crate::library::tests::Fixture::new();
    let edited = member_document(json!({"fixed":0}), false);
    f.publish(
        "base",
        MARTIAL_ATTACKS,
        json!({"members":{"17":edited},"bindings":{}}),
    );
    let library = f.open(&[])?;
    let catalogue = library.document::<Catalogue>(MARTIAL_ATTACKS)?;
    let attack = catalogue.variant(Binding {
        member: 17,
        variant: 0,
    })?;
    let hammer = attack.hammer.as_ref().unwrap();
    let HammerPattern::Single { ice, toss, .. } = &hammer.pattern else {
        panic!("expected single hammer pattern")
    };
    let theft = attack.steal.as_ref().unwrap();
    for (events, expected) in [
        (&attack.events, &[(0, None), (0, Some(2)), (3, Some(3))][..]),
        (
            &catalogue.variant(*ice)?.events,
            &[(2, None), (4, Some(2))][..],
        ),
        (&catalogue.variant(*toss)?.events, &[(6, Some(2))][..]),
        (&theft.success_events, &[(3, None)][..]),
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
                        assert!(hit.is_none());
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
    assert!(
        catalogue
            .variant(Binding {
                member: 17,
                variant: 3
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn explicit_native_bindings_require_existing_members_and_variants() -> Result<()> {
    let mut catalogue = Catalogue {
        members: [(17, member()?)].into(),
        bindings: [(
            41,
            [(
                6,
                Binding {
                    member: 17,
                    variant: 1,
                },
            )]
            .into(),
        )]
        .into(),
    };
    catalogue.members.insert(
        16,
        Member {
            variants: BTreeMap::new(),
            unsupported_reason: Some("native common action directory slot is empty".into()),
        },
    );
    catalogue.bindings.insert(
        40,
        [(
            6,
            Binding {
                member: 16,
                variant: 0,
            },
        )]
        .into(),
    );
    catalogue.validate_bindings()?;
    let decoded: Catalogue = crate::library::decode(&serde_json::to_vec(&catalogue)?)?;
    assert_eq!(decoded.attack(41, 6)?.duration, 50);
    assert!(decoded.attack(40, 6).is_err());
    assert!(decoded.members[&16].variants.is_empty());
    assert!(
        decoded
            .variant(Binding {
                member: 17,
                variant: 4
            })
            .is_err()
    );
    catalogue.members.get_mut(&17).unwrap().variants.remove(&1);
    assert!(catalogue.validate_bindings().is_err());
    catalogue
        .bindings
        .get_mut(&41)
        .unwrap()
        .get_mut(&6)
        .unwrap()
        .member = 18;
    assert!(catalogue.validate_bindings().is_err());
    assert!(
        serde_json::from_value::<Catalogue>(json!({"techniques":{},"mappings":{},"bindings":{}}))
            .is_err()
    );
    Ok(())
}
#[test]
fn secondary_track_changes_remain_local_without_equal_recipe_aliases() -> Result<()> {
    let mut original = member()?;
    let SceneAction::Prepared(ice) = original.variants.get_mut(&1).unwrap() else {
        panic!()
    };
    let Event::Contact(contact) = &mut ice.events[0].1 else {
        panic!()
    };
    contact.radius += 1.;
    let decoded: Member = crate::library::decode(&serde_json::to_vec(&original)?)?;
    assert_eq!(
        serde_json::to_value(&decoded)?,
        serde_json::to_value(&original)?
    );
    let attack = decoded.variants[&0].prepared()?;
    let Event::Contact(main) = &attack.events[0].1 else {
        panic!()
    };
    let Event::Contact(alternate) = &decoded.variants[&1].prepared()?.events[0].1 else {
        panic!()
    };
    let Event::Contact(theft) = &attack.steal.as_ref().unwrap().success_events[0].1 else {
        panic!()
    };
    assert_eq!(alternate.radius, main.radius + 1.);
    assert_eq!(theft.radius, main.radius);
    Ok(())
}
