use super::*;
use resonance_content::{
    battle_audio::{Selection, document},
    field_audio::document as field,
    library::Library,
};

fn stereo(music: u8, effects: u8, voice: u8) -> Settings {
    Settings {
        music,
        effects,
        battle_effects: effects,
        voice,
        stereo: true,
    }
}

fn prepared_music(root: &Package) -> Result<Arc<Assets>> {
    let library = root.library()?;
    let mixer = Cache::default().capture_fixture(&mut library.snapshot())?;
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
    let root = asset_root()?;
    let library = Library::open(&root, &[])?;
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
        let (assets, mut prepared, selected) = inputs.prepare_named(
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
        )?;
        let catalogue = &assets.audio;
        // Voice selectors use the explicit voice adapter, not the sound-cue table.
        let mut requested = Selection::default();
        let mut lines = Vec::new();
        for &id in &expected {
            let key = catalogue.bindings.voices.target(id)?;
            assert!(selected.streams.contains(key), "missing voice {id}");
            requested.streams.insert(key.clone());
            lines.push((catalogue.bind(key, sound::Role::RecordedVoice)?, id));
        }
        let audio = Assets::capture_named(
            catalogue,
            &requested,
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
        let (mut frames, mut control) = test_session(audio.mixer.clone());
        let mut playback = Playback::begin(&mut control, audio.clone(), stereo(0, 0, 127), None)?;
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
                    && let Some(&(_, id)) = lines.iter().find(|(binding, _)| *binding == sound)
                {
                    assert!(
                        playback.active_voices().all(|voice| voice.actor != actor),
                        "dialogue stream {id} interrupted the preceding line"
                    );
                    heard.push(id);
                    speaking = Some(id);
                }
            }
            playback.centered(&frame.cues)?;
            if frames.render_update(&control, update)? > 0.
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
    let mut mix: serde_json::Value = root.read(path)?;
    let gains = super::tests::curve();
    mix["music_gains"] = serde_json::to_value(gains.as_slice())?;
    root.save(path, &mix)?;
    let battle = prepared_music(&root)?;
    let mixer = battle.mixer.clone();
    let sample = centered_sample(16384)[0];
    for level in [0, 32, 64, 127] {
        let (mut frames, mut control) = test_session(mixer.clone());
        control.levels([level, 0, 0])?;
        frames.command(play(7))?;
        // A newly selected track fades up the configured controller curve.
        frames.advance(BLOCK_FRAMES * 10)?;
        for interrupted in [false, true] {
            if interrupted {
                // The scripted fade must start at the current, capped music level.
                control.send(music_volume(0, 60))?;
            }
            let position = f32::from(level) * frames.frame as f32 / RATE.div_ceil(10) as f32;
            let low = position as usize;
            let expected = sample * (gains[low] + (gains[low + 1] - gains[low]) * position.fract());
            let first = frames.pcm()?[0];
            assert!((first - expected).abs() < 1e-6);
            frames.advance(BLOCK_FRAMES - 2)?;
            let last = frames.pcm()?[0];
            if interrupted && level > 0 {
                assert!(last < first, "the scripted fade must reverse the fade-in");
            }
        }
        for phase in 0..4 {
            match phase {
                1 => frames.apply_battle_command(Command::Begin(
                    battle.clone(),
                    stereo(level, 0, 0),
                    Some(song("test-song")),
                ))?,
                2 => {
                    frames.command(AudioCommand::Music(MusicCommand::Stop))?;
                    frames.command(play(7))?;
                }
                3 => frames.apply_battle_command(Command::End(true))?,
                _ => (),
            }
            frames.command(music_volume(127, 0))?;
            let expected = sample * gains[usize::from(level)];
            for _ in 0..BLOCK_FRAMES * 2 {
                for sample in frames.pcm()? {
                    assert!(
                        (sample - expected).abs() < 1e-7,
                        "level {level}, phase {phase}: {sample} != {expected}"
                    );
                }
            }
        }
        control.check()?;
    }
    let (mut frames, mut control) = test_session(mixer);
    control.send(play(7))?;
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
            control.send(music_volume(volume, 0))?;
        }
        let expected = sample * gains[expected];
        for _ in 0..BLOCK_FRAMES {
            assert_eq!(frames.pcm()?, [expected; 2]);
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
    root.save(document::PATH, &definition)?;
    let library = root.library()?;
    let mut pinned = library.snapshot();
    let before = document::Catalogue::capture(&mut pinned, &|| false)?;
    let mut document: serde_json::Value =
        pinned.json(PATH, resonance_content::preparation::JSON_LIMIT)?;
    for (bus, decay) in [("field_reverbs", 3.), ("battle_reverbs", 4.)] {
        let preset = document[bus]["auxiliary_a"].as_str().unwrap().to_owned();
        document["reverbs"][preset]["decay_seconds"] = decay.into();
    }
    document["voice_gains"][64] = 0.5.into();
    let mix: Mix = serde_json::from_value(document)?;
    let layer = Package::new()?;
    layer.save(PATH, &mix)?;
    let music_reverb = [0.5, 0.5, 5., 0.5, 0.];
    let key = layer.define_song("test-song", Some(music_reverb))?;
    let edited = root.modded("shared-mix", &layer)?;
    let mut snapshot = edited.snapshot();
    let battle = document::Catalogue::capture(&mut snapshot, &|| false)?;
    let field = Cache::default().capture_fixture(&mut snapshot)?;
    assert_eq!(battle.audio.reverbs, mix.battle_reverbs());
    assert_eq!(field.reverbs, mix.field_reverbs());
    assert_eq!(battle.audio.voice_gains[64], 0.5);
    assert_eq!(field.voice_gains[64], 0.5);
    assert_eq!(field.named_music[&key].reverb, Some(music_reverb));
    let selected = battle.music.get(&key)?.reverb.map(Into::<[f32; 5]>::into);
    assert_eq!(selected, Some(music_reverb));
    assert!(before.music.get(&key)?.reverb.is_none());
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
    let samples = music_ramp();
    root.looped("audio/music/test-song.flac", &samples, RATE)?;
    root.looped("audio/music/battle-song.flac", &[-8000; 128], RATE)?;
    root.write(
        field::MUSIC,
        br#"{"7":"audio/music/test-song","8":"audio/music/battle-song"}"#,
    )?;
    let mut definition = root.choices()?;
    definition.music.insert(song("battle-song"));
    let mix: resonance_content::field_audio::mix::Mix =
        root.read(resonance_content::field_audio::mix::PATH)?;
    for (name, parameters) in [
        ("test-song", mix.field_reverbs()[0]),
        ("battle-song", mix.battle_reverbs()[0]),
    ] {
        root.define_song(name, Some(parameters))?;
    }
    root.save(resonance_content::field_audio::mix::PATH, &mix)?;
    root.set_choices(&definition)?;
    let battle = prepared_music(&root)?;
    let mixer = battle.mixer.clone();
    let (mut frames, _control) = test_session(mixer.clone());
    frames.at_full_volume(MusicCommand::Play(7))?;
    frames.expect_recording(&samples[..357])?;
    frames.apply_battle_command(Command::Begin(
        battle,
        stereo(127, 127, 127),
        Some(song("battle-song")),
    ))?;
    frames.command(music_volume(127, 0))?;
    frames.expect_recording(&samples[357..480])?;
    frames.expect_recording(&[-8000; 340])?;
    let player = &frames.battle().field.music.as_ref().unwrap().player.player;
    assert_eq!(
        player.position(),
        480,
        "battle must not advance the retained field song"
    );
    frames.apply_battle_command(Command::End(true))?;
    frames.expect_recording(&[-8000; 960 - 820])?;
    frames.expect_recording(&samples[480..880])?;
    assert_eq!(frames.studio.music_reverb(), mix.field_reverbs()[0]);
    assert!(frames.battle.is_none());

    // A selected song is the same recording in field and battle contexts.
    for (song, first) in [(8, -8000), (7, samples[0])] {
        frames.at_full_volume(MusicCommand::Play(song))?;
        frames.align_block()?;
        assert_eq!(frames.pcm()?, centered_sample(first));
    }
    Ok(())
}

#[test]
fn named_battle_audio_uses_current_samples_context_and_aliases() -> Result<()> {
    let root = fixture()?;
    let definition: resonance_audio::effect::Definition =
        root.read("audio/sounds/test-cue/recipe.jsonc")?;
    let program =
        definition.into_program(&mut |path, _| Ok(fs::read(root.path().join(path))?.into()))?;
    assert!(
        program.reverbs.is_none(),
        "effect should use the current scene's reverb"
    );
    let mut aliases: BTreeMap<u32, resonance_content::sound::Key> = root.read(field::SPEECH)?;
    aliases.insert(7, sound_key(65543));
    root.save(field::SPEECH, &aliases)?;
    let mut field = root.choices()?;
    let field_environment = [[0.5, 0.5, 1., 0.5, 0.]; 2];
    field.reverbs = Some(field_environment);
    root.set_choices(&field)?;
    let mut definition = document::Definition {
        speech_rates: vec![speech([65543], Some(32028))],
        reverbs: Some([[0.5, 0.5, 2., 0.5, 0.], field_environment[1]]),
        effect_spatial: DEFAULT_EFFECT_SPATIAL,
        voice_spatial: DEFAULT_VOICE_SPATIAL,
        scene_mix: None,
    };
    root.save(document::PATH, &definition)?;
    let library = root.library()?;
    let mut cache = Cache::default();
    let field = cache.capture_fixture(&mut library.snapshot())?;
    let selected = Selection {
        music: [song("test-song")].into(),
        sounds: [sound_key(3)].into(),
        streams: [sound_key(65543)].into(),
        voices: [sound_key(65543)].into(),
    };
    let capture = |cache: &mut Cache,
                   catalogue: &document::Catalogue,
                   snapshot: &mut resonance_content::library::Snapshot| {
        Assets::capture_named(
            catalogue,
            &selected,
            snapshot,
            Diagnostics::new(true),
            cache,
            &|| false,
        )
    };
    let mut pinned = library.snapshot();
    let catalogue = document::Catalogue::capture(&mut pinned, &|| false)?;
    let before = capture(&mut cache, &catalogue, &mut pinned)?;
    let field_cue = field.native_sound(3)?;
    let before_cue = before.mixer.native_sound(3)?;
    assert_eq!(field_cue.reverbs(), field_environment);
    assert_eq!(before.mixer.reverbs, definition.reverbs.unwrap());
    assert_eq!(before_cue.reverbs(), before.mixer.reverbs);
    assert!(!Arc::ptr_eq(field_cue, before_cue));
    assert_eq!(field.instrument()?.pcm, before.mixer.instrument()?.pcm);
    assert!(Arc::ptr_eq(
        before.mixer.native_voice(7)?,
        before.mixer.native_voice(65543)?
    ));
    assert_eq!(before.mixer.native_voice(7)?.rate, 32028);
    assert!(before.mixer.native_voice(131079).is_err());

    definition.reverbs.as_mut().unwrap()[0][2] = 3.;
    root.save(document::PATH, &definition)?;
    let fresh = |cache: &mut Cache| {
        let mut snapshot = root.library()?.snapshot();
        let current = document::Catalogue::capture(&mut snapshot, &|| false)?;
        capture(cache, &current, &mut snapshot)
    };
    let changed = fresh(&mut cache)?;
    assert_eq!(
        changed.mixer.native_sound(3)?.reverbs(),
        definition.reverbs.unwrap()
    );
    assert_eq!(before_cue.reverbs()[0][2], 2.);
    root.mono("audio/instruments/test.flac", &[9000, 8000], 22050)?;
    root.mono("audio/speech/archive-a/line.flac", &[7000, 6000], 22050)?;
    let current = fresh(&mut cache)?;
    assert_eq!(current.mixer.instrument()?.pcm, [9000, 8000]);
    assert_eq!(before.mixer.instrument()?.pcm, [16384]);
    assert_eq!(current.mixer.native_voice(7)?.value(0), 7000);
    assert_eq!(before.mixer.native_voice(7)?.value(0), 12000);
    let retained = capture(&mut cache, &catalogue, &mut pinned)?;
    retained.mixer.assert_voice(7, 32028, &[12000]);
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
    assert_eq!(voice_only.mixer.counts().1, 0);
    let diagnostics = Diagnostics::default();
    let result = Assets::capture_named(
        &voice_catalogue,
        &selected,
        &mut library.snapshot(),
        diagnostics.clone(),
        &mut cache,
        &|| false,
    );
    rejected(result, "audio/instruments/test.flac");
    assert!(
        !diagnostics.has_errors(),
        "selected failures return to the caller"
    );
    assert!(fresh(&mut cache).is_err());
    Ok(())
}

#[test]
fn recorded_effects_follow_battle_entry_priority_and_return_to_field_ownership() -> Result<()> {
    let root = fixture()?;
    let entry = resonance_content::field_audio::ServiceCue::BattleEntry as i16;
    let mut effects: BTreeMap<u32, resonance_content::sound::Key> = root.read(field::EFFECTS)?;
    effects.insert(u32::try_from(entry)?, sound_key(3));
    root.save(field::EFFECTS, &effects)?;
    root.write(
        "audio/sounds/test-cue/recipe.jsonc",
        br#"{
        "kind":"wave", "audio":"audio/effects/test-cue/sound.flac",
        "loop":{"start_frame":0,"end_frame":64}
    }"#,
    )?;
    root.mono("audio/effects/test-cue/sound.flac", &[8000; 64], RATE)?;
    let mut definition = root.choices()?;
    definition.effects.insert(sound_key(3));
    root.set_choices(&definition)?;
    let battle = prepared_music(&root)?;
    let mixer = battle.mixer.clone();
    let (mut frames, _control) = test_session(mixer.clone());
    frames.command(test_sound(entry, None))?;
    for _ in 0..37 {
        assert!(frames.pcm()?[0] > 0.);
    }
    frames.apply_battle_command(Command::Begin(battle, stereo(127, 127, 127), None))?;
    assert!(frames.sounds.is_empty());
    assert_eq!(frames.battle().effects.len(), 1);
    assert!(frames.pcm()?[0] > 0., "entry cue must survive the handoff");
    frames.apply_battle_command(Command::Sound {
        category: EffectCategory::Battle,
        cue: Positioned::new(
            Sound::Cue(3),
            mixer.native_sound(3)?.clone(),
            Some(0.),
            frames.battle().assets.effect_spatial,
        )?,
        priority: 10,
    })?;
    frames.advance(BLOCK_FRAMES)?;
    assert_eq!(frames.battle().effects.len(), 2);
    frames.apply_battle_command(Command::End(true))?;
    assert!(frames.battle.is_none() && frames.sounds.is_empty());
    frames.advance(BLOCK_FRAMES + resonance_audio::RELEASE_FRAMES as usize)?;
    assert_eq!(frames.pcm()?, [0.; 2]);
    frames.command(sound_at(3, None, 0, 127))?;
    let mut heard = false;
    for _ in 0..2 * BLOCK_FRAMES {
        heard |= frames.pcm()?[0] > 0.;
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
        let (mut frames, mut control) = test_session(self.mixer.clone());
        let mut playback = Playback::begin(&mut control, self.clone(), stereo(0, 0, 127), None)?;
        let mut audible = false;
        for (update, cues) in (1..).zip(channel) {
            let unfinished = playback
                .voices
                .first()
                .filter(|voice| !voice.complete.load(Ordering::Acquire))
                .map(|voice| voice.playback);
            playback.centered(cues)?;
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
            audible |= frames.render_update(&control, update)? > 0.;
        }
        playback.centered(&[])?;
        assert_eq!(audible, voiced);
        ensure!(
            playback.voices.is_empty(),
            "defeat voice unfinished at victory"
        );
        Ok(())
    }
}
