use super::*;
use crate::skit::{SkitCatalog, SkitMedia, document};

fn wave(rate: u32, frames: u32) -> Result<Vec<u8>> {
    resonance_formats::flac::encode(1, rate, &vec![123; frames as usize], None)
}

const SCRIPT: &str = "skits/arrival/scenario.sym";
const LINE: &str = "audio/speech/skits/line.flac";
const REPLACEMENT: &str = "audio/speech/skits/replacement.flac";

fn script(f: &Fixture, imports: &str, task: &str) {
    f.put(
        "base",
        SCRIPT,
        format!(
            "script scenario;
        {imports}
        events {{ entry entry; auxiliary messages; }}
        task entry() {{ {task} end; }}
        messages: data {{ word(0); word(0); }}"
        ),
    );
}

fn silence(frames: u32, rate: u32) -> Value {
    json!({"silence":{"frames":frames,"sample_rate":rate,"channels":1}})
}

fn fixture() -> Result<Fixture> {
    let f = Fixture::new();
    let fields = [(81, "house-of-salvation"), (82, "another-place")];
    f.fields(&fields);
    crate::check::install! { f, "base";
        document::BINDINGS => json {"1":"skits/arrival"};
        "skits/arrival/skit.jsonc" => json {
            "script":SCRIPT,"allow_skip":false,"replay_order":1,"speed":1.000875
        };
        "bindings/voices.jsonc" => json {
            "100":"audio/sounds/line","101":"audio/sounds/line",
            "102":"audio/sounds/silent","999":"audio/sounds/unselected"
        };
        LINE => bytes(wave(32000,16)?);
    }
    f.voice("base", "line", LINE);
    f.voice("base", "silent", silence(1000, 32000));
    f.voice("base", "unselected", "unselected-missing.flac");
    script(
        &f,
        "",
        "native::play_voice(100); native::play_voice(101); native::play_voice(102);",
    );
    Ok(f)
}

fn metadata(snapshot: &mut Snapshot) -> Result<SkitCatalog> {
    document::capture(snapshot, &|| false)
}

fn capture(snapshot: &mut Snapshot) -> Result<SkitCatalog> {
    let key = document::Key::new("skits/arrival")?;
    Ok(document::capture_scenario(snapshot, &key, &|| false)?.0)
}
fn voice(catalog: &SkitCatalog, selector: u32) -> &SkitMedia {
    &catalog.voices[catalog.voice_bindings.target(selector).unwrap()]
}
/// Playback clocks may be silent or override the recording's own sample rate.
fn timing(catalog: &SkitCatalog, selector: u32) -> (u32, u32, Option<u32>) {
    let media = voice(catalog, selector);
    let recorded = media.recording.as_ref().map(|_| media.source.sample_rate);
    (media.source.frames, media.playback_rate, recorded)
}

crate::scenarios! {
    setup { let fixture = fixture()?; }

    skit_media_uses_current_pcm_and_merged_mappings_with_shared_silent_clocks {
        fixture.change(
            "mod",
            "bindings/voices.patch.sym",
            "VoiceBindings",
            r#"value[100]="audio/sounds/replacement";"#,
        );
        fixture.voice("mod", "replacement", REPLACEMENT);
        fixture.put("mod", REPLACEMENT, wave(24000,32)?);
        let library = fixture.open(&["mod"])?;
        let mut snapshot = library.snapshot();
        let captured = capture(&mut snapshot)?;
        // A named selector stays named in memory until a numeric selector replaces it.
        script(&fixture, r#"asset Line: Sound = "audio/sounds/replacement";"#, r#"
            result = (memory::i32[0x0808] = Line);
            if (memory::i32[0x080c]) { native::play_voice("audio/sounds/replacement"); }
            native::play_voice(memory::i32[0x0808]);
            result = (memory::i32[0x0808] = 102);
            native::play_voice(memory::i32[0x0808]);
        "#);
        let named = capture(&mut library.snapshot())?;
        assert_eq!(named.voices.len(), 2);
        for skit in [&named, &captured] {
            assert_eq!(timing(skit, 100), (32, 24021, Some(24000)));
            assert_eq!(timing(skit, 102), (1000, 32028, None));
        }
        assert_eq!(timing(&captured, 101), (16, 32028, Some(32000)));
        let selected = captured.selected.as_ref().unwrap();
        assert!(!captured.definitions.get(selected)?.allow_skip);
        fixture.put("mod", REPLACEMENT, wave(48000, 64)?);
        assert_eq!(voice(&capture(&mut snapshot)?, 100).source.frames, 32);
        let refreshed = capture(&mut library.snapshot())?;
        assert_eq!(timing(&refreshed, 100), (64, 48042, Some(48000)));
        let files = prepare(snapshot, true)?;
        assert_eq!(files.read(REPLACEMENT)?.as_ref(), wave(24000, 32)?);
        let resident = document::read(&files)?;
        let arrival = document::Key::new("skits/arrival")?;
        crate::observe!("skit metadata";
            !resident.definitions.get(&arrival)?.allow_skip;
            resident.voices.is_empty(),"common metadata must not reload selected clocks";
            files.keys().all(|path|!path.ends_with(".preload.json"));
        );
    }

    silent_skit_can_be_voiced_by_changing_only_the_shared_mapping {
        fs::create_dir(fixture.path("mod"))?;
        let library = fixture.open(&["mod"])?;
        let mut snapshot = library.snapshot();
        assert!(voice(&capture(&mut snapshot)?, 102).recording.is_none());
        let path = "audio/speech/skits/colette-001.flac";
        fixture.voice("mod","silent",path);
        fixture.put("mod",path,wave(44100,4410)?);
        let fresh = capture(&mut fixture.snapshot(&["mod"])?)?;
        crate::observe!("replacement and retained recordings";
            timing(&fresh, 102) => (4410, 44138, Some(44100));
            voice(&fresh, 102).recording.as_deref() => Some(path);
            voice(&capture(&mut snapshot)?, 102).recording.is_none();
            fresh.voices.len() => 2, "the missing unselected FLAC is never opened";
        );
    }
}

#[test]
fn skit_voice_selectors_share_localized_recordings_and_silence_clocks() -> Result<()> {
    let f = fixture()?;
    f.write("base/ui/sign.bin", b"Shop");
    f.write("base/localization/french/ui/sign.bin", b"Boutique");
    for name in ["line", "silent"] {
        f.voice("base", name, format!("audio/sounds#{name}"));
    }
    crate::check::install! { f, "base";
        "media/audio/sounds/line.flac" => bytes(wave(32000, 16)?);
        "localization/japanese/media/audio/sounds/silent.flac" => bytes(wave(48000, 64)?);
        "voices.collection.jsonc" => json {
            "audio/sounds#silent":silence(1000,32000),
            "localization/japanese/audio/sounds#line":silence(500,16000)
        };
    }

    let mods = f.packages(["dub"])?;
    crate::check::install! { f, "dub";
        "localization/japanese/media/audio/sounds/line.flac" => bytes(wave(24000, 32)?);
        "localization/japanese/audio/sounds/silent/sound.jsonc" => json {"/sample_rate":16000};
    }
    let line = (16, 32028, Some(32000));
    let silent = (1000, 32028, None);
    let japanese = (64, 48042, Some(48000));
    let replacement = (32, 24021, Some(24000));
    let retimed = (64, 16014, Some(48000));
    for (audio, layers, first, second) in [
        ("english", mods.as_slice(), line, silent),
        ("japanese", &[][..], (500, 16014, None), japanese),
        ("japanese", mods.as_slice(), replacement, retimed),
    ] {
        let library = f.localized(layers, "french", audio)?;
        let mut snapshot = library.snapshot();
        snapshot.verify("ui/sign.bin", 32, b"Boutique")?;
        let skit = capture(&mut snapshot)?;
        let bindings = &skit.voice_bindings;
        assert_eq!(bindings.target(100)?, bindings.target(101)?);
        assert_eq!(bindings.target(100)?.as_str(), "audio/sounds/line");
        assert_eq!(bindings.target(102)?.as_str(), "audio/sounds/silent");
        for (selector, expected) in [(100, first), (101, first), (102, second)] {
            assert_eq!(
                timing(&skit, selector),
                expected,
                "{audio} {layers:?} voice {selector}"
            );
        }
    }
    Ok(())
}

crate::scenarios! {
    setup { let fixture = fixture()?; }

    invalid_skit_replacements_and_cancellation_do_not_reuse_old_media {
        let library = fixture.open(&[])?;
        assert!(document::capture(&mut library.snapshot(), &|| true).is_err());
        let mut active = library.snapshot();
        let original = capture(&mut active)?;
        let files = Arc::new(prepare(active, false)?);
        let source = files.read(SCRIPT)?;
        script(&fixture, "", "");
        let mut replay = library.snapshot();
        replay.reuse(files.clone())?;
        assert!(capture(&mut replay)?.voices.is_empty());
        assert_eq!(original.voices.len(), 2);
        fixture.put("base", SCRIPT, &source);

        fixture.put("base", LINE, b"invalid FLAC");
        expect_failure(capture(&mut library.snapshot()), &[LINE]);
    }

    skit_dialogue_patches_reload_with_the_program {
        let key = document::Key::new("skits/arrival")?;
        let source = r#"script scenario;
events { entry entry; auxiliary lines; }
task entry() { native::set_skit_subtitle(1, -1, greeting); end; }
lines: messages32 {
    greeting = j"Hello\0";
    reply = j"Hi\0";
}
"#;
        fixture.put("base", SCRIPT, source);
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
        fixture.put("last", path, b"replacement source");
        let replaced = fixture.open(&["mod", "last"])?;
        assert!(replaced.overrides().any(|entry| {
            entry.path == path && entry.previous == "mod" && entry.replacement == "last"
        }));
        replaced
            .snapshot()
            .verify(path, 4096, b"replacement source")?;
    }

    missing_skit_script_fails_preparation {
        fs::remove_file(fixture.path("base/skits/arrival/scenario.sym"))?;
        expect_failure(capture(&mut fixture.snapshot(&[])?), &[SCRIPT]);
    }

    shared_skit_owners_keep_ids_and_allow_independent_mod_overrides {
        let other = "skits/another/skit.jsonc";
        crate::check::install! { fixture, "base";
            other => json {"script":SCRIPT};
            document::BINDINGS => json {"1":"skits/arrival","2":"skits/another"};
        }
        fs::create_dir(fixture.path("mod"))?;
        let mut held = fixture.snapshot(&["mod"])?;
        let shared = metadata(&mut held)?;
        let first = shared.native_skit(1)?;
        let second = shared.native_skit(2)?;
        let first_definition = shared.definitions.get(first)?;
        let second_definition = shared.definitions.get(second)?;
        crate::observe!("two owners for one script";
            first!=second;
            first_definition.script => second_definition.script;
            !first_definition.allow_skip;
            second_definition.allow_skip;
        );
        let replacement = "skits/another/scenario.sym";
        fixture.publish("mod", other, json!({"script":replacement}));
        fixture.put("mod", replacement, "replacement source");
        let fresh = metadata(&mut fixture.snapshot(&["mod"])?)?;
        assert_eq!(fresh.definitions.get(first)?.script, SCRIPT);
        assert_eq!(fresh.definitions.get(second)?.script, replacement);
        let retained = metadata(&mut held)?;
    } => [retained.definitions.get(second)?.script => SCRIPT];

    skit_field_keys_survive_binding_reordering_and_retained_snapshots {
        let key = document::Key::new("skits/arrival")?;
        fixture.base(
            &key.entry_path(),
            json!({
            "title":"Arrival","script":"skits/arrival/scenario.sym",
            "notification":{"trigger":"entry","condition":{"all":[
                {"fields":["fields/house-of-salvation"]},
                {"fields":["fields/house-of-salvation","fields/another-place"]}
            ]}}}),
        );
        let mut retained = fixture.snapshot(&[])?;
        let old = metadata(&mut retained)?;
        fixture.field_bindings("mod", &[(81, "another-place"), (82, "house-of-salvation")]);
        let current = metadata(&mut fixture.snapshot(&["mod"])?)?;
        for catalog in [&old, &current, &metadata(&mut retained)?] {
            use document::Condition::{All, Fields};
            let definition = catalog.definitions.get(&key)?;
            let notification = definition.notification.as_ref().unwrap();
            let All(conditions) = &notification.condition else {
                panic!("missing skit conditions")
            };
            let [Fields(required), Fields(allowed)] = conditions.as_slice() else {
                panic!("missing named fields")
            };
            let fields = |keys: &[crate::field::document::Key]| {
                keys.iter().map(ToString::to_string).collect::<Vec<_>>()
            };
            crate::observe!("named skit fields";
                fields(required) => ["fields/house-of-salvation"];
                fields(allowed) => ["fields/house-of-salvation","fields/another-place"];
            );
        }
        fs::remove_file(fixture.path("base/fields/house-of-salvation/field.jsonc"))?;
        fixture.rejects(&["mod"], &["fields/house-of-salvation"]);
    }
}
