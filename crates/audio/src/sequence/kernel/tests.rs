use super::*;
use crate::data::{
    Command::{self, *},
    Note,
    Variable::{Global, Local},
};
use crate::fixtures::*;

const MONOPHONIC: Note = Note {
    priority: 9,
    ..NOTE
};
const POLYPHONIC: Note = Note {
    max_voices: 255,
    ..MONOPHONIC
};

fn prepare(voice: &mut Voice<'_>, controls: &mut Controls) {
    let mut budget = crate::music_voice::INSTRUCTION_BUDGET;
    voice.prepare_commands(controls, &mut budget).unwrap();
}

fn fixture(commands: impl Into<Vec<Command>>) -> Scenario {
    let mut case = Scenario::default();
    case.program(1, commands);
    case.resources.samples.clear();
    case.score.loop_start_tick = 2;
    case.score.end_tick = 10;
    case
}

impl Scenario {
    fn controlled(&self, note: Note) -> (Voice<'_>, shared::Control) {
        let control = shared::Control::default();
        let voice = Voice::new_at(&self.resources, &self.tables, note, 0, control.clone()).unwrap();
        (voice, control)
    }
}

fn event(tick: u32, channel: u8, kind: EventKind) -> Event {
    Event {
        tick,
        channel,
        kind,
    }
}

#[test]
fn controller_operands_preserve_fraction_clamp_and_lfo_read_only_semantics() {
    use crate::data::{Arithmetic, Controller::*, Operand, Variable::Controller as Register};
    let cases = [
        (Paired(7), 7001, 7001),
        (Paired(10), 8193, 8193),
        (Paired(11), -1, 0),
        (PitchBend, 32767, 16383),
        (Surround, 12345, 12345),
        (Lfo, 1, 8192),
    ];
    let mut commands = cases
        .map(|(controller, value, _)| set(Register(controller), value))
        .to_vec();
    for (index, (controller, _, _)) in cases.into_iter().enumerate() {
        commands.push(Calculate {
            destination: Global(index as u8),
            operation: Arithmetic::Add,
            left: Register(controller),
            right: Operand::Constant(0),
        });
    }
    commands.push(End);
    let case = fixture(commands);
    let (mut voice, control) = case.controlled(POLYPHONIC);
    let mut channel = Controls::default();
    prepare(&mut voice, &mut channel);
    for (index, (controller, _, expected)) in cases.into_iter().enumerate() {
        assert_eq!(control.variable(index as u8), expected, "{controller:?}");
    }
    channel.set_coarse(7, 40);
    assert_eq!(channel.paired[7], (40 << 7) | (7001 & 127));
    channel.paired[1] = 255;
    channel.paired[11] = 1234;
    channel.post = [77, 88];
    let child = channel.child();
    assert_eq!(
        (
            child.paired[7],
            child.paired[10],
            child.pitch_bend,
            child.surround
        ),
        (channel.paired[7], 8193, 16383, 12345)
    );
    assert_eq!(
        (child.paired[1], child.paired[11], child.post),
        (0, 127 << 7, [77, 0])
    );
}

#[test]
fn macro_mailboxes_deliver_every_message_in_order_and_wake_a_trap_once() {
    let messages = [11, -7, 23, 5, 91, 42];
    let mut commands: Vec<_> = (0..messages.len() as u8)
        .map(|i| receive(Global(i)))
        .collect();
    commands.extend([message_trap(2), WAIT_FOREVER]);
    let mut case = fixture(commands);
    case.program(2, [receive(Global(6)), set(Global(7), 1), WAIT_FOREVER]);
    let (mut voice, control) = case.controlled(MONOPHONIC);
    for value in messages {
        voice.send_message(value).unwrap();
    }
    prepare(&mut voice, &mut Controls::default());
    for (index, value) in messages.into_iter().enumerate() {
        assert_eq!(control.variable(index as u8), value);
    }
    voice.send_message(99).unwrap();
    assert_eq!(control.variable(6), 0);
    prepare(&mut voice, &mut Controls::default());
    assert_eq!((control.variable(6), control.variable(7)), (99, 1));
    control.set_variable(7, 0);
    voice.send_message(55).unwrap();
    prepare(&mut voice, &mut Controls::default());
    assert_eq!((control.variable(6), control.variable(7)), (99, 0));
}

#[test]
fn macro_arithmetic_saturates_signed_values_and_validates_registers_and_branches() {
    use crate::data::{Arithmetic::*, Comparison, Operand};
    for (operation, left, right, expected) in [
        (Add, 32767, 1, 32767),
        (Add, -32768, -1, -32768),
        (Subtract, -32768, 1, -32768),
        (Subtract, -5, -3, -2),
        (Multiply, -200, 200, -32768),
        (Multiply, -200, -200, 32767),
        (Divide, -32768, -1, 32767),
        (Divide, -7, 2, -3),
        (Divide, 12, 0, 0),
    ] {
        assert_eq!(operation.evaluate(left, right), expected);
    }
    for command in [
        set(Global(16), 1),
        Calculate {
            destination: Local(0),
            operation: Add,
            left: Local(16),
            right: Operand::Constant(0),
        },
        Branch {
            comparison: Comparison::Less,
            left: Local(0),
            right: Local(1),
            invert: true,
            instruction: 1,
        },
    ] {
        assert!(
            fixture([command]).resources.validate().is_err(),
            "{command:?}"
        );
    }
}

#[test]
fn allocation_priority_ages_and_authored_updates_take_effect() {
    let case = fixture([
        SetAge { value: 1000 },
        AgePeriod { milliseconds: 30 },
        wait_ms(10),
        AddAge { value: 2000 },
        Priority { value: 3 },
        WAIT_FOREVER,
    ]);
    let mut voice = Voice::new(&case.resources, &case.tables, POLYPHONIC).unwrap();
    let deadline = crate::volume::frames_from_millis(10).unwrap().div_ceil(32) * 32;
    let initial_age = voice.allocation_priority().1;
    for frame in 0..=deadline {
        crate::music_voice::test_frame(&mut voice, Controls::default()).unwrap();
        if frame == 160 {
            assert!(voice.allocation_priority().1 < initial_age);
        }
    }
    assert_eq!(voice.allocation_priority().0, 3);
    assert!(voice.allocation_priority().1 > 1000);
}

#[test]
fn age_periods_decay_monotonically_to_their_native_frame_endpoints() {
    for milliseconds in [0, 117, 118] {
        let case = fixture([
            SetAge { value: 60_000 },
            AgePeriod { milliseconds },
            WAIT_FOREVER,
        ]);
        let mut voice = Voice::new(&case.resources, &case.tables, MONOPHONIC).unwrap();
        prepare(&mut voice, &mut Controls::default());
        let frames = crate::volume::frames_from_millis(u64::from(milliseconds)).unwrap();
        let mut previous = voice.allocation_priority().1;
        for frame in 0..frames.max(160) {
            crate::music_voice::test_frame(&mut voice, Controls::default()).unwrap();
            let age = voice.allocation_priority().1;
            assert!(age <= previous);
            if milliseconds == 0 {
                assert_eq!(age, 60_000);
            } else if frame + 1 < frames {
                assert!(age > 0);
            } else {
                assert_eq!(age, 0);
            }
            previous = age;
        }
    }
}

#[test]
fn smallest_tempos_eventually_dispatch_the_next_tick() -> Result<()> {
    for bpm in [1, 2] {
        let mut case = fixture([End]);
        let song = &mut case.score;
        song.initial_bpm_1024 = bpm;
        song.first_events = vec![event(1, 0, EventKind::Volume { value: 31 })];
        let loaded = case.load();
        let mut kernel = Kernel::new(&loaded, false, shared::Control::default(), false)?;
        let frames = TICK_DENOMINATOR.div_ceil(u128::from(bpm) * TICKS_PER_BEAT) as u64;
        kernel.clock.advance(frames - 1, bpm);
        kernel.prepare_controls(LiveControls::default())?;
        assert_eq!(kernel.controls[0].paired[7], 127 << 7);
        kernel.clock.advance(1, bpm);
        kernel.prepare_controls(LiveControls::default())?;
        assert_eq!(kernel.controls[0].paired[7], 31 << 7);
    }
    Ok(())
}

#[test]
fn terminal_events_precede_loop_entry_and_tempo_restarts_from_the_loop_position() -> Result<()> {
    let mut case = fixture([End]);
    let song = &mut case.score;
    song.initial_bpm_1024 = 120 * 1024;
    song.end_tick = 8;
    song.first_events = vec![
        event(7, 0, EventKind::Volume { value: 31 }),
        event(8, 1, EventKind::PitchBend { value: 8192 }),
        event(8, 2, EventKind::Volume { value: 40 }),
    ];
    song.loop_events = vec![event(2, 2, EventKind::Volume { value: 70 })];
    song.tempos = vec![Tempo {
        tick: 4,
        bpm_1024: 240 * 1024,
    }];
    let loaded = case.load();
    let mut kernel = Kernel::new(&loaded, true, shared::Control::default(), true)?;
    let mut changed_tempo = false;
    for _ in 0..20 {
        kernel.prepare_controls(LiveControls::default())?;
        kernel.next_quantum()?;
        changed_tempo |= kernel.bpm == 240 * 1024;
        if !kernel.result.as_ref().unwrap().loop_starts.is_empty() {
            break;
        }
    }
    assert!(changed_tempo);
    assert!(!kernel.result.as_ref().unwrap().loop_starts.is_empty());
    assert_eq!(kernel.controls[0].paired[7], 31 << 7);
    assert_eq!(kernel.controls[1].pitch_bend, 8192);
    assert_eq!(kernel.controls[2].paired[7], 70 << 7);
    assert_eq!(kernel.bpm, 120 * 1024);
    Ok(())
}

#[test]
fn held_notes_keep_absolute_deadlines_across_multiple_loops() -> Result<()> {
    let mut case = fixture([WAIT_KEY_OFF, End]);
    let song = &mut case.score;
    song.initial_bpm_1024 = 160_000;
    song.loop_start_tick = 0;
    song.end_tick = 4;
    let note = Note {
        velocity: 90,
        max_voices: 64,
        ..NOTE
    };
    song.first_events = vec![note_event(0, SEQUENCE, 20, note)];
    let result = render_preview(case.load(), DRY, 1600)?;
    assert_eq!(result.notes, 1);
    assert!(result.loop_starts.len() >= 5);
    let note = &result.voice_lifetimes[0];
    assert_eq!(note.start_frame, 0);
    let end = note
        .end_frame
        .expect("held note never received its note-off");
    let deadline = (20 * crate::SOURCE_RATE).div_ceil(1000);
    assert!((deadline..=deadline + 32).contains(&end));
    Ok(())
}

#[test]
fn sequence_pause_retires_notes_preserves_cursor_and_resumes_on_the_shared_clock() -> Result<()> {
    let mut case = fixture([WAIT_FOREVER]);
    case.score.end_tick = 100;
    case.score.first_events = [0, 10]
        .map(|tick| note_event(tick, SEQUENCE, 50, POLYPHONIC))
        .into();
    let loaded = case.load();
    let mut kernel = Kernel::new(&loaded, false, shared::Control::default(), false)?;
    let advance = |kernel: &mut Kernel<'_>, quanta| -> Result<()> {
        for _ in 0..quanta {
            kernel.prepare_controls(LiveControls::default())?;
            kernel.next_quantum()?;
            if kernel.frame.is_multiple_of(160) {
                kernel.finish_block(&mut [SILENCE; 160]);
            }
        }
        Ok(())
    };
    kernel.prepare_controls(LiveControls::default())?;
    assert_eq!(kernel.voices.len(), 1);
    let time = kernel.clock.0;
    let next = kernel.events.first().unwrap().tick;
    kernel.pause(true);
    assert!(kernel.voices.is_empty());
    advance(&mut kernel, 50)?;
    assert_eq!(kernel.clock.0, time);
    assert_eq!(kernel.events.first().unwrap().tick, next);
    assert!(!kernel.ended);
    kernel.pause(false);
    advance(&mut kernel, 20)?;
    assert_eq!(
        kernel.voices.len(),
        1,
        "held notes are not restarted; the next authored note is issued"
    );
    assert!(kernel.clock.0 > time);
    Ok(())
}
