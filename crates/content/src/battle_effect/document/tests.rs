use super::*;
use crate::{action, battle_effect::EffectOperation, library::tests::Fixture};
use serde_json::json;
const FLARE: &str = "battle/effects/flare";
fn copy_launch(f: &Fixture, layer: &str, program: &str) {
    f.change(layer,&format!("{FLARE}/effect.patch.sym"),"BattleEffect",&format!(
        r#"value.programs = std::map::insert(value.programs, "{program}", value.programs["launch"]);"#
    ));
}

crate::scenarios! {
    setup { let f = Fixture::new(); }

    named_effect_references_follow_patched_programs_and_share_a_captured_bank {
        let owner = action::EffectKey::new(FLARE)?;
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
        f.base(&key.entry_path(), &action);
        f.base(&owner.entry_path(), &bank);
        let library = f.open(&[])?;
        let catalogue = library.catalogue::<Effect>()?;
        crate::observe!("named particle program resolution";
            serde_json::to_value(catalogue.get(&owner)?)? => bank;
            reference.member(catalogue)? => 0;
            EffectRef::new(owner.as_str()).is_err();
            library.resource_entry("battle_effect", "battle/effects/flare#impact")? => owner.entry_path();
            action::EffectKey::new("battle/effects/flare#impact").is_err();
        );
        copy_launch(&f, "mod", "early");
        let library = f.open(&["mod"])?;
        let member = reference.member(library.catalogue()?)?;
        crate::observe!("named program membership and reference location";
            member => 1;
            library.reference_properties(&key.entry_path(), &owner, "$").len() => 2;
        );
        let mut snapshot = library.snapshot();
        let captured = action::capture(&mut snapshot, &key)?;
        assert_eq!(captured.effects.len(), 1);
        let source = &captured.effects[&owner];
        assert_eq!(source.actors.len(), 1);
        assert_eq!(source.programs[usize::from(member)][0].at, 4);
        let mut reused = action::Captured::default();
        reused.add(&mut snapshot, &key, |owner| captured.effects.get(owner).cloned())?;
        reused.add(&mut snapshot, &key, |_| panic!("duplicate bank request"))?;
        assert!(std::sync::Arc::ptr_eq(&reused.effects[&owner], source));
        let mut broken = action;
        broken["execution"]["events"][1][1]["effect"] = "battle/effects/flare#missing".into();
        f.publish("mod", &key.entry_path(), broken);
        f.rejects(&["mod"], &["flare#missing", &key.entry_path()]);
    }

    particle_child_programs_link_after_all_bank_edits {
        let mut particle: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/material-particle.json"
        ))?;
        particle["template"]["periodic_effect"] = json!({"member":"trail","interval":3});
        let owner = action::EffectKey::new(FLARE)?;
        f.base(
            &owner.entry_path(),
            json!({"templates":{"flash":particle},"programs":{"launch":[]}}),
        );
        f.rejects(&[], &["flare#trail", r#"["periodic_effect"]["member"]"#]);
        copy_launch(&f, "fix", "trail");
        let library = f.open(&["fix"])?;
        let bank = library.entry(&owner)?;
        let stored = serde_json::to_value(bank)?;
        let prepared = Effect::capture(&mut library.snapshot(), &owner)?;
        let child = prepared.actors[0].template()?.periodic_effect.unwrap();
        crate::observe!("linked particle program";
            stored["templates"]["flash"]["template"]["periodic_effect"]["member"] => "trail";
            library.reference_properties(&owner.entry_path(),&owner,"$").len() => 1;
            child.member => 1;
        );
    }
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
    let spawn = |effect: &Definition| match effect.programs[0][0].operation {
        EffectOperation::Spawn { particle, .. } => particle,
        _ => panic!("expected a spawn operation"),
    };
    let (a, b) = (spawn(&first), spawn(&second));
    assert_ne!(a, b);
    crate::observe!("template rename and authored order";
        first.actors[usize::from(a)] => second.actors[usize::from(b)];
        serde_json::to_value(&second)? => authored;
    );
    let template = authored["templates"]
        .as_object_mut()
        .unwrap()
        .remove("spark")
        .unwrap();
    authored["templates"]["renamed"] = template;
    crate::check::unreadable::<Definition>(&authored);
    authored["programs"][0][0]["particle"] = "renamed".into();
    let renamed: Definition = serde_json::from_value(authored.clone())?;
    assert_eq!(serde_json::to_value(renamed)?, authored);
    Ok(())
}

#[test]
fn malformed_effect_metadata_is_rejected() {
    for bad in ["", "nested#name", "../other", "x/y"] {
        assert!(EffectRef::new(&format!("battle/effects/flare#{bad}")).is_err());
        crate::check::unreadable::<Effect>(&json!({"programs":{bad:[]}}));
    }
    for value in [
        json!({"templates":[]}),
        json!({"templates":{"":{"kind":"unsupported","reason":"empty"}}}),
        json!({"templates":{"spark":{"kind":"unsupported","reason":"test"}},"programs":[[{"kind":"spawn","particle":0}]]}),
        json!({"artwork":{"models":{"1":"invalid model metadata"}}}),
    ] {
        crate::check::unreadable::<Definition>(&value);
    }
}
