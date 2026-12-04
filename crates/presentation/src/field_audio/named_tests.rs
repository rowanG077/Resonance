use super::*;
use resonance_content::{
    field_audio::document,
    library::{Library, Mod},
};
use serde_json::json;

pub(super) fn flac(values: &[i16], rate: u32) -> Result<Vec<u8>> {
    resonance_asset_writer::flac::encode(1, rate, values, None)
}

pub(super) fn looped_flac(values: &[i16], rate: u32) -> Result<Vec<u8>> {
    resonance_asset_writer::flac::encode(1, rate, values, Some(0..values.len() as u32))
}

pub(super) fn write(root: &Path, path: &str, bytes: &[u8]) -> Result<()> {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, bytes)?;
    Ok(())
}

pub(super) fn music_key() -> resonance_content::music::Key {
    resonance_content::music::Key::new("audio/music/test-song").unwrap()
}

pub(super) fn sound_key(id: u32) -> resonance_content::sound::Key {
    resonance_content::sound::Key::new(match id {
        3 => "audio/sounds/test-cue",
        65543 => "audio/sounds/archive-a",
        131079 => "audio/sounds/archive-b",
        42 => "audio/sounds/skit-arrival",
        43 => "audio/sounds/skit-pause",
        _ => panic!("unknown fixture selector"),
    })
    .unwrap()
}

pub(super) fn fixture() -> Result<tempfile::TempDir> {
    let root = tempfile::tempdir()?;
    let (resources, score, tables) =
        test_score_data(resonance_audio::data::ScoreOrigin::SoundEffect);
    let program = resonance_audio::package::editable::Program {
        programs: resources.programs,
        samples: BTreeMap::from([(
            1,
            resonance_audio::package::editable::Sample {
                silence: None,
                path: "audio/instruments/test.flac".into(),
                key: 60,
                loop_start: 0,
                loop_length: 0,
            },
        )]),
        score,
        tables,
        reverbs: None,
    };
    for (path, value) in [
        (
            resonance_audio::effect::recipe::TABLES,
            serde_json::to_value(&program.tables)?,
        ),
        (
            resonance_content::library::DESCRIPTOR,
            serde_json::to_value(resonance_content::library::Descriptor {
                version: resonance_content::library::VERSION,
                game: resonance_content::library::GAME.into(),
            })?,
        ),
        ("bindings/fields.jsonc", json!({"330":"fields/iselia"})),
        (
            "fields/iselia/field.jsonc",
            json!({
                "script":"fields/iselia/scenario.sym", "messages":"fields/iselia/messages.jsonc",
                "scene":"fields/iselia/scene.jsonc", "collision":"fields/iselia/collision.jsonc",
                "actors":"fields/iselia/actors.jsonc", "audio":{
                    "music":["audio/music/test-song"], "effects":["audio/sounds/test-cue"],
                    "speech":[{"ids":["audio/sounds/archive-a"],"sample_rate":32028},{"ids":["audio/sounds/archive-b"]}]
                }, "movies":[]
            }),
        ),
        (document::MUSIC, json!({"7":"audio/music/test-song"})),
        (
            "audio/music/test-song/music.jsonc",
            json!({"file":"audio/music/test-song.flac"}),
        ),
        (document::EFFECTS, json!({"3":"audio/sounds/test-cue"})),
        (
            "audio/sounds/test-cue/sound.jsonc",
            json!({"kind":"effect","file":"audio/sounds/test-cue/recipe.jsonc"}),
        ),
        (
            "audio/sounds/archive-a/sound.jsonc",
            json!({"kind":"voice","source":"audio/speech/archive-a/line.flac"}),
        ),
        (
            "audio/sounds/archive-b/sound.jsonc",
            json!({"kind":"voice","source":"audio/speech/archive-b/line.flac"}),
        ),
        (
            "audio/sounds/test-cue/recipe.jsonc",
            serde_json::to_value(resonance_audio::effect::Definition::Synthesized(
                resonance_audio::effect::Recipe::from_program(&program)?,
            ))?,
        ),
        (
            document::SPEECH,
            json!({"65543":"audio/sounds/archive-a", "131079":"audio/sounds/archive-b"}),
        ),
        (
            resonance_content::field_audio::mix::PATH,
            json!({
                "reverbs": {
                    "field":{"coloration":0.5,"mix":0.5,"decay_seconds":1.,"damping":0.5,"predelay_seconds":0.},
                    "battle":{"coloration":0.5,"mix":0.5,"decay_seconds":2.,"damping":0.5,"predelay_seconds":0.}
                },
                "field_reverbs":{"auxiliary_a":"field","auxiliary_b":"field"},
                "battle_reverbs":{"auxiliary_a":"battle","auxiliary_b":"field"},
                "voice_gains":(0..128).map(|value| value as f32 / 127.).collect::<Vec<_>>()
            }),
        ),
    ] {
        write(root.path(), path, &serde_json::to_vec_pretty(&value)?)?;
    }
    write(
        root.path(),
        "audio/music/test-song.flac",
        &looped_flac(&[16384; 128], RATE)?,
    )?;
    write(
        root.path(),
        "audio/instruments/test.flac",
        &flac(&[16384], RATE)?,
    )?;
    write(
        root.path(),
        "audio/speech/archive-a/line.flac",
        &flac(&[12000], RATE)?,
    )?;
    write(
        root.path(),
        "audio/speech/archive-b/line.flac",
        &flac(&[6000], RATE)?,
    )?;
    Ok(root)
}

// The tests prepare the same field owner used by the real loading pipeline.
impl Cache {
    pub(super) fn capture_test_field(
        &mut self,
        path: &str,
        snapshot: &mut resonance_content::library::Snapshot,
        diagnostics: Diagnostics,
        cancelled: impl Fn() -> bool,
    ) -> Result<Arc<Assets>> {
        ensure!(!cancelled(), "audio preparation cancelled");
        let key = resonance_content::field::document::Key::new(
            path.strip_suffix("/field.jsonc")
                .context("field entry path")?,
        )?;
        let field = resonance_content::field::document::Definition::read(snapshot, &key)?;
        self.capture_named(&field.audio, snapshot, diagnostics, cancelled)
    }
}

pub(super) fn read_choices(root: &Path) -> Result<document::Definition> {
    let field: resonance_content::field::document::Definition =
        serde_json::from_slice(&fs::read(root.join("fields/iselia/field.jsonc"))?)?;
    Ok(field.audio)
}

pub(super) fn write_choices(root: &Path, audio: &document::Definition) -> Result<()> {
    let path = root.join("fields/iselia/field.jsonc");
    let mut field: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    field["audio"] = serde_json::to_value(audio)?;
    fs::write(path, serde_json::to_vec(&field)?)?;
    Ok(())
}

#[test]
fn inline_speech_edits_change_only_selected_clocks_and_reject_ambiguity() -> Result<()> {
    let root = fixture()?;
    let mut choices = document::Definition {
        speech: vec![document::Speech {
            ids: [sound_key(65543), sound_key(131079)].into(),
            sample_rate: Some(24000),
        }],
        ..Default::default()
    };
    write_choices(root.path(), &choices)?;
    let library = Library::open(root.path(), &[])?;
    let mut pinned = library.snapshot();
    let mut cache = Cache::default();
    let before = cache.capture_test_field(
        "fields/iselia/field.jsonc",
        &mut pinned,
        Diagnostics::new(true),
        || false,
    )?;
    assert!(before.named_recordings.is_empty());
    assert!(
        before
            .named_sounds
            .values()
            .all(|source| source.effect().is_none())
    );
    assert_eq!(
        before.named_sounds.keys().cloned().collect::<Vec<_>>(),
        [sound_key(65543), sound_key(131079)]
    );
    assert!(
        before
            .named_sounds
            .values()
            .all(|source| source.clip().is_some_and(|voice| voice.rate == 24000))
    );
    choices.speech = vec![document::Speech {
        ids: [sound_key(131079)].into(),
        sample_rate: None,
    }];
    write_choices(root.path(), &choices)?;
    let after = cache.capture_test_field(
        "fields/iselia/field.jsonc",
        &mut Library::open(root.path(), &[])?.snapshot(),
        Diagnostics::new(true),
        || false,
    )?;
    assert_eq!(
        after.named_sounds.keys().cloned().collect::<Vec<_>>(),
        [sound_key(131079)]
    );
    assert_eq!(after.native_voice(131079)?.rate, RATE);
    assert_eq!(
        cache
            .capture_test_field(
                "fields/iselia/field.jsonc",
                &mut pinned,
                Diagnostics::new(true),
                || false
            )?
            .native_voice(131079)?
            .rate,
        24000
    );
    choices.speech.push(document::Speech {
        ids: [sound_key(131079)].into(),
        sample_rate: Some(32028),
    });
    assert!(
        choices
            .resolve(&mut library.snapshot())
            .err()
            .context("duplicate voice was accepted")?
            .to_string()
            .contains("duplicate speech binding")
    );
    choices.speech.pop();
    choices.speech[0].sample_rate = Some(0);
    assert!(choices.resolve(&mut library.snapshot()).is_err());
    Ok(())
}

#[test]
fn silent_speech_keeps_timing_and_a_mod_can_replace_it_with_a_flac() -> Result<()> {
    let root = fixture()?;
    write(
        root.path(),
        "audio/sounds/archive-a/sound.jsonc",
        &serde_json::to_vec(&json!({
            "kind":"voice","source":{"silence":{"frames":64000,"sample_rate":32000,"channels":1}}
        }))?,
    )?;
    fs::remove_file(root.path().join("audio/speech/archive-a/line.flac"))?;
    let diagnostics = Diagnostics::default();
    let base = Library::open(root.path(), &[])?;
    let assets = Cache::default().capture_test_field(
        "fields/iselia/field.jsonc",
        &mut base.snapshot(),
        diagnostics.clone(),
        || false,
    )?;
    let pause = assets.native_voice(65543)?;
    assert!(pause.bytes.is_empty());
    assert_eq!((pause.sample_count(), pause.rate), (64000, 32028));
    assert_eq!(pause.sample(63999, 1, [1.; 2]), Some([0.; 2]));
    assert_eq!(pause.sample(64000, 1, [1.; 2]), None);
    assert!(diagnostics.entries().is_empty());

    let dub = tempfile::tempdir()?;
    write(
        dub.path(),
        "audio/sounds/archive-a/sound.jsonc",
        br#"{"kind":"voice","source":"audio/speech/dub.flac"}"#,
    )?;
    write(
        dub.path(),
        "audio/speech/dub.flac",
        &flac(&[12000; 8], 32000)?,
    )?;
    let modified = Library::open(
        root.path(),
        &[Mod {
            name: "dub".into(),
            root: dub.path().into(),
        }],
    )?;
    let assets = Cache::default().capture_test_field(
        "fields/iselia/field.jsonc",
        &mut modified.snapshot(),
        diagnostics.clone(),
        || false,
    )?;
    assert_eq!(assets.native_voice(65543)?.sample_count(), 8);
    assert_eq!(assets.native_voice(65543)?.value(0), 12000);
    assert_eq!(assets.native_voice(65543)?.rate, 32028);
    assert_eq!(assets.native_voice(131079)?.value(0), 6000);
    assert!(diagnostics.entries().is_empty());
    Ok(())
}

#[test]
fn missing_selected_media_is_fatal_and_capture_cancellation_is_not_swallowed() -> Result<()> {
    let root = fixture()?;
    let library = Library::open(root.path(), &[])?;
    fs::remove_file(root.path().join("audio/speech/archive-a/line.flac"))?;
    let diagnostics = Diagnostics::default();
    let error = Cache::default()
        .capture_test_field(
            "fields/iselia/field.jsonc",
            &mut library.snapshot(),
            diagnostics.clone(),
            || false,
        )
        .err()
        .context("missing selected speech was skipped")?;
    assert!(format!("{error:#}").contains("archive-a/line.flac"));
    let checks = std::cell::Cell::new(0);
    let diagnostics = Diagnostics::default();
    let result = Cache::default().capture_test_field(
        "fields/iselia/field.jsonc",
        &mut library.snapshot(),
        diagnostics.clone(),
        || {
            checks.set(checks.get() + 1);
            checks.get() >= 3
        },
    );
    let error = result.err().context("cancellation was swallowed")?;
    assert!(format!("{error:#}").contains("cancelled"));
    assert!(diagnostics.entries().is_empty());
    Ok(())
}

#[test]
fn named_skit_audio_joins_the_field_bank_and_uses_current_pcm() -> Result<()> {
    use resonance_content::skit::document as skits;
    let root = fixture()?;
    let skit_key = skits::Key::new("skits/arrival")?;
    let script = "skits/arrival/scenario.sym";
    for (path, value) in [
        (
            "skits/arrival/skit.jsonc",
            json!({"script":script,"media":{"speed":1.000875}}),
        ),
        (
            "audio/sounds/skit-arrival/sound.jsonc",
            json!({"kind":"voice","source":"audio/speech/skits/arrival.flac"}),
        ),
        (
            "audio/sounds/skit-pause/sound.jsonc",
            json!({"kind":"voice","source":{"silence":{"frames":2400,"sample_rate":24000,"channels":1}}}),
        ),
        (
            document::SPEECH,
            json!({"42":"audio/sounds/skit-arrival","43":"audio/sounds/skit-pause",
            "65543":"audio/sounds/archive-a","131079":"audio/sounds/archive-b"}),
        ),
    ] {
        write(root.path(), path, &serde_json::to_vec(&value)?)?;
    }
    write(
        root.path(),
        script,
        b"script scenario;
        events { entry entry; auxiliary messages; }
        task entry() { native::play_voice(42); native::play_voice(43); end; }
        messages: data { word(0); word(0); }",
    )?;
    let path = "audio/speech/skits/arrival.flac";
    write(root.path(), path, &flac(&[15000, 7500], 24000)?)?;
    let library = Library::open(root.path(), &[])?;
    let mut cache = Cache::default();
    let prepare = |cache: &mut Cache| -> Result<(Arc<Assets>, resonance_events::EventRuntime)> {
        let mut snapshot = library.snapshot();
        let mut assets = cache.capture_test_field(
            "fields/iselia/field.jsonc",
            &mut snapshot,
            Diagnostics::new(true),
            || false,
        )?;
        let program =
            resonance_content::scenario::capture_program(&mut snapshot, script, &|| false)?;
        let skits = Arc::new(skits::capture_selected(
            &mut snapshot,
            &skit_key,
            &program,
            &|| false,
        )?);
        cache.capture_skits(&mut assets, &skits, Vec::new(), &mut snapshot, &|| false)?;
        let resources = Arc::new(resonance_events::ResourceLibrary {
            library: Some(library.clone()),
            skits: Some(skits),
            ..Default::default()
        });
        let mut world = resonance_events::GameWorld::default();
        world.skit = Some(resonance_events::skit::Scene {
            definition: Some(skit_key.clone()),
            ..Default::default()
        });
        let events = resonance_events::EventRuntime::with_state(
            program,
            resources,
            world,
            Default::default(),
        )?;
        Ok((assets, events))
    };
    let applied_rate = |assets: &Arc<Assets>,
                        mut events: resonance_events::EventRuntime,
                        expected_rate|
     -> Result<()> {
        let (source, control) = assets.clone().session();
        let mut frames = source.decoder();
        let mut requested = false;
        for _ in 0..32 {
            for command in events.world.audio_commands.drain(..) {
                let selected = matches!(&command, AudioCommand::Named(NamedAudioCommand::Voice { sound, .. }) if sound == &sound_key(42));
                if let AudioCommand::Named(NamedAudioCommand::Voice { sample_rate, .. }) = &command
                {
                    if selected {
                        assert_eq!(*sample_rate, Some(expected_rate));
                    }
                }
                control.send(command)?;
                if selected {
                    requested = true;
                    break;
                }
            }
            if requested {
                break;
            }
            events.step()?;
        }
        ensure!(requested, "skit did not emit its selected recorded voice");
        assert!(
            frames.voice.is_none(),
            "enqueueing a voice must not apply it"
        );
        let clip = assets.native_voice(42)?;
        let end = (clip.sample_count() as u64 * u64::from(RATE)).div_ceil(u64::from(expected_rate));
        for frame in 0..end {
            let expected = clip
                .sample(
                    frame * u64::from(expected_rate),
                    RATE,
                    [std::f32::consts::FRAC_1_SQRT_2; 2],
                )
                .unwrap();
            assert_eq!(
                frames.frame()?.unwrap(),
                expected,
                "applied skit PCM frame {frame}"
            );
            let Some(FieldVoice {
                source: VoiceSource::Recorded(clip),
                frame: position,
                ..
            }) = &frames.voice
            else {
                anyhow::bail!("skit voice was not installed in the mixer")
            };
            assert_eq!(clip.rate, expected_rate);
            assert_eq!(*position, frame + 1);
        }
        assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        assert!(
            frames.voice.is_none(),
            "skit voice clock did not reach its real sample end"
        );
        Ok(())
    };
    let (first, first_events) = prepare(&mut cache)?;
    assert_eq!(first.native_voice(42)?.value(0), 15000);
    assert_eq!(first.native_voice(42)?.rate, 24000);
    assert_eq!(
        library
            .catalogue::<skits::Definition>()?
            .get(&skit_key)?
            .media
            .playback_rate(first.native_voice(42)?.rate)?,
        24021
    );
    applied_rate(&first, first_events, 24021)?;
    assert!(first.native_voice(43)?.bytes.is_empty());
    assert!(matches!(
        first.named_sounds.get(&sound_key(65543)),
        Some(PreparedSound::Stream(_))
    ));
    write(root.path(), path, &flac(&[4000, 2000, 1000], 48000)?)?;
    let (edited, edited_events) = prepare(&mut cache)?;
    assert_eq!(edited.native_voice(42)?.value(0), 4000);
    assert_eq!(edited.native_voice(42)?.sample_count(), 3);
    assert_eq!(edited.native_voice(42)?.rate, 48000);
    assert_eq!(
        library
            .catalogue::<skits::Definition>()?
            .get(&skit_key)?
            .media
            .playback_rate(edited.native_voice(42)?.rate)?,
        48042
    );
    applied_rate(&edited, edited_events, 48042)?;
    assert_eq!(first.native_voice(42)?.value(0), 15000);
    assert_eq!(
        first.native_voice(65543)?.bytes,
        edited.native_voice(65543)?.bytes
    );
    let diagnostics = Diagnostics::default();
    let mut snapshot = library.snapshot();
    let program = resonance_content::scenario::capture_program(&mut snapshot, script, &|| false)?;
    let skits = skits::capture_selected(&mut snapshot, &skit_key, &program, &|| false)?;
    let mut assets = Arc::new(Assets::silent(diagnostics.clone()));
    assert!(
        cache
            .capture_skits(&mut assets, &skits, Vec::new(), &mut snapshot, &|| true)
            .is_err()
    );
    assert!(diagnostics.entries().is_empty());
    Ok(())
}

#[test]
fn named_audio_edits_rates_lengths_and_scoped_mapping_mods_reach_playback() -> Result<()> {
    let root = fixture()?;
    let library = Library::open(root.path(), &[])?;
    let mut cache = Cache::default();
    let prepare = |cache: &mut Cache, library: &Library| {
        cache.capture_test_field(
            "fields/iselia/field.jsonc",
            &mut library.snapshot(),
            Diagnostics::new(true),
            || false,
        )
    };
    let before = prepare(&mut cache, &library)?;
    let before_program = before.native_sound(3)?.program().unwrap();
    let same = prepare(&mut cache, &library)?;
    let same_program = same.native_sound(3)?.program().unwrap();
    assert_eq!(
        before_program.resources().samples[&1].pcm,
        same_program.resources().samples[&1].pcm
    );
    assert_eq!(before.native_voice(65543)?.value(0), 12000);
    assert_eq!(before.native_voice(131079)?.value(0), 6000);
    assert_eq!(before.native_voice(65543)?.rate, 32028);
    write(
        root.path(),
        "audio/instruments/test.flac",
        &flac(&[8192, 4096], 22050)?,
    )?;
    write(
        root.path(),
        "audio/speech/archive-a/line.flac",
        &flac(&[5000, 4000, 3000], 22050)?,
    )?;
    let edited = prepare(&mut cache, &library)?;
    let edited_program = edited.native_sound(3)?.program().unwrap();
    assert_eq!(edited_program.resources().samples[&1].pcm, [8192, 4096]);
    assert_eq!(edited_program.resources().samples[&1].rate, 22050);
    assert_eq!(before_program.resources().samples[&1].pcm, [16384]);
    assert!(!Arc::ptr_eq(
        before.native_sound(3)?,
        edited.native_sound(3)?
    ));
    assert_eq!(edited.native_voice(65543)?.sample_count(), 3);
    assert_eq!(edited.native_voice(65543)?.rate, 32028);
    assert_eq!(
        before.native_voice(131079)?.bytes,
        edited.native_voice(131079)?.bytes
    );

    let overlay = tempfile::tempdir()?;
    write(
        overlay.path(),
        "audio/music/test-song/music.jsonc",
        br#"{"file":"audio/music/replacement.flac"}"#,
    )?;
    write(
        overlay.path(),
        "audio/music/replacement.flac",
        &flac(&[4000; 64], 48000)?,
    )?;
    let modded = Library::open(
        root.path(),
        &[Mod {
            name: "remix".into(),
            root: overlay.path().into(),
        }],
    )?;
    let mut snapshot = modded.snapshot();
    let changed = cache.capture_test_field(
        "fields/iselia/field.jsonc",
        &mut snapshot,
        Diagnostics::new(true),
        || false,
    )?;
    let music = music_key();
    let first = changed.named_recordings[&music]
        .start()?
        .next_frame()?
        .unwrap();
    assert_eq!(first, [4000. * std::f32::consts::FRAC_1_SQRT_2; 2]);
    assert!(
        snapshot
            .overrides()
            .iter()
            .any(|entry| entry.path == "audio/music/test-song/music.jsonc")
    );
    assert_eq!(
        prepare(&mut cache, &library)?.named_recordings[&music]
            .start()?
            .next_frame()?
            .unwrap(),
        [16384. * std::f32::consts::FRAC_1_SQRT_2; 2]
    );
    assert!(
        cache
            .capture_test_field(
                "fields/iselia/field.jsonc",
                &mut library.snapshot(),
                Diagnostics::default(),
                || true
            )
            .is_err()
    );

    // Exercise the public recorder's named field lookup and the actual mixer.
    let output = root.path().join("recording.wav");
    record_field_audio(
        root.path(),
        330,
        &output,
        320,
        &[(
            0,
            AudioCommand::Voice {
                resource: 65543,
                completion: None,
            },
        )],
        true,
        [127; 3],
    )?;
    let mut recording = hound::WavReader::open(output)?;
    assert!(
        recording
            .samples::<i16>()
            .any(|value| value.is_ok_and(|value| value != 0))
    );
    fs::remove_file(root.path().join("audio/instruments/test.flac"))?;
    let failure = prepare(&mut cache, &library)
        .err()
        .context("missing sample was hidden by a warm cache")?;
    assert!(format!("{failure:#}").contains("audio/instruments/test.flac"));
    Ok(())
}

#[test]
fn ordinary_flac_effect_mods_reach_field_cues_and_keep_prepared_snapshots() -> Result<()> {
    let root = fixture()?;
    let overlay = tempfile::tempdir()?;
    write(
        overlay.path(),
        "audio/sounds/test-cue/sound.jsonc",
        br#"{"kind":"effect","file":"audio/effects/door-close.flac"}"#,
    )?;
    write(
        overlay.path(),
        "audio/effects/door-close.flac",
        &flac(&[10000; 64], RATE)?,
    )?;
    let library = Library::open(
        root.path(),
        &[Mod {
            name: "door-recording".into(),
            root: overlay.path().into(),
        }],
    )?;
    let mut cache = Cache::default();
    let mut snapshot = library.snapshot();
    let before = cache.capture_test_field(
        "fields/iselia/field.jsonc",
        &mut snapshot,
        Diagnostics::new(true),
        || false,
    )?;
    assert!(before.native_sound(3)?.program().is_none());
    let render = |assets: &Arc<Assets>| -> Result<[f32; 2]> {
        let (audio, _control) = assets.clone().session();
        let mut frames = audio.decoder();
        frames.command(AudioCommand::Sound {
            id: 3,
            pan: 0,
            volume: 127,
            slot: Some(1),
        })?;
        frames
            .frame()?
            .context("recording effect did not enter field playback")
    };
    assert!(render(&before)?[0] > 0.);
    write(
        overlay.path(),
        "audio/effects/door-close.flac",
        &flac(&[-8000; 96], 48000)?,
    )?;
    let pinned = cache.capture_test_field(
        "fields/iselia/field.jsonc",
        &mut snapshot,
        Diagnostics::new(true),
        || false,
    )?;
    assert_eq!(render(&before)?, render(&pinned)?);
    let edited = cache.capture_test_field(
        "fields/iselia/field.jsonc",
        &mut library.snapshot(),
        Diagnostics::new(true),
        || false,
    )?;
    assert!(!Arc::ptr_eq(
        before.native_sound(3)?,
        edited.native_sound(3)?
    ));
    assert!(render(&edited)?[0] < 0.);
    assert!(
        render(&before)?[0] > 0.,
        "already prepared playback must retain its captured FLAC"
    );
    fs::remove_file(overlay.path().join("audio/effects/door-close.flac"))?;
    let error = cache
        .capture_test_field(
            "fields/iselia/field.jsonc",
            &mut library.snapshot(),
            Diagnostics::new(true),
            || false,
        )
        .err()
        .context("warm recorded effect cache hid a missing file")?;
    assert!(format!("{error:#}").contains("audio/effects/door-close.flac"));
    Ok(())
}
