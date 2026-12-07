use super::*;
use crate::audio::fixtures::TestPcm;
use crate::test_support::{Install, TestApp, observe, scenarios};
use crate::{
    loading::Resident,
    new_game::{self, Session},
};
use resonance_content::library::Library;
use resonance_events::input::{Button, Buttons};
use resonance_game::field::FieldInput;

impl Control {
    /// Leave the last line queued behind the active line and any unconsumed completions.
    fn queued(&self, frames: &mut Frames, count: usize) -> Result<Vec<Arc<AtomicBool>>> {
        (0..count)
            .map(|index| {
                if index != 0 {
                    frames.frame()?;
                }
                self.queue_voice(7)
            })
            .collect()
    }

    fn expect_rejected(&self, id: u32) {
        let (command, token) = tracked_voice(id);
        observe!(self.send(command).is_err(), token.load(Ordering::Acquire));
    }
}

/// A real session and a device-free player with the same diagnostics policy.
/// Keep a decoder in the test so it can explicitly stall or retire the worker.
fn live_player(
    app: &mut App,
    mut session: Session,
    source: FieldSource,
    control: Control,
    resident: Resident,
) -> Entity {
    session.select_audio(control.assets.clone());
    session.audio = None;
    resident.active.store(true, Ordering::Release);
    app.init_resource::<bevy::asset::Assets<FieldSource>>()
        .add_message::<AppExit>()
        .insert_resource(resident)
        .insert_resource(crate::diagnostics::Diagnostics(control.diagnostics.clone()))
        .insert_resource(session)
        .insert_resource(control);
    let handle = app.add_asset(source);
    app.spawn_node(AudioPlayer(handle))
}

fn player_frames(world: &mut World) -> Result<Frames> {
    let mut players = world.query::<&AudioPlayer<FieldSource>>();
    let player = players.single(world)?;
    Ok(world.asset(&player.0).decoder())
}

resonance_content::scenarios! {
    setup { let install = Install::new()?; }
    #[ignore = "requires RESONANCE_TEST_ASSETS; original Meltokio sewer script and PCM synthesis without a device"]
    meltokio_sewer_background_audio_survives_idle_updates {
        let mut scene = install.field(466)?.story(1_304_000, |entry, _| {
            entry.position = [472.98508, 3736.6846, 1170.];
            entry.persistent.event_flags.insert(65);
            Ok(())
        })?;
        scene.advance_until(resonance_game::field::FieldSession::player_has_control)?;
        scene.ticks(1800, Default::default())?;
        ensure!(scene.player_has_control(), "sewer idle scene lost control");
        let background = scene.namespace()?.native_key(318)?;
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
    }

    #[ignore = "requires named RESONANCE_TEST_ASSETS; plays recorded world music and native vehicle cues without a device"]
    original_world_music_and_vehicle_sounds_render_from_verified_assets {
        let package = crate::test_support::capture_world(&install.base)?;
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
    }
}

pub(crate) fn assert_cinematic_inherits_muted_music(session: Session) -> Result<Session> {
    let bank = session.audio.clone().expect("destination bank");
    let mut assets = synthetic_assets();
    // Keep the recording longer than the rendered blocks to observe its clock.
    let recording = crate::audio::Recording::test(&[[12000; 2]; BLOCK_FRAMES * 3], None)?.0;
    assets.add_music(0, recording, None);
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
    observe!(music.key => test_music_key(0), music.player.position() => (2 * BLOCK_FRAMES) as u64);
    Ok(world.remove_resource().unwrap())
}

/// Queue the same cue in two independent mixers. The control mixer keeps playing
/// while the test tries to replace, interrupt or fail the active cue.
fn paired(
    assets: Assets,
    cue: AudioCommand,
    elapsed: usize,
) -> Result<(Frames, Control, Frames, Control)> {
    let (mut frames, control) = test_session(assets.clone());
    let (mut reference, baseline) = test_session(assets);
    control.send(cue.clone())?;
    baseline.send(cue)?;
    frames.compare(&mut reference, elapsed)?;
    Ok((frames, control, reference, baseline))
}

fn broken_mix(paranoid: bool) -> Result<Assets> {
    let mut assets = synthetic_assets();
    assets.diagnostics = Diagnostics::new(paranoid);
    let samples = std::array::from_fn::<_, 500, _>(|frame| {
        let f = frame as i16;
        [f * 23 - 5000, 5000 - f * 19]
    });
    let music = crate::audio::Recording::test(&samples, Some(0..500))?.0;
    assets.add_music(0, music, None);
    let effect = broken_score(9, assets.reverbs)?;
    assets.add_sound(9, effect);
    Ok(assets)
}

scenarios! {
    failed_sound_preserves_music_and_reports_once_in_each_error_policy(
        (frames, control, reference, _) = paired(broken_mix(paranoid)?, play(0), 0)?;
        paranoid in [false, true]
    ) {
        {
            control.send(test_sound(9, None))?;
            rejected(frames.frame(), "instruction budget exhausted");
        } => [
            frames.music.is_some(), frames.sounds.is_empty(),
            frames.track().player.position() => 0, frames.frame => 0,
        ];
        {} => [frames.compare(reference, 320)? > 0., (frames.frame, reference.frame) => (320, 320)];
    }

    interrupted_voices_finish_at_their_last_consumed_frame(
        (frames, control) = test_session(voice_assets(Diagnostics::new(true), RATE as usize * 12))
    ) {
        { let replaced = control.queue_voice(7)?; } => [frames.pcm()?[0] > 0.];
        { let stopped = control.queue_voice(7)?; } => [frames.pcm()?[0] > 0.];
        { control.assert_finished_at(&replaced, 1); } => [!stopped.load(Ordering::Acquire)];
        { control.send(AudioCommand::StopVoice)?; } => [frames.pcm()? => [0.; 2]];
        { control.assert_finished_at(&stopped, 2); } => [control.pending_completions() => 0];
    }

    rejected_field_handoff_can_retry_the_same_prepared_bank(
        (source, control) = Arc::new(synthetic_assets()).session()
    ) {
        {
            control.fill_queue();
            let destination = Arc::new(voice_assets(Diagnostics::new(true), 32));
        } => [control.enter_field(destination.clone()).is_err()];
        {
            let mut frames = source.decoder();
            frames.frame()?;
        } => [frames.assets.native_voice(7).is_err()];
        {
            control.enter_field(destination.clone())?;
            control.send(AudioCommand::voice(7))?;
        } => [frames.pcm()?[0] > 0., Arc::ptr_eq(&frames.assets, &destination)];
    }
}

// Share immutable preparation across these device-free handoff cases; each
// invocation still gets a fresh VM, party, commands and audio owner.
pub(super) fn handoff_session() -> Result<Session> {
    static PACKAGE: std::sync::LazyLock<Result<Arc<crate::new_game::FieldPackage>>> =
        std::sync::LazyLock::new(|| Ok(Arc::new(Install::new()?.field(5)?)));
    let package = PACKAGE
        .as_ref()
        .map_err(|error| anyhow::anyhow!("{error:#}"))?;
    Session::load_prepared(package.clone(), None, None)
}

fn pending_commands(world: &World) -> &[AudioCommand] {
    &world.resource::<Session>().events.world.audio_commands
}

fn muted_mono_session(effects: Option<u8>) -> Result<Session> {
    let mut session = handoff_session()?;
    let party = session.events.world.party.as_mut().unwrap();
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

/// A live mixer has one queue slot left. The settings case spends it on a
/// control, while the script case admits the first of three commands.
fn congested_handoff(paranoid: bool, settings: bool) -> Result<(World, FieldSource)> {
    let mut session = if settings {
        muted_mono_session(None)?
    } else {
        handoff_session()?
    };
    let mut assets = voice_assets(Diagnostics::new(paranoid), 64);
    if settings {
        assets.voice_gains = std::array::from_fn(|level| level as f32 / 127.);
    }
    let (source, control) = Arc::new(assets).session();
    control.leave_one_slot()?;
    session.select_audio(control.assets.clone());
    session.audio = None;
    let (voice, completion) = tracked_voice(7);
    session.events.world.audio_commands = if settings {
        vec![voice]
    } else {
        vec![
            AudioCommand::StopSound(1),
            voice,
            AudioCommand::StopSound(2),
        ]
    };
    let mut world = handoff_world(session, control);
    world.init_resource::<Trace>();
    assert_deferred(prepare_handoff(&mut world), paranoid)?;
    assert!(!completion.load(Ordering::Acquire));
    Ok((world, source))
}

fn muted_handoff(recovered: bool, effects: u8) -> Result<World> {
    let mut session = muted_mono_session(Some(effects))?;
    let mut assets = voice_assets(Diagnostics::default(), 64);
    assets.voice_gains = std::array::from_fn(|level| level as f32 / 127.);
    assets.add_sound(1, test_score());
    let assets = Arc::new(assets);
    let mut world = World::new();
    world.init_resource::<Resident>();
    world.init_resource::<bevy::asset::Assets<FieldSource>>();
    session.select_audio(assets.clone());
    if recovered {
        let (source, control) = assets.session();
        drop(source.decoder());
        world.insert_resource(control);
        session.audio = None;
    }
    session.events.world.audio_commands = vec![sound_at(1, None, 0, 127), AudioCommand::voice(7)];
    world.insert_resource(session);
    Ok(world)
}

scenarios! {
    "requires RESONANCE_TEST_ASSETS; no window or audio device";
    handoff_applies_saved_settings_before_cues_on_new_and_recovered_mixers(
        world = muted_handoff(recovered, effects)?;
        (recovered, effects) in [(false, 0), (false, 127), (true, 0), (true, 127)]
    ) {
        {} => [prepare_handoff(world)?];
        {
            let mut frames = player_frames(world)?;
            let mut peak = 0.0_f32;
            for _ in 0..4096 {
                let frame = frames.pcm()?;
                assert_eq!(frame[0], frame[1], "saved mono setting was not applied");
                peak = peak.max(frame[0].abs());
            }
        } => [frames.levels => [71, effects, 0], !frames.stereo, peak == 0. => effects == 0];
    }

    handoff_defers_cues_until_settings_fit_in_the_queue(
        (world, source) = congested_handoff(paranoid, true)?;
        (paranoid, stalled) in [(false, false), (true, false), (false, true)]
    ) {
        {} => [pending_commands(world).len() => 1, world.resource::<Trace>().0.is_empty()];
        {
            if stalled {
                world.resource_mut::<Control>().expire_queue();
                observe!(
                    !prepare_handoff(world)?, !world.contains_resource::<Control>(),
                    world.resource::<Session>().audio.is_some(), pending_commands(world).len() => 1,
                );
                continue;
            }
            let mut frames = source.decoder();
            frames.frame()?;
        } => [
            prepare_handoff(world)?, frames.pcm()? => [0.; 2],
            frames.levels[2] => 0, !frames.stereo, world.resource::<Trace>().0.len() => 1,
        ];
    }

    handoff_retains_unsent_commands_and_records_only_admitted_cues(
        (world, source) = congested_handoff(paranoid, false)?;
        paranoid in [false, true]
    ) {
        {} => [
            matches!(pending_commands(world), [
                AudioCommand::Voice { resource: 7, .. }, AudioCommand::StopSound(2)
            ]),
            world.resource::<Trace>().0.len() => 1,
        ];
        {
            let mut frames = source.decoder();
            frames.frame()?;
        } => [
            prepare_handoff(world)?, pending_commands(world).is_empty(),
            world.resource::<Trace>().0.len() => 3,
            matches!(frames.message()?, Message::Script(AudioCommand::Voice { resource: 7, .. })),
            matches!(frames.message()?, Message::Script(AudioCommand::StopSound(2))),
            matches!(frames.receive.as_ref().unwrap().try_recv(), Err(mpsc::TryRecvError::Empty)),
        ];
    }

    stalled_handoffs_distinguish_empty_retries_from_partial_decoder_progress(
        assets = synthetic_assets(); command_count in [0, 2]
    ) {
        {
            assets.diagnostics = Diagnostics::default();
            let (mut frames, control) = test_session(assets.clone());
            let mut session = handoff_session()?;
            session.select_audio(control.assets.clone());
            session.audio = None;
            session.events.world.audio_commands = vec![AudioCommand::StopVoice; command_count];
            let mut world = handoff_world(session, control);
            synchronize_settings(&mut world)?;
            world.resource::<Control>().fill_queue();
        } => [!leave_field(&mut world)?];
        {
            world.resource_mut::<Control>().expire_queue();
            if command_count != 0 {
                frames.frame()?;
                world.resource::<Control>().leave_one_slot()?;
                // Admitting one script cue restarts the timeout for its successor.
                observe!(
                    !leave_field(&mut world)?, world.contains_resource::<Control>(),
                    pending_commands(&world).len() => 1,
                );
                world.resource_mut::<Control>().expire_queue();
            }
        } => [
            leave_field(&mut world)? => command_count == 0,
            !world.contains_resource::<Control>(), world.resource::<Session>().audio.is_some(),
        ];
    }

    scene_bank_handoff_defers_queue_pressure_and_recovers_decoder_failure(
        assets = synthetic_assets(); paranoid in [false, true]
    ) {
        {
            assets.diagnostics = Diagnostics::new(paranoid);
            let destination = Arc::new(assets.clone());
            let (source, control) = Arc::new(assets.clone()).session();
            control.fill_queue();
            let mut session = handoff_session()?;
            session.select_audio(destination.clone());
            let mut world = handoff_world(session, control);
            world.init_resource::<bevy::asset::Assets<FieldSource>>();
            assert_deferred(prepare_scene(&mut world), paranoid)?;
        } => [Arc::ptr_eq(world.resource::<Session>().audio.as_ref().unwrap(), &destination)];
        {
            let mut frames = source.decoder();
            frames.frame()?;
        } => [
            prepare_scene(&mut world)?, world.resource::<Session>().audio.is_none(),
            Arc::ptr_eq(&world.resource::<Control>().assets, &destination),
        ];
        {
            drop(frames);
            world.resource_mut::<Session>().select_audio(destination.clone());
            let result = prepare_scene(&mut world);
            assert_eq!(result.is_err(), paranoid);
            assert!(world.contains_resource::<Session>());
            if !paranoid {
                assert!(result?);
                world.resource::<Control>().check()?;
            }
        } => [
            world.resource::<Session>().audio.is_some() => paranoid,
            !paranoid || !world.contains_resource::<Control>(),
        ];
    }
}

#[test]
fn stopped_field_slots_cancel_pending_starts_and_play_authored_releases() -> Result<()> {
    use resonance_audio::fixtures::{WAIT_FOREVER, WAIT_KEY_OFF, wait_ms};
    let mut assets = synthetic_assets();
    let mut case = score_data(1, assets.reverbs);
    // Hold until released, sustain for 10 ms, then park the looping sample.
    *case.opening().last_mut().unwrap() = WAIT_KEY_OFF;
    case.opening().extend([wait_ms(10), WAIT_FOREVER]);
    assets.add_sound(1, Arc::new(case.prepare()?.into()));
    for elapsed in [0, 73] {
        let (mut frames, control, mut reference, _baseline) =
            paired(assets.clone(), test_sound(1, Some(3)), elapsed)?;
        control.send(AudioCommand::StopSound(3))?;
        // This includes both the submitted block and the note's own release.
        for _ in elapsed..320 {
            let output = frames.pcm()?;
            if elapsed == 0 {
                assert_eq!(output, [0.; 2]);
            } else {
                observe!(Some(output) => reference.frame()?, output[0] > 0.);
            }
        }
        assert!(frames.sounds.iter().all(|s| s.slot.is_none()));
        frames.advance(960)?;
        observe!(frames.sounds.is_empty(), frames.pcm()? => [0.; 2]);
    }
    Ok(())
}

#[test]
fn failed_field_slot_replacements_leave_the_old_sound_playing() -> Result<()> {
    for paranoid in [false, true] {
        let mut assets = synthetic_assets();
        assets.diagnostics = Diagnostics::new(paranoid);
        assets.add_sound(1, test_score());
        let (mut frames, control, mut reference, _baseline) =
            paired(assets, test_sound(1, Some(3)), 73)?;
        for command in [test_sound(99, Some(3)), sound_at(1, Some(3), 128, 127)] {
            control.send(command)?;
            assert!(frames.frame().is_err());
            assert_eq!(frames.sounds.len(), 1);
            assert_eq!(frames.sounds[0].slot, Some(3));
            frames.compare(&mut reference, 200)?;
        }
    }
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut assets = synthetic_assets(); }
    occupied_sound_slots_can_be_replaced_at_the_polyphony_limit {
        assets.add_sound(1, test_score());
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
    }

    music_replacement_does_not_compete_with_cue_wrappers {
        let changed_reverb = [0.8, 0.7, 2., 0.4, 0.02];
        assets.add_music(1, test_music(), None);
        assets.add_music(2, test_music(), Some(changed_reverb));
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
    }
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

scenarios! {
    setup { let root = fixture()?; }

    invalid_audio_headers_fail_before_loading_media {
        let path = resonance_content::field_audio::mix::PATH;
        let original: serde_json::Value = root.read(path)?;
        let mut missing = original.clone();
        missing.as_object_mut().unwrap().remove("voice_gains");
        let mut invalid_preset = original.clone();
        invalid_preset["reverbs"]["field"]["decay_seconds"] = (-1).into();
        let mut empty_curve = original;
        empty_curve["voice_gains"] = serde_json::json!([]);
        for (defect, value) in [("missing gains", missing), ("invalid reverb", invalid_preset),
                                ("empty curve", empty_curve)] {
            root.save(path, &value)?;
            assert!(root.library().is_err(), "accepted {defect}");
        }
    }

    invalid_selected_music_is_fatal_under_both_diagnostic_policies {
        root.write("audio/music/test-song.flac", b"not a FLAC")?;
        let library = root.library()?;
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let load = Cache::default().capture_test_field(&mut library.snapshot(), diagnostics, || false);
            assert!(load.is_err(), "accepted invalid selected music, paranoid={paranoid}");
        }
    }

    music_without_a_preset_preserves_the_current_effect_and_invalid_presets_fail_admission {
        let preset = [0.8, 0.7, 2., 0.4, 0.02];
        let mut assets = synthetic_assets();
        assets.add_music(1, test_music(), Some(preset));
        assets.add_music(0, test_music(), None);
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
    }

    named_voice_curve_controls_native_volume {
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
    }

    field_audio_rejects_oversized_owner_before_decoding {
        let path = "fields/iselia/field.jsonc";
        fs::File::create(root.path().join(path))?
            .set_len(resonance_content::preparation::JSON_LIMIT as u64 + 1)?;
        rejected(root.library(), "exceeds");
    }

    valid_audio_banks_admit_entries_beyond_former_count_limits {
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
        observe!("large bank and retained aliases";
            loaded.counts() => (257, 1025, 4097);
            Arc::ptr_eq(loaded.native_sound(0)?, loaded.native_sound(1024)?);
            Arc::ptr_eq(loaded.native_voice(0)?, loaded.native_voice(4096)?);
        );
    }
}

scenarios! {
    setup {
        let diagnostics = Diagnostics::new(paranoid);
        let assets = voice_assets(diagnostics.clone(), 32);
        let (source, control) = Arc::new(assets).session();
        let mut frames = source.decoder();
    }

    missing_selected_audio_fails_without_consuming_successor_commands(paranoid in [false, true]) {
        let missing = control.queue_voice(99)?;
        control.send(test_sound(999, None))?;
        let played = control.queue_voice(7)?;
        observe!("failed selection";
            frames.frame().is_err();
            missing.load(Ordering::Acquire);
            !played.load(Ordering::Acquire);
            frames.voice.is_none();
        );
        drop(frames);
    } => [played.load(Ordering::Acquire)];

    rejected_voice_requests_complete_and_the_queue_recovers(paranoid in [false, true]) {
        control.fill_queue();
        control.expect_rejected(7);
        frames.frame()?;
        let played = control.queue_voice(7)?;
        observe!(frames.pcm()?.iter().any(|sample| *sample > 0.), !played.load(Ordering::Acquire));
        frames.advance(32)?;
        control.acknowledge_frames(frames.frame);
        assert!(played.load(Ordering::Acquire));
        let waiting = control.queued(&mut frames, 3)?;
        // One voice awaits consumption, one is playing and one is queued.
        observe!(control.pending_completions() => 1,
                 waiting.iter().all(|token| !token.load(Ordering::Acquire)));
        drop(frames);
        observe!(waiting.iter().all(|token| token.load(Ordering::Acquire)),
                 control.pending_completions() => 0);
        control.expect_rejected(7);
    }

    #[ignore = "requires cooked fields; no window or audio device"]
    idle_field_observes_decoder_failure_and_recovers_or_exits(paranoid in [false, true]) {
        let (voice, waiting) = tracked_voice(7);
        let mut session = Session::load(&crate::test_support::asset_root())?;
        session.field_mut().voice_feedback = true;
        session.events.world.audio_commands = vec![voice];
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<Image>();
        let art = crate::field_view::prepared_live_test_art(&session, app.read_resource::<AssetServer>());
        app.insert_resource(art).add_systems(Update, update);
        let retired = live_player(&mut app, session, source, control, Resident::default());
        crate::field_weapons::without_models_for_test(app.world_mut());
        app.update();
        observe!(frames.pcm()?[0] > 0., !waiting.load(Ordering::Acquire));

        // An accepted voice is still waiting when a later selected command fails.
        app.read_resource::<Control>().send(play(999))?;
        assert_eq!(frames.next(), None);
        drop(frames);
        assert!(pending_commands(app.world()).is_empty());
        app.update();
        observe!("decoder retirement";
            waiting.load(Ordering::Acquire);
            app.world().get_entity(retired).is_err();
            !app.read_resource::<Messages<AppExit>>().is_empty() => paranoid;
        );
        if paranoid {
            assert!(!app.world().contains_resource::<Control>());
            continue;
        }
        let mut replacement = player_frames(app.world_mut())?;
        let (voice, completed) = tracked_voice(7);
        app.edit_resource::<Session>().events.world.audio_commands.push(voice);
        app.update();
        assert!(replacement.pcm()?[0] > 0.);
        replacement.advance(32)?;
        let control = app.read_resource::<Control>();
        control.acknowledge_frames(replacement.frame);
        assert!(completed.load(Ordering::Acquire));
        control.check()?;
    }

    #[ignore = "requires cooked fields; no window or audio device"]
    field_transition_retries_full_audio_and_retires_stopped_audio(
        (paranoid, stopped) in [(false, false), (false, true), (true, false), (true, true)]
    ) {
        let root = crate::test_support::asset_root();
        let mut session = Session::load(&root)?;
        let library = &session.data().namespace;
        let opening = library.native_key(5)?;
        let destination = library.native_key(340)?;
        for tick in 0..3000 {
            if session.events.world.field_transition.is_some() { break; }
            session.field_mut().step(FieldInput {
                pressed_buttons: Buttons::default().with(Button::Accept, tick % 120 == 0),
                ..Default::default()
            })?;
        }
        let request = session.events.world.field_transition.as_ref().unwrap();
        assert_eq!(request.map, destination);
        let operation = request.operation.clone();
        session.events.world.audio_commands.clear();
        let waiting = control.queued(&mut frames, 2)?;
        let mut decoder = (!stopped).then_some(frames);
        if !stopped { control.fill_queue(); }
        let mut resident = Resident::default();
        resident.diagnostics = diagnostics.clone();
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(crate::test_support::run_options(&root))
            // Match the ordinary player: transition precedes audio update.
            .add_systems(Update, (new_game::transition, update).chain());
        let entity = live_player(&mut app, session, source, control, resident);
        app.update();
        assert!(app.read_resource::<Messages<AppExit>>().is_empty());
        if !stopped || paranoid {
            let session = app.read_resource::<Session>();
            observe!(session.field_key() => Some(&opening),
                session.events.world.field_transition.is_some(), operation.is_pending());
        }
        if let Some(frames) = &mut decoder {
            assert!(waiting.iter().all(|token| !token.load(Ordering::Acquire)));
            frames.frame()?;
        }
        if paranoid {
            app.edit_resource::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        }
        app.update();
        if let Some(frames) = &mut decoder {
            frames.frame()?;
            app.read_resource::<Control>().acknowledge_frames(frames.frame);
        }
        app.wait(30, "field preparation stalled",
            |app| app.read_resource::<Session>().field_key() != Some(&opening), App::update);
        let session = app.read_resource::<Session>();
    } => [
        session.field_key() => Some(&destination), session.audio.is_some(),
        app.read_resource::<Messages<AppExit>>().is_empty(),
        waiting.iter().all(|token| token.load(Ordering::Acquire)),
        app.world().get_entity(entity).is_err() => stopped,
        diagnostics.entries().iter().all(|entry| entry.scope == "field audio handoff"),
    ];
}

#[test]
fn voice_loader_handles_metadata_missing_files_and_replaced_pcm() {
    let (mut voice, bytes) = prepared_voice();
    let mut files = resonance_content::prepared::Files::default();
    files.insert(voice.path.clone(), bytes.clone());
    let load = |voice: &resonance_content::field_audio::Voice,
                files: &resonance_content::prepared::Files| {
        voice.validate()?;
        Clip::prepare(files.read(&voice.path)?, voice).map(Arc::new)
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
    observe!(replaced.value(0) => 8192, first.value(0) => 16384);
    let released = Arc::downgrade(&first);
    let replacement = Arc::downgrade(&replaced);
    drop((first, faster, replaced));
    assert!(released.upgrade().is_none());
    assert!(replacement.upgrade().is_none());
    assert_eq!(load(&voice, &files).unwrap().value(0), 8192);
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
    Arc::make_mut(&mut banks[0]).add_voice(1, recorded_voice(vec![16384; 1000], 1));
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
        observe!(
            control.pending_completions() => 0,
            completion.load(Ordering::Acquire) => frames.assets.native_voice(1).is_ok(),
        );
        control.enter_field(bank)?;
        control.send(play(7))?;
    }
    frames.compare(&mut reference, RATE as usize)?;
    observe!(audible, control.rendered_frames() => reference_control.rendered_frames());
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
    let mut field = Install::new()?
        .field(535)?
        .story(2_302_000, |entry, library| {
            entry.persistent.party.as_mut().unwrap().formation = [1, 2, 3, 4, 9]
                .into_iter()
                .map(|id| library.native_key::<resonance_content::characters::Entry>(id))
                .collect::<Result<_>>()?;
            Ok(())
        })?;
    let theme = field
        .namespace()?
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
    observe!(
        heard_introduction,
        battles => 3,
        field.story_progress()? => 2_306_000,
        field.events.world.field_transition.as_ref().unwrap().map => field.namespace()?.native_key(277)?,
    );
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS with Triet; no window or audio device"]
fn colette_room_exit_restores_inn_music_before_the_next_scene() -> Result<()> {
    use resonance_game::field::FieldEntry;

    fn enter_room(session: &mut Session, room: u32, story: Option<i32>) -> Result<Arc<Assets>> {
        let library = &session.data().namespace;
        let package = Arc::new(crate::test_support::capture_field(
            library,
            &library.native_key(room)?,
            &mut Default::default(),
        )?);
        let mut persistent = session.events.persistent_state()?;
        if let Some(progress) = story {
            persistent
                .memory
                .write(0x40, symphonia_script::Width::S32, progress)?;
        }
        let field = package.enter(FieldEntry {
            persistent,
            available_fields: package.menu.files.catalogue()?.clone(),
            ..Default::default()
        })?;
        let audio = package.audio.clone();
        session.activate(field, package, false);
        Ok(audio)
    }

    let mut app = crate::movie::tests::fixture();
    let root = app.read_resource::<crate::RunOptions>().assets.clone();
    let mut session = Session::load(&root)?;
    let namespace = session
        .events
        .resources()
        .namespace()
        .map_err(anyhow::Error::msg)?;
    let room = namespace.native_key(528)?;
    let exterior = namespace.native_key(526)?;
    let scene_music = namespace.native_key::<resonance_content::music::Definition>(51)?;
    let inn_music = namespace.native_key::<resonance_content::music::Definition>(8)?;
    let bank = enter_room(&mut session, 528, Some(1_203_000))?;
    let mut audio = validation::Playback::new(bank, session.field_mut());
    let world = app.world_mut();
    world.insert_resource(session);
    world.insert_resource(audio.control.clone());
    for next_room in [false, true] {
        if next_room {
            // The next room inherits this mixer and only changes volume.
            let bank = enter_room(&mut world.resource_mut::<Session>(), 529, None)?;
            world.resource_mut::<Control>().enter_field(bank)?;
        }
        let mut heard_scene_music = false;
        for tick in 0..5000 {
            let mut session = world.resource_mut::<Session>();
            session.field_mut().step(FieldInput {
                pressed_buttons: Buttons::default().with(Button::Accept, tick % 2 == 0),
                ..crate::field_test::dialogue_input()
            })?;
            let exiting = !next_room && session.events.world.field_transition.is_some();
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
            observe!(heard_scene_music, session.field_key() => Some(&exterior));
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

resonance_content::scenarios! {
    setup { let mut assets = synthetic_assets(); }
    field_entry_clears_scripted_music_fades_before_destination_commands {
        assets.add_music(0, test_music(), None);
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
    }

    script_volume_uses_the_game_clock_and_accepts_long_fades {
        assets.add_music(0, test_music(), None);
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
    }
}

#[test]
fn sound_mode_changes_the_mixed_channels_without_restarting_sources() -> Result<()> {
    let mut assets = synthetic_assets();
    assets.voice_gains[0] = 0.;
    assets.voice_gains[64] = 0.25;
    assets.add_voice(1, recorded_voice([16384, -8192].repeat(1000), 2));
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
    observe!(frames.next() => None, frames.voice.is_none());
    Ok(())
}
