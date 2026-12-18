use super::*;
use serde_json::json;

fn attacks() -> Result<[Attack; 7]> {
    let attack: Attack = serde_json::from_value(json!({
        "continuation":{"directions":14,"fallback":4},
        "duration":34,"chain_at":19,"combo_input_until":9,"recovery":10,"reach":[120,0],
        "events":[[0,{"pose":{"clip":"slot-30","rate":0.0,"blend":4}}],
            [12,{"contact":{"duration":11,"groups":[0],"shape":{"kind":"box"},
                "radius":30.0,"height":30.0,"hit":{
                    "kind":"slash","power":"normal","element":"inherited",
                    "guard_pressure":1,"hitstun":30,"cooldown":120,"stun_chance":0,
                    "stagger":2,"armor_damage":1,"recoil":1}}}],
            [12,{"projectile":{"member":2}}]]
    }))?;
    Ok(std::array::from_fn(|_| attack.clone()))
}

fn document() -> Result<NativeAttacks> {
    Ok(Role::ALL.into_iter().zip(attacks()?).collect())
}

#[test]
fn named_roles_and_independent_edits_preserve_timelines_and_explicit_values() -> Result<()> {
    let original = document()?;
    let text = serde_json::to_string(&original)?;
    assert!(text.contains("aerial-thrust") && text.contains(r#""rate":0.0"#));
    let mut decoded: NativeAttacks = serde_json::from_str(&text)?;
    assert_eq!(
        serde_json::to_value(&decoded)?,
        serde_json::to_value(&original)?
    );
    validate_native(&decoded)?;
    for attack in decoded.values_mut() {
        let super::super::Event::Contact(contact) = &mut attack.events[1].1 else {
            panic!()
        };
        contact.hit.power = crate::battle_action::Power::Fixed(0);
        let super::super::Event::Projectile { hit, .. } = &attack.events[2].1 else {
            panic!()
        };
        assert!(
            hit.is_none(),
            "absent projectile hit retains the inherited recipe"
        );
    }
    let super::super::Event::Contact(contact) =
        &mut decoded.get_mut(&Role::AerialThrust).unwrap().events[1].1
    else {
        panic!()
    };
    contact.hit.power = crate::battle_action::Power::Percent(250);
    for (role, attack) in &decoded {
        let super::super::Event::Contact(contact) = &attack.events[1].1 else {
            panic!()
        };
        assert_eq!(
            contact.hit.power,
            if *role == Role::AerialThrust {
                crate::battle_action::Power::Percent(250)
            } else {
                crate::battle_action::Power::Fixed(0)
            }
        );
        assert_eq!(attack.duration, original[role].duration);
        assert_eq!(attack.continuation, original[role].continuation);
    }
    Ok(())
}
#[test]
fn native_normals_require_roles_and_valid_directional_choices() -> Result<()> {
    let mut missing = document()?;
    missing.remove(&Role::Rising);
    assert!(validate_native(&missing).is_err());
    for invalid in [
        Continuation {
            directions: 128,
            fallback: None,
        },
        Continuation {
            directions: 0,
            fallback: Some(7),
        },
    ] {
        assert!(Choices::try_from(invalid).is_err());
        let mut malformed = document()?;
        malformed.get_mut(&Role::Thrust).unwrap().continuation = invalid;
        assert!(validate_native(&malformed).is_err());
    }
    assert!(serde_json::from_value::<Choices>(json!({"directions":["up"]})).is_err());
    let choices = Choices::try_from(Continuation {
        directions: 14,
        fallback: Some(4),
    })?;
    let json = serde_json::to_value(&choices)?;
    assert_eq!(
        json,
        json!({"directions":["rising","thrust","low"],"fallback":"finisher"})
    );
    assert_eq!(
        Continuation::from(choices),
        Continuation {
            directions: 14,
            fallback: Some(4)
        }
    );
    assert!(
        serde_json::from_value::<NativeAttacks>(serde_json::to_value(vec![attacks()?])?).is_err()
    );
    Ok(())
}
#[test]
fn direction_names_are_explicit_and_do_not_select_party_identity() -> Result<()> {
    let native: crate::battle_rules::NativeNormals =
        [(crate::overworld::PartyCharacter::Lloyd, document()?)].into();
    let restored: crate::battle_rules::NativeNormals =
        crate::library::decode(&serde_json::to_vec(&native)?)?;
    assert_eq!(
        serde_json::to_value(&restored)?,
        serde_json::to_value(&native)?
    );
    assert_eq!(
        restored.len(),
        1,
        "a native adapter is not an authored nine-owner registration gate"
    );
    let malformed = json!({"lloyd":{"unknown-role":{}}});
    assert!(serde_json::from_value::<crate::battle_rules::NativeNormals>(malformed).is_err());
    Ok(())
}

#[test]
fn structural_mapping_stops_in_field_and_nested_array_order() {
    use std::cell::RefCell;
    let calls = RefCell::new(Vec::new());
    let event = super::super::Event::<u8, u8, u8, u8, u8, u8, u8>::Projectile {
        member: 1,
        hit: Some(2),
        feedback: Some(3),
    };
    let result = event.try_map(
        |_| {
            calls.borrow_mut().push("hit");
            Err::<u8, _>("stop")
        },
        Ok,
        Ok,
        Ok,
        |id| {
            calls.borrow_mut().push("projectile");
            Ok(id)
        },
        |id| {
            calls.borrow_mut().push("feedback");
            Ok(id)
        },
        Ok,
    );
    assert_eq!(result.unwrap_err(), "stop");
    assert_eq!(*calls.borrow(), ["projectile", "hit"]);
    let voices = crate::battle_voice::Voices {
        hurt: [Some(1), Some(2)],
        defeat: Some(3),
        ..Default::default()
    };
    let mut calls = Vec::new();
    let result = voices.try_map(|id| {
        calls.push(id);
        if id == 2 { Err("stop") } else { Ok(id) }
    });
    assert_eq!(result.unwrap_err(), "stop");
    assert_eq!(calls, [1, 2]);
}
