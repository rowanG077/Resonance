use super::super::fixtures::synthetic_assets as mixer;
use super::*;
use VoicePriority::{Action, AfterSpeech, Announcement, Conversation, Reaction};
use resonance_content::{observe, scenarios};

/// A cue update can happen before submitted samples reach the output. Only
/// Consume acknowledges PCM. Pause and Resume queue mixer changes before render.
#[derive(Clone, Copy, Debug)]
enum Clock {
    Poll,
    Render(usize),
    Consume(usize),
    Pause(usize),
    Resume(usize),
}
use Clock::*;

type Utterance = (u64, VoicePriority);
type SpeechStep<'a> = (Clock, &'a [Cue], Option<Utterance>, &'a [VoicePriority]);

impl Playback {
    pub(super) fn centered(&mut self, cues: &[Cue]) -> Result<()> {
        self.dispatch(cues, |_| None)
    }

    /// Consume submitted PCM before polling the next update. Tests for lagging
    /// feedback advance the decoder alone until the acknowledgement is due.
    fn consume(&mut self, frames: &mut Frames, count: usize) -> Result<()> {
        frames.advance(count)?;
        self.control.acknowledge_frames(frames.frame);
        self.centered(&[])
    }

    /// Each row observes the game-side channel after dispatch. The playback
    /// ordinal distinguishes a retained voice from another take of the same line.
    #[track_caller]
    fn speech(&mut self, frames: &mut Frames, steps: &[SpeechStep<'_>]) -> Result<()> {
        for (index, &(clock, cues, active, pending)) in steps.iter().enumerate() {
            let at = || format!("speech step {index}, {clock:?}, {cues:?}");
            let count = match clock {
                Poll => 0,
                Render(frames) | Consume(frames) => frames,
                Pause(frames) | Resume(frames) => {
                    self.pause_voice_streams(matches!(clock, Pause(_)))?;
                    frames
                }
            };
            if !matches!(clock, Poll) {
                frames.advance(count).with_context(at)?;
            }
            if matches!(clock, Consume(_)) {
                self.control.acknowledge_frames(frames.frame);
            }
            self.centered(cues).with_context(at)?;
            let channels = self
                .voices
                .iter()
                .map(|v| (v.playback.0, v.priority))
                .collect::<Vec<_>>();
            assert_eq!(channels, active.as_slice(), "{}", at());
            if let Some((id, _)) = active {
                assert_eq!(self.next_voice, id + 1, "{}", at());
            }
            assert_eq!(self.pending(), pending, "{}", at());
        }
        Ok(())
    }

    fn pending(&self) -> Vec<VoicePriority> {
        self.pending_voices
            .iter()
            .map(|voice| voice.priority)
            .collect()
    }

    /// Keep a token independent of any later channel replacement.
    fn current(&self) -> (VoiceId, Arc<AtomicBool>) {
        let line = &self.voices[0];
        (line.playback, line.complete.clone())
    }
}

fn channel(playback: VoiceId) -> PlayingVoice {
    PlayingVoice {
        actor: ActorId::from_index(0).unwrap(),
        playback,
        priority: VoicePriority::Action,
        arte: None,
        complete: Arc::new(AtomicBool::new(false)),
    }
}
impl Frames {
    #[track_caller]
    pub(super) fn battle(&self) -> &State {
        self.battle
            .as_ref()
            .expect("expected an active battle mixer")
    }

    fn start_voice(
        &mut self,
        binding: Sound,
        source: Source,
        x: Option<f32>,
    ) -> Result<Arc<AtomicBool>> {
        let channel = channel(VoiceId(1));
        let complete = channel.complete.clone();
        self.apply_battle_command(Command::Voice {
            channel,
            cue: Positioned::new(binding, source, x, self.battle().assets.voice_spatial)?,
            timing: VoiceTiming::Immediate,
        })?;
        Ok(complete)
    }

    fn expect_stream_command(&self, expected: u16) -> Result<Command> {
        let Message::Battle(_, command) = self.message()? else {
            anyhow::bail!("expected a battle command")
        };
        let Command::Voice { cue, .. } = &command else {
            anyhow::bail!("expected voice, got {command:?}")
        };
        assert_eq!(cue.binding, Sound::Stream(expected));
        Ok(command)
    }
}

const DRY_GAIN: [[f32; 2]; 3] = [[1.; 2], [0.; 2], [0.; 2]];

impl Assets {
    pub(super) fn with_mixer(mixer: Arc<super::super::Assets>, diagnostics: Diagnostics) -> Self {
        Self {
            mixer,
            diagnostics,
            sounds: Default::default(),
            effect_spatial: DEFAULT_EFFECT_SPATIAL,
            voice_spatial: DEFAULT_VOICE_SPATIAL,
            scene_mix: None,
        }
    }
}

fn assets_with(diagnostics: Diagnostics) -> Arc<Assets> {
    Arc::new(Assets::with_mixer(Arc::new(mixer()), diagnostics))
}

fn assets() -> Arc<Assets> {
    assets_with(Diagnostics::new(true))
}

impl Control {
    /// Issue one battle handoff with the test mix and optional entry track.
    fn begin_battle(&mut self, assets: Arc<Assets>, track: Option<i16>) -> Result<Playback> {
        Playback::begin(self, assets, settings(), track.map(test_music_key))
    }
}

fn voice_settings(voice: u8) -> Settings {
    Settings {
        voice,
        stereo: true,
        ..settings()
    }
}

fn scene_mix(fade_ms: u16) -> SceneMix {
    SceneMix {
        music_percent: 75,
        fade_ms,
        other_voice_percent: 50,
    }
}

pub(super) fn curve() -> [f32; 128] {
    std::array::from_fn(|i| (i as f32 / 127.).powi(2))
}

fn settings() -> Settings {
    Settings {
        music: 91,
        effects: 87,
        battle_effects: 73,
        voice: 65,
        stereo: false,
    }
}

fn battle_frames() -> Result<(Frames, Control)> {
    let (mut frames, control) = test_session(mixer());
    frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
    Ok((frames, control))
}

fn bank_mut(assets: &mut Arc<Assets>) -> &mut super::super::Assets {
    Arc::get_mut(&mut Arc::get_mut(assets).unwrap().mixer).unwrap()
}

fn voice_playback(samples: usize, bindings: &[u16]) -> Result<(Playback, Frames)> {
    let (frames, mut control) = test_session(mixer());
    let mut prepared = assets();
    let clip = recorded_voice(vec![12000; samples], 1);
    let mixer = bank_mut(&mut prepared);
    for &id in bindings {
        mixer.add_voice(u32::from(id), clip.clone());
    }
    let playback = control.begin_battle(prepared, None)?;
    Ok((playback, frames))
}

fn stream_cue(actor: ActorId, priority: VoicePriority, id: u16, action: Option<ActionId>) -> Cue {
    voice_cue(
        actor,
        priority,
        Sound::Stream(id),
        action,
        VoiceTiming::Immediate,
    )
}

fn voice_cue(
    actor: ActorId,
    priority: VoicePriority,
    sound: Sound,
    action: Option<ActionId>,
    timing: VoiceTiming,
) -> Cue {
    Cue::Voice {
        actor,
        action: action.filter(|_| priority == Action),
        priority,
        sound,
        position: [0.; 3],
        centered: true,
        timing,
    }
}

fn callout_ids(callout: &Cue) -> (ActorId, ActionId) {
    match *callout {
        Cue::Voice {
            actor,
            action: Some(id),
            ..
        } => (actor, id),
        _ => panic!("expected an arte callout"),
    }
}

fn chained_callouts() -> Result<(Cue, Cue)> {
    let (mut battle, first) = arte_callout()?;
    for _ in 0..120 {
        battle.step(Default::default())?;
    }
    Ok((first, request_callout(&mut battle)?))
}

fn arte_callout() -> Result<(resonance_battle::Battle, Cue)> {
    use crate::test_support::{actor, prepare_attack};
    use resonance_battle::{AttackEvent, PreparedAttack, Side};
    let mut attack = PreparedAttack::new(100);
    attack.events.push((
        0,
        AttackEvent::Voice {
            sound: Sound::Stream(1),
            priority: Action,
        },
    ));
    let mut battle = prepare_attack(actor(Side::Party, 100, 20), attack)?.finish()?;
    let callout = request_callout(&mut battle)?;
    Ok((battle, callout))
}

fn request_callout(battle: &mut resonance_battle::Battle) -> Result<Cue> {
    use resonance_battle::{ActionKey, BattleInput};
    let frame = battle.step(BattleInput::from(resonance_battle::ActionRequest {
        actor: ActorId::from_index(0)?,
        target: ActorId::from_index(1)?,
        action: ActionKey(0),
    }))?;
    frame
        .cues
        .into_iter()
        .find(|cue| {
            matches!(
                cue,
                Cue::Voice {
                    action: Some(_),
                    ..
                }
            )
        })
        .context("arte callout")
}

#[test]
fn battle_handoffs_retry_full_queues_without_losing_mixer_ownership() -> Result<()> {
    for paranoid in [false, true] {
        let diagnostics = Diagnostics::new(paranoid);
        let mut field = mixer();
        field.diagnostics = diagnostics.clone();
        field.add_music(0, test_music(), Some(FIELD_REVERB));
        let (mut frames, mut control) = test_session(field);
        control.send(play(0))?;
        frames.frame()?;
        let mut prepared = assets_with(diagnostics);
        let bank = bank_mut(&mut prepared);
        bank.add_music(1, test_music(), Some(FIELD_REVERB));
        bank.add_voice(257, recorded_voice([12000; 3200], 1));

        let begin = |control: &mut Control| control.begin_battle(prepared.clone(), Some(1));
        let owner = |frames: &Frames, control: &Control, battle: bool| {
            assert_ne!(control.in_field, battle);
            assert_eq!(frames.battle.is_some(), battle);
            frames.assert_music(&test_music_key(i16::from(battle)));
        };

        // Consecutive round trips on the same decoder under queue pressure,
        // followed by a round trip with immediate admission.
        for blocked in [true, false] {
            if blocked {
                control.fill_queue();
            }
            let mut playback = begin(&mut control)?;
            if blocked {
                owner(&frames, &control, false);
                assert!(matches!(playback.handoff, Handoff::Beginning { .. }));
                frames.frame()?;
                assert!(!playback.retry(&mut control)?);
            }
            frames.frame()?;
            owner(&frames, &control, true);

            if blocked {
                control.fill_queue();
            }
            assert_eq!(playback.finish(&mut control, true)?, !blocked);
            if blocked {
                assert!(playback.returning());
                owner(&frames, &control, true);
                frames.frame()?;
                assert!(playback.retry(&mut control)?);
            }
            frames.frame()?;
            owner(&frames, &control, false);
        }

        // Lose an actual decoder while End is waiting for its full queue.
        let cue = |actor| stream_cue(actor, Action, 257, None);
        let mut lost = begin(&mut control)?;
        let mut tokens = Vec::new();
        for index in 0..2 {
            lost.centered(&[cue(ActorId::from_index(index)?)])?;
            if index == 0 {
                frames.frame()?;
            }
            let token = lost.voices[index].complete.clone();
            assert!(!token.load(Ordering::Acquire));
            tokens.push(token);
        }
        control.fill_queue();
        assert!(!lost.finish(&mut control, true)?);
        drop(frames);
        observe!("lost battle decoder";
            control.check().is_err();
            lost.retry(&mut control).is_err();
            lost.returning();
            !control.in_field, "failed End cannot transfer mixer ownership";
        );
        for (state, token) in ["active", "queued"].into_iter().zip(tokens) {
            assert!(
                token.load(Ordering::Acquire),
                "retirement left {state} speech pending"
            );
        }
        assert!(lost.centered(&[]).is_err());
        assert!(control.begin_battle(prepared, None).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked Iselia fields; no window or audio device"]
fn field_transition_waits_for_battle_audio_return() -> Result<()> {
    use crate::{loading::FieldPending, new_game};
    let root = asset_root()?;
    for stalled in [false, true] {
        let mut session = super::super::tests::handoff_session()?;
        session.audio = None;
        session.events.world.audio_commands = vec![AudioCommand::StopSound(1)];
        let resources = session.events.resources().clone();
        let origin = session.field_key().cloned();
        let destination = resources
            .namespace()
            .map_err(anyhow::Error::msg)?
            .native_key(340)?;
        session
            .events
            .world
            .request_destination(
                resonance_events::SceneDestination::Field {
                    field: destination.clone(),
                    position: [0.; 3],
                    heading: 0.,
                },
                &resources,
            )
            .map_err(anyhow::Error::msg)?;

        let (mut frames, mut control, mut playback) =
            field_effect_in_battle(Diagnostics::default())?;
        frames.frame()?;
        control.fill_queue();
        assert!(!playback.finish(&mut control, true)?);

        let mut world = super::super::tests::handoff_world(session, control);
        world.init_resource::<bevy::asset::Assets<FieldSource>>();
        world.insert_resource(crate::test_support::run_options(&root));
        world.insert_resource(playback);
        new_game::transition(&mut world);
        use crate::test_support::TestApp;
        world.wait(
            30,
            "field preparation stalled",
            |world| !world.resource::<FieldPending>().is_running(),
            |_| {},
        );
        if stalled {
            // The first failed finish already started the queue timeout.
            // Expire it before the retry, regardless of field load time.
            world.resource_mut::<Control>().expire_queue();
        } else {
            // The destination is ready and queue space opens before battle retries.
            frames.frame()?;
        }
        new_game::transition(&mut world);
        let session = world.resource::<new_game::Session>();
        observe!("battle still owns audio";
            session.field_key() => origin.as_ref();
            matches!(session.events.world.audio_commands.as_slice(), [AudioCommand::StopSound(1)]);
        );
        crate::battle::retry_audio(&mut world);
        observe!(!world.contains_resource::<Playback>(), world.contains_resource::<Control>() => !stalled);
        new_game::transition(&mut world);
        observe!(world.resource::<new_game::Session>().field_key() => Some(&destination));
        if !stalled {
            frames.frame()?;
            assert!(frames.battle.is_none());
            assert!(frames.sounds.is_empty());
            assert!(frames.sound_bindings.iter().all(Option::is_none));
        }
    }
    Ok(())
}

/// Begin while a field effect is bound to the script's first occupied slot.
/// Leave both commands in the queue until the case runs the next mixer frame.
fn field_effect_in_battle(diagnostics: Diagnostics) -> Result<(Frames, Control, Playback)> {
    let mut field = mixer();
    field.diagnostics = diagnostics.clone();
    field.add_sound(201, test_score());
    let (frames, mut control) = test_session(field);
    control.send(test_sound(201, Some(1)))?;
    let playback = control.begin_battle(assets_with(diagnostics), None)?;
    Ok((frames, control, playback))
}

scenarios! {
    battle_begin_and_initial_music_need_only_one_queue_slot(
        (frames, control) = test_session(mixer())
    ) {
        {
            let mut prepared = assets();
            bank_mut(&mut prepared).add_music(1, test_music(), Some(FIELD_REVERB));
            control.fill_queue();
            frames.message()?;
            let mut playback = control.begin_battle(prepared, Some(1))?;
        } => [matches!(playback.handoff, Handoff::Active)];
        {
            frames.frame()?;
            frames.assert_music(&test_music_key(1));
        } => [playback.finish(control, false)?];
        { frames.frame()?; } => [frames.battle.is_none(), frames.background_music.is_none()];
    }

    ending_without_resuming_retires_field_audio_and_routes_the_next_entry_cue(
        (frames, control, playback) = field_effect_in_battle(Diagnostics::new(true))?
    ) {
        { frames.frame()?; } => [frames.battle.is_some(), playback.finish(control, false)?];
        { frames.frame()?; } => [
            frames.battle.is_none(), frames.music.is_none(), frames.sounds.is_empty(),
            frames.sound_bindings.iter().all(Option::is_none),
        ];
        { control.battle_entry()?; } => [
            matches!(frames.message()?, Message::Script(AudioCommand::Sound { id, .. })
                if id == resonance_content::field_audio::ServiceCue::BattleEntry as i16),
        ];
        {
            let _next = control.begin_battle(assets(), None)?;
            frames.frame()?;
        } => [frames.battle.is_some()];
    }

    cancelling_pending_begin_preserves_or_retires_the_field_for_its_destination(
        @owned diagnostics = Diagnostics::new(false);
        resume in [true, false]
    ) {
        {
            let mut field = voice_assets(diagnostics.clone(), 64);
            field.add_music(0, test_music(), Some(FIELD_REVERB));
            let (mut frames, mut control) = test_session(field);
            control.send(play(0))?;
            control.send(AudioCommand::voice(7))?;
            frames.frame()?;
            control.fill_queue();
            let mut playback = control.begin_battle(assets_with(diagnostics), None)?;
        } => [
            matches!(playback.handoff, Handoff::Beginning { .. }),
            playback.finish(&mut control, resume)? => resume,
            control.in_field,
        ];
        {
            frames.frame()?;
            if !resume {
                assert!(playback.returning());
                assert!(playback.retry(&mut control)?);
                frames.frame()?;
            }
            let music = resume.then(|| test_music_key(0));
        } => [
            frames.battle.is_none(), control.in_field,
            frames.track_keys() => [music.as_ref(); 2], frames.voice.is_some() => resume,
        ];
    }
}

#[test]
fn many_voice_completions_wait_for_each_consumed_frame() -> Result<()> {
    let (_source, control) = Arc::new(mixer()).session();
    let mut tokens = Vec::new();
    let queue = &control.feedback.state.completions;
    for frame in 1..=96 {
        let token = Arc::new(AtomicBool::new(false));
        complete(queue, frame, token.clone(), &control.diagnostics)?;
        tokens.push(token);
    }
    for consumed in [0, 48, 96] {
        if consumed != 0 {
            control.acknowledge_frames(consumed);
        }
        for (index, token) in tokens.iter().enumerate() {
            assert_eq!(
                token.load(Ordering::Acquire),
                index < consumed as usize,
                "token {index} at {consumed}"
            );
        }
    }
    assert_eq!(control.pending_completions(), 0);
    Ok(())
}
impl Frames {
    /// Insert a running stream directly, independent of spatialization and
    /// scene volume controls. The token must follow submitted PCM to the device.
    fn submit(
        &mut self,
        playback: VoiceId,
        clip: Arc<Clip>,
        gain: [[f32; 2]; 3],
    ) -> Result<Arc<AtomicBool>> {
        let channel = channel(playback);
        let complete = channel.complete.clone();
        let source = VoiceSource::Stream {
            gain,
            lead_in: 0,
            sampler: pcm::Sampler::new(clip)?,
            tail: None,
        };
        self.battle.as_mut().unwrap().voices.push(Voice {
            channel,
            pan: 64,
            spatial_percent: 100,
            source,
            submitted_until: 0,
        });
        Ok(complete)
    }

    fn dry_stream(&mut self, rate: u32, samples: Vec<i16>) -> Result<Arc<AtomicBool>> {
        self.submit(VoiceId(1), Arc::new(test_clip(samples, rate, 1)), DRY_GAIN)
    }
}

/// Use the same non-linear gain curve to test both admission paths.
fn voice_bank(scene: Option<SceneMix>) -> Arc<Assets> {
    let mut prepared = assets();
    Arc::get_mut(&mut prepared).unwrap().scene_mix = scene;
    bank_mut(&mut prepared).voice_gains = curve();
    prepared
}

#[test]
fn streamed_battle_voices_use_prepared_attenuation_after_spatial_level() -> Result<()> {
    let actor = ActorId::from_index(0)?;
    let bank = voice_bank(None);
    for channels in [1, 2] {
        let clip = recorded_voice(vec![16384; channels * 16], channels);
        for (level, volume) in [(0, 100), (32, 100), (127, 100), (127, 50)] {
            for x in [None, Some(0.), Some(320.)] {
                let (mut frames, _control) = test_session(mixer());
                frames.begin_battle(bank.clone(), voice_settings(level), None)?;
                frames.apply_battle_command(Command::VoiceVolume {
                    actor,
                    percent: volume,
                })?;
                frames.start_voice(Sound::Stream(1), Source::Stream(clip.clone()), x)?;
                let (pan, percent) = spatial(x, DEFAULT_VOICE_SPATIAL)?;
                let level = u16::from(level) * u16::from(volume) / 100 * u16::from(percent) / 100;
                let gain = gains::for_voice(curve()[usize::from(level)], pan, channels);
                let mut expected = [[0; 2]; 3];
                gains::add(&mut expected, [0.5; 2], gain);
                frames.frame()?;
                assert_eq!(frames.stream_block[0], expected);
                if level == 0 {
                    assert_eq!(frames.stream_block, [[[0; 2]; 3]; BLOCK_FRAMES]);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn volume_cues_follow_the_curve_for_current_and_future_scores_and_streams() -> Result<()> {
    let actor = ActorId::from_index(0)?;
    let other = ActorId::from_index(1)?;
    let volume = |percent| Cue::VoiceVolume { actor, percent };
    for (sound, channels) in [
        (Sound::Cue(1), 1),
        (Sound::Stream(1), 1),
        (Sound::Stream(1), 2),
    ] {
        let (mut frames, mut control) = test_session(mixer());
        let mut prepared = voice_bank(Some(scene_mix(750)));
        let mixer = bank_mut(&mut prepared);
        mixer.add_sound(1, test_score());
        let samples = vec![16384; RATE as usize * channels];
        mixer.add_voice(1, recorded_voice(samples, channels));
        let mut playback = Playback::begin(&mut control, prepared, voice_settings(127), None)?;
        let voice = voice_cue(actor, Action, sound, None, VoiceTiming::Immediate);
        let sample = |frames: &mut Frames| -> Result<f32> {
            frames.advance(BLOCK_FRAMES * 2 - 1)?;
            let dry = frames.pcm()?[0];
            // Only the stream's dry bus excludes reverb from earlier blocks.
            // The score fixture has no auxiliary sends.
            Ok(if matches!(sound, Sound::Cue(_)) {
                dry
            } else {
                frames.stream_block[0][0][0] as f32 / 32768.
            })
        };
        playback.centered(std::slice::from_ref(&voice))?;
        let full = sample(&mut frames)?;
        assert!(full > 0.);
        // Scene owners, cue batch, playback ordinal, effective controller.
        // Scene attenuation applies to an existing voice and its replacement.
        let others = &[other][..];
        let both = &[other, actor][..];
        for (owners, cues, ordinal, level) in [
            (None, vec![volume(50)], 0, 63),
            (None, vec![volume(0)], 0, 0),
            (None, vec![volume(100)], 0, 127),
            (Some(others), vec![], 0, 63),
            (None, vec![volume(50), voice], 1, 63),
            (None, vec![volume(100)], 1, 63),
            (Some(both), vec![], 1, 127),
            (Some(others), vec![volume(0)], 1, 0),
            (Some(&[]), vec![], 1, 0),
            (None, vec![volume(100)], 1, 127),
        ] {
            if let Some(owners) = owners {
                playback.update_scene_mix(owners.iter().copied())?;
            }
            if !cues.is_empty() {
                playback.centered(&cues)?;
            }
            let actual = sample(&mut frames)?;
            let expected = (level as f32 / 127.).powi(2);
            if level == 0 {
                assert_eq!(actual, 0.);
            }
            assert!(
                (actual / full - expected).abs() < 0.001,
                "{sound:?} {channels}ch, {owners:?}, {cues:?}: {actual} / {full} != {expected}"
            );
            assert_eq!(frames.battle().voices[0].channel.playback, VoiceId(ordinal));
            assert!(!playback.voices[0].complete.load(Ordering::Acquire));
        }
    }
    Ok(())
}

scenarios! {
    setup { let (first, second) = chained_callouts()?; }

    chained_arte_only_waits_for_the_end_of_a_different_callout {
        let (mut playback, mut frames) = voice_playback(8000, &[1])?;
        playback.speech(&mut frames, &[
            (Poll, &[first.clone()], Some((0, Action)), &[]),
            // A long outstanding line can still be replaced immediately.
            (Poll, &[second.clone()], Some((1, Action)), &[]),
            // The same action can advance its dialogue at the authored tick.
            (Render(7000), &[second], Some((2, Action)), &[]),
            (Render(7000), &[first], Some((2, Action)), &[Action]),
            (Consume(1500), &[], Some((3, Action)), &[]),
        ])?;
    }

    paused_chain_preserves_the_tail_and_delayed_multi_part_call {
        let (mut playback, mut frames) = voice_playback(8000, &[1, 2])?;
        let assets = Arc::make_mut(&mut playback.assets);
        let recording = sound::Definition::Voice {
            source: resonance_content::field_audio::speech::Source::Wave("audio/speech/test.flac".into()),
            sample_rate: None,
        };
        assets.sounds = resonance_content::resources::Catalogue::new([
            (assets.mixer.bindings.voices.target(1)?.clone(), recording)
        ])?;
        let mut second = second;
        if let Cue::Voice { sound, .. } = &mut second { *sound = Sound::Named(0); }
        let mut name = second.clone();
        if let Cue::Voice { timing, .. } = &mut name {
            *timing = VoiceTiming::ShortIfDelayed(Sound::Stream(2));
        }
        let opener = Some((0, Action));
        let delayed = Some((1, Action));
        playback.speech(&mut frames, &[(Poll, &[first], opener, &[])])?;
        frames.advance(7000)?;
        // The menu remains open longer than the entire first recording.
        playback.pause_voice_streams(true)?;
        frames.advance(9000)?;
        playback.speech(&mut frames, &[
            (Resume(0), &[second], opener, &[Action]),
            (Pause(2000), &[], opener, &[Action]),
        ])?;
        playback.pause_voice_streams(false)?;
        frames.advance(1500)?;
        // Device acknowledgement lags. The delayed opener must finish even
        // when the next phrase shares its action ID.
        playback.speech(&mut frames, &[
            (Pause(0), &[], opener, &[Action]),
            (Resume(0), &[], delayed, &[]),
            (Render(7000), &[name], delayed, &[Action]),
            (Render(1500), &[], Some((2, Action)), &[]),
        ])?;
        frames.expect_stream_command(2)?;
    }
}

scenarios! {
    setup {
        let (_, callout) = arte_callout()?;
        let (actor, action) = callout_ids(&callout);
        let cue = |priority| stream_cue(actor, priority, 1, Some(action));
    }

    cast_voice_cancellation_preserves_announcements_until_explicit_stop {
        let (mut playback, mut frames) = voice_playback(48000, &[1])?;
        assert_eq!(actor, ActorId::from_index(0)?);
        let stop = |max_priority| Cue::StopVoice { actor, max_priority };
        let current = Some((0, Announcement));
        let next = Some((1, Announcement));
        playback.speech(&mut frames, &[
            (Poll, &[cue(Announcement)], current, &[]),
            (Render(1), &[cue(Action), cue(AfterSpeech)], current, &[Action, AfterSpeech]),
            (Poll, &[stop(Action)], current, &[AfterSpeech]),
        ])?;
        frames.frame()?;
        observe!(playback.busy_voices().contains(actor),
            frames.battle().voices[0].channel.playback => VoiceId(0));
        playback.speech(&mut frames, &[(Poll, &[stop(Announcement)], None, &[])])?;
        frames.frame()?;
        observe!(!playback.busy_voices().contains(actor), frames.battle().voices.is_empty());
        playback.speech(&mut frames, &[
            (Poll, &[cue(Announcement)], next, &[]),
            (Render(1), &[cue(Action)], next, &[Action]),
            (Consume(48_000 + 2 * BLOCK_FRAMES), &[stop(Action)], None, &[]),
        ])?;
        frames.assert_queue_empty();
    }

    silent_defeat_discards_callouts_even_after_the_action_completes {
        let (mut playback, mut frames) = voice_playback(480, &[1])?;
        let announcement = Some((0, Announcement));
        playback.speech(&mut frames, &[
            (Poll, &[cue(Announcement)], announcement, &[]),
            (Render(1), &[callout.clone()], announcement, &[Action]),
            (Poll, &[Cue::Completed { action }], announcement, &[Action]),
            // Defeat can precede obsolete semantic feedback after the action ends.
            (Poll, &[Cue::Defeated { actor }, callout], announcement, &[]),
            (Consume(1000), &[], None, &[]),
        ])?;
        frames.assert_queue_empty();
    }

    deferred_callouts_wait_for_consumption_and_retry_before_reactions {
        let (mut playback, mut frames) = voice_playback(480, &[1, 2])?;
        for (fresh_priority, expected) in [(Action, 2), (Reaction, 1)] {
            playback.centered(&[cue(Announcement)])?;
            frames.frame()?;
            let (announcement, complete) = playback.current();
            playback.centered(&[cue(Action)])?;
            observe!(playback.pending() => [Action], playback.voices[0].playback => announcement);
            frames.advance(1000)?;
            assert!(!complete.load(Ordering::Acquire));
            playback.centered(&[])?;
            observe!(playback.voices[0].playback => announcement, playback.pending() => [Action]);
            playback.control.acknowledge_frames(frames.frame);
            playback.control.fill_queue();
            observe!(playback.centered(&[]).is_err(), playback.pending() => [Action]);
            frames.frame()?;
            let fresh = stream_cue(actor, fresh_priority, 2, Some(action));
            playback.centered(&[fresh])?;
            let command = frames.expect_stream_command(expected)?;
            frames.assert_queue_empty();
            frames.apply_battle_command(command)?;
            observe!("fresh callout";
                playback.pending_voices.is_empty();
                playback.voices.len() => 1;
                playback.voices[0].priority => Action;
                playback.voices[0].playback != announcement;
            );
            playback.consume(&mut frames, 1000)?;
            assert!(playback.voices.is_empty());
        }
    }
}

#[test]
fn a_blocked_arte_only_cancels_an_earlier_kill_voice_when_it_starts() -> Result<()> {
    let (mut battle, callout) = arte_callout()?;
    let (actor, action) = callout_ids(&callout);
    let voice = |priority| stream_cue(actor, priority, 1, None);
    let mut cancelled = battle
        .step(resonance_battle::BattleInput {
            interrupt: vec![action],
            ..Default::default()
        })?
        .cues;
    assert!(cancelled.contains(&Cue::Interrupted { action }));
    // Semantic feedback can append a callout after an interruption in the same frame.
    cancelled.push(callout.clone());
    let kill = voice(AfterSpeech);
    for (requests, interrupt, expected) in [
        ([kill.clone(), callout.clone()], true, &[Announcement][..]),
        ([kill.clone(), callout.clone()], false, &[Action][..]),
        ([callout, kill], false, &[Action, Announcement][..]),
    ] {
        let (mut playback, mut frames) = voice_playback(480, &[1])?;
        playback.centered(&[voice(Announcement)])?;
        frames.frame()?;
        let announcement = playback.voices[0].playback;
        playback.centered(&requests)?;
        // A damage reaction has no arte action and cannot wait for the announcement.
        playback.centered(&[voice(Action)])?;
        if interrupt {
            playback.centered(&cancelled)?;
        }
        assert_eq!(playback.voices[0].playback, announcement);
        for next in expected.iter().copied().map(Some).chain([None]) {
            playback.consume(&mut frames, 1000)?;
            assert_eq!(playback.voices.first().map(|voice| voice.priority), next);
        }
        assert!(playback.pending_voices.is_empty());
    }
    Ok(())
}

#[test]
fn scene_arbitrates_stereo_voices_and_replaces_only_after_queue_admission() -> Result<()> {
    let (mut frames, mut control) = test_session(mixer());
    let mut prepared = assets();
    bank_mut(&mut prepared).add_voice(1, recorded_voice([12000, -12000].repeat(480), 2));
    assert_eq!(prepared.mixer.counts(), (0, 0, 1));
    let mut playback = Playback::begin(
        &mut control,
        prepared,
        voice_settings(settings().voice),
        None,
    )?;
    let actor = ActorId::from_index(11)?;
    let cue = |priority| stream_cue(actor, priority, 1, None);
    playback.centered(&[cue(Announcement)])?;
    let (old, old_complete) = playback.current();
    let first = frames.pcm()?;
    assert!(first[0] > 0. && first[1] < 0.);
    playback.centered(&[cue(Reaction)])?;
    assert_eq!(playback.voices[0].playback, old);
    playback.control.fill_queue();
    observe!(playback.centered(&[cue(Announcement)]).is_err(), playback.voices[0].playback => old);
    frames.frame()?;
    playback.centered(&[cue(Announcement)])?;
    let (replacement, complete) = playback.current();
    assert_ne!(replacement, old);
    frames.frame()?;
    assert_eq!(frames.battle().voices.len(), 1);
    assert_eq!(frames.battle().voices[0].channel.playback, replacement);
    frames.advance(1000)?;
    assert!(frames.battle().voices.is_empty());
    assert!(!complete.load(Ordering::Acquire));
    playback.control.acknowledge_frames(frames.frame);
    assert!(old_complete.load(Ordering::Acquire));
    assert!(complete.load(Ordering::Acquire));
    playback.centered(&[])?;
    assert!(playback.voices.is_empty());
    playback.centered(&[cue(Reaction)])?;
    assert_eq!(playback.voices.len(), 1);
    // A shorter chant must yield even to a reaction, then expire.
    let fallback = voice_cue(actor, Action, Sound::Stream(1), None, VoiceTiming::IfIdle);
    playback.centered(std::slice::from_ref(&fallback))?;
    observe!(playback.voices[0].priority => Reaction, playback.pending_voices.is_empty());
    playback.centered(&[Cue::StopVoice {
        actor,
        max_priority: Action,
    }])?;
    frames.frame()?;
    assert!(playback.voices.is_empty());
    assert!(frames.battle().voices.is_empty());
    playback.centered(&[fallback])?;
    assert_eq!(playback.voices[0].priority, Action);
    Ok(())
}

resonance_content::scenarios! {
    setup { let actor = ActorId::from_index(0)?; }
    streamed_defeat_cry_reserves_the_channel_before_it_becomes_audible {
        for (final_enemy, ticks) in [(false, 18), (true, 25)] {
            let (mut playback, mut frames) = voice_playback(4800, &[1])?;
            let timing = VoiceTiming::EnemyDefeat { final_enemy };
            let cue = voice_cue(actor, Announcement, Sound::Stream(1), None, timing);
            playback.centered(&[cue])?;
            assert!(playback.busy_voices().contains(actor));
            let delay = ticks * u64::from(RATE) * UPDATE_RATE_DENOMINATOR / UPDATE_RATE_NUMERATOR;
            observe!(frames.peak(delay as usize)? => 0., frames.peak(2 * BLOCK_FRAMES)? > 0.);
        }
    }

    kill_voice_waits_for_earlier_speech_and_yields_to_later_speech {
        let cue = |priority, id| stream_cue(actor, priority, id, None);
        let ordinary = [cue(Reaction, 1)];
        let kill = [cue(AfterSpeech, 2)];
        // A projectile can defeat an enemy after its owner is knocked out.
        let knockout = [Cue::Defeated { actor }, cue(Announcement, 1)];
        let conversation = [cue(Conversation, 2)];
        let silent = &knockout[..1];
        for (first, second, playing, kill_waits) in [
            (ordinary.as_slice(), kill.as_slice(), Reaction, true),
            (&kill, &ordinary, Reaction, false),
            (&knockout, &kill, Announcement, true),
            (&kill, &knockout, Announcement, false),
            (&conversation, &knockout, Conversation, false),
            (silent, &kill, Reaction, true),
            (&kill, silent, Reaction, true),
        ] {
            for same_update in [false, true] {
                let (mut playback, mut frames) = voice_playback(480, &[1, 2])?;
                playback.centered(&ordinary)?;
                if same_update {
                    playback.centered(&[first, second].concat())?;
                } else {
                    playback.centered(first)?;
                    playback.centered(second)?;
                }
                assert_eq!(playback.voices[0].priority, playing);
                playback.consume(&mut frames, 1000)?;
                assert_eq!(
                    playback.voices.first().map(|voice| voice.priority),
                    kill_waits.then_some(Announcement),
                    "first {first:?}, second {second:?}, same update {same_update}"
                );
                assert!(playback.pending_voices.is_empty());
            }
        }
    }
}

/// Measure the exact time at which a stream releases its channel. An
/// exhaustive clock bound catches stalls even when the stream is muted.
fn stream_end(rate: u32, samples: usize, gain: [[f32; 2]; 3]) -> Result<u64> {
    let (mut frames, control) = battle_frames()?;
    let clip = Arc::new(test_clip(vec![10000; samples], rate, 1));
    let token = frames.submit(VoiceId(1), clip, gain)?;
    let bound = (samples as u64 * u64::from(RATE)).div_ceil(u64::from(rate)) + u64::from(RATE / 50);
    let mut last_audible = None;
    while !frames.battle().voices.is_empty() {
        assert!(frames.frame < bound, "voice did not finish");
        if frames.pcm()? != [0.; 2] {
            last_audible = Some(frames.frame);
        }
        assert!(!token.load(Ordering::Acquire));
    }
    let end = frames.frame - 1;
    if gain == DRY_GAIN {
        assert!(last_audible.is_some_and(|last| last <= end));
    } else {
        assert_eq!(last_audible, None);
    }
    control.assert_finished_at(&token, end);
    Ok(end)
}

#[test]
fn completion_waits_for_consumed_pcm_including_short_and_muted_clips() -> Result<()> {
    for rate in [8000, 22050, 32000, 96000] {
        for samples in [32, 12000] {
            let dry = stream_end(rate, samples, DRY_GAIN)?;
            let muted = stream_end(rate, samples, [[0.; 2]; 3])?;
            assert_eq!(
                dry, muted,
                "mute changed completion at {rate} Hz, {samples} samples"
            );
        }
    }
    Ok(())
}

resonance_content::scenarios! {
    setup { let (mut frames, control) = battle_frames()?; }
    stopped_score_voice_waits_for_consumed_queued_pcm {
        let token = frames.start_voice(Sound::Cue(1), Source::Score(test_score()), None)?;
        frames.advance(73)?;
        frames.apply_battle_command(Command::Stop(VoiceId(1)))?;
        control.acknowledge_frames(73);
        assert!(!token.load(Ordering::Acquire));
        for _ in 73..160 {
            assert!(frames.pcm()?[0] > 0.);
        }
        control.assert_finished_at(&token, 160);
    }

    pause_retains_cursor_and_filter_without_completing_the_voice {
        let samples: Vec<_> = (0..12000).map(|i| (i % 1000) as i16).collect();
        let mut reference = pcm::Sampler::new(Arc::new(test_clip(samples.clone(), 22050, 1)))?;
        let token = frames.dry_stream(22050, samples)?;
        for paused in [None, Some(true), Some(false)] {
            if let Some(active) = paused {
                // Repeated pause/resume commands are idempotent.
                for _ in 0..2 {
                    frames.apply_battle_command(Command::PauseVoiceStreams(active))?;
                }
            }
            let mut expected = [[[0; 2]; 3]; BLOCK_FRAMES];
            if paused == Some(true) {
                frames.advance(480 - 1)?;
                control.acknowledge_frames(frames.frame);
                assert!(!token.load(Ordering::Acquire));
            } else {
                for bus in &mut expected {
                    gains::add(
                        bus,
                        reference.sample().expect("uninterrupted reference"),
                        DRY_GAIN,
                    );
                }
                frames.frame()?;
            }
            assert_eq!(frames.stream_block, expected, "pause state {paused:?}");
        }
    }
}

#[test]
fn pause_cancelled_before_queued_pcm_drains_matches_uninterrupted_playback() -> Result<()> {
    let (mut frames, _control) = battle_frames()?;
    let (mut reference, _reference_control) = battle_frames()?;
    for player in [&mut frames, &mut reference] {
        player.dry_stream(32000, vec![12000; 12000])?;
    }
    frames.compare(&mut reference, 73)?;
    for (paused, count) in [(true, 101 - 73), (false, 640 - 101)] {
        frames.apply_battle_command(Command::PauseVoiceStreams(paused))?;
        frames.compare(&mut reference, count)?;
    }
    Ok(())
}

scenarios! {
    stop_pause_and_handoff_drain_submitted_pcm_before_releasing_the_tail(
        (frames, control) = battle_frames()?;
        command in [Command::Stop(VoiceId(1)), Command::PauseVoiceStreams(true), Command::End(false)]
    ) {
        {
            let token = frames.dry_stream(32000, vec![12000; 12000])?;
            frames.advance(73)?;
            let submitted = frames.stream_block;
            let stopped = matches!(command, Command::Stop(_));
            let ended = matches!(command, Command::End(_));
            frames.apply_battle_command(command)?;
            if stopped {
                frames.apply_battle_command(Command::Stop(VoiceId(1)))?;
            }
        } => [
            frames.battle.as_ref().map(|b| b.voices.len()) => (!ended).then_some(usize::from(!stopped)),
        ];
        {
            for bus in submitted.iter().skip(73) {
                assert_eq!(frames.pcm()?, bus[0].map(|v| v as f32 / 32768.));
            }
            control.acknowledge_frames(159);
        } => [!token.load(Ordering::Acquire)];
        { control.acknowledge_frames(160); } => [token.load(Ordering::Acquire) => stopped];
        { let start = frames.pcm()?[0]; } => [start > 0.];
        { frames.advance(158)?; } => [frames.pcm()?[0] < start, frames.pcm()? => [0.; 2]];
    }

    stale_stop_cannot_touch_a_replacement_and_handoff_drops_its_clip(
        (frames, control) = battle_frames()?
    ) {
        {
            let [old, new] = [VoiceId(1), VoiceId(2)];
            let old_done = frames.dry_stream(22050, vec![1234; 18000])?;
            frames.frame()?;
            frames.apply_battle_command(Command::Stop(old))?;
            let clip = recorded_voice(vec![2345; 16000], 1);
            let weak = Arc::downgrade(&clip);
            let new_done = frames.submit(new, clip, DRY_GAIN)?;
            frames.apply_battle_command(Command::Stop(old))?;
            frames.advance(160)?;
            control.acknowledge_frames(160);
        } => [
            old_done.load(Ordering::Acquire), !new_done.load(Ordering::Acquire),
            frames.battle().voices[0].channel.playback => new,
        ];
        { frames.apply_battle_command(Command::End(false))?; } => [weak.upgrade().is_none()];
    }

    beginning_battle_retires_field_voice_requests(
        field = mixer()
    ) {
        {
            field.add_voice(1, recorded_voice(vec![16384; 1000], 1));
            let (mut frames, mut control) = test_session(field.clone());
            control.send(AudioCommand::voice(1))?;
            frames.frame()?;
        } => [frames.voice.is_some()];
        {
            let pending = control.queue_voice(1)?;
            let _playback = control.begin_battle(assets(), None)?;
            frames.frame()?;
        } => [frames.voice.is_none()];
        { control.acknowledge_frames(frames.frame); } => [
            control.pending_completions() => 0, pending.load(Ordering::Acquire),
            frames.battle.is_some(), !control.in_field,
        ];
    }
}

#[test]
fn ownership_changes_retain_nonzero_studio_history_and_pending_returns() -> Result<()> {
    for resume in [false, true] {
        let field = mixer();
        let mut reference = Studio::new(field.reverbs)?;
        let (mut frames, mut control) = test_session(field);
        let history = (0..6007).map(|i| [[0; 2], [1000 + i % 31, -2000], [-3000, 5000 + i % 17]]);
        frames.check_studio(&mut reference, history);
        let mut different = assets();
        bank_mut(&mut different).reverbs = [[0.7, 0.7, 2.5, 0.6, 0.05]; 2];
        let mut nonzero = 0;
        for command in [
            Command::Begin(different, settings(), None),
            Command::End(resume),
        ] {
            frames.apply_battle_command(command)?;
            nonzero += frames.check_studio(&mut reference, [[[0; 2]; 3]; 337]);
        }
        let mut destination = mixer();
        destination.reverbs = [[0.1, 0.2, 0.3, 0.4, 0.01]; 2];
        control.enter_field(destination)?;
        nonzero += frames.check_return(&mut reference, 337)?;
        assert!(nonzero > 900, "fixture must retain an audible history");
    }
    Ok(())
}

#[test]
fn battle_return_preserves_scripted_music_gain_and_unfinished_fades() -> Result<()> {
    let reverbs = [[0., 0., 1., 0., 0.]; 2];
    let track = test_music();
    let mut peaks = Vec::new();
    for (volume, duration_ticks) in [(127, 0), (0, 0), (48, 0), (0, 3)] {
        let mut field = mixer();
        field.reverbs = reverbs;
        field.add_music(0, track.clone(), Some(reverbs[0]));
        let (mut frames, _control) = test_session(field);
        frames.at_full_volume(MusicCommand::Play(0))?;
        frames.command(music_volume(volume, duration_ticks))?;
        frames.advance(480)?;
        let saved = frames.track().fade;
        let saved_reverb = frames.studio.music_reverb();
        let mut battle = assets();
        Arc::get_mut(&mut battle).unwrap().scene_mix = Some(scene_mix(5));
        bank_mut(&mut battle).add_music(1, track.clone(), None);
        frames.apply_battle_command(Command::Begin(battle, settings(), Some(test_music_key(1))))?;
        let mut owners = ActorSet::default();
        owners.insert(ActorId::from_index(0)?);
        // Preserve the track fade under both directions of the scene fade.
        let fade = Fade::new(0., 1., 90)?;
        frames.music.as_mut().unwrap().fade = fade;
        let start = frames.frame;
        for (active, level) in [(owners, 68), (ActorSet::default(), 91), (owners, 68)] {
            frames.apply_battle_command(Command::SceneOwners(active))?;
            frames.advance(BLOCK_FRAMES * 3)?;
            let at = frames.frame - start - BLOCK_FRAMES as u64;
            let expected = 12000. / 32768. * fade.value_at(at) * track.gains[level];
            assert!((frames.music_block[0][0] - expected).abs() < 0.0001);
        }
        // Stopping halfway through the fade-in must preserve the scene's attenuation.
        let expected = 12000. / 32768. * fade.value_at(frames.frame - start) * track.gains[68];
        frames.apply_battle_command(Command::Music(None, 50))?;
        assert!((frames.pcm()?[0] - expected).abs() < 0.0001);
        frames.apply_battle_command(Command::End(true))?;
        frames.command(AudioCommand::Music(MusicCommand::Resume))?;
        let music = frames.track();
        assert_eq!(music.key, test_music_key(0));
        for offset in [0, 32, 1600] {
            assert_eq!(music.fade.value_at(offset), saved.value_at(offset));
        }
        assert_eq!(frames.studio.music_reverb(), saved_reverb);
        let mut peak = 0f32;
        let mut final_frame = [0.; 2];
        for elapsed in 0..2000 {
            assert_eq!(frames.track().fade.value(), saved.value_at(elapsed));
            final_frame = frames.pcm()?;
            // Submitted battle samples and native releases have drained after two blocks.
            if elapsed >= 320 {
                peak = peak.max(final_frame[0].abs());
            }
        }
        if volume == 0 {
            assert_eq!(final_frame, [0.; 2]);
        }
        peaks.push(peak);
    }
    assert!(peaks[0] > 0.);
    assert_eq!(peaks[1], 0., "muted field music became audible on return");
    assert!(
        peaks[2] > 0. && peaks[2] < peaks[0],
        "partial gain was overwritten"
    );
    assert!(peaks[3] > 0., "unfinished fade did not resume");
    Ok(())
}

#[test]
fn battle_return_restores_the_suspended_reverb_parameters() -> Result<()> {
    let field_reverb = [0.8, 0.7, 3.6, 0.6, 0.08];
    let battle_reverb = [0.7, 0.7, 2.5, 0.6, 0.05];
    for resume in [false, true] {
        let (mut frames, _control) = test_session(mixer());
        // The actual selected effect can differ from the current catalog,
        // including when a song leaves the preceding selection unchanged.
        frames.studio.set_music_reverb(field_reverb)?;
        frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
        frames.studio.set_music_reverb(battle_reverb)?;
        frames.apply_battle_command(Command::End(resume))?;
        observe!(frames.studio.music_reverb() => if resume { field_reverb } else { battle_reverb });
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked battle music 85/95; no window or audio device"]
fn music_replacement_and_same_track_calls_preserve_playback() -> Result<()> {
    let root = asset_root_or("cooked");
    let library = resonance_content::library::Library::open(&root, &[])?;
    let song = |id| -> Result<music_resource::Key> {
        library.native_key::<resonance_content::music::Definition>(id)
    };
    let mut snapshot = library.snapshot();
    let catalogue =
        resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| false)?;
    let battle_assets = Assets::capture_named(
        &catalogue,
        &resonance_content::battle_audio::Selection {
            music: [song(85)?, song(95)?].into(),
            ..Default::default()
        },
        &mut snapshot,
        Diagnostics::new(true),
        &mut Cache::default(),
        &|| false,
    )?;
    let position = |frames: &Frames| frames.track().player.position();
    let (mut frames, _control) = test_session(mixer());
    frames.apply_battle_command(Command::Begin(battle_assets, settings(), None))?;
    frames.apply_battle_command(Command::Music(Some(song(85)?), 250))?;
    frames.advance(480)?;
    let before = position(&frames);
    let fade = frames.track().fade.value();
    assert!(position(&frames) > 0);
    frames.apply_battle_command(Command::Music(Some(song(85)?), 987))?;
    observe!(position(&frames) => before, frames.track().fade.value() => fade);
    frames.assert_music(&song(85)?);
    assert!(
        frames
            .apply_battle_command(Command::Music(Some(song(96)?), 0))
            .is_err()
    );
    frames.assert_music(&song(85)?);
    assert_eq!(frames.track().fade.value(), fade);
    frames.apply_battle_command(Command::Music(Some(song(95)?), 50))?;
    frames.assert_music(&song(95)?);
    frames.advance(480)?;
    assert!(position(&frames) > 0);
    let level = |frames: &Frames| {
        let fade = frames.track().fade;
        fade.with_ceiling(frames.levels[0]).value()
    };
    let before = level(&frames);
    frames.apply_battle_command(Command::Music(None, 50))?;
    observe!(frames.battle().stop_music, level(&frames) => before);
    Ok(())
}

#[test]
fn missing_music_preserves_owner_under_both_error_policies() -> Result<()> {
    for paranoid in [false, true] {
        let diagnostics = Diagnostics::new(paranoid);
        let mut assets = assets_with(diagnostics.clone());
        bank_mut(&mut assets).add_music(0, test_music(), None);
        let (mut frames, mut control) = test_session(mixer());
        let playback = control.begin_battle(assets, Some(0))?;
        frames.frame()?;
        frames.command(music_volume(48, 0))?;
        assert!(playback.music(Some(test_music_key(95)), 0).is_err());
        assert!(diagnostics.entries().is_empty());
        frames.frame()?;
        observe!(!frames.battle().stop_music, frames.track().fade.value() => 48. / 127.);
        frames.assert_music(&test_music_key(0));
        control.check()?;
    }
    Ok(())
}

#[test]
fn battle_handoff_uses_existing_decoder_and_restores_field_settings() -> Result<()> {
    let mut field_assets = mixer();
    let entry = resonance_content::field_audio::ServiceCue::BattleEntry as i16;
    field_assets.add_sound(entry, test_score());
    field_assets.add_sound(1, test_score());
    let entry_key = field_assets.bindings.sounds.target(entry as u32)?.clone();
    let (source, mut control) = Arc::new(field_assets).session();
    control.levels([33, 44, 55])?;
    let mut frames = source.decoder();
    frames.frame()?;
    let field = frames.assets.clone();
    control.battle_entry()?;
    control.send(test_sound(1, None))?;
    control.send(AudioCommand::Named(NamedAudioCommand::Sound {
        sound: entry_key,
        pan: 64,
        volume: 127,
        slot: None,
        repeat: false,
    }))?;
    frames.frame()?;
    assert_eq!(frames.sounds.len(), 3);
    assert!(!frames.sounds[2].battle_entry);
    assert_eq!(frames.sounds[2].controls.priority, None);
    let mut playback = control.begin_battle(assets(), None)?;
    frames.frame()?;
    assert_eq!(frames.levels, [91, 127, 127]);
    assert!(!frames.stereo);
    assert!(frames.battle.is_some());
    assert!(!Arc::ptr_eq(&frames.assets, &field));
    assert!(frames.sounds.is_empty());
    let retained = &frames.battle().effects;
    assert_eq!(retained.len(), 1);
    assert!(retained[0].battle_entry);
    assert_eq!(retained[0].controls.priority, Some(u16::from(u8::MAX - 1)));
    assert_eq!(retained[0].volume, 44. / 127.);
    control.battle_entry()?;
    frames.frame()?;
    observe!(frames.battle().effects.len() => 2, playback.finish(&mut control, true)?);
    frames.frame()?;
    assert!(frames.battle.is_none());
    assert!(Arc::ptr_eq(&frames.assets, &field));
    assert_eq!(frames.levels, [33, 44, 55]);
    assert!(frames.stereo);
    assert_eq!(control.rendered_frames(), 5);
    Ok(())
}

#[test]
fn battle_return_replays_only_accepted_field_sound_bindings() -> Result<()> {
    let mut field = mixer();
    // Only the impact produces negative samples, including when slot 4 plays alongside it.
    for (id, sample) in [(201, -16000), (237, 512)] {
        let flac = flac(&[sample; 8], RATE)?;
        let mut read = |_: &str, _: usize| Ok(Arc::from(flac.as_slice()));
        let cue = resonance_content::sound::Definition::Effect(resonance_audio::effect::Wave::new(
            "cue.flac".into(),
        ))
        .prepare_in(Some(field.reverbs), &mut read, &mut Default::default())?;
        field.add_sound(id, Arc::new(cue));
    }
    let (mut frames, mut control) = test_session(field);
    let cue = test_sound;
    let set_volume = |slot, volume| AudioCommand::SoundVolume { slot, volume };
    for command in [
        // Kilia's field script binds this one-shot well before the battle.
        cue(201, Some(1)),
        set_volume(1, 48),
        AudioCommand::SoundPan { slot: 1, pan: 34 },
        cue(237, Some(2)),
        AudioCommand::StopSound(2),
        cue(201, Some(4)),
        cue(237, Some(4)),
        cue(237, Some(5)),
        cue(237, None),
    ] {
        control.send(command)?;
    }
    frames.advance(2 * BLOCK_FRAMES)?;
    assert!(frames.sounds.is_empty());
    // Rejected commands leave the last accepted cue and controls intact.
    assert!(frames.command(cue(999, Some(1))).is_err());
    assert!(frames.command(set_volume(1, 220)).is_err());

    // Preparing more media in this field must keep its earlier bindings.
    control.enter_field((*frames.assets).clone())?;
    let mut playback = control.begin_battle(assets(), None)?;
    playback.event_audio(vec![AudioCommand::StopSound(1)])?;
    assert_eq!(frames.pcm()?, [0.; 2]);

    // A single queue slot must admit the whole return, including cue replay.
    control.fill_queue();
    frames.message()?;
    assert!(playback.finish(&mut control, true)?);
    frames.frame()?;
    let restored: Vec<_> = frames
        .sounds
        .iter()
        .map(|s| {
            let binding = frames.sound_bindings[usize::from(s.slot.unwrap())]
                .as_ref()
                .unwrap();
            let cue = [201, 237]
                .into_iter()
                .find(|&id| Arc::ptr_eq(&binding.source, frames.assets.native_sound(id).unwrap()));
            (s.slot, cue, s.volume, s.controls.pan)
        })
        .collect();
    let mut heard_impact = false;
    for _ in 0..BLOCK_FRAMES {
        heard_impact |= frames.pcm()?[0] < 0.;
    }
    assert!(heard_impact, "field return must replay the finished impact");
    assert_eq!(
        restored,
        [
            (Some(1), Some(201), 48. / 127., Some(34)),
            (Some(4), Some(237), 1., Some(64)),
        ]
    );
    control.leave_field()?;
    frames.frame()?;
    assert!(frames.sound_bindings.iter().all(Option::is_none));
    Ok(())
}

#[test]
fn tolerant_audio_skips_missing_playback_requests() -> Result<()> {
    let diagnostics = Diagnostics::default();
    let silent = Arc::new(super::super::Assets::silent(diagnostics.clone()));
    let assets = Arc::new(Assets::with_mixer(silent, diagnostics.clone()));
    let (mut frames, mut control) = test_session(assets.mixer.clone());
    let playback = control.begin_battle(assets, None)?;
    playback.menu_cue(60)?;
    playback.system_cue(61)?;
    assert!(playback.music(Some(test_music_key(85)), 0).is_err());
    playback.music(None, 0)?;
    frames.frame()?;
    assert!(frames.battle().stop_music());
    assert!(diagnostics.has_errors());
    control.check()?;
    Ok(())
}

#[test]
fn unprepared_sounds_and_invalid_spatial_controls_are_rejected() {
    let assets = assets();
    observe!(
        assets.sound(Sound::Cue(60)).is_err(),
        assets.sound(Sound::Stream(1)).is_err(),
        spatial(Some(f32::NAN), assets.effect_spatial).is_err(),
        spatial(Some(0.), assets.effect_spatial).unwrap() => (0, 95),
        spatial(Some(640.), assets.voice_spatial).unwrap() => (104, 95),
        spatial(None, assets.voice_spatial).unwrap() => (64, 100),
        spatial(None, [320., 5., 17., 0., 127.]).unwrap() => (64, 100),
    );
}

#[test]
fn battle_effects_share_voice_allocation_and_keep_system_feedback_audible() -> Result<()> {
    use crate::audio::fixtures::{DRY, tone};
    use resonance_audio::sequence::SOUND_EFFECT_VOICE_BUDGET;
    const SOURCE_FRAMES: usize = 3 * BLOCK_FRAMES;
    let release_end = SOURCE_FRAMES + resonance_audio::RELEASE_FRAMES as usize;
    let score = |id, amplitude, repeat| {
        tone(
            id,
            amplitude,
            SOURCE_FRAMES,
            repeat,
            SOUND_EFFECT_VOICE_BUDGET as u8,
        )
    };
    let quiet = score(1, 8, true)?;
    let stronger = score(1, 16, true)?;
    let system = score(2, 4096, false)?;
    let mut bank = mixer();
    bank.reverbs = DRY;
    let (mut frames, _control) = test_session(bank);
    frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
    let sound = |score: &Arc<PreparedEffect>, category, priority, x| Command::Sound {
        category,
        priority,
        cue: Positioned::new(Sound::Cue(1), score.clone(), x, DEFAULT_EFFECT_SPATIAL).unwrap(),
    };
    // Compete for every slot before the next control pass.
    let fill = |frames: &mut Frames, score, priority, spatial: bool| -> Result<()> {
        for index in 0..SOUND_EFFECT_VOICE_BUDGET {
            let x = (spatial && index == 1).then_some(0.);
            frames.apply_battle_command(sound(score, EffectCategory::Battle, priority, x))?;
        }
        Ok(())
    };
    fill(&mut frames, &quiet, 1, true)?;
    let effects = &frames.battle().effects;
    let spatial = (u16::from(settings().battle_effects) * 95 / 100) as u8;
    observe!("spatial and centered voices";
        effects[0].controls.pan => Some(64);
        effects[0].controls.sound_velocity => Some(settings().effects);
        effects[1].controls.pan => Some(0);
        effects[1].controls.sound_velocity => Some(spatial);
    );
    frames.apply_battle_command(sound(&system, EffectCategory::System, 0, None))?;
    let mut pcm = Vec::new();
    for frame in 0..release_end + 2 * BLOCK_FRAMES {
        if frame == BLOCK_FRAMES {
            // Higher combat importance can replace combat voices, but not system feedback.
            fill(&mut frames, &stronger, 0, false)?;
        }
        pcm.push(frames.pcm()?[0]);
        if frame == 2 * BLOCK_FRAMES {
            assert_eq!(frames.battle().effects.len(), SOUND_EFFECT_VOICE_BUDGET);
        }
    }
    let combat_only_ceiling = (2 * SOUND_EFFECT_VOICE_BUDGET * 16) as f32 / 32768.;
    let quiet_ceiling = (SOUND_EFFECT_VOICE_BUDGET * 8) as f32 / 32768.;
    observe!("system feedback under combat saturation";
        pcm[0] > combat_only_ceiling && pcm[2 * BLOCK_FRAMES] > combat_only_ceiling;
        pcm[SOURCE_FRAMES] > combat_only_ceiling, "system cue lost its native release";
        pcm[SOURCE_FRAMES] > pcm[release_end - 1] && pcm[release_end - 1] > pcm[release_end];
        pcm[release_end..].iter().all(|&value| value == pcm[release_end]);
        pcm[release_end] > quiet_ceiling, "combat importance failed to replace weaker voices";
        frames.battle().effects.len() => SOUND_EFFECT_VOICE_BUDGET - 1, "stale players";
        frames.sounds.is_empty();
    );
    frames.apply_battle_command(Command::End(false))?;
    frames.advance(2 * BLOCK_FRAMES)?;
    assert_eq!(frames.peak(BLOCK_FRAMES)?, 0.);
    frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
    fill(&mut frames, &stronger, 0, false)?;
    frames.start_voice(Sound::Cue(2), Source::Score(system), None)?;
    let mut peak = 0f32;
    for _ in 0..2 * BLOCK_FRAMES {
        peak = peak.max(frames.pcm()?[0].abs());
    }
    assert!(
        peak > combat_only_ceiling,
        "combat effects silenced battle speech"
    );
    Ok(())
}
