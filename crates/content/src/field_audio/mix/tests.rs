use super::*;
use crate::{field_audio::document::Definition, library::tests::Fixture};
use serde_json::{Value, json};

fn original() -> Mix {
    let field = [0.8, 0.7, 3.6, 0.6, 0.08];
    let battle = [0.7, 0.7, 2.5, 0.6, 0.05];
    let effects = [1., 0.5, 1., 0.8, 0.01];
    Mix::from_native(
        (0..128).map(|v| v as f32 / 127.).collect(),
        (0..128).map(|v| (v as f32 / 127.).powi(2)).collect(),
        None,
        [field, effects],
        [battle, effects],
    )
    .unwrap()
}
fn document() -> Result<Value> {
    let mut doc = crate::check::wire(&original())?;
    let reverbs = doc["reverbs"].as_object_mut().unwrap();
    let effects = reverbs.remove("field-effects").unwrap();
    reverbs.remove("battle-effects");
    reverbs.insert("effects".into(), effects);
    for domain in ["field_reverbs", "battle_reverbs"] {
        doc[domain]["auxiliary_b"] = "effects".into();
    }
    Ok(doc)
}

#[test]
fn named_mix_preserves_parameters_gains_and_every_music_action() -> Result<()> {
    let before = original();
    let doc = document()?;
    assert_eq!(doc["reverbs"].as_object().unwrap().len(), 3);
    assert_eq!(doc["field_reverbs"]["auxiliary_b"], "effects");
    assert_eq!(doc["battle_reverbs"]["auxiliary_b"], "effects");
    assert!(doc.get("music_reverbs").is_none());
    let after: Mix = serde_json::from_value(doc)?;
    assert_eq!(after.field_reverbs(), before.field_reverbs());
    assert_eq!(after.battle_reverbs(), before.battle_reverbs());
    assert_eq!(after.voice_gains, before.voice_gains);
    assert_eq!(after.music_gains, before.music_gains);
    let buses = after.battle_reverbs();
    let shared = after.environment(buses, true)?;
    assert_eq!(shared.voice_gains.as_slice(), before.voice_gains);
    let mut doc = document()?;
    doc["battle_voice_gains"] = doc["music_gains"].clone();
    let split: Mix = serde_json::from_value(doc)?;
    let field = split.environment(split.field_reverbs(), false)?;
    let battle = split.environment(buses, true)?;
    assert_eq!(field.voice_gains.as_slice(), before.voice_gains);
    assert_eq!(battle.voice_gains.as_slice(), before.music_gains);
    // Each selected Music owns its override; None retains the live room.
    for reverb in [
        None,
        Some(before.field_reverbs()[0]),
        Some(before.battle_reverbs()[0]),
        None,
    ] {
        let music = crate::music::Definition {
            file: "audio/music/test/song.flac".into(),
            reverb: reverb.map(Into::into),
        };
        let restored: crate::music::Definition =
            serde_json::from_slice(&serde_json::to_vec(&music)?)?;
        assert_eq!(restored.reverb.map(<[f32; 5]>::from), reverb);
    }
    Ok(())
}

#[test]
fn named_mix_mods_share_presets_and_keep_local_overrides() -> Result<()> {
    let files = Fixture::new();
    files.base(PATH, document()?);
    let mut edited = document()?;
    edited["reverbs"]["effects"]["decay_seconds"] = 0.25.into();
    edited["reverbs"]["field"]["predelay_seconds"] = 0.02.into();
    files.publish("acoustics", PATH, edited);
    let library = files.open(&["acoustics"])?;
    let after = Mix::read(&mut library.snapshot())?;
    assert_eq!(after.field_reverbs()[1][2], 0.25);
    assert_eq!(after.battle_reverbs()[1][2], 0.25);
    assert_eq!(after.field_reverbs()[0][4], 0.02);
    let mut local: Definition = serde_json::from_value(json!({"reverbs":{
        "auxiliary_a":{"coloration":0.1,"mix":0.2,"decay_seconds":0.3,"damping":0.4,"predelay_seconds":0.01},
        "auxiliary_b":{"coloration":0.5,"mix":0.6,"decay_seconds":0.7,"damping":0.8,"predelay_seconds":0.02}
    }}))?;
    let environment = local.environment(&mut library.snapshot())?;
    crate::observe!("prepared reverbs and voice gains";
        environment.reverbs => [[0.1, 0.2, 0.3, 0.4, 0.01], [0.5, 0.6, 0.7, 0.8, 0.02]];
        environment.voice_gains.as_slice() => after.voice_gains;
    );
    local.reverbs = None;
    assert_eq!(
        local.environment(&mut library.snapshot())?.reverbs,
        after.field_reverbs()
    );
    Ok(())
}

#[test]
fn named_mix_accepts_an_additional_authored_preset_without_platform_slots() -> Result<()> {
    let mut doc = document()?;
    doc["reverbs"]["small-room"] = json!({"coloration":0.2,"mix":0.3,"decay_seconds":0.4,"damping":0.5,"predelay_seconds":0.01});
    doc["field_reverbs"]["auxiliary_a"] = "small-room".into();
    let mix: Mix = serde_json::from_value(doc.clone())?;
    // The original field preset is now unused; both effects buses still share one named preset.
    crate::observe!("persisted field mix";
        crate::check::wire(&mix)? => doc;
        mix.field_reverbs()[0] => [0.2, 0.3, 0.4, 0.5, 0.01];
    );
    let again: Mix = serde_json::from_slice(&serde_json::to_vec(&mix)?)?;
    assert_eq!(again, mix);
    Ok(())
}

#[test]
fn named_mix_rejects_missing_choices_unknown_names_and_invalid_units() -> Result<()> {
    crate::check::reject_changes::<Mix>(
        &document()?,
        [
            ("/field_reverbs/auxiliary_a", json!("absent")),
            ("/field_reverbs/auxiliary_b", json!([1, 2])),
            ("/battle_reverbs/auxiliary_b", json!([])),
            ("/reverbs/field/decay_seconds", json!(-1)),
            ("/reverbs/field/predelay_seconds", json!(100)),
            ("/voice_gains", json!([])),
            ("/music_gains", json!([])),
        ],
    );
    let mut unused = document()?;
    unused["reverbs"]["unused"] = unused["reverbs"]["field"].clone();
    unused["reverbs"]["unused"]["decay_seconds"] = json!(-1.0);
    crate::check::unreadable::<Mix>(&unused);
    let old = json!({"music_reverbs":{"presets":[[0.5,0.5,1.,0.5,0.]],"selectors":[0]},"voice_gains":original().voice_gains,"field_reverbs":vec![[0.5,0.5,1.,0.5,0.];2],"battle_reverbs":vec![[0.5,0.5,1.,0.5,0.];2]});
    crate::check::unreadable::<Mix>(&old);
    Ok(())
}
