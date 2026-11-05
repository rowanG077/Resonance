use super::*;
use crate::audio::fixtures::TestPcm;
use crate::{
    field_test::Scene,
    loading::Resident,
    new_game::{self, Session},
};
use resonance_content::library::Library;
use resonance_events::input::{Button, Buttons};
use resonance_game::field::FieldInput;

fn queued_voices(
    control: &Control,
    frames: &mut Frames,
    count: usize,
) -> Result<Vec<Arc<AtomicBool>>> {
    let mut waiting = Vec::new();
    for index in 0..count {
        let token = control.queue_voice(7)?;
        waiting.push(token);
        if index + 1 < count {
            frames.frame()?;
        }
    }
    Ok(waiting)
}

fn install_player(
    app: &mut App,
    session: Session,
    control: Control,
    source: FieldSource,
) -> Entity {
    app.init_resource::<bevy::asset::Assets<FieldSource>>()
        .add_message::<AppExit>()
        .insert_resource(crate::diagnostics::Diagnostics(control.diagnostics.clone()))
        .insert_resource(session)
        .insert_resource(control);
    let world = app.world_mut();
    let handle = world
        .resource_mut::<bevy::asset::Assets<FieldSource>>()
        .add(source);
    world.spawn(AudioPlayer(handle)).id()
}

fn player_frames(world: &mut World) -> Result<Frames> {
    let mut players = world.query::<&AudioPlayer<FieldSource>>();
    let player = players.single(world)?;
    Ok(world
        .resource::<bevy::asset::Assets<FieldSource>>()
        .get(&player.0)
        .unwrap()
        .decoder())
}

fn native_field(root: &Path, original: u32) -> Result<resonance_content::field::document::Key> {
    let library = Library::open(root, &[])?;
    library.native_key::<resonance_content::field::document::Definition>(original)
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; original Meltokio sewer script and PCM synthesis without a device"]
fn meltokio_sewer_background_audio_survives_idle_updates() -> Result<()> {
    let root = asset_root()?;
    let mut scene = Scene::story(&root, 466, 1_304_000, |entry| {
        entry.position = [472.98508, 3736.6846, 1170.];
        entry.persistent.event_flags.insert(65);
        Ok(())
    })?;
    scene.advance_until(resonance_game::field::FieldSession::player_has_control)?;
    scene.ticks(1800, Default::default())?;
    ensure!(scene.player_has_control(), "sewer idle scene lost control");
    let background = scene.native_sound(318)?;
    let cues = scene
        .audio
        .commands
        .iter()
        .filter(|(_, _, command)| {
            matches!(command,
                AudioCommand::Named(NamedAudioCommand::Sound { sound, repeat: false, .. })
                    if sound == &background
            )
        })
        .count();
    ensure!(cues >= 2, "sewer background audio did not repeat: {cues}");
    Ok(())
}

#[test]
#[ignore = "requires named RESONANCE_TEST_ASSETS; plays recorded world music and native vehicle cues without a device"]
fn original_world_music_and_vehicle_sounds_render_from_verified_assets() -> Result<()> {
    let root = asset_root()?;
    let package = crate::overworld::Package::prepare(
        &root,
        &mut Default::default(),
        || false,
        Diagnostics::new(true),
    )?;
    let bank = package.audio;
    for id in [2, 3, 4, 5] {
        let (mut frames, control) = test_session(bank.clone());
        control.send(play(id))?;
        ensure!(
            frames.peak(RATE as usize * 2)? > 0.001,
            "silent world music {id}"
        );
    }
    for id in [24, 25] {
        let (mut frames, control) = test_session(bank.clone());
        control.send(AudioCommand::RepeatSound {
            id,
            pan: 64,
            volume: 64,
            slot: 15,
        })?;
        frames.peak(RATE as usize * 7)?;
        ensure!(
            frames.peak(RATE as usize)? > 0.001,
            "silent world vehicle {id}"
        );
        assert_eq!(
            frames
                .sounds
                .iter()
                .filter(|sound| sound.slot == Some(15))
                .count(),
            1
        );
        control.send(AudioCommand::StopSound(15))?;
        frames.frame()?;
        assert!(frames.sounds.iter().all(|sound| sound.slot != Some(15)));
        assert!(frames.sounds.iter().all(|sound| sound.repeat.is_none()));
        // Both engine loops have a fade longer than a mixer block.
        frames.advance(RATE as usize / 20)?;
        ensure!(
            !frames.sounds.is_empty(),
            "vehicle sound {id} lost its fade"
        );
        for _ in 0..RATE * 2 {
            if frames.sounds.is_empty() {
                break;
            }
            frames.frame()?;
        }
        ensure!(frames.sounds.is_empty(), "vehicle sound {id} kept playing");
    }
    Ok(())
}

pub(crate) fn assert_cinematic_inherits_muted_music(session: Session) -> Result<Session> {
    let bank = session.audio.clone().expect("destination bank");
    let mut assets = synthetic_assets();
    // Keep the recording longer than the rendered blocks to observe its clock.
    let recording = crate::audio::Recording::test(&[[12000; 2]; BLOCK_FRAMES * 3], None)?.0;
    test_insert_music(&mut assets, 0, recording, None);
    let (source, mut control) = Arc::new(assets).session();
    control.send(play(0))?;
    control.send(music_volume(0, 0))?;
    let mut frames = source.decoder();
    assert_eq!(frames.pcm()?, [0.; 2]);
    control.leave_field()?;
    let mut world = World::new();
    world.insert_resource(control);
    world.insert_resource(session);
    assert!(prepare_handoff(&mut world)?);
    assert!(Arc::ptr_eq(&world.resource::<Control>().assets, &bank));
    assert_eq!(frames.peak(BLOCK_FRAMES)?, 0.);
    let music = frames.music.as_ref().expect("inherited music");
    assert_eq!(music.key, test_music_key(0));
    assert_eq!(music.player.player.position(), (2 * BLOCK_FRAMES) as u64);
    Ok(world.remove_resource().unwrap())
}

#[test]
fn failed_sound_preserves_music_and_reports_once_in_each_error_policy() -> Result<()> {
    for paranoid in [false, true] {
        let mut assets = synthetic_assets();
        assets.diagnostics = Diagnostics::new(paranoid);
        let samples: Vec<_> = (0..500)
            .map(|frame| [frame * 23 - 5000, 5000 - frame * 19])
            .collect();
        let music = crate::audio::Recording::test(&samples, Some(0..500))?.0;
        test_insert_music(&mut assets, 0, music, None);
        let effect = broken_score(9, assets.reverbs)?;
        test_insert_sound(&mut assets, 9, effect);
        let (mut frames, control) = test_session(assets.clone());
        let (mut reference, reference_control) = test_session(assets);
        control.send(play(0))?;
        reference_control.send(play(0))?;
        control.send(test_sound(9, None))?;
        rejected(frames.frame(), "instruction budget exhausted");
        assert!(frames.music.is_some());
        assert!(frames.sounds.is_empty());
        assert_eq!(frames.track().player.player.position(), 0);
        assert_eq!(frames.frame, 0);
        assert!(frames.compare(&mut reference, 320)? > 0.);
        assert_eq!((frames.frame, reference.frame), (320, 320));
    }
    Ok(())
}

#[test]
fn interrupted_voices_finish_at_their_last_consumed_frame() -> Result<()> {
    let assets = voice_assets(Diagnostics::new(true), RATE as usize * 12);
    let (mut frames, control) = test_session(assets);
    let replaced = control.queue_voice(7)?;
    assert!(frames.pcm()?[0] > 0.);
    let stopped = control.queue_voice(7)?;
    assert!(frames.pcm()?[0] > 0.);
    control.assert_finished_at(&replaced, 1);
    assert!(!stopped.load(Ordering::Acquire));
    control.send(AudioCommand::StopVoice)?;
    assert_eq!(frames.pcm()?, [0.; 2]);
    control.assert_finished_at(&stopped, 2);
    assert_eq!(control.pending_completions(), 0);
    Ok(())
}

#[test]
fn rejected_field_handoff_can_retry_the_same_prepared_bank() -> Result<()> {
    let (source, mut control) = Arc::new(synthetic_assets()).session();
    control.fill_queue();
    let destination = Arc::new(voice_assets(Diagnostics::new(true), 32));
    assert!(control.enter_field(destination.clone()).is_err());
    let mut frames = source.decoder();
    frames.frame()?;
    assert!(frames.assets.native_voice(7).is_err());
    control.enter_field(destination.clone())?;
    control.send(AudioCommand::voice(7))?;
    assert!(frames.pcm()?[0] > 0.);
    assert!(Arc::ptr_eq(&frames.assets, &destination));
    Ok(())
}

// Share immutable preparation across these device-free handoff cases; each
// invocation still gets a fresh VM, party, commands and audio owner.
pub(super) fn handoff_session() -> Result<Session> {
    static PACKAGE: std::sync::OnceLock<
        std::result::Result<Arc<crate::new_game::FieldPackage>, String>,
    > = std::sync::OnceLock::new();
    let package = PACKAGE
        .get_or_init(|| {
            asset_root()
                .and_then(|root| Scene::prepare(&root, 5))
                .map(Arc::new)
                .map_err(|error| format!("{error:#}"))
        })
        .as_ref()
        .map_err(|error| anyhow::anyhow!(error.clone()))?;
    Session::load_prepared(package.clone(), None, None)
}

fn pending_commands(world: &World) -> &[AudioCommand] {
    &world.resource::<Session>().events().world.audio_commands
}

fn muted_mono_session(effects: Option<u8>) -> Result<Session> {
    let mut session = handoff_session()?;
    let party = session.events_mut().world.party.as_mut().unwrap();
    let settings = &mut party.settings.preferences;
    settings.stereo = false;
    settings.event_voiceover = false;
    if let Some(level) = effects {
        settings.volumes.music = 71;
        settings.volumes.effects = level;
    }
    Ok(session)
}

pub(super) fn handoff_world(session: Session, control: Control) -> World {
    let mut world = World::new();
    world.init_resource::<Resident>();
    world.insert_resource(session);
    world.insert_resource(control);
    world
}

fn assert_deferred(result: Result<bool>, paranoid: bool) -> Result<()> {
    assert_eq!(result.is_err(), paranoid);
    if !paranoid {
        assert!(!result?);
    }
    Ok(())
}

fn congested_handoff(
    mut session: Session,
    assets: Assets,
    commands: Vec<AudioCommand>,
) -> Result<(World, FieldSource)> {
    let paranoid = assets.diagnostics.paranoid();
    let (source, control) = Arc::new(assets).session();
    control.leave_one_slot()?;
    session.select_audio(control.assets.clone());
    session.audio = None;
    session.events_mut().world.audio_commands = commands;
    let mut world = handoff_world(session, control);
    world.init_resource::<Trace>();
    assert_deferred(prepare_handoff(&mut world), paranoid)?;
    Ok((world, source))
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
fn handoff_applies_saved_settings_before_cues_on_new_and_recovered_mixers() -> Result<()> {
    for recovered in [false, true] {
        for effects in [0, 127] {
            let mut session = muted_mono_session(Some(effects))?;
            let mut assets = voice_assets(Diagnostics::default(), 64);
            assets.voice_gains = std::array::from_fn(|level| level as f32 / 127.);
            test_insert_sound(&mut assets, 1, test_score());
            let assets = Arc::new(assets);
            let mut world = World::new();
            world.insert_resource(Resident::default());
            world.init_resource::<bevy::asset::Assets<FieldSource>>();
            session.select_audio(assets.clone());
            if recovered {
                let (source, control) = assets.session();
                drop(source.decoder());
                world.insert_resource(control);
                session.audio = None;
            }
            session.events_mut().world.audio_commands =
                vec![sound_at(1, None, 0, 127), AudioCommand::voice(7)];
            world.insert_resource(session);
            assert!(prepare_handoff(&mut world)?);
            let mut frames = player_frames(&mut world)?;
            let mut peak = 0.0_f32;
            for _ in 0..4096 {
                let frame = frames.pcm()?;
                assert_eq!(frame[0], frame[1], "saved mono setting was not applied");
                peak = peak.max(frame[0].abs());
            }
            assert_eq!(frames.levels, [71, effects, 0]);
            assert!(!frames.stereo);
            assert_eq!(
                peak == 0.,
                effects == 0,
                "saved effects/voice settings were not applied"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
fn handoff_defers_cues_until_settings_fit_in_the_queue() -> Result<()> {
    for (paranoid, stalled) in [(false, false), (true, false), (false, true)] {
        let mut assets = voice_assets(Diagnostics::new(paranoid), 64);
        assets.voice_gains = std::array::from_fn(|level| level as f32 / 127.);
        let (voice, completion) = tracked_voice(7);
        let (mut world, source) =
            congested_handoff(muted_mono_session(None)?, assets, vec![voice])?;
        assert_eq!(pending_commands(&world).len(), 1);
        assert!(!completion.load(Ordering::Acquire));
        assert!(world.resource::<Trace>().0.is_empty());
        if stalled {
            // Retire a mixer that never drains while preserving its pending command.
            world.resource_mut::<Control>().expire_queue();
            assert!(!prepare_handoff(&mut world)?);
            assert!(!world.contains_resource::<Control>());
            assert!(world.resource::<Session>().audio.is_some());
            assert_eq!(pending_commands(&world).len(), 1);
            continue;
        }
        let mut frames = source.decoder();
        frames.frame()?;
        assert!(prepare_handoff(&mut world)?);
        assert_eq!(frames.pcm()?, [0.; 2]);
        assert_eq!(frames.levels[2], 0);
        assert!(!frames.stereo);
        assert_eq!(world.resource::<Trace>().0.len(), 1);
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
fn stalled_handoffs_distinguish_empty_retries_from_partial_decoder_progress() -> Result<()> {
    for command_count in [0, 2] {
        let mut assets = synthetic_assets();
        assets.diagnostics = Diagnostics::default();
        let (mut frames, control) = test_session(assets);
        let mut session = handoff_session()?;
        session.select_audio(control.assets.clone());
        session.audio = None;
        session.events_mut().world.audio_commands = vec![AudioCommand::StopVoice; command_count];
        let mut world = handoff_world(session, control);
        synchronize_settings(&mut world)?;
        world.resource::<Control>().fill_queue();
        assert!(!leave_field(&mut world)?);
        world.resource_mut::<Control>().expire_queue();

        if command_count != 0 {
            frames.frame()?;
            world.resource::<Control>().leave_one_slot()?;
            // One script cue fits, the second must retry. Decoder progress
            // restarts the timeout even though the complete batch did not fit.
            assert!(!leave_field(&mut world)?);
            assert!(world.contains_resource::<Control>());
            assert_eq!(pending_commands(&world).len(), 1);
            world.resource_mut::<Control>().expire_queue();
        }

        assert_eq!(leave_field(&mut world)?, command_count == 0);
        assert!(!world.contains_resource::<Control>());
        assert!(world.resource::<Session>().audio.is_some());
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
fn scene_bank_handoff_defers_queue_pressure_and_recovers_decoder_failure() -> Result<()> {
    for paranoid in [false, true] {
        let mut assets = synthetic_assets();
        assets.diagnostics = Diagnostics::new(paranoid);
        let destination = Arc::new(assets.clone());
        let (source, control) = Arc::new(assets).session();
        control.fill_queue();
        let mut session = handoff_session()?;
        session.select_audio(destination.clone());
        let mut world = handoff_world(session, control);
        world.init_resource::<bevy::asset::Assets<FieldSource>>();
        assert_deferred(prepare_scene(&mut world), paranoid)?;
        assert!(Arc::ptr_eq(
            world.resource::<Session>().audio.as_ref().unwrap(),
            &destination
        ));

        let mut frames = source.decoder();
        frames.frame()?;
        assert!(prepare_scene(&mut world)?);
        assert!(world.resource::<Session>().audio.is_none());
        assert!(Arc::ptr_eq(
            &world.resource::<Control>().assets,
            &destination
        ));

        drop(frames);
        world
            .resource_mut::<Session>()
            .select_audio(destination.clone());
        let result = prepare_scene(&mut world);
        assert_eq!(result.is_err(), paranoid);
        assert!(world.contains_resource::<Session>());
        if paranoid {
            assert!(world.resource::<Session>().audio.is_some());
            assert!(!world.contains_resource::<Control>());
        } else {
            assert!(result?);
            world.resource::<Control>().check()?;
            assert!(world.resource::<Session>().audio.is_none());
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
fn handoff_retains_unsent_commands_and_records_only_admitted_cues() -> Result<()> {
    for paranoid in [false, true] {
        let assets = voice_assets(Diagnostics::new(paranoid), 64);
        let (voice, completion) = tracked_voice(7);
        let commands = vec![
            AudioCommand::StopSound(1),
            voice,
            AudioCommand::StopSound(2),
        ];
        let (mut world, source) = congested_handoff(handoff_session()?, assets, commands)?;
        assert!(matches!(
            pending_commands(&world),
            [
                AudioCommand::Voice { resource: 7, .. },
                AudioCommand::StopSound(2)
            ]
        ));
        assert!(!completion.load(Ordering::Acquire));
        assert_eq!(world.resource::<Trace>().0.len(), 1);

        let mut frames = source.decoder();
        frames.frame()?;
        assert!(prepare_handoff(&mut world)?);
        assert!(pending_commands(&world).is_empty());
        assert_eq!(world.resource::<Trace>().0.len(), 3);
        assert!(matches!(
            frames.message()?,
            Message::Script(AudioCommand::Voice { resource: 7, .. })
        ));
        assert!(matches!(
            frames.message()?,
            Message::Script(AudioCommand::StopSound(2))
        ));
        frames.assert_queue_empty();
    }
    Ok(())
}

#[test]
fn stopped_field_slots_cancel_pending_starts_and_play_authored_releases() -> Result<()> {
    use resonance_audio::data::Command;
    let (mut resources, score, tables) = score_data(1);
    let program = resources.programs.get_mut(&1).unwrap();
    let wait = |milliseconds, key_off| Command::Wait {
        milliseconds,
        key_off,
        from_start: false,
        sample_end: false,
    };
    // Hold until released, sustain for 10 ms, then park the looping sample.
    *program.last_mut().unwrap() = wait(None, true);
    program.extend([wait(Some(10), false), wait(None, false)]);
    let mut assets = synthetic_assets();
    let sound_effect = Loaded::new(resources, score, tables, assets.reverbs)?;
    test_insert_sound(&mut assets, 1, Arc::new(sound_effect.into()));
    let assets = Arc::new(assets);
    for elapsed in [0, 73] {
        let (mut frames, control) = test_session(assets.clone());
        let (mut reference, reference_control) = test_session(assets.clone());
        let sound = test_sound(1, Some(3));
        control.send(sound.clone())?;
        reference_control.send(sound)?;
        frames.compare(&mut reference, elapsed)?;
        control.send(AudioCommand::StopSound(3))?;
        // This includes both the submitted block and the note's own release.
        for _ in elapsed..320 {
            let output = frames.pcm()?;
            if elapsed == 0 {
                assert_eq!(output, [0.; 2]);
            } else {
                assert_eq!(Some(output), reference.frame()?);
                assert!(output[0] > 0.);
            }
        }
        assert!(frames.sounds.iter().all(|s| s.slot.is_none()));
        frames.advance(960)?;
        assert!(frames.sounds.is_empty());
        assert_eq!(frames.pcm()?, [0.; 2]);
    }
    Ok(())
}

#[test]
fn failed_field_slot_replacements_leave_the_old_sound_playing() -> Result<()> {
    for paranoid in [false, true] {
        let mut assets = synthetic_assets();
        assets.diagnostics = Diagnostics::new(paranoid);
        test_insert_sound(&mut assets, 1, test_score());
        let (mut frames, control) = test_session(assets.clone());
        let (mut reference, reference_control) = test_session(assets);
        let sound = |id| test_sound(id, Some(3));
        control.send(sound(1))?;
        reference_control.send(sound(1))?;
        frames.compare(&mut reference, 73)?;
        for command in [sound(99), sound_at(1, Some(3), 128, 127)] {
            control.send(command)?;
            assert!(frames.frame().is_err());
            assert_eq!(frames.sounds.len(), 1);
            assert_eq!(frames.sounds[0].slot, Some(3));
            frames.compare(&mut reference, 200)?;
        }
    }
    Ok(())
}

#[test]
fn occupied_sound_slots_can_be_replaced_at_the_polyphony_limit() -> Result<()> {
    let mut assets = synthetic_assets();
    test_insert_sound(&mut assets, 1, test_score());
    let (mut frames, control) = test_session(assets);
    for slot in 0..resonance_audio::sequence::VOICE_BUDGET as u8 {
        control.send(test_sound(1, Some(slot)))?;
    }
    frames.advance(73)?;
    control.send(sound_at(1, Some(3), 0, 32))?;
    frames.frame()?;
    let replacement = frames
        .sounds
        .iter()
        .filter(|sound| sound.slot == Some(3))
        .collect::<Vec<_>>();
    assert_eq!(replacement.len(), 1);
    assert_eq!(replacement[0].controls.pan, Some(0));
    assert_eq!(replacement[0].volume, 32. / 127.);
    frames.advance(480)?;
    control.check()?;
    Ok(())
}

#[test]
fn music_replacement_does_not_compete_with_cue_wrappers() -> Result<()> {
    let mut assets = synthetic_assets();
    let changed_reverb = [0.8, 0.7, 2., 0.4, 0.02];
    test_insert_music(&mut assets, 1, test_music(), None);
    test_insert_music(&mut assets, 2, test_music(), Some(changed_reverb));
    let (mut frames, control) = test_session(assets);
    control.send(play(1))?;
    frames.advance(73)?;
    let held = (0..64)
        .map(|_| ScorePlayer::new(test_score(), &frames.synth))
        .collect::<Result<Vec<_>>>()?;
    control.send(play(2))?;
    frames.frame()?;
    frames.assert_music(&test_music_key(2));
    assert_eq!(frames.studio.music_reverb(), changed_reverb);
    drop(held);
    assert!(frames.peak(640)? > 0.);
    control.check()?;
    Ok(())
}

fn prepared_voice() -> (resonance_content::field_audio::Voice, Arc<[u8]>) {
    let bytes = flac(&[16384], RATE).unwrap().into();
    (
        resonance_content::field_audio::Voice {
            path: "audio/valid.flac".into(),
            frames: 1,
            sample_rate: RATE,
            source_sample_rate: RATE,
            channels: 1,
        },
        bytes,
    )
}

#[test]
fn release_reaches_dry_and_aux_once_across_field_and_preset_changes() -> Result<()> {
    let assets = synthetic_assets();
    let mut reference = Studio::new(assets.reverbs)?;
    let (mut frames, mut control) = test_session(assets);
    frames.synth.release([[160, -160], [160, -320], [0; 2]], 0);
    for frame in 0..640 {
        if frame == 73 {
            control.enter_field(synthetic_assets())?;
        }
        if frame == 199 {
            let parameters = [0.2, 0.7, 0.5, 0.4, 0.];
            frames.studio.set_music_reverb(parameters)?;
            reference.set_music_reverb(parameters)?;
        }
        let remaining = (160 - frame).max(0);
        let expected = reference
            .process([[remaining, -remaining], [remaining, -2 * remaining], [0; 2]])
            .map(|sample| sample as f32 / 32768.);
        assert_eq!(frames.pcm()?, expected, "frame {frame}");
    }
    Ok(())
}

#[test]
fn silent_start_initializes_both_effects_once_when_valid_assets_arrive() -> Result<()> {
    let (mut frames, mut control) = test_session(Assets::silent(Diagnostics::new(false)));
    assert!(!frames.studio_initialized);
    let assets = synthetic_assets();
    let mut reference = Studio::new(assets.reverbs)?;
    control.enter_field(assets)?;
    assert_eq!(frames.pcm()?, [0.; 2]);
    reference.process([[0; 2]; 3]);
    assert!(frames.studio_initialized);
    for (count, buses) in [
        (3000, [[0; 2], [1000; 2], [0; 2]]),
        (3007, [[0; 2], [0; 2], [2000; 2]]),
    ] {
        let audible = frames.check_studio(&mut reference, std::iter::repeat_n(buses, count));
        assert!(audible > 0, "missing auxiliary response to {buses:?}");
    }
    let mut another = synthetic_assets();
    another.reverbs = [[0.1, 0.2, 0.3, 0.4, 0.01]; 2];
    control.enter_field(another)?;
    frames.check_return(&mut reference, 337)?;
    Ok(())
}

#[test]
fn invalid_audio_headers_fail_before_loading_media() -> Result<()> {
    let root = fixture()?;
    let path = resonance_content::field_audio::mix::PATH;
    let original: serde_json::Value = root.read(path)?;
    for defect in ["missing_gains", "invalid_reverb", "voice_gains"] {
        let mut value = original.clone();
        match defect {
            "missing_gains" => {
                value.as_object_mut().unwrap().remove("voice_gains");
            }
            "invalid_reverb" => value["reverbs"]["field"]["decay_seconds"] = (-1).into(),
            _ => value["voice_gains"] = serde_json::json!([]),
        }
        root.save(path, &value)?;
        assert!(root.library().is_err());
    }
    Ok(())
}

#[test]
fn invalid_selected_music_is_fatal_under_both_diagnostic_policies() -> Result<()> {
    let root = fixture()?;
    root.write("audio/music/test-song.flac", b"not a FLAC")?;
    let library = root.library()?;
    for paranoid in [false, true] {
        assert!(
            Cache::default()
                .capture_test_field(&mut library.snapshot(), Diagnostics::new(paranoid), || {
                    false
                },)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn music_without_a_preset_preserves_the_current_effect_and_invalid_presets_fail_admission()
-> Result<()> {
    let root = fixture()?;
    let preset = [0.8, 0.7, 2., 0.4, 0.02];
    let mut assets = synthetic_assets();
    test_insert_music(&mut assets, 1, test_music(), Some(preset));
    test_insert_music(&mut assets, 0, test_music(), None);
    let (mut frames, _control) = test_session(assets);
    frames.command(play(1))?;
    assert_eq!(frames.studio.music_reverb(), preset);
    frames.command(play(0))?;
    frames.assert_music(&test_music_key(0));
    assert_eq!(frames.studio.music_reverb(), preset);
    root.save(
        "audio/music/test-song/music.jsonc",
        &serde_json::json!({
            "file":"audio/music/test-song.flac", "reverb":{
                "coloration":2., "mix":0., "decay_seconds":1., "damping":0., "predelay_seconds":0.
            }
        }),
    )?;
    assert!(root.library().is_err());
    Ok(())
}

#[test]
fn named_voice_curve_controls_native_volume() -> Result<()> {
    let root = fixture()?;
    let loaded = root.field(&mut Cache::default())?;
    let (mut frames, mut control) = test_session(loaded);
    let mut sample_at = |level| -> Result<[f32; 2]> {
        control.levels([127, 127, level])?;
        control.send(AudioCommand::voice(65543))?;
        frames.pcm()
    };
    let full = sample_at(127)?;
    assert!(full.into_iter().any(|sample| sample != 0.));
    assert_eq!(sample_at(0)?, [0.; 2]);
    for (sample, full) in sample_at(64)?.into_iter().zip(full) {
        assert!((sample - full * 64. / 127.).abs() < 0.000001);
    }
    Ok(())
}

#[test]
fn missing_selected_audio_fails_without_consuming_successor_commands() {
    for paranoid in [false, true] {
        let assets = voice_assets(Diagnostics::new(paranoid), 32);
        let (source, control) = Arc::new(assets).session();
        let missing = control.queue_voice(99).unwrap();
        control.send(test_sound(999, None)).unwrap();
        let played = control.queue_voice(7).unwrap();
        let mut frames = source.decoder();
        assert!(frames.frame().is_err());
        assert!(missing.load(Ordering::Acquire));
        assert!(!played.load(Ordering::Acquire));
        assert!(frames.voice.is_none());
        drop(frames);
        assert!(played.load(Ordering::Acquire));
    }
}

#[test]
fn rejected_voice_requests_complete_and_the_queue_recovers() -> Result<()> {
    for paranoid in [false, true] {
        let assets = voice_assets(Diagnostics::new(paranoid), 32);
        let (source, control) = Arc::new(assets).session();
        control.fill_queue();
        let (voice, rejected) = tracked_voice(7);
        assert!(control.send(voice).is_err());
        assert!(rejected.load(Ordering::Acquire));
        let mut frames = source.decoder();
        frames.frame()?;
        let played = control.queue_voice(7)?;
        assert!(frames.pcm()?.iter().any(|sample| *sample > 0.));
        assert!(!played.load(Ordering::Acquire));
        frames.advance(32)?;
        control.acknowledge_frames(frames.frame);
        assert!(played.load(Ordering::Acquire));
        let waiting = queued_voices(&control, &mut frames, 3)?;
        // One interrupted voice awaits sink consumption, one is playing,
        // and the third request is still queued when the decoder vanishes.
        assert_eq!(control.pending_completions(), 1);
        assert!(waiting.iter().all(|token| !token.load(Ordering::Acquire)));
        drop(frames);
        assert!(waiting.iter().all(|token| token.load(Ordering::Acquire)));
        assert_eq!(control.pending_completions(), 0);
        let (voice, disconnected) = tracked_voice(7);
        assert!(control.send(voice).is_err());
        assert!(disconnected.load(Ordering::Acquire));
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked fields; no window or audio device"]
fn idle_field_observes_decoder_failure_and_recovers_or_exits() -> Result<()> {
    let root = crate::test_support::asset_root();
    for paranoid in [false, true] {
        let diagnostics = Diagnostics::new(paranoid);
        let assets = voice_assets(diagnostics.clone(), 32);
        let (source, control) = Arc::new(assets).session();
        let mut frames = source.decoder();
        let (voice, waiting) = tracked_voice(7);
        let mut session = Session::load(&root)?;
        session.select_audio(control.assets.clone());
        session.audio = None;
        session.field_mut().voice_feedback = true;
        session.events_mut().world.audio_commands = vec![voice];
        let resident = Resident::default();
        resident.active.store(true, Ordering::Release);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let art = crate::field_view::prepared_live_test_art(
            &session,
            app.world().resource::<AssetServer>(),
        );
        app.insert_resource(art)
            .insert_resource(resident)
            .add_systems(Update, update);
        let retired = install_player(&mut app, session, control, source);
        crate::field_weapons::without_models_for_test(app.world_mut());
        app.update();
        assert!(frames.pcm()?[0] > 0.);
        assert!(!waiting.load(Ordering::Acquire));
        // An accepted voice is still waiting when a later selected command fails.
        app.world().resource::<Control>().send(play(999))?;
        assert_eq!(frames.next(), None);
        drop(frames);
        assert!(pending_commands(app.world()).is_empty());
        app.update();
        assert!(waiting.load(Ordering::Acquire));
        assert!(app.world().get_entity(retired).is_err());
        assert_eq!(
            !app.world().resource::<Messages<AppExit>>().is_empty(),
            paranoid
        );
        if paranoid {
            assert!(!app.world().contains_resource::<Control>());
            continue;
        }
        let mut replacement = player_frames(app.world_mut())?;
        let (voice, completed) = tracked_voice(7);
        let mut session = app.world_mut().resource_mut::<Session>();
        session.events_mut().world.audio_commands.push(voice);
        app.update();
        assert!(replacement.pcm()?[0] > 0.);
        replacement.advance(32)?;
        let control = app.world().resource::<Control>();
        control.acknowledge_frames(replacement.frame);
        assert!(completed.load(Ordering::Acquire));
        control.check()?;
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked fields; no window or audio device"]
fn field_transition_retries_full_audio_and_retires_stopped_audio() -> Result<()> {
    let root = crate::test_support::asset_root();
    for paranoid in [false, true] {
        for stopped in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let opening = native_field(&root, 5)?;
            let destination = native_field(&root, 340)?;
            let mut session = Session::load(&root)?;
            for tick in 0..3000 {
                if session.events().world.field_transition.is_some() {
                    break;
                }
                session.field_mut().step(FieldInput {
                    pressed_buttons: Buttons::default().with(Button::Accept, tick % 120 == 0),
                    ..Default::default()
                })?;
            }
            let request = session.events().world.field_transition.as_ref().unwrap();
            assert_eq!(request.map, destination);
            let operation = request.operation.clone();
            session.events_mut().world.audio_commands.clear();
            let assets = voice_assets(diagnostics.clone(), 32);
            let (source, control) = Arc::new(assets).session();
            session.select_audio(control.assets.clone());
            session.audio = None;
            let mut decoder = Some(source.decoder());
            let waiting = queued_voices(&control, decoder.as_mut().unwrap(), 2)?;
            if stopped {
                drop(decoder.take());
            } else {
                control.fill_queue();
            }
            let mut resident = Resident::default();
            resident.diagnostics = diagnostics.clone();
            resident.active.store(true, Ordering::Release);
            let mut app = App::new();
            app.init_resource::<ButtonInput<KeyCode>>()
                .insert_resource(resident)
                .insert_resource(crate::test_support::run_options(&root))
                // Match the ordinary player: transition precedes audio update.
                .add_systems(Update, (new_game::transition, update).chain());
            let entity = install_player(&mut app, session, control, source);
            app.update();
            assert!(app.world().resource::<Messages<AppExit>>().is_empty());
            if !stopped || paranoid {
                let session = app.world().resource::<Session>();
                assert_eq!(session.field_key(), Some(&opening));
                assert!(session.events().world.field_transition.is_some());
                assert!(operation.is_pending());
            }
            if let Some(frames) = &mut decoder {
                assert!(waiting.iter().all(|token| !token.load(Ordering::Acquire)));
                frames.frame()?;
            }
            if paranoid {
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(KeyCode::Enter);
            }
            app.update();
            if !stopped {
                let frames = decoder.as_mut().unwrap();
                frames.frame()?;
                app.world()
                    .resource::<Control>()
                    .acknowledge_frames(frames.frame);
            }
            let began = std::time::Instant::now();
            while app.world().resource::<Session>().field_key() == Some(&opening) {
                ensure!(began.elapsed().as_secs() < 30, "field preparation stalled");
                app.update();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let session = app.world().resource::<Session>();
            assert_eq!(session.field_key(), Some(&destination));
            assert!(
                session.audio.is_some(),
                "destination audio was not retained"
            );
            assert!(app.world().resource::<Messages<AppExit>>().is_empty());
            assert!(waiting.iter().all(|token| token.load(Ordering::Acquire)));
            assert_eq!(app.world().get_entity(entity).is_err(), stopped);
            assert!(
                diagnostics
                    .entries()
                    .iter()
                    .all(|entry| entry.scope == "field audio handoff")
            );
        }
    }
    Ok(())
}

#[test]
fn voice_loader_handles_metadata_missing_files_and_replaced_pcm() {
    let (mut voice, bytes) = prepared_voice();
    let mut files = resonance_content::prepared::Files::default();
    files.insert(voice.path.clone(), bytes.clone());
    let load = |voice: &resonance_content::field_audio::Voice,
                files: &resonance_content::prepared::Files| {
        Clip::capture(voice, files.read(&voice.path)?)
    };
    let first = load(&voice, &files).unwrap();
    voice.sample_rate = 48000;
    let faster = load(&voice, &files).unwrap();
    assert!(!Arc::ptr_eq(&first, &faster));
    assert!(Arc::ptr_eq(&first.bytes, &faster.bytes));
    assert_eq!(faster.rate, 48000);
    voice.frames = 2;
    assert!(load(&voice, &files).is_err());
    voice.frames = 1;
    files.remove(&voice.path);
    assert!(load(&voice, &files).is_err());

    let bytes = flac(&[8192], RATE).unwrap().into();
    files.insert(voice.path.clone(), bytes);
    let replaced = load(&voice, &files).unwrap();
    assert_eq!(replaced.value(0), 8192);
    assert_eq!(first.value(0), 16384);
    let released = Arc::downgrade(&first);
    let replacement = Arc::downgrade(&replaced);
    drop((first, faster, replaced));
    assert!(released.upgrade().is_none());
    assert!(replacement.upgrade().is_none());
    assert_eq!(load(&voice, &files).unwrap().value(0), 8192);
}

#[test]
fn field_audio_rejects_oversized_owner_before_decoding() -> Result<()> {
    let root = fixture()?;
    let path = "fields/iselia/field.jsonc";
    fs::File::create(root.path().join(path))?
        .set_len(resonance_content::preparation::JSON_LIMIT as u64 + 1)?;
    rejected(root.library(), "exceeds");
    Ok(())
}

#[test]
fn valid_audio_banks_admit_entries_beyond_former_count_limits() -> Result<()> {
    let root = fixture()?;
    let mut snapshot = root.library()?.snapshot();
    let definition = root.choices()?;
    let mut resolved = definition.resolve(&mut snapshot)?;
    let music = resolved.music[&song("test-song")].clone();
    let effect = resolved.sounds[&sound_key(3)].clone();
    let voice = resolved.sounds[&sound_key(65543)].clone();
    use resonance_content::resources::NativeBindings;
    resolved.bindings.music =
        NativeBindings::new((0..257).map(|id| (id as u32, test_music_key(id))))?;
    resolved.music = resolved
        .bindings
        .music
        .iter()
        .map(|(_, key)| (key.clone(), music.clone()))
        .collect();
    resolved.sounds.clear();
    for (kind, count, source, bindings) in [
        ("effect", 1025, effect, &mut resolved.bindings.sounds),
        ("voice", 4097, voice, &mut resolved.bindings.voices),
    ] {
        let keys = (0..count).map(|id| {
            let key = sound::Key::new(format!("audio/sounds/{kind}-{id}")).unwrap();
            resolved.sounds.insert(key.clone(), source.clone());
            (id, key)
        });
        *bindings = NativeBindings::new(keys)?;
    }
    let environment = definition.environment(&mut snapshot)?;
    let loaded = Cache::default().capture_resolved(
        &environment,
        resolved,
        &mut snapshot,
        Diagnostics::new(true),
        &|| false,
    )?;
    assert_eq!(loaded.counts(), (257, 1025, 4097));
    assert!(Arc::ptr_eq(
        loaded.native_sound(0)?,
        loaded.native_sound(1024)?
    ));
    assert!(Arc::ptr_eq(
        loaded.native_voice(0)?,
        loaded.native_voice(4096)?
    ));
    Ok(())
}

#[test]
#[ignore = "requires cooked Iselia fields; no window or audio device"]
fn field_handoffs_preserve_music_pcm_and_retire_scene_voices() -> Result<()> {
    let root = asset_root_or("cooked");
    let library = Library::open(&root, &[])?;
    let mut banks = [332, 330, 340]
        .into_iter()
        .map(|id| Assets::for_native_field(&library, id))
        .collect::<Result<Vec<_>>>()?;
    // A pending line belongs to the old scene even when its ID is reused.
    test_insert_voice(
        Arc::make_mut(&mut banks[0]),
        1,
        recorded_voice(vec![16384; 1000], 1),
    );
    let (mut reference, reference_control) = test_session(banks[0].clone());
    let (mut frames, mut control) = test_session(banks[0].clone());
    reference_control.send(play(7))?;
    control.send(play(7))?;
    let mut audible = false;
    for bank in banks.into_iter().skip(1) {
        // Cross score block boundaries and leave a live reverb tail.
        audible |= frames.compare(&mut reference, RATE as usize + 31)? > 0.001;
        let (voice, completion) = tracked_voice(1);
        if frames.assets.native_voice(1).is_ok() {
            control.send(voice)?;
        }
        let sound = frames
            .assets
            .bindings
            .sounds
            .iter()
            .find_map(|(id, _)| {
                frames
                    .assets
                    .native_sound(id as i16)
                    .ok()
                    .map(|_| id as i16)
            })
            .context("missing native effect")?;
        control.send(test_sound(sound, Some(1)))?;
        control.leave_field()?;
        control.leave_field()?;
        // Loading can last arbitrarily long without pausing the music.
        frames.compare(&mut reference, 913)?;
        assert!(frames.voice.is_none() && frames.sounds.is_empty());
        control.acknowledge_frames(frames.frame);
        assert_eq!(control.pending_completions(), 0);
        assert_eq!(
            completion.load(Ordering::Acquire),
            frames.assets.native_voice(1).is_ok()
        );
        control.enter_field(bank)?;
        control.send(play(7))?;
    }
    frames.compare(&mut reference, RATE as usize)?;
    assert!(audible);
    assert_eq!(
        control.rendered_frames(),
        reference_control.rendered_frames()
    );
    // A destination request resolves against its bank, including speech.
    let voice = frames
        .assets
        .bindings
        .voices
        .iter()
        .find_map(|(id, _)| frames.assets.native_voice(id).ok().map(|_| id))
        .context("missing native voice")?;
    let complete = control.queue_voice(voice)?;
    frames.frame()?;
    assert_eq!(frames.voice.as_ref().unwrap().frame, 1);
    assert_eq!(control.pending_completions(), 0);
    assert!(!complete.load(Ordering::Acquire));
    control.check()?;
    drop(control);
    assert!(frames.frame()?.is_none());
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS with the Tower of Salvation; no devices"]
fn salvation_scene_keeps_kratos_theme_audible_after_battle() -> Result<()> {
    let root = asset_root()?;
    let mut field = Scene::story(&root, 535, 2_302_000, |entry| {
        let data = entry.data.as_ref().context("field metadata missing")?;
        let library = data
            .namespace
            .as_ref()
            .context("character namespace missing")?;
        entry.persistent.party.as_mut().unwrap().formation = [1, 2, 3, 4, 9]
            .into_iter()
            .map(|id| library.native_key::<resonance_content::characters::Entry>(id))
            .collect::<Result<_>>()?;
        Ok(())
    })?;
    let theme = field
        .events
        .resources()
        .namespace()
        .map_err(anyhow::Error::msg)?
        .native_key::<resonance_content::music::Definition>(
            symphonia_constants::MusicId::Kratos.raw().into(),
        )?;
    let introduction =
        symphonia_constants::VoiceArchiveReference::EventScenes041Through050.raw() + 245;
    let mut heard_introduction = false;
    let battles = field.replay(|field| {
        let introducing = field.events.world.dialogue.values().any(|d| {
            d.body.tokens.iter().any(|token| {
                matches!(token, resonance_events::dialogue::TextToken::Control { opcode, value }
                    if *opcode == symphonia_constants::MessageControl::Voice.raw()
                        && *value as u32 == introduction)
            })
        });
        if introducing && !heard_introduction {
            field.audio.frames.assert_music(&theme);
            // The introduction opens on the same tick as a 300-tick fade.
            // Leave the window open until the music has reached its target.
            field.ticks(300, Default::default())?;
            let frames = &field.audio.frames;
            frames.assert_music(&theme);
            assert!(
                frames.track().fade.value() > 0.5,
                "Kratos theme was muted after the battle"
            );
            assert!(
                frames
                    .music_block
                    .iter()
                    .flatten()
                    .any(|sample| sample.abs() > 0.001)
            );
            heard_introduction = true;
        }
        Ok(field.events.world.field_transition.is_some())
    })?;
    assert!(heard_introduction);
    assert_eq!(battles, 3);
    assert_eq!(field.story_progress()?, 2_306_000);
    assert_eq!(
        field.events.world.field_transition.as_ref().unwrap().map,
        native_field(&root, 277)?
    );
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS with Triet; no window or audio device"]
fn colette_room_exit_restores_inn_music_before_the_next_scene() -> Result<()> {
    use resonance_game::field::FieldEntry;

    fn enter_room(
        root: &Path,
        session: &mut Session,
        room: u32,
        story: Option<i32>,
    ) -> Result<Arc<Assets>> {
        let package = Arc::new(Scene::prepare(root, room)?);
        let mut persistent = session.events().persistent_state()?;
        if let Some(progress) = story {
            persistent
                .memory
                .write(0x40, symphonia_script::Width::S32, progress)?;
        }
        let field = package.enter(FieldEntry {
            persistent,
            available_fields: package.files.catalogue()?.clone(),
            ..Default::default()
        })?;
        let audio = package.audio.clone();
        session.activate(field, package, false);
        Ok(audio)
    }

    let mut app = crate::movie::tests::fixture();
    let root = app.world().resource::<crate::RunOptions>().assets.clone();
    let mut session = Session::load(&root)?;
    let namespace = session
        .events()
        .resources()
        .namespace()
        .map_err(anyhow::Error::msg)?;
    let room = native_field(&root, 528)?;
    let exterior = native_field(&root, 526)?;
    let scene_music = namespace.native_key::<resonance_content::music::Definition>(51)?;
    let inn_music = namespace.native_key::<resonance_content::music::Definition>(8)?;
    let bank = enter_room(&root, &mut session, 528, Some(1_203_000))?;
    let mut audio = validation::Playback::new(bank, session.field_mut());
    let world = app.world_mut();
    world.insert_resource(session);
    world.insert_resource(audio.control.clone());
    for next_room in [false, true] {
        if next_room {
            // The next room inherits this mixer and only changes volume.
            let bank = enter_room(&root, &mut world.resource_mut::<Session>(), 529, None)?;
            world.resource_mut::<Control>().enter_field(bank)?;
        }
        let mut heard_scene_music = false;
        for tick in 0..5000 {
            let mut session = world.resource_mut::<Session>();
            session.field_mut().step(FieldInput {
                pressed_buttons: Buttons::default().with(Button::Accept, tick % 2 == 0),
                ..crate::field_test::dialogue_input()
            })?;
            let exiting = !next_room && session.events().world.field_transition.is_some();
            if exiting {
                // Exercise the production handoff before the ordinary audio update.
                let start = std::time::Instant::now();
                while world.resource::<Session>().field_key() == Some(&room) {
                    new_game::transition(world);
                    ensure!(start.elapsed().as_secs() < 30, "inn transition stalled");
                    std::thread::yield_now();
                }
            } else {
                flush_commands(world)?;
            }
            audio.advance()?;
            if next_room {
                audio.frames.assert_music(&inn_music);
                if world.resource::<Session>().field().story_progress()? == 1_204_000 {
                    break;
                }
            } else {
                heard_scene_music |= audio.frames.track_keys()[0] == Some(&scene_music);
                if exiting {
                    break;
                }
            }
        }
        let session = world.resource::<Session>();
        if next_room {
            assert_eq!(session.field().story_progress()?, 1_204_000);
        } else {
            assert!(heard_scene_music);
            assert_eq!(session.field_key(), Some(&exterior));
            audio.frames.assert_music(&inn_music);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires imported Steam inn music; no window or audio device"]
fn one_shot_music_finishes_and_can_be_requested_again() -> Result<()> {
    let root = asset_root()?;
    let library = Library::open(&root, &[])?;
    let assets = Assets::for_native_field(&library, 96)?;
    let id = symphonia_constants::MusicId::HaveASweatDream.raw();
    let inn = assets.bindings.music.target(id.into())?.clone();
    let mut snapshot = library.snapshot();
    let music = snapshot.capture_resource(&inn)?;
    let song = resonance_content::music::capture(&mut snapshot, &music.file, &|| false)?;
    let recording = resonance_audio::recording::Prepared::from_source(song)?;
    assert!(recording.repeat().is_none());
    let duration = (u64::from(recording.frames()) * u64::from(RATE))
        .div_ceil(u64::from(recording.sample_rate()));
    let (mut frames, _control) = test_session(assets);
    frames.command(AudioCommand::Music(MusicCommand::PlayJingle(id)))?;
    let mut audible = false;
    for _ in 0..duration {
        let frame = frames.frame()?.context("mixer stopped")?;
        audible |= frame.iter().any(|sample| sample.abs() > 0.001);
        assert!(frames.music.is_some(), "one-shot music ended early");
    }
    assert!(audible);
    assert!(frames.frame()?.is_some());
    assert!(frames.music.is_none(), "one-shot music did not finish");
    frames.command(AudioCommand::Music(MusicCommand::PlayJingle(id)))?;
    frames.assert_music(&inn);
    assert!(
        frames.peak(RATE as usize * 2)? > 0.001,
        "silent one-shot replay"
    );
    Ok(())
}

#[test]
fn score_block_gains_preview_elapsed_time_without_advancing_the_fade() {
    let duration_ms = 10;
    let duration_frames = (duration_ms * u64::from(RATE)).div_ceil(1000);
    let mut fade = Fade::new(1., 0., duration_ms).unwrap();
    let elapsed_frames = 64;
    fade.advance(elapsed_frames);
    let expected = std::array::from_fn(|quantum| {
        let elapsed = elapsed_frames + quantum as u64 * CONTROL_FRAMES as u64;
        (1. - elapsed as f64 / duration_frames as f64) as f32
    });
    assert_eq!(block_gains(fade), expected);
    assert_eq!(
        fade.value(),
        expected[0],
        "preview must not advance the fade"
    );
    fade.advance(duration_frames - elapsed_frames - 1);
    assert!(fade.value() > 0.);
    fade.advance(1);
    assert_eq!(block_gains(fade), [0.; CONTROLS_PER_BLOCK]);
}

#[test]
fn field_entry_clears_scripted_music_fades_before_destination_commands() -> Result<()> {
    let mut assets = synthetic_assets();
    test_insert_music(&mut assets, 0, test_music(), None);
    let assets = Arc::new(assets);
    let (mut frames, mut control) = test_session(assets.clone());
    control.send(play(0))?;
    control.levels([80, 127, 127])?;
    frames.frame()?;
    for (volume, duration_ticks) in [(0, 0), (50, 0), (0, 120)] {
        control.send(music_volume(volume, duration_ticks))?;
        frames.advance(BLOCK_FRAMES)?;
        let fade = frames.track().fade;
        // A skit returns the base bank while its volume ramp is still running.
        control.enter_field(assets.clone())?;
        frames.frame()?;
        let previous = frames.track().fade;
        assert_eq!(previous.value(), fade.value_at(1));
        if duration_ticks > 0 {
            assert!(previous.value() > previous.value_at(2));
        }
        control.leave_field()?;
        frames.frame()?;
        assert_eq!(frames.track().fade.value(), previous.value_at(1));

        control.enter_scene(assets.clone(), false)?;
        frames.frame()?;
        assert_eq!(frames.track().fade.value(), previous.value_at(2));
        control.leave_field()?;
        control.enter_field(assets.clone())?;
        control.send(play(0))?;
        frames.frame()?;
        assert_eq!(frames.track().fade.value(), 1.);
        assert_eq!(frames.levels[0], 80, "keep the user's music setting");
    }
    control.enter_field(assets)?;
    control.send(music_volume(50, 0))?;
    frames.frame()?;
    assert_eq!(frames.track().fade.value(), 50. / 127.);
    Ok(())
}

#[test]
fn script_volume_uses_the_game_clock_and_accepts_long_fades() -> Result<()> {
    let mut assets = synthetic_assets();
    test_insert_music(&mut assets, 0, test_music(), None);
    let (mut frames, _control) = test_session(assets);
    frames.command(play(0))?;
    frames.command(music_volume(50, 0))?;
    assert_eq!(frames.track().fade.value(), 50. / 127.);
    frames.command(music_volume(0, 1))?;
    // An update is 1001/60000 seconds: 535 frames at the source's 32,028 Hz.
    let one_update = (u64::from(RATE) * 1001).div_ceil(60_000);
    frames.advance(one_update as usize - 1)?;
    assert!(frames.track().fade.value() > 0.);
    frames.frame()?;
    assert_eq!(frames.track().fade.value(), 0.);

    frames.command(music_volume(72, 7200))?;
    // Two minutes of game updates include the rational clock's extra time.
    let duration = (120_120 * u64::from(RATE)).div_ceil(1000);
    frames.music.as_mut().unwrap().fade.advance(duration - 1);
    assert!(frames.track().fade.value() < 72. / 127.);
    frames.frame()?;
    assert_eq!(frames.track().fade.value(), 72. / 127.);
    Ok(())
}

#[test]
fn sound_mode_changes_the_mixed_channels_without_restarting_sources() -> Result<()> {
    let mut assets = synthetic_assets();
    assets.voice_gains[0] = 0.;
    assets.voice_gains[64] = 0.25;
    test_insert_voice(
        &mut assets,
        1,
        recorded_voice([16384, -8192].repeat(1000), 2),
    );
    let (mut frames, mut control) = test_session(assets);
    control.send(AudioCommand::voice(1))?;
    let mut consumed = None;
    for (index, (stereo, levels, pcm)) in [
        (false, [127; 3], [0.125; 2]),
        (true, [127; 3], [0.5, -0.25]),
        (true, [0, 0, 127], [0.5, -0.25]),
        (true, [127, 127, 0], [0.; 2]),
        (true, [127, 127, 64], [0.125, -0.0625]),
    ]
    .into_iter()
    .enumerate()
    {
        control.stereo(stereo)?;
        control.levels(levels)?;
        assert_eq!(
            control.consumed_settings()?,
            consumed,
            "settings published before PCM"
        );
        frames.expect_output(1, pcm);
        let frame = index as u64 + 1;
        consumed = Some(ConsumedSettings {
            stereo,
            levels,
            frame,
        });
        assert_eq!(control.consumed_settings()?, consumed);
        assert_eq!(frames.voice.as_ref().unwrap().frame, frame);
    }
    control.check()
}

#[test]
fn movie_mutes_the_game_bus_without_pausing_sources_and_teardown_disconnects() -> Result<()> {
    let (mut frames, mut control) = test_session(voice_assets(Diagnostics::new(true), 100000));
    control.movie(true)?;
    control.send(AudioCommand::voice(7))?;
    frames.expect_output(160, [0.; 2]);
    assert_eq!(frames.voice.as_ref().unwrap().frame, 160);
    control.movie(false)?;
    // Speech is outside the two synthesizer groups restored over two
    // seconds, so it returns immediately at centered mono gain.
    frames.expect_output(65000, centered_sample(16384));
    assert_eq!(frames.master.value(), 1.);
    control.check()?;
    drop(control);
    assert_eq!(frames.next(), None);
    assert!(frames.voice.is_none());
    Ok(())
}
