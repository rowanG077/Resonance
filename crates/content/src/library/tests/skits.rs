use super::*;
use crate::skit::{SkitCatalog, SkitMedia, document};

fn wave(rate: u32, frames: u32) -> Result<Vec<u8>> {
    resonance_formats::flac::encode(1, rate, &vec![123; frames as usize], None)
}

const SCRIPT: &str = "skits/arrival/scenario.sym";
const LINE: &str = "audio/speech/skits/line.flac";
const REPLACEMENT: &str = "audio/speech/skits/replacement.flac";

fn recording(
    f: &Fixture,
    layer: &str,
    name: &str,
    path: &str,
    rate: u32,
    frames: u32,
) -> Result<()> {
    f.publish(
        layer,
        &format!("audio/sounds/{name}/sound.jsonc"),
        json!({"kind":"voice","source":path}),
    );
    f.write(&format!("{layer}/{path}"), wave(rate, frames)?);
    Ok(())
}

fn silence(frames: u32, rate: u32) -> Value {
    json!({"silence":{"frames":frames,"sample_rate":rate,"channels":1}})
}

fn fixture() -> Result<Fixture> {
    let f = Fixture::new();
    let fields = [(81, "house-of-salvation"), (82, "another-place")];
    for (_, name) in fields {
        f.field("base", name);
    }
    f.field_bindings("base", &fields);
    f.documents("base", json!({
        (document::BINDINGS): {"1":"skits/arrival"},
        "skits/arrival/skit.jsonc": {
            "script":SCRIPT,"allow_skip":false,"replay_order":1,"media":{"speed":1.000875}
        },
        "bindings/voices.jsonc": {
            "100":"audio/sounds/line","101":"audio/sounds/line",
            "102":"audio/sounds/silent","999":"audio/sounds/unselected"
        },
        "audio/sounds/silent/sound.jsonc": {"kind":"voice","source":silence(1000,32000)},
        "audio/sounds/unselected/sound.jsonc": {"kind":"voice","source":"unselected-missing.flac"}
    }));
    f.write(&format!("base/{SCRIPT}"), "script scenario;
        events { entry entry; auxiliary messages; }
        task entry() { native::play_voice(100); native::play_voice(101); native::play_voice(102); end; }
        messages: data { word(0); word(0); }");
    recording(&f, "base", "line", LINE, 32000, 16)?;
    Ok(f)
}

fn capture(snapshot: &mut Snapshot) -> Result<SkitCatalog> {
    let key = document::Key::new("skits/arrival")?;
    Ok(document::capture_scenario(snapshot, &key, &|| false)?.0)
}
fn voice(catalog: &SkitCatalog, selector: u32) -> &SkitMedia {
    &catalog.voices[catalog.voice_bindings.target(selector).unwrap()]
}
/// Playback clocks may be silent or override the recording's own sample rate.
fn timing(catalog: &SkitCatalog, selector: u32) -> Result<(u32, u32, Option<u32>)> {
    let voice = voice(catalog, selector);
    let speed = &catalog
        .definitions
        .get(catalog.selected.as_ref().unwrap())?
        .media;
    let recording = voice.voice.as_ref().map(|line| line.source_sample_rate);
    Ok((
        voice.frames,
        speed.playback_rate(voice.sample_rate)?,
        recording,
    ))
}

#[test]
fn skit_media_uses_current_pcm_and_merged_mappings_with_shared_silent_clocks() -> Result<()> {
    let fixture = fixture()?;
    fixture.patch(
        "mod",
        "bindings/voices.patch.sym",
        "VoiceBindings",
        r#"
        let mut changed=original; changed[100]="audio/sounds/replacement"; return changed;
    "#,
    );
    recording(&fixture, "mod", "replacement", REPLACEMENT, 24000, 32)?;
    let library = fixture.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    let captured = capture(&mut snapshot)?;
    // A named selector stays named in memory until a numeric selector replaces it.
    fixture.write(
        &format!("base/{SCRIPT}"),
        br#"script scenario;
        asset Line: Sound = "audio/sounds/replacement";
        events { entry entry; auxiliary messages; }
        task entry() {
            result = (memory::i32[0x0808] = Line);
            if (memory::i32[0x080c]) { native::play_voice("audio/sounds/replacement"); }
            native::play_voice(memory::i32[0x0808]);
            result = (memory::i32[0x0808] = 102);
            native::play_voice(memory::i32[0x0808]);
            end;
        }
        messages: data { word(0); word(0); }"#,
    );
    let named = capture(&mut library.snapshot())?;
    assert_eq!(named.voices.len(), 2);
    for skit in [&named, &captured] {
        assert_eq!(timing(skit, 100)?, (32, 24021, Some(24000)));
        assert_eq!(timing(skit, 102)?, (1000, 32028, None));
    }
    assert_eq!(timing(&captured, 101)?, (16, 32028, Some(32000)));
    let selected = captured.selected.as_ref().unwrap();
    assert!(!captured.definitions.get(selected)?.allow_skip);
    fixture.write(&format!("mod/{REPLACEMENT}"), wave(48000, 64)?);
    assert_eq!(voice(&capture(&mut snapshot)?, 100).frames, 32);
    let refreshed = capture(&mut library.snapshot())?;
    assert_eq!(timing(&refreshed, 100)?, (64, 48042, Some(48000)));
    let files = prepare(snapshot, true)?;
    assert_eq!(files.read(REPLACEMENT)?.as_ref(), wave(24000, 32)?);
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
    fs::create_dir(fixture.path("mod"))?;
    let library = fixture.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    assert!(voice(&capture(&mut snapshot)?, 102).voice.is_none());
    let path = "audio/speech/skits/colette-001.flac";
    recording(&fixture, "mod", "silent", path, 44100, 4410)?;
    let fresh = capture(&mut fixture.open(&["mod"])?.snapshot())?;
    assert_eq!(timing(&fresh, 102)?, (4410, 44138, Some(44100)));
    assert_eq!(voice(&fresh, 102).voice.as_ref().unwrap().path, path);
    assert!(voice(&capture(&mut snapshot)?, 102).voice.is_none());
    assert_eq!(
        fresh.voices.len(),
        2,
        "the missing unselected FLAC is never opened"
    );
    Ok(())
}

#[test]
fn skit_voice_selectors_share_localized_recordings_and_silence_clocks() -> Result<()> {
    let f = fixture()?;
    f.write("base/ui/sign.bin", b"Shop");
    f.write("base/localization/french/ui/sign.bin", b"Boutique");
    for name in ["line", "silent"] {
        f.publish(
            "base",
            &format!("audio/sounds/{name}/sound.jsonc"),
            json!({"kind":"voice","source":format!("audio/sounds#{name}")}),
        );
    }
    f.write("base/media/audio/sounds/line.flac", wave(32000, 16)?);
    f.write(
        "base/localization/japanese/media/audio/sounds/silent.flac",
        wave(48000, 64)?,
    );
    f.publish(
        "base",
        "voices.collection.jsonc",
        json!({
            "audio/sounds#silent":silence(1000,32000),
            "localization/japanese/audio/sounds#line":silence(500,16000)
        }),
    );

    let mods = f.packages(["dub"])?;
    f.write(
        "dub/localization/japanese/media/audio/sounds/line.flac",
        wave(24000, 32)?,
    );
    f.publish(
        "dub",
        "localization/japanese/audio/sounds/silent/sound.jsonc",
        json!({"/sample_rate":16000}),
    );
    for (audio, layers, first, second) in [
        (
            "english",
            mods.as_slice(),
            (16, 32028, Some(32000)),
            (1000, 32028, None),
        ),
        (
            "japanese",
            &[][..],
            (500, 16014, None),
            (64, 48042, Some(48000)),
        ),
        (
            "japanese",
            mods.as_slice(),
            (32, 24021, Some(24000)),
            (64, 16014, Some(48000)),
        ),
    ] {
        let library = Library::open_paths_with_languages(&f.path("base"), layers, "french", audio)?;
        let mut snapshot = library.snapshot();
        assert_eq!(&*snapshot.read("ui/sign.bin", 32)?, b"Boutique");
        let skit = capture(&mut snapshot)?;
        let bindings = &skit.voice_bindings;
        assert_eq!(bindings.target(100)?, bindings.target(101)?);
        assert_eq!(bindings.target(100)?.as_str(), "audio/sounds/line");
        assert_eq!(bindings.target(102)?.as_str(), "audio/sounds/silent");
        for (selector, expected) in [(100, first), (101, first), (102, second)] {
            assert_eq!(
                timing(&skit, selector)?,
                expected,
                "{audio} {layers:?} voice {selector}"
            );
        }
    }
    Ok(())
}

#[test]
fn invalid_skit_replacements_and_cancellation_do_not_reuse_old_media() -> Result<()> {
    let fixture = fixture()?;
    let library = fixture.open(&[])?;
    assert!(document::capture_metadata(&mut library.snapshot(), &|| true).is_err());
    let mut active = library.snapshot();
    let original = capture(&mut active)?;
    let files = Arc::new(prepare(active, false)?);
    let source = files.read(SCRIPT)?;
    fixture.write(
        &format!("base/{SCRIPT}"),
        b"script scenario;
        events { entry entry; auxiliary messages; }
        task entry() { end; }
        messages: data { word(0); word(0); }",
    );
    let mut replay = library.snapshot();
    replay.reuse(files.clone())?;
    assert!(capture(&mut replay)?.voices.is_empty());
    assert_eq!(original.voices.len(), 2);
    fixture.write(&format!("base/{SCRIPT}"), &source);

    fixture.write(&format!("base/{LINE}"), b"invalid FLAC");
    expect_failure(capture(&mut library.snapshot()), &[LINE]);
    Ok(())
}

#[test]
fn skit_dialogue_patches_reload_with_the_program() -> Result<()> {
    let fixture = fixture()?;
    let key = document::Key::new("skits/arrival")?;
    let source = r#"script scenario;
events { entry entry; auxiliary lines; }
task entry() { native::set_skit_subtitle(1, -1, greeting); end; }
lines: messages32 {
    greeting = j"Hello\0";
    reply = j"Hi\0";
}
"#;
    fixture.write(&format!("base/{SCRIPT}"), source);
    let edit = |text| fixture.diff("mod", SCRIPT, source, &source.replace("Hello", text));
    edit("Bonjour");
    let library = fixture.open(&["mod"])?;
    let load = || document::capture_scenario(&mut library.snapshot(), &key, &|| false);
    let (_, first) = load()?;
    edit("A longer greeting");
    let (_, next) = load()?;
    assert_eq!(first.string(0).as_deref(), Some("Bonjour"));
    assert_eq!(next.string(0).as_deref(), Some("A longer greeting"));
    assert_eq!(next.string(1).as_deref(), Some("Hi"));
    let path = SCRIPT;
    fixture.write(&format!("last/{path}"), b"replacement source");
    let replaced = fixture.open(&["mod", "last"])?;
    assert!(replaced.overrides().any(|entry| {
        entry.path == path && entry.previous == "mod" && entry.replacement == "last"
    }));
    assert_eq!(
        &*replaced.snapshot().read(path, 4096)?,
        b"replacement source"
    );
    Ok(())
}

#[test]
fn missing_skit_script_fails_preparation() -> Result<()> {
    let fixture = fixture()?;
    fs::remove_file(fixture.path("base/skits/arrival/scenario.sym"))?;
    expect_failure(capture(&mut fixture.open(&[])?.snapshot()), &[SCRIPT]);
    Ok(())
}

#[test]
fn shared_skit_owners_keep_ids_and_allow_independent_mod_overrides() -> Result<()> {
    let fixture = fixture()?;
    let other = "skits/another/skit.jsonc";
    fixture.documents(
        "base",
        json!({
            (other): {"script":SCRIPT},
            (document::BINDINGS): {"1":"skits/arrival","2":"skits/another"}
        }),
    );
    fs::create_dir(fixture.path("mod"))?;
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
    let replacement = "skits/another/scenario.sym";
    fixture.publish("mod", other, json!({"script":replacement}));
    fixture.write(&format!("mod/{replacement}"), "replacement source");
    let fresh = document::capture_metadata(&mut fixture.open(&["mod"])?.snapshot(), &|| false)?;
    assert_eq!(fresh.definitions.get(first)?.script, SCRIPT);
    assert_eq!(fresh.definitions.get(second)?.script, replacement);
    let retained = document::capture_metadata(&mut held, &|| false)?;
    assert_eq!(retained.definitions.get(second)?.script, SCRIPT);
    Ok(())
}

#[test]
fn skit_field_keys_survive_binding_reordering_and_retained_snapshots() -> Result<()> {
    let fixture = fixture()?;
    let key = document::Key::new("skits/arrival")?;
    fixture.publish(
        "base",
        &key.entry_path(),
        json!({
        "title":"Arrival","script":"skits/arrival/scenario.sym",
        "notification":{"trigger":"entry","location":{"field":"fields/house-of-salvation"},
            "condition":{"fields":["fields/house-of-salvation","fields/another-place"]}}}),
    );
    let mut retained = fixture.open(&[])?.snapshot();
    let old = document::capture_metadata(&mut retained, &|| false)?;
    fixture.field_bindings("mod", &[(81, "another-place"), (82, "house-of-salvation")]);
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
    fs::remove_file(fixture.path("base/fields/house-of-salvation/field.jsonc"))?;
    fixture.rejects(&["mod"], &["fields/house-of-salvation"]);
    Ok(())
}
