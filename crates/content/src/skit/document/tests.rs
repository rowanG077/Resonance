use super::*;

#[test]
fn skit_availability_uses_names_and_omits_unconditional_defaults() -> Result<()> {
    let entry: Definition = serde_json::from_value(serde_json::json!({
        "title":"A conversation","script":"skits/conversation/scenario.sym","messages":null,
        "notification":{"trigger":"entry","party":["characters/lloyd","characters/colette"],
        "location":"sylvarant","condition":{"not":{"member":"characters/sheena"}}}
    }))?;
    entry.validate()?;
    let notification = entry.notification.as_ref().unwrap();
    assert_eq!(
        notification
            .party
            .iter()
            .map(|k| k.as_str())
            .collect::<Vec<_>>(),
        ["characters/lloyd", "characters/colette"]
    );
    assert!(matches!(notification.trigger, SkitTrigger::Entry));
    assert!(matches!(notification.location, Location::Sylvarant));
    let defaults: Definition = serde_json::from_value(serde_json::json!({
        "script":"skits/conversation/scenario.sym","title":"A conversation",
        "notification":{"trigger":"entry"}
    }))?;
    let mut value = serde_json::to_value(&defaults)?;
    assert_eq!(
        value["notification"],
        serde_json::json!({"trigger":"entry"})
    );
    assert!(value.get("media").is_none());
    let mut changed = defaults;
    changed.media.speed = 1.25;
    value = serde_json::to_value(&changed)?;
    assert_eq!(value["media"], serde_json::json!({"speed":1.25}));
    assert!(serde_json::from_value::<Definition>(serde_json::json!({
        "script":"skits/conversation/scenario.sym","notification":{"trigger":"entry","party":["unknown"]}
    })).is_err());
    assert!(
        serde_json::from_value::<Definition>(serde_json::json!({
            "script":"skits/conversation/scenario.sym","notification":{"party":[]}
        }))
        .is_err()
    );
    Ok(())
}

#[test]
fn skit_speed_preserves_native_integer_timing_for_every_supported_source_rate() -> Result<()> {
    let media: Media = serde_json::from_str(r#"{"speed":1.000875}"#)?;
    for source_rate in 8000..=96000 {
        let native = (u64::from(source_rate) * 32028 / 32000) as u32;
        if native <= 96000 {
            assert_eq!(media.playback_rate(source_rate)?, native, "{source_rate}");
        } else {
            assert!(media.playback_rate(source_rate).is_err());
        }
    }
    Ok(())
}

#[test]
fn skit_media_defaults_to_source_speed_and_rejects_invalid_selection() -> Result<()> {
    let root = tempfile::tempdir()?;
    let write = |path: &str, bytes: &[u8]| -> Result<()> {
        let path = root.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        Ok(std::fs::write(path, bytes)?)
    };
    let json = |path: &str, value: &serde_json::Value| write(path, &serde_json::to_vec(value)?);
    json(
        crate::library::DESCRIPTOR,
        &serde_json::json!({"version":crate::library::VERSION,"game":crate::library::GAME}),
    )?;
    let key = crate::sound::Key::new("audio/sounds/test/line")?;
    let retained = crate::sound::Key::new("audio/sounds/test/retained")?;
    for sound in [&key, &retained] {
        json(
            &sound.entry_path(),
            &serde_json::json!({"kind":"voice","source":{"silence":{"frames":123,"sample_rate":44100,"channels":1}}}),
        )?;
    }
    // Unselected recordings do not become an eager global dependency.
    json(
        "audio/sounds/unrelated/sound.jsonc",
        &serde_json::json!({"kind":"voice","source":"absent/unrelated.flac"}),
    )?;
    let unrelated_portrait = portraits::Key::new("portraits/unrelated/default")?;
    json(
        &unrelated_portrait.entry_path(),
        &serde_json::json!({
            "kind":"states","size":[16,16],"initial":"resting",
            "states":{"resting":"absent/unrelated.ktx2"}
        }),
    )?;
    json(
        "bindings/voices.jsonc",
        &serde_json::json!({"9":key.as_str()}),
    )?;
    let source = b"script scenario; events { entry entry; auxiliary messages; }
        task entry() { native::play_voice(9); end; }
        messages: data { word(0); word(0); }";
    // Each name is an ordinary skit, even with a separate portrait family installed.
    let skits = [
        ("portraits", serde_json::json!({"speed":0.5}), 22050),
        ("effects", serde_json::json!({"speed":2.0}), 88200),
        ("catalogue", serde_json::json!({}), 44100),
    ];
    for (name, media, _) in &skits {
        let path = format!("skits/{name}/scenario.sym");
        write(&path, source)?;
        json(
            &format!("skits/{name}/skit.jsonc"),
            &serde_json::json!({"script":path,"media":media}),
        )?;
    }
    let library = crate::library::Library::open(root.path(), &[])?;
    assert!(
        capture_metadata(&mut library.snapshot(), &|| false)?
            .voices
            .is_empty()
    );
    for (name, _, rate) in skits {
        let skit = Key::new(format!("skits/{name}"))?;
        let mut snapshot = library.snapshot();
        let program = crate::scenario::capture_program(
            &mut snapshot,
            &format!("{skit}/scenario.sym"),
            &|| false,
        )?;
        let mut selected = capture_selected(&mut snapshot, &skit, &program, &|| false)?;
        assert_eq!(selected.voices.len(), 1);
        assert!(selected.portraits.is_empty());
        assert_eq!(selected.voices[&key].sample_rate, 44100);
        assert_eq!(
            selected
                .definitions
                .get(&skit)?
                .media
                .playback_rate(selected.voices[&key].sample_rate)?,
            rate
        );
        // A real saved resource can be reused after its literal was removed.
        let reference = symphonia_script::authored::AssetReference {
            family: crate::sound::Definition::FAMILY.into(),
            key: retained.as_str().into(),
        };
        capture_assets(&mut snapshot, &mut selected, [&reference], &|| false)?;
        assert_eq!(selected.voices.len(), 2);
        assert!(selected.voices.contains_key(&retained));
        let missing_image = symphonia_script::authored::AssetReference {
            family: portraits::Document::FAMILY.into(),
            key: unrelated_portrait.as_str().into(),
        };
        assert!(capture_assets(&mut snapshot, &mut selected, [&missing_image], &|| false).is_err());
    }
    let sounds = library.catalogue::<crate::sound::Definition>()?;
    let mut invalid = BTreeSet::from([crate::sound::Key::new("audio/sounds/absent")?]);
    assert!(resolve_voices(&invalid, sounds, &mut |_, _| Ok(None)).is_err());
    invalid.clear();
    assert!(
        resolve_voices(&invalid, sounds, &mut |_, _| panic!(
            "empty selection reads nothing"
        ))?
        .is_empty()
    );
    for speed in [0.0, -1.0, f64::NAN, f64::INFINITY, 0.001, 1000.0] {
        assert!(
            Media { speed }.playback_rate(44100).is_err(),
            "speed {speed}"
        );
    }
    Ok(())
}
