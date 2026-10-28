use super::*;
use crate::skit::{SkitCatalog, SkitMedia, document};

fn wave(rate: u32, frames: u32) -> Result<Vec<u8>> {
    resonance_asset_writer::flac::encode(1, rate, &vec![123; frames as usize], None)
}

fn fixture() -> Result<Fixture> {
    let fixture = Fixture::new();
    fixture.field("base", "house-of-salvation");
    fixture.field("base", "another-place");
    fixture.publish(
        "base",
        FIELDS,
        serde_json::json!({"81":"fields/house-of-salvation","82":"fields/another-place"}),
    );
    fixture.publish(
        "base",
        "bindings/skits.jsonc",
        serde_json::json!({"1":"skits/arrival"}),
    );
    fixture.publish(
        "base",
        "skits/arrival/skit.jsonc",
        serde_json::json!({
            "script":"skits/arrival/scenario.sym","allow_skip":false,"replay_order":1,
            "media":{"speed":1.000875}
        }),
    );
    fixture.write("base/skits/arrival/scenario.sym", b"script scenario;
        events { entry entry; auxiliary messages; }
        task entry() { native::play_voice(100); native::play_voice(101); native::play_voice(102); end; }
        messages: data { word(0); word(0); }");
    fixture.publish(
        "base",
        "bindings/voices.jsonc",
        serde_json::json!({
        "100":"audio/sounds/line","101":"audio/sounds/line",
        "102":"audio/sounds/silent","999":"audio/sounds/unselected"}),
    );
    fixture.publish(
        "base",
        "audio/sounds/line/sound.jsonc",
        serde_json::json!({
        "kind":"voice","source":"audio/speech/skits/line.flac"}),
    );
    fixture.publish(
        "base",
        "audio/sounds/silent/sound.jsonc",
        serde_json::json!({
        "kind":"voice","source":{"silence":{"frames":1000,"sample_rate":32000,"channels":1}}}),
    );
    fixture.publish(
        "base",
        "audio/sounds/unselected/sound.jsonc",
        serde_json::json!({
        "kind":"voice","source":"unselected-missing.flac"}),
    );
    fixture.write("base/audio/speech/skits/line.flac", &wave(32000, 16)?);
    Ok(fixture)
}

fn capture(snapshot: &mut Snapshot) -> Result<SkitCatalog> {
    let key = document::Key::new("skits/arrival")?;
    let definition = snapshot.capture_resource(&key)?;
    let program = crate::scenario::capture_program(snapshot, &definition.script, &|| false)?;
    document::capture_selected(snapshot, &key, &program, &|| false)
}
fn voice(catalog: &SkitCatalog, selector: u32) -> &SkitMedia {
    &catalog.voices[catalog.voice_bindings.target(selector).unwrap()]
}
fn timing(catalog: &SkitCatalog, selector: u32) -> Result<(u32, u32)> {
    let voice = voice(catalog, selector);
    let speed = &catalog
        .definitions
        .get(catalog.selected.as_ref().unwrap())?
        .media;
    Ok((voice.frames, speed.playback_rate(voice.sample_rate)?))
}

#[test]
fn skit_media_uses_current_pcm_and_merged_mappings_with_shared_silent_clocks() -> Result<()> {
    let fixture = fixture()?;
    fixture.write(
        "mod/bindings/voices.patch.sym",
        br#"script assets; use assets::VoiceBindings;
        pub fn patch(original: VoiceBindings) -> VoiceBindings {
            let mut changed=original; changed[100]="audio/sounds/replacement"; return changed;
        }"#,
    );
    fixture.publish(
        "mod",
        "audio/sounds/replacement/sound.jsonc",
        serde_json::json!({
        "kind":"voice","source":"audio/speech/skits/replacement.flac"}),
    );
    fixture.write("mod/audio/speech/skits/replacement.flac", &wave(24000, 32)?);
    let library = fixture.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    let captured = capture(&mut snapshot)?;
    assert_eq!(timing(&captured, 100)?, (32, 24021));
    assert_eq!(timing(&captured, 101)?, (16, 32028));
    assert_eq!(
        voice(&captured, 101)
            .voice
            .as_ref()
            .unwrap()
            .source_sample_rate,
        32000
    );
    assert_eq!(timing(&captured, 102)?, (1000, 32028));
    assert!(voice(&captured, 102).voice.is_none());
    assert!(
        !captured
            .definitions
            .get(captured.selected.as_ref().unwrap())?
            .allow_skip
    );
    fixture.write("mod/audio/speech/skits/replacement.flac", &wave(48000, 64)?);
    assert_eq!(voice(&capture(&mut snapshot)?, 100).frames, 32);
    assert_eq!(
        timing(&capture(&mut library.snapshot())?, 100)?,
        (64, 48042)
    );
    let files = crate::prepared::Files::from_snapshot(
        snapshot,
        || false,
        crate::diagnostics::Diagnostics::new(true),
    )?;
    assert_eq!(
        files.read("audio/speech/skits/replacement.flac")?.as_ref(),
        wave(24000, 32)?
    );
    let resident = document::read(&files)?;
    assert!(
        !resident
            .definitions
            .get(&document::Key::new("skits/arrival")?)?
            .allow_skip
    );
    assert!(
        resident.voices.is_empty(),
        "common metadata must not reload selected clocks"
    );
    assert!(files.keys().all(|path| !path.ends_with(".preload.json")));
    Ok(())
}

#[test]
fn silent_skit_can_be_voiced_by_changing_only_the_shared_mapping() -> Result<()> {
    let fixture = fixture()?;
    fs::create_dir(fixture.0.path().join("mod"))?;
    let library = fixture.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    assert!(voice(&capture(&mut snapshot)?, 102).voice.is_none());
    fixture.publish(
        "mod",
        "audio/sounds/silent/sound.jsonc",
        serde_json::json!({
        "kind":"voice","source":"audio/speech/skits/colette-001.flac"}),
    );
    fixture.write(
        "mod/audio/speech/skits/colette-001.flac",
        &wave(44100, 4410)?,
    );
    let fresh = capture(&mut fixture.open(&["mod"])?.snapshot())?;
    assert_eq!(timing(&fresh, 102)?, (4410, 44138));
    assert_eq!(
        voice(&fresh, 102).voice.as_ref().unwrap().path,
        "audio/speech/skits/colette-001.flac"
    );
    assert!(voice(&capture(&mut snapshot)?, 102).voice.is_none());
    assert_eq!(
        fresh.voices.len(),
        2,
        "the missing unselected FLAC is never opened"
    );
    Ok(())
}

#[test]
fn invalid_skit_replacements_and_cancellation_do_not_reuse_old_media() -> Result<()> {
    let fixture = fixture()?;
    let library = fixture.open(&[])?;
    assert!(document::capture_metadata(&mut library.snapshot(), &|| true).is_err());
    fixture.write("base/audio/speech/skits/line.flac", b"invalid FLAC");
    let error = format!("{:#}", capture(&mut library.snapshot()).unwrap_err());
    assert!(error.contains("audio/speech/skits/line.flac"), "{error}");
    Ok(())
}

#[test]
fn skit_dialogue_can_be_added_by_a_mod_without_changing_its_identity() -> Result<()> {
    let fixture = fixture()?;
    fs::create_dir(fixture.0.path().join("mod"))?;
    let mut held = fixture.open(&["mod"])?.snapshot();
    let key = document::Key::new("skits/arrival")?;
    assert!(
        capture(&mut held)?
            .definitions
            .get(&key)?
            .messages
            .is_none()
    );
    let path = "skits/arrival/messages.jsonc";
    fixture.write(&format!("mod/{path}"), br#"["", "New dialogue", ""]"#);
    fixture.publish(
        "mod",
        &key.entry_path(),
        serde_json::json!({
        "script":"skits/arrival/scenario.sym","messages":path,"allow_skip":false,
        "replay_order":1,"media":{"speed":1.000875}}),
    );
    assert!(
        capture(&mut held)?
            .definitions
            .get(&key)?
            .messages
            .is_none()
    );
    let mut fresh = fixture.open(&["mod"])?.snapshot();
    assert_eq!(
        capture(&mut fresh)?
            .definitions
            .get(&key)?
            .messages
            .as_deref(),
        Some(path)
    );
    let files = crate::prepared::Files::from_snapshot(
        fresh,
        || false,
        crate::diagnostics::Diagnostics::new(true),
    )?;
    assert_eq!(files.json::<Vec<String>>(path)?, ["", "New dialogue", ""]);
    let files = crate::prepared::Files::from_snapshot(
        held,
        || false,
        crate::diagnostics::Diagnostics::new(true),
    )?;
    assert!(
        document::read(&files)?
            .definitions
            .get(&key)?
            .messages
            .is_none()
    );
    assert!(!files.contains_key(path));
    fixture.write(&format!("mod/{path}"), b"malformed JSON");
    assert!(fixture.open(&["mod"]).is_err());
    Ok(())
}

#[test]
fn optional_dialogue_does_not_make_the_scenario_optional() -> Result<()> {
    let fixture = fixture()?;
    fs::remove_file(fixture.0.path().join("base/skits/arrival/scenario.sym"))?;
    let error = format!(
        "{:#}",
        capture(&mut fixture.open(&[])?.snapshot()).unwrap_err()
    );
    assert!(error.contains("skits/arrival/scenario.sym"), "{error}");
    Ok(())
}

#[test]
fn shared_skit_owners_keep_ids_and_allow_independent_mod_overrides() -> Result<()> {
    let fixture = fixture()?;
    fixture.publish(
        "base",
        "skits/another/skit.jsonc",
        serde_json::json!({
        "script":"skits/arrival/scenario.sym"}),
    );
    fixture.publish(
        "base",
        "bindings/skits.jsonc",
        serde_json::json!({"1":"skits/arrival","2":"skits/another"}),
    );
    fs::create_dir(fixture.0.path().join("mod"))?;
    let mut held = fixture.open(&["mod"])?.snapshot();
    let shared = document::capture_metadata(&mut held, &|| false)?;
    let first = shared.native_skit(1)?;
    let second = shared.native_skit(2)?;
    assert_ne!(first, second);
    assert_eq!(
        shared.definitions.get(first)?.script,
        shared.definitions.get(second)?.script
    );
    assert!(
        !shared.definitions.get(first)?.allow_skip && shared.definitions.get(second)?.allow_skip
    );
    fixture.publish(
        "mod",
        "skits/another/skit.jsonc",
        serde_json::json!({
        "script":"skits/another/scenario.sym","messages":"skits/another/messages.jsonc"}),
    );
    fixture.write("mod/skits/another/scenario.sym", b"replacement source");
    fixture.write("mod/skits/another/messages.jsonc", br#"["Hello"]"#);
    let fresh = document::capture_metadata(&mut fixture.open(&["mod"])?.snapshot(), &|| false)?;
    assert_eq!(
        fresh.definitions.get(first)?.script,
        "skits/arrival/scenario.sym"
    );
    assert_eq!(
        fresh.definitions.get(second)?.script,
        "skits/another/scenario.sym"
    );
    assert!(fresh.definitions.get(first)?.messages.is_none());
    assert_eq!(
        fresh.definitions.get(second)?.messages.as_deref(),
        Some("skits/another/messages.jsonc")
    );
    assert_eq!(
        document::capture_metadata(&mut held, &|| false)?
            .definitions
            .get(second)?
            .script,
        "skits/arrival/scenario.sym"
    );
    Ok(())
}

#[test]
fn skit_field_keys_survive_binding_reordering_and_retained_snapshots() -> Result<()> {
    let fixture = fixture()?;
    let key = document::Key::new("skits/arrival")?;
    fixture.publish(
        "base",
        &key.entry_path(),
        serde_json::json!({
        "title":"Arrival","script":"skits/arrival/scenario.sym",
        "notification":{"trigger":"entry","location":{"field":"fields/house-of-salvation"},
            "condition":{"fields":["fields/house-of-salvation","fields/another-place"]}}}),
    );
    let mut retained = fixture.open(&[])?.snapshot();
    let old = document::capture_metadata(&mut retained, &|| false)?;
    fixture.publish(
        "mod",
        FIELDS,
        serde_json::json!({"81":"fields/another-place","82":"fields/house-of-salvation"}),
    );
    let current = document::capture_metadata(&mut fixture.open(&["mod"])?.snapshot(), &|| false)?;
    for catalog in [
        &old,
        &current,
        &document::capture_metadata(&mut retained, &|| false)?,
    ] {
        let notification = catalog
            .definitions
            .get(&key)?
            .notification
            .as_ref()
            .unwrap();
        assert!(
            matches!(&notification.location,document::Location::Map(field) if field.as_str()=="fields/house-of-salvation")
        );
        assert!(
            matches!(&notification.condition,document::Condition::Fields(fields)
            if fields.iter().map(|key|key.as_str()).collect::<Vec<_>>()==["fields/house-of-salvation","fields/another-place"])
        );
    }
    fs::remove_file(
        fixture
            .0
            .path()
            .join("base/fields/house-of-salvation/field.jsonc"),
    )?;
    let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
    assert!(error.contains("fields/house-of-salvation"), "{error}");
    Ok(())
}
