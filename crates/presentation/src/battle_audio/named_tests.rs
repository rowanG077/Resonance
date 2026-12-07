use super::*;
use resonance_content::observe;
use resonance_content::{
    battle_audio::{Selection, document},
    field_audio::document as field,
    library::{Library, Snapshot},
};

fn battle_definition() -> document::Definition {
    document::Definition {
        speech_rates: Default::default(),
        reverbs: None,
        effect_spatial: DEFAULT_EFFECT_SPATIAL,
        voice_spatial: DEFAULT_VOICE_SPATIAL,
        scene_mix: None,
    }
}

fn stereo(music: u8, effects: u8, voice: u8) -> Settings {
    Settings {
        music,
        effects,
        battle_effects: effects,
        voice,
        stereo: true,
    }
}

fn prepared_music(root: &Overlay) -> Result<Arc<Assets>> {
    let library = root.library()?;
    let mixer = Cache::default().capture_fixture(&mut library.snapshot())?;
    let mut assets = Assets::with_mixer(mixer, Diagnostics::new(true));
    assets.sounds = library
        .catalogue::<resonance_content::sound::Definition>()?
        .clone();
    Ok(Arc::new(assets))
}

#[test]
#[ignore = "requires current RESONANCE_TEST_ASSETS; prepares Mithos's and Abyssion's health conversations and original PCM"]
fn health_conversations_bind_party_branches_and_play_original_audio() -> Result<()> {
    use resonance_events::{
        battle::{DefeatPolicy, Setup},
        party::Party,
    };
    use resonance_game::battle::encounter::{
        Assets as EncounterAssets, PrepareOptions, fixtures::native_formation,
    };
    let root = asset_root()?;
    let library = Library::open(&root, &[])?;
    let (files, data) = crate::test_support::gameplay(&library)?;
    let diagnostics = files.diagnostics().clone();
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
            &data,
            &party,
            Setup {
                music: Some(library.native_key(93)?),
                ..native_formation(&library, formation, 60, DefeatPolicy::GameOver)?
            },
            diagnostics.clone(),
            &|| false,
        )?;
        let (assets, mut prepared, selected) = inputs.prepare_named(PrepareOptions {
            random_seed: 17,
            field: Some(library.native_key(136)?),
            story: 1_000_000,
            ..Default::default()
        })?;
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
        let (mut frames, mut playback) = audio.speech_session()?;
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
            if frames.render_update(&playback.control, update)? > 0.
                && let Some(id) = speaking
            {
                audible.insert(id);
            }
            if heard.len() == expected.len()
                && audible.len() == expected.len()
                && playback.busy_voices() == ActorSet::default()
            {
                break;
            }
        }
        observe!("conversation";
            heard => expected;
            audible => expected.into_iter().collect();
            playback.busy_voices() => ActorSet::default(), "final dialogue stream did not finish";
            !diagnostics.has_errors();
        );
    }
    Ok(())
}

resonance_content::scenarios! {
    setup { let root = fixture()?; }

    recorded_music_volume_curve_survives_battle_entry_song_changes_and_return {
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
    }

    a_shared_mix_edit_reaches_field_and_battle_and_preserves_captured_settings {
        use resonance_content::field_audio::mix::{Mix, PATH};
        root.save(document::PATH, &battle_definition())?;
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
        let layer = Overlay::empty()?;
        layer.save(PATH, &mix)?;
        let music_reverb = [0.5, 0.5, 5., 0.5, 0.];
        let key = layer.define_song("test-song", Some(music_reverb))?;
        let edited = root.modded("shared-mix", &layer)?;
        let mut snapshot = edited.snapshot();
        let battle = document::Catalogue::capture(&mut snapshot, &|| false)?;
        let field = Cache::default().capture_fixture(&mut snapshot)?;
        observe!(
            battle.audio.reverbs => mix.battle_reverbs(), field.reverbs => mix.field_reverbs(),
            battle.audio.voice_gains[64] => 0.5, field.voice_gains[64] => 0.5,
            field.named_music[&key].reverb => Some(music_reverb),
            battle.music.get(&key)?.reverb.map(Into::<[f32; 5]>::into) => Some(music_reverb),
            before.music.get(&key)?.reverb.is_none(),
            before.audio.reverbs[0][2] => 2.,
            document::Catalogue::capture(&mut pinned, &|| false)?.audio.reverbs[0][2] => 2.,
        );
        let mut choices = snapshot
            .json::<resonance_content::field::document::Definition>(
                "fields/iselia/field.jsonc",
                1024 * 1024,
            )?
            .audio;
        choices.reverbs = Some([[0.5, 0.5, 6., 0.5, 0.]; 2].into());
        let local = choices.environment(&mut snapshot)?;
        observe!(local.reverbs[0][2] => 6., local.voice_gains[64] => 0.5);
    }

    recorded_battle_handoff_preserves_queued_pcm_position_and_inherited_environment {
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
        let enter = Command::Begin(battle, stereo(127, 127, 127), Some(song("battle-song")));
        frames.apply_battle_command(enter)?;
        frames.command(music_volume(127, 0))?;
        frames.expect_recording(&samples[357..480])?;
        frames.expect_recording(&[-8000; 340])?;
        let player = &frames.battle().field.music.as_ref().unwrap().player;
        assert_eq!(player.position(), 480, "battle advanced the retained field song");
        frames.apply_battle_command(Command::End(true))?;
        frames.expect_recording(&[-8000; 960 - 820])?;
        frames.expect_recording(&samples[480..880])?;
        observe!(frames.studio.music_reverb() => mix.field_reverbs()[0], frames.battle.is_none());

        // A selected song is the same recording in field and battle contexts.
        for (song, first) in [(8, -8000), (7, samples[0])] {
            frames.at_full_volume(MusicCommand::Play(song))?;
            frames.align_block()?;
            assert_eq!(frames.pcm()?, centered_sample(first));
        }
    }

    named_battle_audio_uses_current_samples_context_and_aliases {
        let definition: resonance_content::sound::Definition =
            root.read("audio/sounds/test-cue/sound.jsonc")?;
        let resonance_content::sound::Definition::Synthesized(program) = definition else {
            anyhow::bail!("expected a synthesized effect")
        };
        assert!(program.reverbs.is_none(), "effect overrides scene reverb");
        let mut aliases: BTreeMap<u32, resonance_content::sound::Key> = root.read(field::SPEECH)?;
        aliases.insert(7, sound_key(65543));
        root.save(field::SPEECH, &aliases)?;
        let mut field = root.choices()?;
        let field_environment = [[0.5, 0.5, 1., 0.5, 0.]; 2];
        field.reverbs = Some(field_environment.into());
        root.set_choices(&field)?;
        let mut definition = document::Definition {
            speech_rates: [(sound_key(65543), 32028)].into(),
            reverbs: Some([[0.5, 0.5, 2., 0.5, 0.], field_environment[1]].into()),
            ..battle_definition()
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
        // Retain the snapshot together with the catalogue it resolved. Fresh
        // captures share the weak cache without changing retained recordings.
        let layer = |library: &Library| -> Result<_> {
            let mut snapshot = library.snapshot();
            Ok((document::Catalogue::capture(&mut snapshot, &|| false)?, snapshot))
        };
        let mut capture = |(catalogue, snapshot): &mut (document::Catalogue, Snapshot),
                           selection: &Selection, diagnostics, cancelled| {
            Assets::capture_named(catalogue, selection, snapshot, diagnostics, &mut cache, &|| cancelled)
        };
        let mut pinned = layer(&library)?;
        let strict = || Diagnostics::new(true);
        let before = capture(&mut pinned, &selected, strict(), false)?;
        let field_cue = field.native_sound(3)?;
        let before_cue = before.mixer.native_sound(3)?;
        observe!(
            field_cue.reverbs() => field_environment,
            before.mixer.reverbs => <[[f32; 5];2]>::from(definition.reverbs.unwrap()),
            before_cue.reverbs() => before.mixer.reverbs,
            !Arc::ptr_eq(field_cue, before_cue),
            field.instrument()?.pcm => before.mixer.instrument()?.pcm,
            Arc::ptr_eq(before.mixer.native_voice(7)?, before.mixer.native_voice(65543)?),
            before.mixer.native_voice(7)?.rate => 32028,
            before.mixer.native_voice(131079).is_err(),
        );

        definition
            .reverbs
            .as_mut()
            .unwrap()
            .auxiliary_a
            .decay_seconds = 3.;
        root.save(document::PATH, &definition)?;
        let fresh = || layer(&root.library()?);
        let changed = capture(&mut fresh()?, &selected, strict(), false)?;
        observe!(
            changed.mixer.native_sound(3)?.reverbs() => <[[f32; 5];2]>::from(definition.reverbs.unwrap()),
            before_cue.reverbs()[0][2] => 2.,
        );
        root.mono(INSTRUMENT, &[9000, 8000], 22050)?;
        root.mono(FIRST_LINE, &[7000, 6000], 22050)?;
        let current = capture(&mut fresh()?, &selected, strict(), false)?;
        observe!("replaced files";
            current.mixer.instrument()?.pcm => [9000, 8000];
            before.mixer.instrument()?.pcm => [16384];
            current.mixer.native_voice(7)?.value(0) => 7000;
            before.mixer.native_voice(7)?.value(0) => 12000;
        );
        let retained = capture(&mut pinned, &selected, strict(), false)?;
        retained.mixer.assert_voice(7, 32028, &[12000]);
        assert!(capture(&mut pinned, &selected, Diagnostics::default(), true).is_err());
        fs::remove_file(root.path().join(INSTRUMENT))?;
        // An unrequested effect stays cold. Selecting it must fail under either
        // diagnostic policy. The independent voice-only capture remains valid.
        let mut voice_layer = layer(&library)?;
        let voices = Selection {
            streams: [sound_key(65543)].into(),
            ..Default::default()
        };
        let voice_only = capture(&mut voice_layer, &voices, strict(), false)?;
        observe!(voice_only.mixer.native_voice(7)?.value(0) => 7000, voice_only.mixer.counts().1 => 0);
        let diagnostics = Diagnostics::default();
        voice_layer.1 = library.snapshot();
        rejected(
            capture(&mut voice_layer, &selected, diagnostics.clone(), false),
            INSTRUMENT,
        );
        assert!(!diagnostics.has_errors(), "selected failures must return to the caller");
        assert!(capture(&mut fresh()?, &selected, strict(), false).is_err());
    }

    recorded_effects_follow_battle_entry_priority_and_return_to_field_ownership {
        let entry = resonance_content::field_audio::ServiceCue::BattleEntry as i16;
        let mut effects: BTreeMap<u32, resonance_content::sound::Key> = root.read(field::EFFECTS)?;
        effects.insert(u32::try_from(entry)?, sound_key(3));
        root.save(field::EFFECTS, &effects)?;
        root.write(
            "audio/sounds/test-cue/sound.jsonc",
            br#"{
            "kind":"effect", "file":"audio/effects/test-cue/sound.flac",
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
        observe!(frames.sounds.is_empty(), frames.battle().effects.len() => 1);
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
    }
}

impl Assets {
    fn speech_session(self: &Arc<Self>) -> Result<(Frames, Playback)> {
        let (frames, mut control) = test_session(self.mixer.clone());
        let playback = Playback::begin(&mut control, self.clone(), stereo(0, 0, 127), None)?;
        Ok((frames, playback))
    }

    /// Render only the defeated actor's channel over the measured time to victory.
    pub(crate) fn check_defeat_voice_pcm(
        self: &Arc<Self>,
        channel: &[Vec<Cue>],
        voiced: bool,
    ) -> Result<()> {
        let (mut frames, mut playback) = self.speech_session()?;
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
            audible |= frames.render_update(&playback.control, update)? > 0.;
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
