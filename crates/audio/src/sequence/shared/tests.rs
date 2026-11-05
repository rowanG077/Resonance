use super::*;
use crate::{
    data::{
        Arithmetic,
        Command::{self, *},
        ControlTarget, Controller, Envelope as EnvelopeType, Operand,
        Variable::{Controller as Register, Global, Local},
    },
    envelope,
    fixtures::*,
    sequence::{MESSAGE_BUDGET, VOICE_BUDGET},
};

const FIRST_NOTE: Note = Note {
    priority: 9,
    ..FULL_VELOCITY
};
const EVERY_QUANTUM: u32 = crate::SOURCE_RATE * 60 * 1024 / (384 * 32);

/// Shared-clock cases use a full block of constant PCM. The first nonzero
/// sample and any release tail are visible without frequency analysis.
fn instrument(commands: impl Into<Vec<Command>>, looping: bool) -> Scenario {
    let mut case = Scenario::default();
    case.program(1, commands);
    case.signal(vec![12000; BLOCK_FRAMES], looping);
    case.score.end_tick = u32::from(u16::MAX);
    let source = VoiceSource::Sequence {
        group: 1,
        program: 1,
        drums: false,
    };
    case.score.first_events = vec![note_event(0, source, u16::MAX, FIRST_NOTE)];
    case.tables.mix.volume[0] = 0.;
    case.tables.mix.alternate_volume[0] = 0.;
    case
}

fn tone(tail: impl IntoIterator<Item = Command>, looping: bool) -> Scenario {
    let mut program = vec![
        DIRECT,
        Envelope {
            envelope: EnvelopeType::Ordinary(Default::default()),
        },
        START_SAMPLE,
    ];
    program.extend(tail);
    instrument(program, looping)
}

fn held() -> Scenario {
    tone([WAIT_FOREVER], true)
}

fn finite() -> Scenario {
    tone([End], false)
}

fn priority(value: u16) -> LiveControls {
    LiveControls {
        priority: Some(value),
        ..Default::default()
    }
}

impl Synthesizer {
    fn global(&self, index: u8) -> i32 {
        self.state().random.variable(index)
    }

    #[track_caller]
    fn expect_playing(&self, streams: &[&Stream], frames: usize) {
        for frame in 0..frames {
            self.advance().unwrap();
            for (index, stream) in streams.iter().enumerate() {
                assert!(
                    stream.shared_frame().unwrap()[0][0] > 0,
                    "stream {index}, frame {frame}"
                );
            }
        }
    }
}

fn prefader() -> Scenario {
    let mut case = held();
    case.linear_gain(128.);
    case.resources
        .programs
        .get_mut(&1)
        .unwrap()
        .insert(0, select(ControlTarget::PreAuxiliaryB));
    case
}

#[test]
fn sound_velocity_scales_dry_and_prefader_sends_before_macros() {
    let render = |sound: bool, level: u8, controls| {
        let mut case = prefader();
        case.tables.mix.volume = case.tables.mix.volume.map(|v| v.powi(2));
        let volume = SetVolume {
            factor: 90,
            offset: 0,
            curve: None,
            from_velocity: true,
        };
        case.resources
            .programs
            .get_mut(&1)
            .unwrap()
            .insert(1, volume);
        if sound {
            case.sound(54, u16::MAX, FIRST_NOTE);
        }
        *case.voices() = [127u16, 90]
            .map(|base| Note {
                velocity: (base * u16::from(level) / 127) as u8,
                max_voices: u8::MAX,
                ..FIRST_NOTE
            })
            .into();
        let synth = Synthesizer::default();
        let stream = synth.play(case.load());
        stream.controls(controls);
        synth.block(&stream)
    };
    for level in [0, 32, 127] {
        let live = LiveControls {
            sound_velocity: Some(level),
            ..Default::default()
        };
        let actual = render(true, 127, live);
        assert_eq!(
            actual,
            render(true, level, LiveControls::default()),
            "sound level {level}"
        );
        if level == 0 {
            assert!(!audible(&actual));
        } else {
            assert!(
                actual
                    .iter()
                    .any(|frame| frame[0][0] > 0 && frame[2][0] > 0)
            );
        }
        assert_eq!(
            render(false, 127, live),
            render(false, 127, LiveControls::default()),
            "music level {level}"
        );
    }
    // A group mute leaves pre-fader sends intact.
    let muted = render(
        true,
        127,
        LiveControls {
            volume: 0.,
            ..Default::default()
        },
    );
    assert!(
        muted
            .iter()
            .any(|frame| frame[0] == [0; 2] && frame[2][0] > 0)
    );
}

#[test]
fn live_source_volume_scales_existing_notes_and_prefader_sends() {
    let synth = Synthesizer::default();
    let stream = synth.play(prefader().load());
    let mut full = None;
    for level in [1., 0.25, 0., 1.] {
        stream.controls(LiveControls {
            source_volume: level,
            ..Default::default()
        });
        let frame = synth.block(&stream)[159];
        let reference = *full.get_or_insert(frame);
        assert!(reference[0][0] > 0 && reference[2][0] > 0);
        for (actual, full) in frame
            .into_iter()
            .flatten()
            .zip(reference.into_iter().flatten())
        {
            assert!(
                (actual as f32 - full as f32 * level).abs() <= 2.,
                "level {level}: {actual}, full {full}"
            );
            if level == 0. {
                assert_eq!(actual, 0);
            }
        }
    }
}

#[test]
fn combat_effects_preserve_sustained_music_and_new_instruments() -> Result<()> {
    let music = held().load();
    let mut effect = held();
    effect.sound(
        1,
        u16::MAX,
        Note {
            max_voices: u8::MAX,
            ..FIRST_NOTE
        },
    );
    let effect = effect.load();
    let baseline = Synthesizer::default();
    let stream = baseline.start(music.clone(), true)?;
    baseline.block(&stream);
    let expected = baseline.block(&stream);
    for music_first in [true, false] {
        let synth = Synthesizer::default();
        let stream = music_first
            .then(|| synth.start(music.clone(), true))
            .transpose()?;
        if let Some(stream) = &stream {
            synth.block(stream);
        }
        let effects: Vec<_> = (0..VOICE_BUDGET)
            .map(|_| {
                let effect = synth.play(effect.clone());
                effect.controls(priority(254));
                effect
            })
            .collect();
        let stream = match stream {
            Some(stream) => stream,
            None => {
                synth.advance()?; // Fill the effect budget before admitting music.
                synth.start(music.clone(), true)?
            }
        };
        synth.block(&stream);
        assert_eq!(synth.block(&stream), expected, "music_first={music_first}");
        drop(effects);
    }
    Ok(())
}

#[test]
fn replacement_voice_starts_its_own_lfo_phase() {
    let mut case = tone(
        [
            Lfo { period_ms: 100 },
            wait_ms(10),
            Calculate {
                destination: Global(0),
                operation: Arithmetic::Add,
                left: Register(Controller::Lfo),
                right: Operand::Constant(0),
            },
            WAIT_FOREVER,
        ],
        true,
    );
    case.tables.modulation.sine = std::array::from_fn(|i| i as i16 * 4);
    let loaded = case.load();
    let fresh = Synthesizer::default();
    let expected = fresh.play(loaded.clone());
    let used = Synthesizer::default();
    let previous = used.play(loaded.clone());
    for _ in 0..7 {
        used.block(&previous);
    }
    // The per-source limit forces reuse of the old slot.
    let replacement = used.play(loaded);
    for _ in 0..3 {
        fresh.block(&expected);
        used.block(&replacement);
    }
    assert_ne!(fresh.global(0), 0, "fixture did not sample the oscillator");
    assert_eq!(used.global(0), fresh.global(0));
}

#[test]
fn dropped_player_drains_submitted_audio_then_fades_to_silence() -> Result<()> {
    let synth = Synthesizer::default();
    let stream = synth.play(held().load());
    synth.advance()?;
    let heard = stream.shared_frame().unwrap();
    assert!(heard[0][0] > 0);
    drop(stream);
    assert_eq!(
        synth.unread_frame(),
        SILENCE,
        "already read PCM is not mixed twice"
    );
    for _ in 1..160 {
        synth.advance()?;
        assert_eq!(
            synth.unread_frame(),
            heard,
            "submitted block survives handle drop"
        );
    }
    let mut previous = heard[0][0];
    for _ in 0..160 {
        synth.advance()?;
        let tail = synth.unread_frame()[0][0];
        assert!((0..=previous).contains(&tail));
        previous = tail;
    }
    for _ in 0..320 {
        synth.advance()?;
        assert_eq!(synth.unread_frame(), SILENCE);
    }
    Ok(())
}

#[test]
fn pause_drains_audio_without_ending_the_score() -> Result<()> {
    let synth = Synthesizer::default();
    let mut stream = synth.play(held().load());
    assert!(synth.block(&stream)[159][0][0] > 0);
    stream.pause(true)?;
    let fade = synth.block(&stream);
    assert!(fade[0][0][0] > fade[159][0][0]);
    assert!(!audible(&synth.block(&stream)));
    assert!(
        stream.shared_frame().is_some(),
        "paused score remains resumable"
    );
    stream.pause(false)?;
    synth.advance()?;
    assert_eq!(stream.shared_frame(), None, "no further notes after resume");
    Ok(())
}

#[test]
fn macro_end_waits_for_sample_and_its_release_before_completion() -> Result<()> {
    let synth = Synthesizer::default();
    let stream = synth.play(finite().load());
    assert!(synth.block(&stream).iter().any(|frame| frame[0][0] > 0));
    assert!(synth.block(&stream)[0][0][0] > 0);
    assert!(stream.shared_frame().is_some());
    synth.advance()?;
    assert_eq!(stream.shared_frame(), None);
    assert_eq!(synth.unread_frame(), SILENCE);
    Ok(())
}

#[test]
fn replacing_a_voice_does_not_discard_its_queued_samples_or_adopt_its_controls() -> Result<()> {
    let synth = Synthesizer::default();
    let old = synth.play(held().load());
    let heard = synth.block(&old)[159];
    let new = synth.play(held().load());
    new.controls(LiveControls {
        volume: 0.,
        ..Default::default()
    });
    let tail = synth.block(&old);
    assert_eq!(tail[0], heard);
    assert!(tail[159][0][0] < heard[0][0]);
    assert_eq!(new.shared_frame(), Some(SILENCE));
    synth.advance()?;
    assert_eq!(old.shared_frame(), None);
    assert_eq!(new.shared_frame(), Some(SILENCE));
    Ok(())
}

#[test]
fn external_release_is_finite_and_preserves_tiny_stereo_values() -> Result<()> {
    let synth = Synthesizer::default();
    let samples = [[159, -159], [31, -47], [1, -1]];
    synth.release(samples, 0);
    synth.advance()?;
    assert_eq!(synth.unread_frame(), samples);
    synth.advance_by(160);
    assert_eq!(synth.unread_frame(), SILENCE);
    Ok(())
}

#[test]
fn runtime_priority_covers_notes_children_macro_updates_and_restoring_authored_priority()
-> Result<()> {
    for child in [false, true] {
        let quiet = || {
            let mut case = held();
            case.voices()[0].priority = 255;
            case
        };
        let mut retry = quiet();
        retry.score.initial_bpm_1024 = EVERY_QUANTUM;
        // Retry before the child starts, then as the later cue clears its override.
        for tick in [1, 11] {
            let mut event = retry.score.first_events[0].clone();
            event.tick = tick;
            retry.score.first_events.push(event);
        }
        let mut important = tone([Priority { value: 0 }, WAIT_FOREVER], true);
        important.voices()[0].priority = 0;
        if child {
            important.program(2, important.resources.programs[&1].clone());
            important.program(1, [spawn(2, 0, 2), End]);
        }
        let synth = Synthesizer::default();
        let earlier = synth.play(retry.load());
        let important = synth.play(important.load());
        important.controls(priority(256));
        assert!(synth.block(&important)[159][0][0] > 0);
        assert_eq!(earlier.shared_frame(), Some(SILENCE));
        let rejected = synth.play(quiet().load());
        assert!(synth.block(&important)[159][0][0] > 0);
        assert_eq!(rejected.shared_frame(), Some(SILENCE));
        let mut controls = [LiveControls::default(); 5];
        controls[0] = priority(256);
        important.set_shared_controls(controls)?;
        assert!(synth.block(&earlier)[159][0][0] > 0);
        assert_eq!(
            rejected.shared_frame(),
            None,
            "rejected stream must complete"
        );
        // Replacement at frame 352 releases through 511. The transport block
        // remains readable through 639, including its silent remainder.
        let tail = synth.block(&important);
        assert!(tail[31][0][0] > 0);
        assert!(!audible(&tail[32..]));
        assert_eq!(important.submitted_until(), 640);
        synth.advance()?;
        assert_eq!(
            important.shared_frame(),
            None,
            "replaced stream must complete"
        );
        drop((earlier, important, rejected));
        synth.advance_by(3 * BLOCK_FRAMES);
        assert!(synth.state().entries.is_empty());
    }
    Ok(())
}

#[test]
fn stealing_uses_ages_at_the_previous_quantum_end_in_either_entry_order() -> Result<()> {
    let loaded = |value, milliseconds, tick| {
        let mut case = tone(
            [SetAge { value }, AgePeriod { milliseconds }, WAIT_FOREVER],
            true,
        );
        case.score.initial_bpm_1024 = EVERY_QUANTUM;
        case.score.first_events[0].tick = tick;
        case.voices()[0].max_voices = 2;
        case.load()
    };
    for reverse in [false, true] {
        // A third note must steal the voice whose age fell in the first quantum.
        let mut entries = [loaded(1000, 1, 0), loaded(500, 0, 0), loaded(1000, 0, 1)];
        if reverse {
            entries.reverse();
        }
        let synth = Synthesizer::default();
        let mut streams = entries
            .into_iter()
            .map(|loaded| synth.start_recorded(loaded, false, true))
            .collect::<Result<Vec<_>>>()?;
        if reverse {
            streams.reverse();
        }
        assert!(synth.block(&streams[2])[159][0][0] > 0);
        let end = |n: usize| synth.take_preview(&streams[n]).unwrap().voice_lifetimes[0].end_frame;
        assert_eq!(end(0), Some(32));
        assert_eq!(end(1), None);
    }
    Ok(())
}

#[test]
fn sound_effects_sustain_until_release_without_an_arrangement_deadline() -> Result<()> {
    let envelope = EnvelopeType::Ordinary(envelope::Parameters {
        release_ms: 2,
        ..Default::default()
    });
    let mut case = tone([Envelope { envelope }, WAIT_KEY_OFF, Release, End], true);
    case.score.end_tick = 0;
    case.sound(1, 1, FIRST_NOTE); // Incidental length must not release a sound effect.
    let synth = Synthesizer::default();
    let stream = synth.play(case.load());
    synth.expect_playing(&[&stream], 3 * BLOCK_FRAMES);
    stream.controls(LiveControls {
        release: true,
        ..Default::default()
    });
    let start = synth.block(&stream);
    assert!(start[0][0][0] > 0 && start[159][0][0] < start[0][0][0]);
    let tail = synth.block(&stream);
    let end = crate::volume::frames_from_millis(2)? as usize + crate::RELEASE_FRAMES as usize;
    assert!(
        tail[0][0][0] > 0,
        "last envelope sample must finish its transport release"
    );
    assert!(!audible(&tail[end - BLOCK_FRAMES..]));
    synth.advance()?;
    assert_eq!(stream.shared_frame(), None);
    Ok(())
}

#[test]
fn finite_cues_release_their_priority_slots_before_later_quiet_cues() -> Result<()> {
    let synth = Synthesizer::default();
    for priority in [9, 9, 9, 0] {
        let mut case = finite();
        case.sound(
            1,
            u16::MAX,
            Note {
                priority,
                ..FIRST_NOTE
            },
        );
        let stream = synth.play(case.load());
        assert!(
            synth.block(&stream).iter().any(|frame| frame[0][0] > 0),
            "completed sounds occupied priority slots"
        );
        synth.block(&stream);
        synth.advance()?;
        assert_eq!(stream.shared_frame(), None);
        synth.advance_by(BLOCK_FRAMES - 1);
    }
    Ok(())
}

#[test]
fn admitting_a_cue_preserves_a_dropped_cues_final_submitted_block() -> Result<()> {
    let synth = Synthesizer::default();
    let old = synth.play(finite().load());
    synth.block(&old);
    synth.advance()?;
    assert!(old.shared_frame().unwrap()[0][0] > 0);
    drop(old);
    let new = synth.play(instrument([End], false).load());
    for _ in 1..160 {
        synth.advance()?;
        assert!(
            synth.unread_frame()[0][0] > 0,
            "new admissions must preserve queued PCM"
        );
    }
    synth.advance()?;
    let _ = new.shared_frame();
    assert_eq!(synth.unread_frame(), SILENCE);
    Ok(())
}

#[test]
fn ended_looping_sample_releases_its_envelope_and_completes() {
    let synth = Synthesizer::default();
    let stream = synth.play(tone([wait_ms(6), End], true).load());
    assert!(synth.block(&stream).iter().any(|frame| frame[0][0] > 0));
    let release = synth.block(&stream);
    assert!(release[0][0][0] > release[159][0][0]);
    for _ in 0..2 {
        synth.block(&stream);
    }
    assert_eq!(stream.shared_frame(), None);
    assert_eq!(synth.unread_frame(), SILENCE);
}

#[test]
fn messages_are_delivered_after_the_current_quantum_in_either_voice_order() {
    for order in [[1, 2], [2, 1]] {
        let mut case = instrument([set(Local(0), 42), send(2), End], false);
        case.program(2, [DIRECT, message_trap(3), WAIT_FOREVER]);
        case.program(3, [receive(Global(0)), START_SAMPLE, End]);
        *case.voices() = order
            .map(|macro_id| Note {
                macro_id,
                max_voices: 2,
                ..FIRST_NOTE
            })
            .into();
        let synth = Synthesizer::default();
        let stream = synth.play(case.load());
        let output = synth.block(&stream);
        assert!(!audible(&output[..32]));
        assert!(output[32][0][0] > 0);
        assert_eq!(synth.global(0), 42);
    }
}

#[test]
fn every_exclusive_group_command_runs_in_standalone_and_shared_playback() -> Result<()> {
    let member = |group| {
        [
            ExclusiveGroup { group, kill: false },
            DIRECT,
            START_SAMPLE,
            WAIT_FOREVER,
        ]
    };
    let kill = |group| ExclusiveGroup { group, kill: true };
    let mut case = instrument(member(1), true);
    case.program(2, member(2));
    case.program(3, [wait_ms(2), kill(1), kill(2), End]);
    *case.voices() = (1..=3)
        .map(|macro_id| Note {
            macro_id,
            max_voices: 3,
            ..FIRST_NOTE
        })
        .collect();
    let loaded = case.load();
    let mut standalone = Stream::new(loaded.clone(), false)?;
    let synth = Synthesizer::default();
    let shared = synth.play(loaded);
    let mut heard = false;
    for _ in 0..8 {
        let local = standalone.block(LiveControls::default())?;
        let block = synth.block(&shared);
        assert_eq!(
            local.is_some(),
            shared.shared_frame().is_some(),
            "different completion blocks"
        );
        let Some(local) = local else {
            assert!(heard, "group members must play before being stopped");
            return Ok(());
        };
        assert_eq!(block.as_slice(), local);
        heard |= audible(&block);
    }
    panic!("both group kills must execute before the caller ends");
}

fn faulty(commands: Vec<Command>) -> Scenario {
    let mut case = instrument(commands, false);
    case.sound(9, u16::MAX, FIRST_NOTE);
    case
}

#[test]
fn instruction_fuel_spans_host_yields_and_a_failed_entry_does_not_stop_healthy_audio() {
    let budget = crate::music_voice::INSTRUCTION_BUDGET;
    let restart = Jump {
        program: 1,
        instruction: 0,
    };
    let spin = |last| {
        let mut commands = vec![Noop; budget - 2];
        commands.extend([last, restart]);
        faulty(commands)
    };
    let mut batch = vec![send(1); MESSAGE_BUDGET / 2 + 1];
    batch.extend([wait_ms(1), restart]);
    let mut siblings = faulty(batch);
    *siblings.voices() = vec![
        Note {
            max_voices: 2,
            ..FIRST_NOTE
        };
        2
    ];
    let mut tremolo = faulty(vec![
        Tremolo {
            scale: 1,
            modulation_scale: 0,
        },
        WAIT_FOREVER,
    ]);
    tremolo.tables.modulation.tremolo = [f32::MAX; 5];
    let exhausted = "music program 1 instruction budget exhausted";
    for (name, case, expected_error) in [
        ("instructions", spin(Noop), exhausted),
        ("host yield", spin(send(1)), exhausted),
        (
            "siblings",
            siblings,
            "audio message-delivery budget exceeded",
        ),
        ("tremolo", tremolo, "nonfinite tremolo gain"),
    ] {
        let synth = Synthesizer::default();
        let reference = Synthesizer::default();
        let healthy = synth.play(held().load());
        let expected = reference.play(held().load());
        let failed = synth.play(case.load());
        for frame in 0..BLOCK_FRAMES {
            if frame == 0 {
                expect_error(synth.advance(), expected_error);
                assert!(healthy.shared_frame().unwrap()[0][0] > 0);
            } else {
                synth.advance().unwrap();
            }
            reference.advance().unwrap();
            assert_eq!(failed.shared_frame(), None, "{name}, frame {frame}");
            assert_eq!(
                healthy.shared_frame(),
                expected.shared_frame(),
                "{name}, frame {frame}"
            );
        }
        let mut replacement = finite();
        replacement.sound(9, u16::MAX, FIRST_NOTE);
        let replacement = synth.play(replacement.load());
        synth.expect_playing(&[&replacement], 1);
    }
    // Exactly one full budget of finite work is allowed.
    let mut valid = vec![Noop; budget - 1];
    valid.push(End);
    let synth = Synthesizer::default();
    let _stream = synth.play(instrument(valid, false).load());
    synth.advance().unwrap();
}

#[test]
fn full_recipient_does_not_block_delivery_or_charge_another_sender() {
    // Every batch fits, but the recipient retains messages across quanta.
    let synth = Synthesizer::default();
    let held = synth.play(held().load());
    let mut commands = vec![send(1); MESSAGE_BUDGET / 2];
    commands.extend([
        wait_ms(1),
        Jump {
            program: 1,
            instruction: 0,
        },
    ]);
    let flooding = synth.play(faulty(commands).load());
    let full_mailbox = "audio pending-message budget exceeded";
    expect_error(synth.advance(), full_mailbox);
    assert!(held.shared_frame().unwrap()[0][0] > 0);
    assert!(flooding.shared_frame().is_some());
    drop(flooding);
    synth.advance_by(159);

    let sound = |id, macro_id, commands| {
        let mut case = tone(commands, true);
        let program = case.resources.programs.remove(&1).unwrap();
        case.program(macro_id, program);
        case.sound(
            id,
            u16::MAX,
            Note {
                macro_id,
                ..FIRST_NOTE
            },
        );
        case
    };
    let mut receiver = sound(10, 1, vec![message_trap(2), WAIT_FOREVER]);
    receiver.program(2, [receive(Global(1)), WAIT_FOREVER]);
    let receiver = synth.play(receiver.load());
    let sender = synth.play(sound(11, 3, vec![set(Local(0), 77), send(1), WAIT_FOREVER]).load());
    expect_error(synth.advance(), full_mailbox);
    assert_eq!(synth.global(1), 77);
    for stream in [&held, &sender, &receiver] {
        assert!(stream.shared_frame().unwrap()[0][0] > 0);
    }
    synth.expect_playing(&[&sender, &receiver], 319);

    // One entry may spend the entire allowance without charging the next sender.
    let synth = Synthesizer::default();
    let mut full = vec![send(99); MESSAGE_BUDGET];
    full.push(WAIT_FOREVER);
    let full = synth.play(sound(12, 4, full).load());
    let later = synth.play(sound(13, 5, vec![send(99), set(Global(2), 77), WAIT_FOREVER]).load());
    synth.expect_playing(&[&full, &later], 320);
    assert_eq!(synth.global(2), 77);
}
