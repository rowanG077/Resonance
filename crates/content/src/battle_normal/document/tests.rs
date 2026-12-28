use super::*;
use crate::{
    action::{Definition, Execution},
    battle_normal::Event,
    resources::Resource,
};
use anyhow::Result;
use serde_json::json;

#[test]
fn normal_actions_preserve_independent_timelines_without_character_bindings() -> Result<()> {
    let source = json!({"execution":{"kind":"normal","track":{
        "duration":34,"chain_at":19,"combo_input_until":9,"recovery":10,
        "events":[[0,{"pose":{"clip":"slot-30","rate":0.0,"blend":4}}],
            [12,{"contact":{"duration":11,"groups":[0],"shape":{"kind":"box"},
                "radius":30.0,"height":30.0,"hit":{
                    "kind":"slash","power":"normal","element":"inherited",
                    "guard_pressure":1,"hitstun":30,"cooldown":120,"stun_chance":0,
                    "stagger":2,"armor_damage":1,"recoil":1}}}]]
    }}});
    let original: Definition = serde_json::from_value(source.clone())?;
    original.validate()?;
    let encoded = serde_json::to_string(&original)?;
    assert!(encoded.contains(r#""rate":0.0"#));
    let mut edited: Definition = serde_json::from_str(&encoded)?;
    assert_eq!(
        serde_json::to_value(&edited)?,
        serde_json::to_value(&original)?
    );
    let Execution::Normal { track } = &mut edited.execution else {
        panic!()
    };
    let Event::Contact(contact) = &mut track.events[1].1 else {
        panic!()
    };
    contact.hit.power = crate::battle_action::Power::Percent(250);
    track.duration = 38;
    edited.validate()?;
    let Execution::Normal { track } = &original.execution else {
        panic!()
    };
    let Event::Contact(contact) = &track.events[1].1 else {
        panic!()
    };
    assert_eq!(contact.hit.power, crate::battle_action::Power::Normal);
    assert_eq!(track.duration, 34);

    // Input policy belongs to the directional role in the battle profile.
    for field in ["continuation", "reach", "chain_retry_at"] {
        let mut malformed = source.clone();
        malformed["execution"]["track"][field] = json!(0);
        assert!(serde_json::from_value::<Definition>(malformed).is_err());
    }
    Ok(())
}

#[test]
fn direction_names_are_explicit_and_do_not_select_party_identity() -> Result<()> {
    let document = json!({"directions":["rising","thrust","low"],"fallback":"finisher"});
    let choices: Choices = serde_json::from_value(document.clone())?;
    assert_eq!(choices.mask(), 14);
    assert_eq!(choices.fallback, Some(Role::Finisher));
    assert_eq!(serde_json::to_value(&choices)?, document);
    assert_eq!(serde_json::to_value(Role::AerialThrust)?, "aerial-thrust");
    assert!(serde_json::from_value::<Choices>(json!({"directions":["up"]})).is_err());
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
