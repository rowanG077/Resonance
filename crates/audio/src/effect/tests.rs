use super::*;
use resonance_content::observe;
type Definition = super::Definition<()>;
use crate::fixtures::*;
use crate::sequence::{SOUND_EFFECT_VOICE_BUDGET, shared::Synthesizer};
use serde_json::json;

#[test]
fn synthesized_effects_read_numeric_program_and_sample_ids_through_the_kind_tag() -> Result<()> {
    let document = editable("audio/instruments/bell/sample.flac");
    let definition: Definition = serde_json::from_value(document.clone())?;
    // Runtime output mode and volume no longer enter a serialized score.
    for field in ["mono", "source_volume", "group_volume"] {
        let mut invalid = document.clone();
        invalid[field] = json!(0.5);
        let result = serde_json::from_value::<Definition>(invalid);
        assert!(result.is_err(), "accepted {field}");
    }
    let encoded = serde_json::to_string(&definition)?;
    let value: serde_json::Value = serde_json::from_str(&encoded)?;
    let decoded: Definition = serde_json::from_str(&encoded)?;
    observe!("program round trip";
        value.get("version").is_none();
        value["voices"] => json!([{"group":3,"notes":[{"program":1}]}]);
        serde_json::to_value(decoded)? => serde_json::to_value(&definition)?;
    );
    let duplicate = encoded.replacen("\"programs\":{", "\"programs\":{\"1\":[],", 1);
    assert!(serde_json::from_str::<Definition>(&duplicate).is_err());
    for key in ["01", "65536", "-1"] {
        let mut invalid = serde_json::to_value(&definition)?;
        invalid["programs"] = json!({key: []});
        assert!(serde_json::from_value::<Definition>(invalid).is_err());
    }
    let mut edited = value;
    edited["voices"][0]["notes"][0]["pan"] = 0.into();
    edited["voices"][0]["notes"][0]["velocity"] = 96.into();
    let Definition::Synthesized(edited) = serde_json::from_value(edited)? else {
        unreachable!()
    };
    let note = edited.voices[0].notes[0];
    assert_eq!((note.pan, note.velocity, note.key), (0, 96, 60));
    let wait = json!({"operation":"wait","sample_end":true});
    assert_eq!(
        serde_json::from_value::<crate::data::Command>(wait)?,
        Step::Wait(None, false, false, true).build()
    );
    Ok(())
}

#[test]
fn shared_programs_expand_current_code_and_reject_conflicting_sample_bindings() -> Result<()> {
    let shared = json!({"instructions":[{"operation":"start_sample","sample":2},{"operation":"end"}],
        "samples":{"2":{"path":"shared.flac"}}});
    let definition = json!({"kind":"synthesized","programs":{"1":"audio/effects/programs/bell/program.jsonc"},
        "voices":[{"group":3,"notes":[{"program":1}]}]});
    let expand =
        |definition: serde_json::Value, shared: serde_json::Value| -> Result<Arc<Loaded>> {
            let shared: Arc<[u8]> = serde_json::to_vec(&shared)?.into();
            let prepared = prepare(
                definition,
                with_tables(|path, _| match path {
                    "audio/effects/programs/bell/program.jsonc" => Ok(shared.clone()),
                    "shared.flac" => flac(1, SOURCE_RATE, &[999]),
                    _ => anyhow::bail!("missing shared program {path}"),
                }),
            )?;
            let Prepared::Synthesized(program) = prepared else {
                panic!("expected synthesized effect")
            };
            Ok(program)
        };
    let first = expand(definition.clone(), shared.clone())?;
    assert_eq!(first.resources().samples[&2].pcm, [999]);
    let mut edit = shared.clone();
    edit["instructions"][0] = json!({"operation":"wait","milliseconds":20});
    let second = expand(definition.clone(), edit)?;
    assert_eq!(first.resources().programs[&1][0], START_SAMPLE);
    let edited = second.resources().programs[&1][0].operation();
    assert!(matches!(edited, crate::data::Op::Wait(Some(20), ..)));
    let mut duplicate = definition.clone();
    duplicate["samples"] = shared["samples"].clone();
    assert!(expand(duplicate.clone(), shared.clone()).is_ok());
    duplicate["samples"]["2"]["key"] = 48.into();
    expect_error(expand(duplicate, shared.clone()), "conflicting sample 2");
    let mut missing = definition.clone();
    missing["programs"]["1"] = "audio/effects/programs/missing/program.jsonc".into();
    assert!(expand(missing, shared.clone()).is_err());
    for instructions in [
        json!("audio/effects/programs/another/program.jsonc"),
        json!([{"operation":"not-an-instruction"},{"operation":"end"}]),
    ] {
        let mut bad = shared.clone();
        bad["instructions"] = instructions.clone();
        assert!(
            expand(definition.clone(), bad).is_err(),
            "accepted {instructions}"
        );
    }
    Ok(())
}

fn flac(channels: u16, rate: u32, samples: &[i16]) -> Result<Arc<[u8]>> {
    Ok(resonance_formats::flac::encode(channels, rate, samples, None)?.into())
}
fn prepare(
    document: serde_json::Value,
    mut read: impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
) -> Result<Prepared> {
    let definition: Definition = serde_json::from_value(document)?;
    definition.prepare_in(Some(DRY), &mut read, &mut SampleCache::default())
}
fn prepared(bytes: Arc<[u8]>, mut extra: serde_json::Value) -> Result<Prepared> {
    const PATH: &str = "audio/effects/door/close.flac";
    extra["kind"] = "effect".into();
    extra
        .as_object_mut()
        .unwrap()
        .entry("file")
        .or_insert(json!(PATH));
    prepare(extra, |path, limit| {
        assert_eq!((path, limit), (PATH, MAX_FLAC_BYTES));
        Ok(bytes.clone())
    })
}

fn looping_take() -> Result<Prepared> {
    let pcm = flac(2, SOURCE_RATE, &[1000; 64])?;
    prepared(pcm, json!({"loop":{"start_frame":0,"end_frame":32}}))
}

#[test]
#[ignore = "requires imported Steam battle cues; no audio device"]
fn named_battle_recordings_play_and_finish() -> Result<()> {
    use resonance_content::{battle_audio::document::Catalogue, library::Library};
    let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
    let mut snapshot = Library::open(std::path::Path::new(&root), &[])?.snapshot();
    let catalogue = Catalogue::capture(&mut snapshot, &|| false)?;
    for id in [73, 80, 132] {
        let key = catalogue.bindings.sounds.target(id)?;
        let definition: Definition = snapshot.json(
            &key.entry_path(),
            resonance_content::preparation::JSON_LIMIT,
        )?;
        let mut read = |path: &str, limit| snapshot.read(path, limit);
        let effect = definition.prepare_in(
            Some(catalogue.audio.reverbs),
            &mut read,
            &mut SampleCache::default(),
        )?;
        let mut player = CuePlayer::new(effect)?;
        let mut audible = false;
        let mut frames = 0;
        while let Some(frame) = player.tick()? {
            audible |= frame.iter().flatten().any(|sample| sample.abs() > 100);
            frames += 1;
            assert!(frames < 5 * SOURCE_RATE, "cue {id} did not finish");
        }
        assert!(audible, "cue {id} must contain audible samples");
        assert_eq!(player.synth.unread_frame(), SILENCE);
    }
    Ok(())
}

#[test]
fn silent_effect_has_the_same_voice_lifetime_as_its_flac_without_a_file() -> Result<()> {
    let recorded = prepared(flac(2, SOURCE_RATE, &[0; 640])?, json!({}))?;
    let document = json!({"kind":"silence", "frames":320, "sample_rate":SOURCE_RATE});
    let silence = prepare(document, |_, _| {
        anyhow::bail!("silence must not read a file")
    })?;
    let Prepared::Wave(clock) = &silence else {
        panic!("missing silence clock")
    };
    assert!(clock.audio.pcm.is_empty());
    let mut original = CuePlayer::new(recorded)?;
    let mut silent = CuePlayer::new(silence)?;
    for frame in 0..640 {
        assert_eq!(original.tick()?, silent.tick()?, "frame {frame}");
    }
    Ok(())
}

#[test]
fn wave_alternatives_choose_once_per_play_and_keep_the_selected_loop() -> Result<()> {
    let document = json!({
        "kind":"effect", "file":"third.flac",
        "alternatives":[
            {"audio":"first.flac", "chance_percent":34},
            {"audio":"second.flac", "chance_percent":51}
        ],
        "loop":{"start_frame":0, "end_frame":1}
    });
    let effect = prepare(document, |path, _| {
        let sample = match path {
            "first.flac" => 1000,
            "second.flac" => 2000,
            "third.flac" => 3000,
            _ => anyhow::bail!("unexpected audio {path}"),
        };
        flac(2, SOURCE_RATE, &[sample; 2])
    })?;
    let synth = Synthesizer::default();
    let mut heard = std::collections::BTreeSet::new();
    for _ in 0..16 {
        let mut player = CuePlayer::start(&synth, effect.clone())?;
        let first = player.tick()?.unwrap();
        heard.insert(first[0][0]);
        let random = synth.random_state();
        for _ in 1..BLOCK_FRAMES {
            assert_eq!(player.tick()?, Some(first));
        }
        assert_eq!(synth.random_state(), random);
    }
    assert_eq!(heard, [1000, 2000, 3000].into());
    Ok(())
}

#[test]
fn stereo_recording_keeps_header_clock_and_exact_unblended_loop() -> Result<()> {
    let sound = prepared(
        flac(2, SOURCE_RATE, &[1000, -2000, 3000, -4000, 5000, -6000])?,
        json!({"loop":{"start_frame":1,"end_frame":3}}),
    )?;
    let mut player = CuePlayer::new(sound)?;
    for expected in [
        [1000, -2000],
        [3000, -4000],
        [5000, -6000],
        [3000, -4000],
        [5000, -6000],
    ] {
        let frame = player.tick()?.unwrap();
        assert_eq!(frame, [expected, [0; 2], [0; 2]]);
        assert_eq!(
            player.stream.shared_frame(),
            Some(frame),
            "reading a queued frame twice must not advance PCM"
        );
    }
    let sound = prepared(
        flac(2, SOURCE_RATE / 2, &[1000, -1000, 3000, -3000])?,
        json!({}),
    )?;
    let mut player = CuePlayer::new(sound)?;
    for expected in [[1000, -1000], [2000, -2000], [3000, -3000], [3000, -3000]] {
        assert_eq!(player.tick()?.unwrap()[0], expected);
    }
    assert!(player.tick()?.is_none());
    Ok(())
}

#[test]
fn cue_controls_pan_source_gain_group_gain_sends_and_release_remain_live() -> Result<()> {
    let sound = prepared(
        flac(1, SOURCE_RATE, &[16000; 32])?,
        json!({"loop":{"start_frame":0,"end_frame":32}, "sends":[0.5,0.25], "release_ms":1}),
    )?;
    let mut player = CuePlayer::new(sound)?;
    let mut controls = LiveControls {
        source_volume: 0.5,
        volume: 0.25,
        ..Default::default()
    };
    for (pan, mono, expected) in [
        (0, false, [[2000, 0], [4000, 0], [2000, 0]]),
        (127, false, [[0, 2000], [0, 4000], [0, 2000]]),
        (127, true, [[1000; 2], [2000; 2], [1000; 2]]),
    ] {
        controls.pan = Some(pan);
        controls.mono = mono;
        assert_eq!(
            player.controlled(controls)?,
            Some(expected),
            "pan={pan}, mono={mono}"
        );
    }
    controls.release = true;
    let release = (u64::from(SOURCE_RATE)).div_ceil(1000);
    let mut previous = i32::MAX;
    for _ in 0..release {
        let frame = player.controlled(controls)?.unwrap();
        assert!(frame[0][0] <= previous);
        previous = frame[0][0];
    }
    assert!(player.controlled(controls)?.is_none());
    Ok(())
}

#[test]
fn recordings_enter_at_queue_boundaries_and_share_effect_priority_limits() -> Result<()> {
    let sound = looping_take()?;
    let synth = Synthesizer::default();
    synth.advance()?;
    let mut delayed = CuePlayer::start(&synth, sound.clone())?;
    for _ in 1..BLOCK_FRAMES {
        assert_eq!(delayed.tick()?, Some(SILENCE));
    }
    assert_eq!(delayed.tick()?.unwrap()[0], [1000; 2]);
    drop(delayed);
    expect_one_replacement(sound.clone(), sound)
}

/// Fill the effect pool with recordings, then admit a higher priority sound
/// at the next block boundary. Exactly one old stream must stop.
fn expect_one_replacement(sound: Prepared, new: Prepared) -> Result<()> {
    let synth = Synthesizer::default();
    let mut streams = Vec::new();
    for _ in 0..SOUND_EFFECT_VOICE_BUDGET {
        let mut stream = Stream::in_synthesizer(sound.clone(), &synth)?;
        stream.set_shared_controls([LiveControls::default(); CONTROLS_PER_BLOCK])?;
        streams.push(stream);
    }
    let mut playing = || streams.iter_mut().filter_map(Stream::shared_frame).count();
    synth.advance()?;
    assert_eq!(playing(), SOUND_EFFECT_VOICE_BUDGET);
    synth.advance_by(BLOCK_FRAMES - 1);
    let mut important = Stream::in_synthesizer(new, &synth)?;
    important.set_shared_controls([priority(256); CONTROLS_PER_BLOCK])?;
    synth.advance()?;
    assert!(important.shared_frame().is_some());
    assert_eq!(playing(), SOUND_EFFECT_VOICE_BUDGET - 1);
    Ok(())
}

#[test]
fn malformed_replacements_do_not_fall_back_to_synthesis() -> Result<()> {
    let bytes = flac(1, 44100, &[1000, -1000])?;
    for extra in [
        json!({"version":0}),
        json!({"gain":-1}),
        json!({"sends":[2,0]}),
        json!({"release_ms":5001}),
        json!({"loop":{"start_frame":1,"end_frame":3}}),
        json!({"loop":{"start_frame":1,"end_frame":1}}),
        json!({"alternatives":[{"chance_percent":100,"audio":"other.flac"}]}),
        json!({"alternatives":[{"chance_percent":50,"audio":"../escape.flac"}]}),
        json!({"file":"../escape.flac"}),
        json!({"unexpected":true}),
    ] {
        assert!(
            prepared(bytes.clone(), extra.clone()).is_err(),
            "accepted {extra}"
        );
    }
    let cut = &bytes[..bytes.len() - 1];
    for damaged in [
        flac(3, 44100, &[1, 2, 3])?,
        flac(1, 1000, &[1, 2, 3])?,
        Arc::from([]),
        Arc::from(cut),
    ] {
        assert!(prepared(damaged, json!({})).is_err());
    }
    let old = json!({"version":1,"audio":"sample.flac"});
    assert!(serde_json::from_value::<Definition>(old).is_err());
    Ok(())
}

#[test]
fn native_programs_and_recordings_compete_for_the_same_effect_slots() -> Result<()> {
    let sound = looping_take()?;
    let note = FULL_VELOCITY
        .priority(0)
        .polyphony(SOUND_EFFECT_VOICE_BUDGET as u8);
    let mut case = Scenario::default().sound(1, u16::MAX, note);
    case.program(1, [DIRECT, START_SAMPLE, WAIT_FOREVER]);
    expect_one_replacement(sound, case.prepare()?.into())
}

#[test]
fn plain_flac_mapping_needs_no_descriptor() -> Result<()> {
    let bytes = flac(2, SOURCE_RATE, &[123, -456, 789, -987])?;
    let mut reads = vec![];
    let cue = json!({"kind":"effect","file":"audio/effects/click.flac"});
    let prepared = prepare(cue, |path, _| {
        reads.push(path.to_owned());
        Ok(bytes.clone())
    })?;
    assert!(matches!(prepared, Prepared::Wave(_)));
    assert_eq!(reads, ["audio/effects/click.flac"]);
    Ok(())
}
