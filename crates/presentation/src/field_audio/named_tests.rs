use super::*;
use resonance_content::{field_audio::document, library::Library};
use serde_json::json;

#[test]
fn inline_speech_edits_change_only_selected_clocks_and_reject_ambiguity() -> Result<()> {
    let root = fixture()?;
    let mut choices = document::Definition {
        speech: vec![speech([65543, 131079], Some(24000))],
        ..Default::default()
    };
    root.set_choices(&choices)?;
    let library = root.library()?;
    let mut pinned = library.snapshot();
    let mut cache = Cache::default();
    let before = cache.capture_fixture(&mut pinned)?;
    assert_eq!(before.counts(), (0, 0, 2));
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
    choices.speech = vec![speech([131079], None)];
    root.set_choices(&choices)?;
    let after = root.field(&mut cache)?;
    assert_eq!(
        after.named_sounds.keys().cloned().collect::<Vec<_>>(),
        [sound_key(131079)]
    );
    assert_eq!(after.native_voice(131079)?.rate, RATE);
    assert_eq!(
        cache
            .capture_fixture(&mut pinned)?
            .native_voice(131079)?
            .rate,
        24000
    );
    choices.speech.push(speech([131079], Some(32028)));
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
    root.save(
        "audio/sounds/archive-a/sound.jsonc",
        &json!({
            "kind":"voice","source":"audio/speech/archive-a#line"
        }),
    )?;
    root.save("audio/speech/archive-a.collection.jsonc", &json!({
            "audio/speech/archive-a#line":{"silence":{"frames":64000,"sample_rate":32000,"channels":1}}
        }))?;
    fs::remove_file(root.path().join("audio/speech/archive-a/line.flac"))?;
    let diagnostics = Diagnostics::default();
    let base = root.library()?;
    let assets =
        Cache::default().capture_test_field(&mut base.snapshot(), diagnostics.clone(), || false)?;
    let pause = assets.native_voice(65543)?;
    assert!(pause.bytes.is_empty());
    assert_eq!((pause.sample_count(), pause.rate), (64000, 32028));
    assert_eq!(pause.sample(63999, 1, [1.; 2]), Some([0.; 2]));
    assert_eq!(pause.sample(64000, 1, [1.; 2]), None);
    assert!(diagnostics.entries().is_empty());

    let dub = Package::new()?;
    dub.mono("media/audio/speech/archive-a/line.flac", &[12000; 8], 32000)?;
    let modified = root.modded("dub", &dub)?;
    let assets = Cache::default().capture_test_field(
        &mut modified.snapshot(),
        diagnostics.clone(),
        || false,
    )?;
    assets.assert_voice(65543, 32028, &[12000; 8]);
    assets.assert_voice(131079, RATE, &[6000]);
    assert!(diagnostics.entries().is_empty());
    Ok(())
}

#[test]
fn missing_selected_media_is_fatal_and_capture_cancellation_is_not_swallowed() -> Result<()> {
    let root = fixture()?;
    let library = root.library()?;
    fs::remove_file(root.path().join("audio/speech/archive-a/line.flac"))?;
    let diagnostics = Diagnostics::default();
    rejected(
        Cache::default().capture_test_field(&mut library.snapshot(), diagnostics.clone(), || false),
        "archive-a/line.flac",
    );
    let checks = std::cell::Cell::new(0);
    let diagnostics = Diagnostics::default();
    let result =
        Cache::default().capture_test_field(&mut library.snapshot(), diagnostics.clone(), || {
            checks.set(checks.get() + 1);
            checks.get() >= 3
        });
    rejected(result, "cancelled");
    assert!(diagnostics.entries().is_empty());
    Ok(())
}

#[test]
fn named_skit_audio_joins_the_field_bank_and_uses_current_pcm() -> Result<()> {
    use resonance_content::skit::document as skits;
    let root = fixture()?;
    let skit_key = skits::Key::new("skits/arrival")?;
    let script = "skits/arrival/scenario.sym";
    root.save(
        &skit_key.entry_path(),
        &json!({"script":script,"media":{"speed":1.000875}}),
    )?;
    let path = "audio/speech/skits/arrival.flac";
    root.save(
        &sound_key(42).entry_path(),
        &json!({"kind":"voice","source":path}),
    )?;
    root.save(
        &sound_key(43).entry_path(),
        &json!({
            "kind":"voice","source":{"silence":{"frames":2400,"sample_rate":24000,"channels":1}}
        }),
    )?;
    root.bind_voices([42, 43, 65543, 131079])?;
    root.write(
        script,
        b"script scenario;
        events { entry entry; auxiliary messages; }
        task entry() { native::play_voice(42); native::play_voice(43); end; }
        messages: data { word(0); word(0); }",
    )?;
    let original = [15000, 7500];
    root.mono(path, &original, 24000)?;
    let library = root.library()?;
    let media = &library
        .catalogue::<skits::Definition>()?
        .get(&skit_key)?
        .media;
    let mut cache = Cache::default();
    let mut check = |samples: &[i16], rate, expected_rate| -> Result<Arc<Assets>> {
        let mut snapshot = library.snapshot();
        let mut assets = cache.capture_fixture(&mut snapshot)?;
        let (skits, program) = skits::capture_scenario(&mut snapshot, &skit_key, &|| false)?;
        cache.capture_skits(&mut assets, &skits, vec![], &mut snapshot, &|| false)?;
        assets.assert_voice(42, rate, samples);
        assert_eq!(
            media.playback_rate(assets.native_voice(42)?.rate)?,
            expected_rate
        );

        let resources = Arc::new(resonance_events::ResourceLibrary {
            library: Some(library.clone()),
            skits: Some(Arc::new(skits)),
            ..Default::default()
        });
        let mut world = resonance_events::GameWorld::default();
        world.skit = Some(resonance_events::skit::Scene {
            definition: Some(skit_key.clone()),
            ..Default::default()
        });
        let mut events = resonance_events::EventRuntime::with_state(
            program,
            resources,
            world,
            Default::default(),
        )?;
        let (mut frames, control) = test_session(assets.clone());
        'request: for tick in 0..32 {
            for command in events.world.audio_commands.drain(..) {
                if let AudioCommand::Named(NamedAudioCommand::Voice {
                    sound, sample_rate, ..
                }) = &command
                    && sound == &sound_key(42)
                {
                    assert_eq!(*sample_rate, Some(expected_rate));
                    control.send(command)?;
                    break 'request;
                }
                control.send(command)?;
            }
            events.step()?;
            ensure!(tick < 31, "skit did not emit its selected recorded voice");
        }
        assert!(
            frames.voice.is_none(),
            "enqueueing a voice must not apply it"
        );
        let clip = assets.native_voice(42)?;
        let end = (clip.sample_count() as u64 * u64::from(RATE)).div_ceil(u64::from(expected_rate));
        let pan = [std::f32::consts::FRAC_1_SQRT_2; 2];
        for frame in 0..end {
            let expected = clip
                .sample(frame * u64::from(expected_rate), RATE, pan)
                .unwrap();
            assert_eq!(frames.pcm()?, expected, "applied skit PCM frame {frame}");
            let voice = frames.voice.as_ref().context("skit voice not installed")?;
            let VoiceSource::Recorded(current) = &voice.source else {
                anyhow::bail!("skit voice was not a recording");
            };
            assert_eq!((current.rate, voice.frame), (expected_rate, frame + 1));
        }
        assert_eq!(frames.pcm()?, [0.; 2]);
        assert!(
            frames.voice.is_none(),
            "skit voice did not reach sample end"
        );
        Ok(assets)
    };
    let first = check(&original, 24000, 24021)?;
    assert!(first.native_voice(43)?.bytes.is_empty());
    assert!(matches!(
        first.named_sounds.get(&sound_key(65543)),
        Some(PreparedSound::Stream(_))
    ));
    let replacement = [4000, 2000, 1000];
    root.mono(path, &replacement, 48000)?;
    let edited = check(&replacement, 48000, 48042)?;
    first.assert_voice(42, 24000, &original);
    assert_eq!(
        first.native_voice(65543)?.bytes,
        edited.native_voice(65543)?.bytes
    );
    let diagnostics = Diagnostics::default();
    let mut snapshot = library.snapshot();
    let (skits, _) = skits::capture_scenario(&mut snapshot, &skit_key, &|| false)?;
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
    let library = root.library()?;
    let mut cache = Cache::default();
    let prepare =
        |cache: &mut Cache, library: &Library| cache.capture_fixture(&mut library.snapshot());
    let before = prepare(&mut cache, &library)?;
    let same = prepare(&mut cache, &library)?;
    assert_eq!(before.instrument()?.pcm, same.instrument()?.pcm);
    before.assert_voice(65543, 32028, &[12000]);
    before.assert_voice(131079, RATE, &[6000]);
    root.mono("audio/instruments/test.flac", &[8192, 4096], 22050)?;
    root.mono(
        "audio/speech/archive-a/line.flac",
        &[5000, 4000, 3000],
        22050,
    )?;
    let edited = prepare(&mut cache, &library)?;
    assert_eq!(edited.instrument()?.pcm, [8192, 4096]);
    assert_eq!(edited.instrument()?.rate, 22050);
    assert_eq!(before.instrument()?.pcm, [16384]);
    assert!(!Arc::ptr_eq(
        before.native_sound(3)?,
        edited.native_sound(3)?
    ));
    edited.assert_voice(65543, 32028, &[5000, 4000, 3000]);
    assert_eq!(
        before.native_voice(131079)?.bytes,
        edited.native_voice(131079)?.bytes
    );

    let overlay = Package::new()?;
    overlay.write(
        "audio/music/test-song/music.jsonc",
        br#"{"file":"audio/music/replacement.flac"}"#,
    )?;
    overlay.mono("audio/music/replacement.flac", &[4000; 64], 48000)?;
    let modded = root.modded("remix", &overlay)?;
    let mut snapshot = modded.snapshot();
    let changed = cache.capture_fixture(&mut snapshot)?;
    let first = |assets: &Assets| assets.song().start()?.next_frame();
    let centered = |sample| Some([sample * std::f32::consts::FRAC_1_SQRT_2; 2]);
    assert_eq!(first(&changed)?, centered(4000.));
    assert!(
        snapshot
            .overrides()
            .iter()
            .any(|entry| entry.path == song("test-song").entry_path())
    );
    let base = prepare(&mut cache, &library)?;
    assert_eq!(first(&base)?, centered(16384.));
    assert!(
        cache
            .capture_test_field(&mut library.snapshot(), Diagnostics::default(), || true)
            .is_err()
    );

    // Exercise the public recorder's named field lookup and the actual mixer.
    let output = root.path().join("recording.wav");
    record_field_audio(
        root.path(),
        330,
        &output,
        320,
        &[(0, AudioCommand::voice(65543))],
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
    rejected(prepare(&mut cache, &library), "audio/instruments/test.flac");
    Ok(())
}

#[test]
fn ordinary_flac_effect_mods_reach_field_cues_and_keep_prepared_snapshots() -> Result<()> {
    let root = fixture()?;
    let overlay = Package::new()?;
    overlay.write(
        "audio/sounds/test-cue/sound.jsonc",
        br#"{"kind":"effect","file":"audio/effects/door-close.flac"}"#,
    )?;
    overlay.mono("audio/effects/door-close.flac", &[10000; 64], RATE)?;
    let library = root.modded("door-recording", &overlay)?;
    let mut cache = Cache::default();
    let mut snapshot = library.snapshot();
    let before = cache.capture_fixture(&mut snapshot)?;
    assert!(before.native_sound(3)?.program().is_none());
    let render = |assets: &Arc<Assets>| -> Result<[f32; 2]> {
        let (mut frames, _control) = test_session(assets.clone());
        frames.command(sound_at(3, Some(1), 0, 127))?;
        frames.pcm()
    };
    assert!(render(&before)?[0] > 0.);
    overlay.mono("audio/effects/door-close.flac", &[-8000; 96], 48000)?;
    let pinned = cache.capture_fixture(&mut snapshot)?;
    assert_eq!(render(&before)?, render(&pinned)?);
    let edited = cache.capture_fixture(&mut library.snapshot())?;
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
    rejected(
        cache.capture_fixture(&mut library.snapshot()),
        "audio/effects/door-close.flac",
    );
    Ok(())
}
