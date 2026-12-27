use super::super::named_tests::{fixture, flac, looped_flac, sound_key, write};
use super::*;
use resonance_content::{
    battle_audio::{Selection, document},
    field_audio::document as field,
    library::Library,
};

fn render_through_update(frames: &mut Frames, control: &Control, updates: u64) -> Result<bool> {
    let end = updates * u64::from(RATE) * UPDATE_RATE_DENOMINATOR / UPDATE_RATE_NUMERATOR;
    let mut audible = false;
    while frames.frame < end {
        audible |= frames.frame()?.context("battle audio ended early")? != [0.; 2];
    }
    control.acknowledge_frames(frames.frame);
    Ok(audible)
}

fn song(name: &str) -> resonance_content::music::Key {
    resonance_content::music::Key::new(format!("audio/music/{name}")).unwrap()
}
fn prepared_music(mixer: Arc<super::super::Assets>, library: &Library) -> Result<Arc<Assets>> {
    Ok(Arc::new(Assets {
        diagnostics: Diagnostics::new(true),
        mixer,
        sounds: library
            .catalogue::<resonance_content::sound::Definition>()?
            .clone(),
        effect_spatial: DEFAULT_EFFECT_SPATIAL,
        voice_spatial: DEFAULT_VOICE_SPATIAL,
        scene_mix: None,
    }))
}

#[test]
#[ignore = "requires current RESONANCE_TEST_ASSETS; prepares Mithos's and Abyssion's health conversations and original PCM"]
fn health_conversations_bind_party_branches_and_play_original_audio() -> Result<()> {
    use resonance_content::{menu_data::MenuData, prepared::Files, session::SessionData};
    use resonance_events::{
        battle::{DefeatPolicy, Setup},
        party::Party,
    };
    use resonance_game::battle::encounter::{
        Assets as EncounterAssets, PrepareOptions, fixtures::native_formation,
    };
    let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
    let library = Library::open(std::path::Path::new(&root), &[])?;
    let diagnostics = Diagnostics::new(true);
    let mut snapshot = library.snapshot();
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, diagnostics.clone())?;
    let data = SessionData::load(&files)?;
    let menus = MenuData::load(&files)?;
    let mut cache = Cache::default();
    for (formation, members, expected) in [
        (
            79,
            vec![1, 2],
            vec![2050, 2051, 2052, 2038, 2039, 2040, 2041],
        ),
        (79, vec![1, 3], vec![2050, 2051, 2052, 2035, 2036, 2037]),
        (86, vec![3, 4], vec![2064, 2065, 2066, 2067]),
    ] {
        let mut party = Party::new(&data, Default::default())?;
        party.formation = members
            .into_iter()
            .map(|id| library.native_key::<resonance_content::characters::Entry>(id))
            .collect::<Result<Vec<_>>>()?;
        let mut snapshot = library.snapshot();
        let catalogue = document::Catalogue::capture(&mut snapshot, &|| false)?;
        let inputs = EncounterAssets::capture(
            &mut snapshot,
            &menus,
            &data,
            &party,
            Setup {
                music: Some(library.native_key(93)?),
                ..native_formation(&library, formation, 60, DefeatPolicy::GameOver)?
            },
            diagnostics.clone(),
            &|| false,
        )?;
        let (_, mut prepared, selected) = inputs.prepare_named(
            &menus,
            PrepareOptions {
                hunting_symbol: None,
                event_flags: Default::default(),
                random_seed: 17,
                field: Some(library.native_key(136)?),
                world_music: 0,
                story: 1000000,
                colette_state: 0,
                victory_story_flags: [false; 2],
                devils_arms_unlocked: false,
                overlimit_boost: false,
            },
            &catalogue,
        )?;
        // Voice selectors use the explicit voice adapter, not the sound-cue table.
        let expected_keys = expected
            .iter()
            .map(|&id| catalogue.bindings.voices.target(id).cloned())
            .collect::<Result<Vec<_>>>()?;
        assert!(
            expected_keys
                .iter()
                .all(|key| selected.streams.contains(key))
        );
        let expected_bindings = expected_keys
            .iter()
            .map(|key| catalogue.bind(key, resonance_content::sound::Role::RecordedVoice))
            .collect::<Result<Vec<_>>>()?;
        let audio = Assets::capture_named(
            &catalogue,
            &Selection {
                streams: expected_keys.into_iter().collect(),
                ..Default::default()
            },
            &mut snapshot,
            diagnostics.clone(),
            &mut cache,
            &|| false,
        )?;
        let boss = prepared
            .core
            .actor_ids()
            .find(|id| prepared.core.actors()[id.index()].side == resonance_battle::Side::Enemy)
            .unwrap();
        prepared.core.suppress_automatic_decisions();
        for _ in 0..1000 {
            if prepared.core.phase() == resonance_battle::BattlePhase::Combat {
                break;
            }
            prepared.core.step(Default::default())?;
        }
        assert_eq!(prepared.core.phase(), resonance_battle::BattlePhase::Combat);
        let max = prepared.core.actors()[boss.index()].equipment.max_hp;
        prepared.core.set_actor_vitals(boss, max / 2, max, 0, 0)?;
        let (source, mut control) = audio.mixer.clone().session();
        let mut frames = source.decoder();
        let mut playback = Playback::begin(
            &mut control,
            audio.clone(),
            Settings {
                music: 0,
                effects: 0,
                battle_effects: 0,
                voice: 127,
                stereo: true,
            },
            None,
        )?;
        let mut heard = Vec::new();
        let mut audible = std::collections::BTreeSet::new();
        let mut speaking = None;
        for update in 1..=10000 {
            let frame = prepared.core.step(resonance_battle::BattleInput {
                voice_busy: Some(playback.busy_voices()),
                ..Default::default()
            })?;
            for cue in &frame.cues {
                if let Cue::Voice { actor, sound, .. } = *cue
                    && let Some(index) = expected_bindings
                        .iter()
                        .position(|binding| *binding == sound)
                {
                    let id = expected[index];
                    assert!(
                        playback
                            .voices
                            .iter()
                            .filter(|voice| voice.actor == actor)
                            .all(|voice| voice.complete.load(std::sync::atomic::Ordering::Acquire)),
                        "dialogue stream {id} interrupted the preceding line"
                    );
                    heard.push(id);
                    speaking = Some(id);
                }
            }
            playback.dispatch(&frame.cues, |_| None)?;
            if render_through_update(&mut frames, &control, update)?
                && let Some(id) = speaking
            {
                audible.insert(id);
            }
            if heard.len() == expected.len()
                && audible.len() == expected.len()
                && playback.busy_voices() == resonance_battle::ActorSet::default()
            {
                break;
            }
        }
        assert_eq!(heard, expected);
        assert_eq!(audible, expected.into_iter().collect());
        assert_eq!(
            playback.busy_voices(),
            resonance_battle::ActorSet::default(),
            "final dialogue stream did not finish"
        );
        assert!(!diagnostics.has_errors());
    }
    Ok(())
}

#[test]
fn recorded_music_volume_curve_survives_battle_entry_song_changes_and_return() -> Result<()> {
    let root = fixture()?;
    let path = resonance_content::field_audio::mix::PATH;
    let mut mix: serde_json::Value = serde_json::from_slice(&fs::read(root.path().join(path))?)?;
    let gains: Vec<_> = (0..128).map(|i| (i as f32 / 127.).powi(2)).collect();
    mix["music_gains"] = serde_json::to_value(&gains)?;
    write(root.path(), path, &serde_json::to_vec(&mix)?)?;
    let mixer = Cache::default().capture_test_field(
        "fields/iselia/field.jsonc",
        &mut Library::open(root.path(), &[])?.snapshot(),
        Diagnostics::new(true),
        || false,
    )?;
    let battle = prepared_music(mixer.clone(), &Library::open(root.path(), &[])?)?;
    for level in [0, 32, 64, 127] {
        let (source, mut control) = mixer.clone().session();
        control.levels([level, 0, 0])?;
        let mut frames = source.decoder();
        frames.command(AudioCommand::Music(MusicCommand::Play(7)))?;
        // A newly selected track fades up the configured controller curve.
        for _ in 0..BLOCK_FRAMES * 10 {
            frames.frame()?;
        }
        for interrupted in [false, true] {
            if interrupted {
                // The scripted fade must start at the current, capped music level.
                control.send(AudioCommand::MusicVolume {
                    volume: 0,
                    duration_ticks: 60,
                })?;
            }
            let position = f32::from(level) * frames.frame as f32 / RATE.div_ceil(10) as f32;
            let low = position as usize;
            let expected = 0.5
                * std::f32::consts::FRAC_1_SQRT_2
                * (gains[low] + (gains[low + 1] - gains[low]) * position.fract());
            let first = frames.frame()?.unwrap()[0];
            assert!((first - expected).abs() < 1e-6);
            let mut last = first;
            for _ in 1..BLOCK_FRAMES {
                last = frames.frame()?.unwrap()[0];
            }
            if interrupted && level > 0 {
                assert!(last < first, "the scripted fade must reverse the fade-in");
            }
        }
        for phase in 0..4 {
            match phase {
                1 => frames.apply_battle_command(Command::Begin(
                    battle.clone(),
                    Settings {
                        music: level,
                        effects: 0,
                        battle_effects: 0,
                        voice: 0,
                        stereo: true,
                    },
                    Some(song("test-song")),
                ))?,
                2 => {
                    frames.command(AudioCommand::Music(MusicCommand::Stop))?;
                    frames.command(AudioCommand::Music(MusicCommand::Play(7)))?;
                }
                3 => frames.apply_battle_command(Command::End(true))?,
                _ => (),
            }
            frames.command(AudioCommand::MusicVolume {
                volume: 127,
                duration_ticks: 0,
            })?;
            let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * gains[usize::from(level)];
            for _ in 0..BLOCK_FRAMES * 2 {
                for sample in frames.frame()?.unwrap() {
                    assert!(
                        (sample - expected).abs() < 1e-7,
                        "level {level}, phase {phase}: {sample} != {expected}"
                    );
                }
            }
        }
        control.check()?;
    }
    let (source, mut control) = mixer.session();
    let mut frames = source.decoder();
    control.send(AudioCommand::Music(MusicCommand::Play(7)))?;
    for (level, request, expected) in [
        (80, Some(100), 80),
        (80, Some(35), 35),
        (127, None, 35),
        (40, Some(60), 40),
        (127, None, 60),
        (0, None, 0),
    ] {
        control.levels([level, 0, 0])?;
        if let Some(volume) = request {
            control.send(AudioCommand::MusicVolume {
                volume,
                duration_ticks: 0,
            })?;
        }
        let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * gains[expected];
        for _ in 0..BLOCK_FRAMES {
            assert_eq!(frames.frame()?.unwrap(), [expected; 2]);
        }
    }
    control.check()?;
    Ok(())
}

#[test]
fn a_shared_mix_edit_reaches_field_and_battle_and_preserves_captured_settings() -> Result<()> {
    use resonance_content::field_audio::mix::{Mix, PATH};
    let root = fixture()?;
    let definition = document::Definition {
        speech_rates: vec![],
        reverbs: None,
        effect_spatial: DEFAULT_EFFECT_SPATIAL,
        voice_spatial: DEFAULT_VOICE_SPATIAL,
        scene_mix: None,
    };
    write(
        root.path(),
        document::PATH,
        &serde_json::to_vec(&definition)?,
    )?;
    let library = Library::open(root.path(), &[])?;
    let mut pinned = library.snapshot();
    let before = document::Catalogue::capture(&mut pinned, &|| false)?;
    let mut document: serde_json::Value =
        pinned.json(PATH, resonance_content::preparation::JSON_LIMIT)?;
    let field_preset = document["field_reverbs"]["auxiliary_a"]
        .as_str()
        .unwrap()
        .to_owned();
    let battle_preset = document["battle_reverbs"]["auxiliary_a"]
        .as_str()
        .unwrap()
        .to_owned();
    document["reverbs"][field_preset]["decay_seconds"] = 3.0.into();
    document["reverbs"][battle_preset]["decay_seconds"] = 4.0.into();
    document["voice_gains"][64] = 0.5.into();
    let mix: Mix = serde_json::from_value(document)?;
    let layer = tempfile::tempdir()?;
    write(layer.path(), PATH, &serde_json::to_vec(&mix)?)?;
    let music_reverb = [0.5, 0.5, 5., 0.5, 0.];
    write(
        layer.path(),
        &song("test-song").entry_path(),
        &serde_json::to_vec(&resonance_content::music::Definition {
            file: "audio/music/test-song.flac".into(),
            reverb: Some(music_reverb.into()),
        })?,
    )?;
    let edited = Library::open(
        root.path(),
        &[resonance_content::library::Mod {
            name: "shared-mix".into(),
            root: layer.path().into(),
        }],
    )?;
    let mut snapshot = edited.snapshot();
    let battle = document::Catalogue::capture(&mut snapshot, &|| false)?;
    let field = Cache::default().capture_test_field(
        "fields/iselia/field.jsonc",
        &mut snapshot,
        Diagnostics::new(true),
        || false,
    )?;
    assert_eq!(battle.audio.reverbs, mix.battle_reverbs());
    assert_eq!(field.reverbs, mix.field_reverbs());
    assert_eq!(battle.audio.voice_gains[64], 0.5);
    assert_eq!(field.voice_gains[64], 0.5);
    assert_eq!(field.named_reverbs[&song("test-song")], Some(music_reverb));
    assert_eq!(
        battle
            .music
            .get(&song("test-song"))?
            .reverb
            .map(Into::<[f32; 5]>::into),
        Some(music_reverb)
    );
    assert!(before.music.get(&song("test-song"))?.reverb.is_none());
    assert_eq!(before.audio.reverbs[0][2], 2.);
    assert_eq!(
        document::Catalogue::capture(&mut pinned, &|| false)?
            .audio
            .reverbs[0][2],
        2.
    );
    let mut choices = snapshot
        .json::<resonance_content::field::document::Definition>(
            "fields/iselia/field.jsonc",
            1024 * 1024,
        )?
        .audio;
    choices.reverbs = Some([[0.5, 0.5, 6., 0.5, 0.]; 2]);
    let local = choices.environment(&mut snapshot)?;
    assert_eq!(local.reverbs[0][2], 6.);
    assert_eq!(local.voice_gains[64], 0.5);
    Ok(())
}

#[test]
fn recorded_battle_handoff_preserves_queued_pcm_position_and_inherited_environment() -> Result<()> {
    let root = fixture()?;
    let samples: Vec<_> = (0..10000)
        .map(|i| ((i % 1000) * 20 - 9000) as i16)
        .collect();
    write(
        root.path(),
        "audio/music/test-song.flac",
        &looped_flac(&samples, RATE)?,
    )?;
    write(
        root.path(),
        "audio/music/battle-song.flac",
        &looped_flac(&[-8000; 128], RATE)?,
    )?;
    write(
        root.path(),
        field::MUSIC,
        br#"{"7":"audio/music/test-song","8":"audio/music/battle-song"}"#,
    )?;
    let mut definition = crate::field_audio::named_tests::read_choices(root.path())?;
    definition.music.insert(song("battle-song"));
    let mix: resonance_content::field_audio::mix::Mix = serde_json::from_slice(&fs::read(
        root.path().join(resonance_content::field_audio::mix::PATH),
    )?)?;
    for (name, parameters) in [
        ("test-song", mix.field_reverbs()[0]),
        ("battle-song", mix.battle_reverbs()[0]),
    ] {
        write(
            root.path(),
            &song(name).entry_path(),
            &serde_json::to_vec(&resonance_content::music::Definition {
                file: format!("audio/music/{name}.flac"),
                reverb: Some(parameters.into()),
            })?,
        )?;
    }
    write(
        root.path(),
        resonance_content::field_audio::mix::PATH,
        &serde_json::to_vec(&mix)?,
    )?;
    crate::field_audio::named_tests::write_choices(root.path(), &definition)?;
    let mixer = Cache::default().capture_test_field(
        "fields/iselia/field.jsonc",
        &mut Library::open(root.path(), &[])?.snapshot(),
        Diagnostics::new(true),
        || false,
    )?;
    let battle = prepared_music(mixer.clone(), &Library::open(root.path(), &[])?)?;
    let (source, _control) = mixer.clone().session();
    let mut frames = source.decoder();
    let value = |sample: i16| [f32::from(sample) * std::f32::consts::FRAC_1_SQRT_2 / 32768.; 2];
    let full = |frames: &mut Frames| {
        frames.command(AudioCommand::MusicVolume {
            volume: 127,
            duration_ticks: 0,
        })
    };
    frames.command(AudioCommand::Music(MusicCommand::Play(7)))?;
    full(&mut frames)?;
    for &sample in &samples[..357] {
        assert_eq!(frames.frame()?.unwrap(), value(sample));
    }
    frames.apply_battle_command(Command::Begin(
        battle,
        Settings {
            music: 127,
            effects: 127,
            battle_effects: 127,
            voice: 127,
            stereo: true,
        },
        Some(song("battle-song")),
    ))?;
    full(&mut frames)?;
    for &sample in &samples[357..480] {
        assert_eq!(frames.frame()?.unwrap(), value(sample));
    }
    for _ in 0..340 {
        assert_eq!(frames.frame()?.unwrap(), value(-8000));
    }
    let player = &frames
        .battle
        .as_ref()
        .unwrap()
        .field
        .music
        .as_ref()
        .unwrap()
        .player
        .player;
    assert_eq!(
        player.position(),
        480,
        "battle must not advance the retained field song"
    );
    frames.apply_battle_command(Command::End(true))?;
    for _ in 820..960 {
        assert_eq!(frames.frame()?.unwrap(), value(-8000));
    }
    for &sample in &samples[480..880] {
        assert_eq!(frames.frame()?.unwrap(), value(sample));
    }
    assert_eq!(frames.studio.music_reverb(), mix.field_reverbs()[0]);
    assert!(frames.battle.is_none());

    // A selected song is the same recording in field and battle contexts.
    frames.command(AudioCommand::Music(MusicCommand::Play(8)))?;
    full(&mut frames)?;
    while !frames.frame.is_multiple_of(BLOCK_FRAMES as u64) {
        frames.frame()?;
    }
    assert_eq!(frames.frame()?.unwrap(), value(-8000));
    frames.command(AudioCommand::Music(MusicCommand::Play(7)))?;
    full(&mut frames)?;
    while !frames.frame.is_multiple_of(BLOCK_FRAMES as u64) {
        frames.frame()?;
    }
    assert_eq!(frames.frame()?.unwrap(), value(samples[0]));
    Ok(())
}

#[test]
fn named_battle_audio_uses_current_samples_context_and_aliases() -> Result<()> {
    let root = fixture()?;
    let program_path = "audio/sounds/test-cue/recipe.jsonc";
    let mut program = serde_json::from_slice::<resonance_audio::effect::Definition>(&fs::read(
        root.path().join(program_path),
    )?)?
    .into_program(&mut |path, _| Ok(fs::read(root.path().join(path))?.into()))?;
    program.reverbs = None;
    write(
        root.path(),
        program_path,
        &serde_json::to_vec(&resonance_audio::effect::Definition::Synthesized(
            resonance_audio::effect::Recipe::from_program(&program)?,
        ))?,
    )?;
    let (resources, score, tables) =
        test_score_data(resonance_audio::data::ScoreOrigin::SoundEffect);
    program.programs = resources.programs;
    program.score = score;
    program.tables = tables;
    write(
        root.path(),
        "audio/sounds/test-cue/recipe.jsonc",
        &serde_json::to_vec(&resonance_audio::effect::Definition::Synthesized(
            resonance_audio::effect::Recipe::from_program(&program)?,
        ))?,
    )?;
    write(
        root.path(),
        &sound_key(3).entry_path(),
        br#"{"kind":"effect","file":"audio/sounds/test-cue/recipe.jsonc"}"#,
    )?;
    let mut aliases: BTreeMap<u32, resonance_content::sound::Key> =
        serde_json::from_slice(&fs::read(root.path().join(field::SPEECH))?)?;
    aliases.insert(7, sound_key(65543));
    write(root.path(), field::SPEECH, &serde_json::to_vec(&aliases)?)?;
    let mut field = crate::field_audio::named_tests::read_choices(root.path())?;
    let field_environment = [[0.5, 0.5, 1., 0.5, 0.]; 2];
    field.reverbs = Some(field_environment);
    crate::field_audio::named_tests::write_choices(root.path(), &field)?;
    let mut definition = document::Definition {
        speech_rates: vec![field::Speech {
            ids: [sound_key(65543)].into(),
            sample_rate: Some(32028),
        }],
        reverbs: Some([[0.5, 0.5, 2., 0.5, 0.], field_environment[1]]),
        effect_spatial: DEFAULT_EFFECT_SPATIAL,
        voice_spatial: DEFAULT_VOICE_SPATIAL,
        scene_mix: None,
    };
    write(
        root.path(),
        document::PATH,
        &serde_json::to_vec(&definition)?,
    )?;
    let library = Library::open(root.path(), &[])?;
    let mut cache = Cache::default();
    let field = cache.capture_test_field(
        "fields/iselia/field.jsonc",
        &mut library.snapshot(),
        Diagnostics::new(true),
        || false,
    )?;
    let selected = Selection {
        music: [song("test-song")].into(),
        sounds: [sound_key(3)].into(),
        streams: [sound_key(65543)].into(),
        voices: [sound_key(65543)].into(),
    };
    let mut pinned = library.snapshot();
    let catalogue = document::Catalogue::capture(&mut pinned, &|| false)?;
    let before = Assets::capture_named(
        &catalogue,
        &selected,
        &mut pinned,
        Diagnostics::new(true),
        &mut cache,
        &|| false,
    )?;
    let field_cue = field.native_sound(3)?;
    let before_cue = before.mixer.native_sound(3)?;
    let before_program = before_cue.program().unwrap();
    assert_eq!(field_cue.reverbs(), field_environment);
    assert_eq!(before.mixer.reverbs, definition.reverbs.unwrap());
    assert_eq!(before_cue.reverbs(), before.mixer.reverbs);
    assert!(!Arc::ptr_eq(field_cue, before_cue));
    assert_eq!(
        field_cue.program().unwrap().resources().samples[&1].pcm,
        before_program.resources().samples[&1].pcm
    );
    assert!(Arc::ptr_eq(
        before.mixer.native_voice(7)?,
        before.mixer.native_voice(65543)?
    ));
    assert_eq!(before.mixer.native_voice(7)?.rate, 32028);
    assert!(before.mixer.native_voice(131079).is_err());

    definition.reverbs.as_mut().unwrap()[0][2] = 3.;
    write(
        root.path(),
        document::PATH,
        &serde_json::to_vec(&definition)?,
    )?;
    let mut fresh = Library::open(root.path(), &[])?.snapshot();
    let updated = document::Catalogue::capture(&mut fresh, &|| false)?;
    let changed = Assets::capture_named(
        &updated,
        &selected,
        &mut fresh,
        Diagnostics::new(true),
        &mut cache,
        &|| false,
    )?;
    assert_eq!(
        changed.mixer.native_sound(3)?.reverbs(),
        definition.reverbs.unwrap()
    );
    assert_eq!(before_cue.reverbs()[0][2], 2.);
    write(
        root.path(),
        "audio/instruments/test.flac",
        &flac(&[9000, 8000], 22050)?,
    )?;
    write(
        root.path(),
        "audio/speech/archive-a/line.flac",
        &flac(&[7000, 6000], 22050)?,
    )?;
    let mut fresh = Library::open(root.path(), &[])?.snapshot();
    let current = document::Catalogue::capture(&mut fresh, &|| false)?;
    let current = Assets::capture_named(
        &current,
        &selected,
        &mut fresh,
        Diagnostics::new(true),
        &mut cache,
        &|| false,
    )?;
    let current_program = current.mixer.native_sound(3)?.program().unwrap();
    assert_eq!(current_program.resources().samples[&1].pcm, [9000, 8000]);
    assert_eq!(before_program.resources().samples[&1].pcm, [16384]);
    assert_eq!(current.mixer.native_voice(7)?.value(0), 7000);
    assert_eq!(before.mixer.native_voice(7)?.value(0), 12000);
    assert_eq!(
        Assets::capture_named(
            &catalogue,
            &selected,
            &mut pinned,
            Diagnostics::new(true),
            &mut cache,
            &|| false
        )?
        .mixer
        .native_voice(7)?
        .value(0),
        12000
    );
    assert!(
        Assets::capture_named(
            &catalogue,
            &selected,
            &mut pinned,
            Diagnostics::default(),
            &mut cache,
            &|| true
        )
        .is_err()
    );
    fs::remove_file(root.path().join("audio/instruments/test.flac"))?;
    // An unrequested effect stays cold. Selecting it must fail under either
    // diagnostic policy; the independent voice-only capture remains valid.
    let mut voice_snapshot = library.snapshot();
    let voice_catalogue = document::Catalogue::capture(&mut voice_snapshot, &|| false)?;
    let voice_only = Assets::capture_named(
        &voice_catalogue,
        &Selection {
            streams: [sound_key(65543)].into(),
            ..Default::default()
        },
        &mut voice_snapshot,
        Diagnostics::new(true),
        &mut cache,
        &|| false,
    )?;
    assert_eq!(voice_only.mixer.native_voice(7)?.value(0), 7000);
    assert!(
        voice_only
            .mixer
            .named_sounds
            .values()
            .all(|source| source.effect().is_none())
    );
    let diagnostics = Diagnostics::default();
    let error = Assets::capture_named(
        &voice_catalogue,
        &selected,
        &mut library.snapshot(),
        diagnostics.clone(),
        &mut cache,
        &|| false,
    )
    .err()
    .context("selected broken effect was silently skipped")?;
    assert!(format!("{error:#}").contains("audio/instruments/test.flac"));
    assert!(
        !diagnostics.has_errors(),
        "selected failures return to the caller"
    );
    let mut fresh = Library::open(root.path(), &[])?.snapshot();
    let current = document::Catalogue::capture(&mut fresh, &|| false)?;
    assert!(
        Assets::capture_named(
            &current,
            &selected,
            &mut fresh,
            Diagnostics::new(true),
            &mut cache,
            &|| false
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn recorded_effects_follow_battle_entry_priority_and_return_to_field_ownership() -> Result<()> {
    let root = fixture()?;
    let entry = resonance_content::field_audio::ServiceCue::BattleEntry as i16;
    let mut effects: BTreeMap<u32, resonance_content::sound::Key> =
        serde_json::from_slice(&fs::read(root.path().join(field::EFFECTS))?)?;
    effects.insert(u32::try_from(entry)?, sound_key(3));
    write(root.path(), field::EFFECTS, &serde_json::to_vec(&effects)?)?;
    write(
        root.path(),
        "audio/sounds/test-cue/recipe.jsonc",
        br#"{
        "kind":"wave", "audio":"audio/effects/test-cue/sound.flac",
        "loop":{"start_frame":0,"end_frame":64}
    }"#,
    )?;
    write(
        root.path(),
        "audio/effects/test-cue/sound.flac",
        &flac(&[8000; 64], RATE)?,
    )?;
    let mut definition = crate::field_audio::named_tests::read_choices(root.path())?;
    definition.effects.insert(sound_key(3));
    crate::field_audio::named_tests::write_choices(root.path(), &definition)?;
    let mixer = Cache::default().capture_test_field(
        "fields/iselia/field.jsonc",
        &mut Library::open(root.path(), &[])?.snapshot(),
        Diagnostics::new(true),
        || false,
    )?;
    let battle = prepared_music(mixer.clone(), &Library::open(root.path(), &[])?)?;
    let (source, _control) = mixer.clone().session();
    let mut frames = source.decoder();
    frames.command(AudioCommand::Sound {
        id: entry,
        pan: 64,
        volume: 127,
        slot: None,
    })?;
    for _ in 0..37 {
        assert!(frames.frame()?.unwrap()[0] > 0.);
    }
    frames.apply_battle_command(Command::Begin(
        battle,
        Settings {
            music: 127,
            effects: 127,
            battle_effects: 127,
            voice: 127,
            stereo: true,
        },
        None,
    ))?;
    assert!(frames.sounds.is_empty());
    assert_eq!(frames.battle.as_ref().unwrap().effects.len(), 1);
    assert!(
        frames.frame()?.unwrap()[0] > 0.,
        "entry cue must survive the handoff"
    );
    frames.apply_battle_command(Command::Sound {
        category: EffectCategory::Battle,
        binding: Sound::Cue(3),
        score: mixer.native_sound(3)?.clone(),
        x: Some(0.),
        priority: 10,
    })?;
    for _ in 0..BLOCK_FRAMES {
        frames.frame()?;
    }
    assert_eq!(frames.battle.as_ref().unwrap().effects.len(), 2);
    frames.apply_battle_command(Command::End(true))?;
    assert!(frames.battle.is_none() && frames.sounds.is_empty());
    for _ in 0..(BLOCK_FRAMES + resonance_audio::RELEASE_FRAMES as usize) {
        frames.frame()?;
    }
    assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
    frames.command(AudioCommand::Sound {
        id: 3,
        pan: 0,
        volume: 127,
        slot: None,
    })?;
    let mut heard = false;
    for _ in 0..2 * BLOCK_FRAMES {
        heard |= frames.frame()?.unwrap()[0] > 0.;
    }
    assert!(heard, "returned field must still own its recorded cue");
    Ok(())
}

impl Assets {
    /// Render only the defeated actor's channel over the measured time to victory.
    pub(crate) fn check_defeat_voice_pcm(
        self: &Arc<Self>,
        channel: &[Vec<Cue>],
        voiced: bool,
    ) -> Result<()> {
        let (source, mut control) = self.mixer.clone().session();
        let mut frames = source.decoder();
        let mut playback = Playback::begin(
            &mut control,
            self.clone(),
            Settings {
                music: 0,
                effects: 0,
                battle_effects: 0,
                voice: 127,
                stereo: true,
            },
            None,
        )?;
        let mut audible = false;
        for (update, cues) in (1..).zip(channel) {
            let unfinished = playback
                .voices
                .first()
                .filter(|voice| !voice.complete.load(Ordering::Acquire))
                .map(|voice| voice.playback);
            playback.dispatch(cues, |_| None)?;
            let playing = playback.voices.first();
            if let Some(id) = unfinished {
                assert_eq!(
                    playing.map(|voice| voice.playback),
                    Some(id),
                    "defeat cry interrupted"
                );
            }
            if let Some(playing) = playing {
                assert_eq!(playing.priority, VoicePriority::Announcement);
            }
            audible |= render_through_update(&mut frames, &control, update)?;
        }
        playback.dispatch(&[], |_| None)?;
        assert_eq!(audible, voiced);
        ensure!(
            playback.voices.is_empty(),
            "defeat voice unfinished at victory"
        );
        Ok(())
    }
}
