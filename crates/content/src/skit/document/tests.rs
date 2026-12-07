use super::*;
use crate::observe;
use serde_json::json;

#[test]
fn skit_availability_uses_names_and_omits_unconditional_defaults() -> Result<()> {
    let entry: Definition = serde_json::from_value(json!({
        "title":"A conversation","script":"skits/conversation/scenario.sym",
        "notification":{"trigger":"entry","condition":{"all":[
            {"party":["characters/lloyd","characters/colette"]}, "sylvarant",
            {"not":{"member":"characters/sheena"}}
        ]}}
    }))?;
    entry.validate()?;
    let notification = entry.notification.as_ref().unwrap();
    let Condition::All(checks) = &notification.condition else {
        panic!("missing conjunction")
    };
    let Condition::Party(party) = &checks[0] else {
        panic!("missing party check")
    };
    crate::observe!("named notification requirements";
        party.iter().map(|k| k.as_str()).collect::<Vec<_>>() => ["characters/lloyd", "characters/colette"];
        matches!(notification.trigger, SkitTrigger::Entry);
        matches!(checks[1], Condition::Sylvarant);
    );
    let defaults: Definition = serde_json::from_value(json!({
        "script":"skits/conversation/scenario.sym","title":"A conversation",
        "notification":{"trigger":"entry"}
    }))?;
    let mut value = serde_json::to_value(&defaults)?;
    observe!(value["notification"] => json!({"trigger":"entry"}), value.get("speed").is_none());
    let mut changed = defaults;
    changed.speed = 1.25;
    value = serde_json::to_value(&changed)?;
    assert_eq!(value["speed"], 1.25);
    crate::check::unreadable::<Definition>(&json!({
        "script":"skits/conversation/scenario.sym","notification":{"trigger":"entry","condition":{"party":["unknown"]}}
    }));
    crate::check::unreadable::<Definition>(&json!({
        "script":"skits/conversation/scenario.sym","notification":{"condition":{"party":[]}}
    }));
    Ok(())
}

#[test]
fn skit_speed_preserves_native_integer_timing_for_every_supported_source_rate() -> Result<()> {
    let skit: Definition =
        serde_json::from_str(r#"{"script":"skits/test/scenario.sym","speed":1.000875}"#)?;
    for source_rate in crate::field_audio::VOICE_RATES {
        let native = (u64::from(source_rate) * 32028 / 32000) as u32;
        if crate::field_audio::VOICE_RATES.contains(&native) {
            assert_eq!(skit.playback_rate(source_rate)?, native, "{source_rate}");
        } else {
            assert!(skit.playback_rate(source_rate).is_err());
        }
    }
    Ok(())
}

#[test]
fn skit_media_defaults_to_source_speed_and_rejects_invalid_selection() -> Result<()> {
    let f = crate::library::tests::Fixture::new();
    let key = crate::sound::Key::new("audio/sounds/test/line")?;
    let retained = crate::sound::Key::new("audio/sounds/test/retained")?;
    for sound in [&key, &retained] {
        f.base(
            &sound.entry_path(),
            json!({"kind":"voice","source":{"silence":{
                "frames":123,"sample_rate":44100,"channels":1
            }}}),
        );
    }
    // Unselected recordings do not become an eager global dependency.
    let unrelated_portrait = portraits::Key::new("portraits/unrelated/default")?;
    crate::check::install! { f, "base";
        "audio/sounds/unrelated/sound.jsonc" => json {"kind":"voice","source":"absent/unrelated.flac"};
        unrelated_portrait.entry_path() => json {
            "images":[{"name":"base","image":"absent/unrelated.ktx2","size":[16,16]}]
        };
        "bindings/voices.jsonc" => json {"9":key.as_str()};
    }
    let source = b"script scenario; events { entry entry; auxiliary messages; }
        task entry() { native::play_voice(9); end; }
        messages: data { word(0); word(0); }";
    // Each name is an ordinary skit, even with a separate portrait family installed.
    let skits = [
        ("portraits", json!({"speed":0.5}), 22050),
        ("effects", json!({"speed":2.0}), 88200),
        ("catalogue", json!({}), 44100),
    ];
    for (name, mut definition, _) in skits.clone() {
        let path = format!("skits/{name}/scenario.sym");
        f.write(&format!("base/{path}"), source);
        definition["script"] = path.into();
        f.base(&format!("skits/{name}/skit.jsonc"), definition);
    }
    let library = f.open(&[])?;
    assert!(
        capture(&mut library.snapshot(), &|| false)?
            .voices
            .is_empty()
    );
    for (name, _, rate) in skits {
        let skit = Key::new(format!("skits/{name}"))?;
        let mut snapshot = library.snapshot();
        let (mut selected, _) = capture_scenario(&mut snapshot, &skit, &|| false)?;
        observe!(selected.voices.len() => 1, selected.portrait_scales.is_empty());
        let media = &selected.voices[&key];
        observe!(media.source.sample_rate => 44100, media.playback_rate => rate);
        // A real saved resource can be reused after its literal was removed.
        let reference = symphonia_script::authored::AssetReference {
            family: crate::sound::Definition::FAMILY.into(),
            key: retained.as_str().into(),
        };
        capture_assets(&mut snapshot, &mut selected, [&reference], &|| false)?;
        observe!(selected.voices.len() => 2, selected.voices.contains_key(&retained));
        let missing_image = symphonia_script::authored::AssetReference {
            family: portraits::Document::FAMILY.into(),
            key: unrelated_portrait.as_str().into(),
        };
        assert!(capture_assets(&mut snapshot, &mut selected, [&missing_image], &|| false).is_err());
    }
    let sounds = library.catalogue::<crate::sound::Definition>()?;
    let mut invalid = BTreeSet::from([crate::sound::Key::new("audio/sounds/absent")?]);
    assert!(resolve_voices(&invalid, sounds, 1., &mut library.snapshot()).is_err());
    invalid.clear();
    assert!(
        resolve_voices(
            &invalid,
            sounds,
            1.,
            crate::media::plain(|_| panic!("empty selection reads nothing"))
        )?
        .is_empty()
    );
    for speed in [0.0, -1.0, f64::NAN, f64::INFINITY, 0.001, 1000.0] {
        assert!(playback_rate(44100, speed).is_err(), "speed {speed}");
    }
    Ok(())
}
