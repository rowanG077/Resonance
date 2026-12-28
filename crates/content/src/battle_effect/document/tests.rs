use super::*;
use crate::battle_effect::EffectOperation;
use serde_json::json;

#[test]
fn named_effect_references_follow_patched_programs_and_share_a_captured_bank() -> Result<()> {
    use crate::{action, library::tests::Fixture};
    let f = Fixture::new();
    let owner = action::EffectKey::new("battle/effects/flare")?;
    let key = action::Key::new("battle/artes/flare")?;
    let reference = EffectRef::new("battle/effects/flare#impact")?;
    let action = json!({"execution":{
        "kind":"martial","duration":12,"recovery":2,
        "events":[[0,{"effect":"battle/effects/flare#launch"}],[4,{"effect":reference}]]
    }});
    let bank = json!({
        "templates":{"fire":{"kind":"unsupported","reason":"prototype"}},
        "programs":{
            "launch":[{"kind":"spawn","particle":"fire"}],
            "impact":[{"kind":"spawn","particle":"fire","at":4}]
        }
    });
    f.publish("base", &key.entry_path(), action.clone());
    f.publish("base", &owner.entry_path(), bank.clone());
    let library = f.open(&[])?;
    let catalogue = library.catalogue::<Effect>()?;
    assert_eq!(serde_json::to_value(catalogue.get(&owner)?)?, bank);
    assert_eq!(reference.member(catalogue)?, 0);
    assert!(EffectRef::new(owner.as_str()).is_err());
    assert_eq!(
        library.resource_entry("battle_effect", "battle/effects/flare#impact")?,
        owner.entry_path()
    );
    assert!(action::EffectKey::new("battle/effects/flare#impact").is_err());
    f.write(
        "mod/battle/effects/flare/effect.patch.sym",
        br#"
        script assets;
        use assets::BattleEffect;
        use std;
        pub fn patch(original: BattleEffect) -> BattleEffect {
            let mut bank = original;
            bank.programs = std::map::insert(bank.programs, "early", bank.programs["launch"]);
            return bank;
        }
    "#,
    );
    let library = f.open(&["mod"])?;
    let member = reference.member(library.catalogue()?)?;
    assert_eq!(member, 1);
    assert_eq!(
        library
            .reference_properties(&key.entry_path(), &owner, "$")
            .len(),
        2
    );
    let mut snapshot = library.snapshot();
    let captured = action::capture(&mut snapshot, &key, &|| false)?;
    assert_eq!(captured.effects.len(), 1);
    let source = &captured.effects[&owner];
    assert_eq!(source.actors.len(), 1);
    assert_eq!(source.programs[usize::from(member)][0].at, 4);
    let reused = action::capture_additional(&mut snapshot, &key, &|| false, |owner| {
        captured.effects.contains_key(owner)
    })?;
    assert!(reused.effects.is_empty());
    let mut broken = action;
    broken["execution"]["events"][1][1]["effect"] = "battle/effects/flare#missing".into();
    f.publish("mod", &key.entry_path(), broken);
    let message = format!("{:#}", f.open(&["mod"]).unwrap_err());
    assert!(
        message.contains("flare#missing") && message.contains(&key.entry_path()),
        "{message}"
    );
    Ok(())
}

#[test]
fn particle_child_programs_link_after_all_bank_edits() -> Result<()> {
    use crate::library::tests::Fixture;
    let f = Fixture::new();
    let mut particle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/material-particle.json"
    ))?;
    particle["template"]["periodic_effect"] = json!({"member":"trail","interval":3});
    f.publish(
        "base",
        "battle/effects/flare/effect.jsonc",
        json!({"templates":{"flash":particle},"programs":{"launch":[]}}),
    );
    let message = format!("{:#}", f.open(&[]).unwrap_err());
    assert!(
        message.contains("flare#trail") && message.contains(r#"["periodic_effect"]["member"]"#),
        "{message}"
    );
    f.write(
        "fix/battle/effects/flare/effect.patch.sym",
        br#"
        script assets; use assets::BattleEffect; use std;
        pub fn patch(original: BattleEffect) -> BattleEffect {
            let mut bank = original;
            bank.programs = std::map::insert(bank.programs, "trail", bank.programs["launch"]);
            return bank;
        }
        "#,
    );
    let library = f.open(&["fix"])?;
    let owner = crate::action::EffectKey::new("battle/effects/flare")?;
    let bank = library.catalogue::<Effect>()?.get(&owner)?;
    let stored = serde_json::to_value(bank)?;
    assert_eq!(
        stored["templates"]["flash"]["template"]["periodic_effect"]["member"],
        "trail"
    );
    assert_eq!(
        library
            .reference_properties(&owner.entry_path(), &owner, "$")
            .len(),
        1
    );
    let prepared = Effect::capture(&mut library.snapshot(), &owner, &|| false)?;
    assert_eq!(
        prepared.actors[0]
            .template()?
            .periodic_effect
            .unwrap()
            .member,
        1
    );
    Ok(())
}

#[test]
fn names_survive_reordering_edits_and_unused_prototypes() -> Result<()> {
    let mut authored = json!({"templates":{
        "spark":{"kind":"unsupported","reason":"sprite prototype"},
        "unused":{"kind":"unsupported","reason":"next mod"}},
        "programs":[[{"kind":"spawn","particle":"spark"}]]});
    let first: Definition = serde_json::from_value(authored.clone())?;
    authored["templates"]["aardvark"] = json!({"kind":"unsupported","reason":"earlier key"});
    let second: Definition = serde_json::from_value(authored.clone())?;
    let EffectOperation::Spawn { particle: a, .. } = first.programs[0][0].operation else {
        panic!()
    };
    let EffectOperation::Spawn { particle: b, .. } = second.programs[0][0].operation else {
        panic!()
    };
    assert_ne!(a, b);
    assert_eq!(
        first.templates[usize::from(a)],
        second.templates[usize::from(b)]
    );
    assert_eq!(serde_json::to_value(&second)?, authored);
    let template = authored["templates"]
        .as_object_mut()
        .unwrap()
        .remove("spark")
        .unwrap();
    authored["templates"]["renamed"] = template;
    assert!(serde_json::from_value::<Definition>(authored.clone()).is_err());
    authored["programs"][0][0]["particle"] = "renamed".into();
    let renamed: Definition = serde_json::from_value(authored.clone())?;
    assert_eq!(serde_json::to_value(renamed)?, authored);
    Ok(())
}

#[test]
fn malformed_effect_metadata_is_rejected() {
    for bad in ["", "nested#name", "../other", "x/y"] {
        assert!(EffectRef::new(&format!("battle/effects/flare#{bad}")).is_err());
        assert!(serde_json::from_value::<Effect>(json!({"programs":{bad:[]}})).is_err());
    }
    for value in [
        json!({"templates":[]}),
        json!({"templates":{"":{"kind":"unsupported","reason":"empty"}}}),
        json!({"templates":{"spark":{"kind":"unsupported","reason":"test"}},"programs":[[{"kind":"spawn","particle":0}]]}),
        json!({"artwork":{"models":{"1":"invalid model metadata"}}}),
    ] {
        assert!(serde_json::from_value::<Definition>(value).is_err());
    }
}
