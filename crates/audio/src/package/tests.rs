use super::*;
use crate::{
    BLOCK_FRAMES, CONTROL_FRAMES, RELEASE_FRAMES,
    data::{
        Arithmetic,
        Command::*,
        ControlTarget, Controller, Event, EventKind, Interpolation as Mode, Note, Operand,
        ScoreOrigin,
        Variable::{Controller as Register, Global, Local},
        VoiceSource,
    },
    dls,
    fixtures::*,
    mix,
    music_voice::{Controls, Voice, test_frame},
    sequence::{self, BusFrame, LiveControls, shared::Synthesizer, stream::Stream},
};
use resonance_content::{observe, scenarios};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

/// Exercise the editable wire format and the real file reader on every load.
/// The cache survives edits and can be compared with captured-buffer loads.
struct Bank {
    root: tempfile::TempDir,
    document: Value,
    cache: SampleCache,
}

impl Bank {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let case = Scenario::default();
        let sample = &case.resources.samples[&2];
        let pcm: Vec<_> = sample.pcm.iter().chain(&sample.loop_pcm).copied().collect();
        let bytes = resonance_formats::flac::encode(1, u32::from(sample.rate), &pcm, None).unwrap();
        fs::write(root.path().join("sample.flac"), bytes).unwrap();
        Self {
            root,
            document: editable("sample.flac"),
            cache: SampleCache::default(),
        }
    }

    fn prepare(
        &mut self,
        environment: Option<[[f32; 5]; 2]>,
        read: impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
    ) -> Result<Arc<Loaded>> {
        let cue: crate::effect::Definition<()> = serde_json::from_value(self.document.clone())?;
        let crate::effect::Prepared::Synthesized(program) =
            cue.prepare_in(environment, &mut with_tables(read), &mut self.cache)?
        else {
            panic!("expected synthesized effect")
        };
        Ok(program)
    }

    fn load(&mut self) -> Result<Arc<Loaded>> {
        let root = self.root.path().to_owned();
        self.prepare(None, |path, _| Ok(fs::read(root.join(path))?.into()))
    }

    fn command(&mut self, command: Command) -> Result<Arc<Loaded>> {
        self.document["programs"]["1"] = json!([command, End]);
        self.load()
    }

    fn capture(&self) -> Arc<[u8]> {
        fs::read(self.root.path().join("sample.flac"))
            .unwrap()
            .into()
    }

    fn sample(&mut self) -> Result<Arc<Sample>> {
        Ok(self.load()?.resources.samples[&2].clone())
    }
    fn captured_sample(&mut self, bytes: Arc<[u8]>) -> Result<Arc<Sample>> {
        let loaded = self.prepare(None, |_, _| Ok(bytes.clone()))?;
        Ok(loaded.resources.samples[&2].clone())
    }
    fn edit(&mut self, field: &str, value: impl Into<Value>) {
        self.document["samples"]["2"][field] = value.into();
    }
}

scenarios! {
    silent_instrument_preserves_rate_pitch_and_separate_loop_frames(bank = Bank::new()) {
        {
            bank.document["samples"]["2"].as_object_mut().unwrap().remove("path");
            bank.edit("silence", json!({"frames":6,"sample_rate":22050}));
            fs::remove_file(bank.root.path().join("sample.flac"))?;
            let sample = bank.sample()?;
        } => [
            (sample.key, sample.rate) => (60, 22050),
            (sample.loop_start, sample.loop_length) => (2, 2),
            sample.pcm => [0; 4], sample.loop_pcm => [0; 2],
        ];
        { bank.edit("path", "ambiguous.flac"); } => [bank.load().is_err()];
    }

    editable_program_has_one_authoritative_playback_environment(bank = Bank::new()) {
        {
            let environment = [[0.3, 0.4, 1.5, 0.2, 0.]; 2];
            let captured = bank.capture();
            let mut read = |path: &str, _: usize| {
                assert_eq!(path, "sample.flac");
                Ok(captured.clone())
            };
            let standalone = bank.prepare(None, &mut read)?;
        } => [standalone.reverbs => DRY];
        {
            let reverbs = bank.document["reverbs"].take();
            let inherited = bank.prepare(Some(environment), &mut read)?;
        } => [
            inherited.reverbs => environment,
            Arc::ptr_eq(&standalone.resources.samples[&2], &inherited.resources.samples[&2]),
        ];
        {
            // Validate ownership before any payload read.
            let mut unread = |_: &str, _: usize| panic!("unexpected sample read");
            let missing = bank.prepare(None, &mut unread);
            bank.document["reverbs"] = reverbs;
            let conflicting = bank.prepare(Some(environment), &mut unread);
            expect_error(missing, "requires a playback environment");
        } => [format!("{:#}", conflicting.err().unwrap()).contains("remove inline reverbs")];
    }

    fresh_banks_use_current_tuning_and_loop_metadata(bank = Bank::new()) {
        { let first = bank.sample()?; } => [bank.sample()?.pcm => first.pcm];
        {
            let original = bank.document.clone();
            bank.edit("key", 61);
            let retuned = bank.sample()?;
        } => [!Arc::ptr_eq(&first, &retuned), retuned.pcm => first.pcm];
        {
            bank.edit("loop_length", 1);
            let shortened = bank.sample()?;
        } => [
            !Arc::ptr_eq(&retuned, &shortened),
            shortened.pcm => [10, 20, 30, 40, 50], shortened.loop_pcm => [60],
        ];
        {
            bank.document = original;
            let path = bank.root.path().join("sample.flac");
        } => [bank.prepare(None, |_, limit| Ok(vec![0; limit + 1].into())).is_err()];
        { fs::write(&path, b"invalid FLAC")?; } => [bank.load().is_err()];
        { fs::remove_file(path)?; } => [bank.load().is_err()];
    }

    sample_cache_releases_pcm_after_live_owners_drop_and_reprepares(bank = Bank::new()) {
        {
            let pair = [bank.load()?, bank.load()?];
            let live = pair[0].resources.samples[&2].clone();
            let sample = Arc::downgrade(&live);
            drop(pair);
        } => [sample.upgrade().is_some()];
        { drop(live); } => [sample.upgrade().is_none()];
        {
            bank.edit("key", 61);
            let sample = bank.sample()?;
        } => [sample.pcm => [10, 20, 30, 40], sample.key => 61, bank.cache.0.len() => 1];
    }

    sample_cache_tracks_current_flac_bytes(bank = Bank::new()) {
        {
            let bytes = bank.capture();
            let first = bank.captured_sample(bytes.clone())?;
        } => [Arc::ptr_eq(&first, &bank.captured_sample(bytes)?)];
        {
            let edited = resonance_formats::flac::encode(1, 32000, &[10, 20, 30, 40, 50, 1234], None)?;
            let changed = bank.captured_sample(edited.into())?;
        } => [
            !Arc::ptr_eq(&first, &changed),
            first.loop_pcm.last() => Some(&60), changed.loop_pcm.last() => Some(&1234),
        ];
    }

    editable_program_preserves_loop_pcm_and_rejects_invalid_content(bank = Bank::new()) {
        { let sample = bank.sample()?; } => [sample.pcm => [10, 20, 30, 40], sample.loop_pcm => [50, 60]];
        {
            for (pointer, replacement) in [
                ("/samples/2/loop_length", json!(7)),
                ("/samples/2/loop_start", json!(4)),
                ("/samples/2/path", json!("../sample.flac")),
                ("/programs/1/0/sample", json!(3)),
            ] {
                let previous = std::mem::replace(bank.document.pointer_mut(pointer).unwrap(), replacement);
                assert!(bank.load().is_err(), "accepted invalid {pointer}");
                *bank.document.pointer_mut(pointer).unwrap() = previous;
            }
            let mut tables = json!(playback_tables());
            tables["coefficients"] = json!([0]);
        } => [serde_json::from_value::<Tables>(tables).is_err()];
        { bank.edit("sha256", "stale"); } => [bank.load().is_err()];
    }
}

#[test]
fn prepared_constructor_rejects_invalid_score_data() {
    let mut controls = Scenario::default();
    controls.score.controls[0].paired[10] = 16384;
    assert!(controls.prepare().is_err());
    let mut interval = Scenario::default();
    interval.score.end_tick = 0;
    assert!(interval.prepare().is_err());

    let mut case = Scenario::default();
    case.score.first_events.push(Event {
        tick: 0,
        channel: 16,
        kind: EventKind::Volume { value: 127 },
    });
    assert!(case.prepare().is_err());
}

#[test]
fn prepared_constructor_rejects_invalid_reverb() {
    let mut case = Scenario::default();
    case.reverbs[0][0] = f32::NAN;
    assert!(case.prepare().is_err());
}

#[test]
fn package_boundary_rejects_every_unsupported_controller_destination() {
    let mut bank = Bank::new();
    let destination = Register(Controller::Paired(6));
    for command in [
        set(destination, 0),
        copy_register(destination, Local(0)),
        Step::VoiceHandle(destination, false).build(),
        receive(destination),
    ] {
        let error = bank
            .command(command)
            .err()
            .expect("invalid destination accepted");
        observe!(format_args!("{command:?}: {error}"); format!("{error:#}").contains("RPN data-entry"););
    }
}

#[test]
fn pitch_envelope_has_one_validated_sustain() {
    let mut bank = Bank::new();
    let envelope = dls::Timing {
        attack_timecents: 0,
        decay_timecents: 0,
        release_ms: 20,
        attack_velocity_scale: i32::MIN,
        decay_key_scale: i32::MIN,
    };
    for sustain in [0, 193, 194] {
        let result = bank.command(Step::PitchEnvelope(envelope, sustain, 256).build());
        assert_eq!(result.is_ok(), sustain <= 193, "sustain {sustain}");
    }
}

#[test]
fn spatial_instruments_require_their_tables_during_preparation() {
    let spatial = Step::VolumeCurve(true, true).build();
    expect_error(Bank::new().command(spatial), "spatial audio tables");
}

const LINEAR: Command = Step::Interpolation(Mode::Linear, 0).build();

impl Scenario {
    fn voice(&mut self, note: Note, program: impl Into<Vec<Command>>) -> Voice<'_> {
        self.program(note.macro_id, program);
        self.resources.validate().unwrap();
        Voice::new(&self.resources, &self.tables, note).unwrap()
    }

    fn pcm(&mut self, commands: impl Into<Vec<Command>>) -> Vec<[i32; 2]> {
        self.pcm_at(commands, &[], None)
    }

    fn linear_pcm(&mut self, commands: &[Command]) -> Vec<[i32; 2]> {
        self.pcm([&[LINEAR, START_SAMPLE], commands].concat())
    }

    fn modulation(&mut self, commands: &[Command]) -> Vec<[i32; 2]> {
        self.linear_pcm(&[commands, &[wait_ms(100)]].concat())
    }

    /// The end command is implicit. Capture every dry stereo frame before the
    /// voice reports completion, so the length also gives the exact deadline.
    fn pcm_at(
        &mut self,
        commands: impl Into<Vec<Command>>,
        tempos: &[(usize, u32)],
        key_off: Option<usize>,
    ) -> Vec<[i32; 2]> {
        let mut program = commands.into();
        program.push(End);
        let mut voice = self.voice(NOTE, program);
        let mut pcm = Vec::new();
        for frame in 0..64000 {
            for &(_, bpm) in tempos.iter().filter(|(at, _)| *at == frame) {
                voice.set_tempo(bpm);
            }
            if key_off == Some(frame) {
                voice.key_off().unwrap();
            }
            let buses = voice.step().unwrap();
            if voice.is_done() {
                return pcm;
            }
            pcm.push(buses[0]);
        }
        panic!("offline voice exceeded its bounded duration");
    }
}

#[test]
fn noops_preserve_playing_sample_phase_envelope_and_waits() {
    let mut program = timeline(
        14,
        &[
            (0, &[START_SAMPLE]),
            (7, &[Noop, Noop]),
            (14, &[StopSample]),
        ],
    );
    program.insert(0, Noop);
    let render = |keep_noops| {
        let mut case = Scenario::default();
        let commands: Vec<_> = program
            .iter()
            .copied()
            .filter(|cmd| keep_noops || !matches!(cmd, Noop))
            .collect();
        let mut voice = case.voice(FULL_VELOCITY, commands);
        let mut pcm = Vec::new();
        let mut done = Vec::new();
        for _ in 0..5 * BLOCK_FRAMES {
            pcm.push(voice.step().unwrap());
            done.push(voice.is_done());
        }
        assert!(audible(&pcm));
        assert!(done.last().unwrap());
        (pcm, done)
    };
    assert_eq!(render(false), render(true));
}

#[test]
fn timed_pitch_steps_loop_and_key_off_without_losing_the_wait() {
    let mut case = Scenario::default();
    let step = authored(
        json!([{"operation":"pitch_offset","from_original":true,"semitones":0,"wait_ms":10}]),
    )[0];
    let repeat = |count, key_off| Step::Loop(0, count, key_off, false).build();
    for (count, release, steps) in [(2, None, 3), (u16::MAX, Some(480), 2)] {
        let pcm = case.pcm_at([step, repeat(count, true)], &[], release);
        assert_eq!(
            pcm.len(),
            steps * control_deadline(10),
            "loop count {count}"
        );
    }
    let mut voice = case.voice(NOTE, [repeat(u16::MAX, false)]);
    expect_error(voice.step(), "instruction budget");
}

#[test]
fn selectors_route_sends_without_overriding_dry_volume_or_stereo_pan() {
    use ControlTarget::*;
    let mut case = Scenario::default();
    case.linear_gain(128.);
    case.sample().pcm.fill(20000);
    let mut render = |target, volume| {
        let mut voice = case.voice(
            NOTE,
            [select(target), DIRECT, START_SAMPLE, wait_ms(10), End],
        );
        let mut controls = Controls::default();
        controls.paired[7] = volume;
        let first = test_frame(&mut voice, controls).unwrap();
        for _ in 1..BLOCK_FRAMES {
            test_frame(&mut voice, controls).unwrap();
        }
        first
    };
    let normal = render(SurroundPan, 127 << 7);
    let post = render(PostAuxiliaryA, 127 << 7);
    assert!(normal[0][0] > 0);
    assert_eq!(normal[0], post[0]);
    assert_eq!(normal[1], [0; 2]);
    assert!(post[1][0] > 0);
    assert_eq!(post[2], [0; 2]);
    assert_eq!(render(PostAuxiliaryA, 0), SILENCE);
    let pre = render(PreAuxiliaryB, 0);
    assert_eq!(&pre[..2], &[[0; 2]; 2]);
    assert!(pre[2][0] > 0);
}

fn interpolation_case(finished: bool) -> Scenario {
    let mut case = Scenario::default();
    if finished {
        case.sample().loop_length = 0;
        case.sample().loop_pcm.clear();
    }
    case
}

fn tuned(key: u8, cents: i8) -> Command {
    Step::SetNote(key, cents, 0, false).build()
}

#[test]
fn identical_interpolation_preserves_pcm_for_live_and_finished_sources() {
    for finished in [false, true] {
        let mut case = interpolation_case(finished);
        case.coefficients(2, 128);
        for mode in [Mode::Polyphase, Mode::Linear, Mode::Direct] {
            let select = interpolation(mode, 2);
            let mut render = |repeat| {
                case.pcm([
                    select,
                    tuned(60, 50),
                    START_SAMPLE,
                    wait_ms(7),
                    repeat,
                    wait_ms(6),
                    repeat,
                    wait_ms(7),
                ])
            };
            let reference = render(Noop);
            let repeated = render(select);
            assert!(audible(&reference));
            assert_eq!(repeated, reference, "{mode:?}, finished={finished}");
            if finished {
                assert!(!audible(&repeated[control_deadline(7)..]));
            }
        }
    }
}

#[test]
fn interpolation_changes_only_require_an_inactive_source() {
    let initial = interpolation(Mode::Polyphase, 2);
    for finished in [false, true] {
        let mut case = interpolation_case(finished);
        for (mode, coefficients) in [(Mode::Linear, 2), (Mode::Polyphase, 1)] {
            let next = Interpolation { mode, coefficients };
            let mut voice = case.voice(NOTE, [initial, START_SAMPLE, wait_ms(7), next, End]);
            for _ in 0..control_deadline(7) {
                voice.step().unwrap();
            }
            assert_eq!(voice.source_active(), !finished);
            let result = voice.step();
            if finished {
                result.unwrap();
            } else {
                expect_error(result, "changing an active source mode");
            }
        }
    }
}

#[test]
fn custom_volume_curves_and_overlapping_fades_reach_their_targets() {
    let mut case = Scenario::default();
    case.linear_gain(128.);
    case.tables.mix.controller_14_scale = 1. / 16384.;
    case.fill(16000);
    let mut curve = crate::data::VolumeCurve([0; 128]);
    curve.0[63] = 100;
    curve.0[64] = 40;
    curve.0[100] = 180;
    let curved =
        |factor, from_velocity| Step::SetVolume(factor, 0, Some(curve), from_velocity).build();
    let control = |value| VolumeControl { value };
    let mut compare = |actual: &[Command], expected: &[Command]| {
        let mut render = |commands: &[Command]| {
            let start = [DIRECT, START_SAMPLE, level(127), control(8192)];
            case.pcm([&start, commands, &[wait_ms(40)]].concat())
        };
        let pcm = render(actual);
        assert!(audible(&pcm));
        assert_eq!(pcm, render(expected), "{actual:?}");
    };
    compare(&[curved(64, false)], &[level(40)]);
    compare(
        &[curved(127, true), control(4096)],
        &[level(90), control(8192)],
    );

    let fade = |milliseconds, from_silence, level: Option<u8>| FadeVolume {
        factor: if level.is_some() { 0 } else { 64 },
        offset: level.unwrap_or(0),
        curve: level.is_none().then_some(curve),
        milliseconds,
        from_silence,
    };
    for ms in [0, 20] {
        for silent in [false, true] {
            compare(&[fade(ms, silent, None)], &[fade(ms, silent, Some(70))]);
        }
    }
    // A replacement fade starts from the intervening setter's volume.
    let first = fade(20, false, None);
    let overlap = |last| [first, wait_ms(5), level(110), last];
    compare(&overlap(first), &overlap(fade(20, false, Some(0))));
}

#[test]
fn pan_ramp_moves_continuously_and_surround_is_inert_in_stereo() {
    let mut case = Scenario::default();
    case.stereo(0.5);
    case.fill(12000);
    let ramps = authored(json!([
        {"operation":"pan_ramp","axis":"pan","initial":0,"delta":90,"milliseconds":90},
        {"operation":"pan_ramp","axis":"surround","initial":127,"delta":-127,"milliseconds":30}
    ]));
    for lead in [0, 5] {
        let mut render = |count| {
            let start = [DIRECT, START_SAMPLE, wait_ms(lead)];
            case.pcm([&start, &ramps[..count], &[wait_ms(105)]].concat())
        };
        let actual = render(1);
        let start = control_deadline(lead);
        assert_ne!(actual[start + frames(45)], actual[start]);
        assert!(actual.iter().any(|[left, right]| left != right));
        assert_eq!(actual, render(2));
    }
    // A half-unit must reach the gain calculation without MIDI rounding.
    let gains = |pan| {
        let p = mix::Parameters::stereo(100 << 16, 16383, pan, [0; 2]);
        case.tables.mix.gains_for(p)
    };
    let middle = gains((64 << 16) + 32768);
    assert_ne!(middle, gains(64 << 16));
    assert_ne!(middle, gains(65 << 16));
}

#[test]
fn beat_waits_use_source_frames_sample_tempo_and_allow_key_off() {
    let mut case = Scenario::default();
    let beats = |ticks, key_off| Step::BeatWait(ticks, key_off, false).build();
    let mut render = |commands: &[Command], tempos: &[_], key_off| {
        case.pcm_at(
            [&[DIRECT, START_SAMPLE], commands].concat(),
            tempos,
            key_off,
        )
    };
    let bpm = 120 * 1024 + 1023;
    let tick_frames =
        (60_u64 * 1024 * u64::from(crate::SOURCE_RATE)).div_ceil(u64::from(bpm) * 384);
    let repeat = Step::Loop(2, 3, false, false).build();
    let looped = render(&[beats(Some(1), false), repeat], &[(0, bpm)], None);
    assert_eq!(
        looped.len(),
        (4 * tick_frames as usize).next_multiple_of(CONTROL_FRAMES)
    );
    assert!(audible(&looped));
    let changed = render(&[beats(Some(384), false); 2], &[(3200, 60 * 1024)], None);
    assert_eq!(changed.len(), frames(1500).next_multiple_of(CONTROL_FRAMES));
    assert!(audible(&changed));
    let interrupted = render(&[beats(None, true)], &[], Some(64));
    assert_eq!(interrupted.len(), 64);
    assert_eq!(interrupted, render(&[WAIT_KEY_OFF], &[], Some(64)));
}

#[test]
fn pitch_sweeps_combine_independently_and_respect_the_playback_limit() {
    use crate::data::SweepSlot::*;
    let mut case = Scenario::default();
    let sweep = |slot, step_hz, period| Step::PitchSweep(slot, step_hz, period, 0).build();
    let up = sweep(First, 1000, 8);
    let mut render = |commands: &[Command]| case.modulation(commands);
    let plain = render(&[]);
    let first = render(&[up]);
    assert_ne!(first, plain, "sweep must change rendered PCM");
    assert_eq!(first, render(&[sweep(Second, 1000, 8)]));
    assert_eq!(plain, render(&[up, sweep(Second, -1000, 8)]));
    let high = tuned(85, 0);
    assert_eq!(
        render(&[high]),
        render(&[high, up]),
        "sweep above playback limit"
    );
    let retained = case.linear_pcm(&[up, wait_ms(20), wait_ms(80)]);
    assert_eq!(
        retained,
        case.linear_pcm(&[up, wait_ms(20), sweep(Second, 0, 0), wait_ms(80)])
    );
}

#[test]
fn modulators_preserve_vibrato_and_tremolo_input_endpoints() {
    use crate::data::TremoloInput as Input;
    let mut case = Scenario::default();
    case.linear_gain(127.);
    case.tables.modulation.sine = std::array::from_fn(|i| i as i16 * 4);
    let vibrato = |period_ms| Step::Vibrato(period_ms, 256, false, false).build();
    let plain = case.modulation(&[]);
    assert!(audible(&plain));
    assert_ne!(plain, case.modulation(&[vibrato(100)]));
    assert_eq!(plain, case.modulation(&[vibrato(100), vibrato(0)]));
    case.tables.modulation.tremolo = [1. / 8192., 1. / 4096., 1., 1. / 16384., 1.];
    let mut commands = vec![Lfo { period_ms: 20 }, Step::Tremolo(2048, 4096).build()];
    let midpoint = case.modulation(&commands);
    assert_ne!(plain, midpoint);
    commands.push(TremoloInput { input: Input::Lfo });
    let modulated = case.modulation(&commands);
    assert_ne!(modulated, plain);
    assert_ne!(modulated, midpoint);
    for (input, expected) in [(Input::Zero, plain), (Input::Midpoint, midpoint)] {
        commands.push(TremoloInput { input });
        assert_eq!(case.modulation(&commands), expected, "{input:?}");
        commands.pop();
    }
}
const CUE_NOTE: Note = NOTE.polyphony(255);

fn sound_cue() -> Scenario {
    Scenario::default().sound(0, 99, CUE_NOTE)
}

fn random_wait(upper_ms: u16) -> Command {
    Step::RandomWait(upper_ms, false, false).build()
}

fn random_cue(before_ms: u16, wait: Command) -> Scenario {
    let mut case = sound_cue();
    case.program(
        1,
        [
            DIRECT,
            wait_ms(before_ms),
            wait,
            START_SAMPLE,
            wait_ms(5),
            StopSample,
            End,
        ],
    );
    case
}

/// Observe each stream before reading the synthesizer's remaining release tails.
/// A stopped stream and an active silent stream have distinct liveness values.
struct Mix<'a, const N: usize> {
    synth: &'a Synthesizer,
    streams: [Stream; N],
}
impl Synthesizer {
    fn mix<const N: usize>(&self, cues: [impl Into<Arc<Loaded>>; N]) -> Mix<'_, N> {
        Mix {
            synth: self,
            streams: cues.map(|cue| self.play(cue)),
        }
    }
}

impl<const N: usize> Mix<'_, N> {
    fn next(&self) -> ([bool; N], BusFrame) {
        self.synth.advance().unwrap();
        let frames = self.streams.each_ref().map(Stream::shared_frame);
        let mut mixed = self.synth.unread_frame();
        for frame in frames.into_iter().flatten() {
            sequence::add_frame(&mut mixed, frame);
        }
        (frames.map(|frame| frame.is_some()), mixed)
    }

    #[track_caller]
    fn finish(&self, limit: usize) -> Vec<BusFrame> {
        let mut pcm = Vec::new();
        for _ in 0..limit {
            let (live, frame) = self.next();
            pcm.push(frame);
            if live == [false; N] {
                return pcm;
            }
        }
        panic!("mix exceeded {limit} frames");
    }

    #[track_caller]
    fn compare(&self, reference: Self, blocks: usize) {
        for frame in 0..blocks * BLOCK_FRAMES {
            assert_eq!(self.next(), reference.next(), "mixed frame {frame}");
        }
    }
}

fn performance<const N: usize>(cues: [Scenario; N], limit: usize) -> Vec<BusFrame> {
    Synthesizer::default().mix(cues).finish(limit)
}

#[test]
fn randomized_cues_replay_reproducibly_with_bounded_audible_completion() {
    let render = || {
        let players =
            [0, 4].map(|before| {
                let mut cue = sound_cue();
                cue.program(1,authored(json!([
                LINEAR, wait_ms(before),
                {"operation":"random_note","low":53,"high":67,"cents":7,"random_cents":true},
                {"operation":"random_wait","upper_ms":17},
                {"operation":"random_branch","minimum":128,"program":1,"instruction":6},
                wait_ms(1), START_SAMPLE, wait_ms(1),
                {"operation":"random_loop","instruction":7,"count":17},
                End
            ])));
                cue
            });
        let output = performance(players, control_deadline(4 + 17 + 18) + 2 * BLOCK_FRAMES);
        assert!(audible(&output));
        assert_eq!(output.last(), Some(&SILENCE));
        output
    };
    assert_eq!(
        render(),
        render(),
        "a fresh session must replay reproducibly"
    );
}

mod shared_scheduler {
    use super::*;
    use crate::data::MessageTarget;

    /// Simultaneous notes, one per program, in authored order.
    fn chord<const N: usize>(programs: [Vec<Command>; N]) -> Scenario {
        let mut cue = Scenario::default().sound(0, u16::MAX, CUE_NOTE);
        *cue.voices() = programs
            .into_iter()
            .enumerate()
            .map(|(index, mut program)| {
                let macro_id = index as u16 + 1;
                program.insert(0, DIRECT);
                cue.program(macro_id, program);
                CUE_NOTE.program(macro_id)
            })
            .collect();
        cue
    }

    fn cue(program: impl Into<Vec<Command>>) -> Scenario {
        chord([program.into()])
    }

    fn tone(prefix: impl IntoIterator<Item = Command>) -> Vec<Command> {
        prefix
            .into_iter()
            .chain([START_SAMPLE, wait_ms(5), End])
            .collect()
    }

    #[test]
    fn sample_end_wakes_random_waits_before_their_deadline() {
        for active in [false, true] {
            let wait = Step::RandomWait(60_000, false, true).build();
            let start = active.then_some(StartSample { sample: 3 });
            let mut case = cue(tone(start.into_iter().chain([wait; 2])));
            let mut short = case.sample().clone();
            short.loop_length = 0;
            short.loop_pcm.clear();
            short.pcm.fill(-32000);
            case.resources.samples.insert(3, Arc::new(short));
            case.fill(32000);
            let output = performance([case], 2 * 32 + control_deadline(5) + 2 * 160);
            let onset = output.iter().position(|frame| frame[0][0] > 0);
            assert_eq!(
                onset,
                Some(if active { 32 } else { 0 }),
                "sample-end wake, active={active}"
            );
        }
    }

    #[test]
    fn looping_music_and_random_effects_replay_then_release_independently() {
        let random = tone([random_wait(17)]);
        let mut music = cue(random.clone());
        music.score.origin = ScoreOrigin::Sequence;
        music.score.initial_bpm_1024 = 160_000;
        music.score.end_tick = 30;
        music.score.first_events = vec![note_event(0, channel(0, 1), 20, CUE_NOTE)];
        music.score.loop_events = music.score.first_events.clone();
        let music = music.load();
        let effect = chord([random.clone(), random]).load();
        let render = || {
            let synth = Synthesizer::default();
            let song = Stream::in_synthesizer(music.clone(), true, &synth).unwrap();
            let effect = synth.play(effect.clone());
            let mut output = Vec::new();
            let cycle = control_deadline(30);
            for _ in 0..cycle * 3 {
                synth.advance().unwrap();
                output.push(song.shared_frame().unwrap_or(SILENCE));
                let _ = effect.shared_frame();
                let _ = synth.unread_frame();
            }
            assert!(output.chunks(cycle).all(audible));
            assert_eq!(effect.shared_frame(), None);
            drop(song);
            for _ in 0..2 * 160 {
                synth.advance().unwrap();
                let _ = synth.unread_frame();
            }
            assert_eq!(synth.unread_frame(), SILENCE);
            output
        };
        assert_eq!(render(), render());
    }

    #[test]
    fn cross_stream_groups_release_kill_and_clear_membership() {
        for kill in [false, true] {
            for clear in [false, true] {
                let group = ExclusiveGroup { group: 5, kill };
                let mut target = vec![group];
                if clear {
                    target.push(ExclusiveGroup { group: 0, kill });
                }
                target.extend([START_SAMPLE, WAIT_KEY_OFF, End]);
                let caller = cue([wait_ms(5), group, End]);
                let synth = Synthesizer::default();
                let mix = synth.mix([cue(target), caller]);
                let trigger = control_deadline(5);
                let (live, pcm): (Vec<_>, Vec<_>) =
                    (0..trigger + 4 * 160).map(|_| mix.next()).unzip();
                assert!(audible(&pcm[..trigger]));
                assert_eq!(audible(&pcm[trigger + 2 * 160..]), clear, "kill={kill}");
                assert_eq!(live.last(), Some(&[clear, false]), "kill={kill}");
            }
        }
    }

    #[test]
    fn macro_controller_writes_share_sequence_channels_but_not_sound_layers() {
        let writes = [(7, 7001), (10, 6555), (11, 12001)];
        for source in [channel(7, 1), VoiceSource::SoundEffect { id: 7 }] {
            let mut commands = writes
                .map(|(index, value)| set(Register(Controller::Paired(index)), value))
                .to_vec();
            commands.extend([set(Register(Controller::PitchBend), 8401), End]);
            let mut actual = chord([commands, tone([])]);
            actual.score.origin = source.origin();
            let EventKind::Notes { source: entry, .. } = &mut actual.score.first_events[0].kind
            else {
                unreachable!()
            };
            *entry = source;
            let mut expected = chord([vec![End], tone([])]);
            if source.origin() == ScoreOrigin::Sequence {
                for (index, value) in writes {
                    expected.score.controls[0].paired[index as usize] = value as u16;
                }
                expected.score.controls[0].pitch_bend = 8401;
            }
            for case in [&mut actual, &mut expected] {
                case.linear_gain(128.);
                case.stereo(0.5);
            }
            compare([actual], [expected], 3);
        }
    }

    fn compare<const N: usize>(
        actual: [impl Into<Arc<Loaded>>; N],
        expected: [Scenario; N],
        blocks: usize,
    ) {
        Synthesizer::default()
            .mix(actual)
            .compare(Synthesizer::default().mix(expected), blocks);
    }

    #[test]
    fn child_handle_messages_cross_cues_and_wake_after_parent_end() {
        for target in [MessageTarget::Handle(Global(0)), MessageTarget::Macro(2)] {
            let mut producer = cue([
                spawn(2, 9, 255),
                Step::VoiceHandle(Global(0), true).build(),
                End,
            ]);
            producer.program(2, [DIRECT, message_trap(3), START_SAMPLE, WAIT_FOREVER]);
            producer.program(
                3,
                [
                    receive(Local(0)),
                    set(Local(1), 42),
                    branch_equal(Local(0), Local(1), 4),
                    WAIT_FOREVER, // A wrong payload must fail the completion bound.
                    Release,
                    End,
                ],
            );
            let controller = cue([
                wait_ms(3),
                set(Local(0), 42),
                Step::SendMessage(target, Local(0)).build(),
                End,
            ]);
            let delivery = control_deadline(3);
            let output = performance([producer, controller], delivery + 3 * 160);
            assert!(
                audible(&output[..output.len().min(delivery)]),
                "no audio before delivery to {target:?}"
            );
        }
    }

    #[test]
    fn macro_variables_follow_shared_order_and_children_start_with_fresh_locals() {
        let mut producer = cue([set(Local(0), 99), set(Global(0), 7), spawn(2, 9, 255), End]);
        producer.program(
            2,
            [
                branch_equal(Local(0), Local(1), 2),
                End,
                Step::Calculate(
                    Global(0),
                    Arithmetic::Multiply,
                    Global(0),
                    Operand::Constant(-2),
                )
                .build(),
                End,
            ],
        );
        let consumer = |delay| {
            cue(tone([
                wait_ms(delay),
                set(Local(0), -14),
                branch_equal(Global(0), Local(0), 5),
                End,
            ]))
            .load()
        };
        let synth = Synthesizer::default();
        let reference = Synthesizer::default();
        let expected = [cue([End]), cue(tone([wait_ms(2)]))];
        synth
            .mix([producer.load(), consumer(2)])
            .compare(reference.mix(expected), 2);

        // Both prior streams have dropped. Only the synthesizer retains the child's -14.
        let later = consumer(0);
        assert!(Stream::new(later.clone(), false).is_ok());
        synth
            .mix([later])
            .compare(reference.mix([cue(tone([]))]), 2);
    }

    #[test]
    fn child_macros_inherit_gain_and_pan_and_outlive_the_parent() {
        let envelope = authored(json!([{"operation":"envelope","envelope":{
            "kind":"dls","parameters":{
                "attack_timecents":i32::MIN,"decay_timecents":i32::MIN,"release_ms":0,
                "attack_velocity_scale":0,"decay_key_scale":0,"sustain":193
            }
        }}]))[0];
        let render = |level: u8, initial: u8, delta: i8| {
            let mut case = cue(authored(json!([
                {"operation":"set_volume","factor":0,"curve":vec![level;128]},
                {"operation":"pan_ramp","axis":"pan","initial":initial,"delta":delta,"milliseconds":0},
                spawn(2,9,255), End
            ])));
            case.program(2, tone([DIRECT, envelope]));
            case.fill(32000);
            case.linear_gain(128.);
            case.tables.mix.volume_16_scale = 1. / (255 << 16) as f32;
            case.tables.dls.attenuation =
                std::array::from_fn(|index| ((193 - index) * 32767 / 193) as u16);
            case.stereo(0.5);
            let output = performance([case], 32 + control_deadline(5) + 3 * 160);
            output.into_iter().map(|frame| frame[0]).collect::<Vec<_>>()
        };
        let full = render(127, 0, 0);
        let half = render(64, 0, 0);
        let right = render(127, 127, 0);
        let loud = render(200, 0, 0);
        assert_eq!(render(127, 0, -127), full);
        assert_eq!(render(127, 127, 127), right);
        assert_eq!(full.len(), half.len());
        assert!(!audible(&full[..32]));
        let onset = full.iter().position(|frame| frame[0] != 0).unwrap();
        assert!(onset >= 32);
        assert_eq!(full[onset][1], 0);
        assert!(loud[onset][0] > full[onset][0], "gain above 127 was lost");
        assert!(half[onset][0] > 0 && half[onset][0] < full[onset][0]);
        assert_eq!(right[onset][0], 0);
        assert!(right[onset][1] > 0);
    }

    #[test]
    fn refused_child_spawns_leave_the_parent_playing() {
        let prefix = authored(json!([
            {"operation":"spawn_macro","program":999,"instruction":65535,"priority":255,"max_voices":255},
            spawn(2,255,1)
        ]));
        let mut case = cue(tone(prefix));
        case.program(2, tone([random_wait(17)]));
        let loaded = case.load();
        assert!(Stream::new(loaded.clone(), false).is_ok());
        compare([loaded], [cue(tone([]))], 3);
    }
}

#[test]
fn finite_score_keeps_pending_notes_and_ends_when_the_last_macro_finishes() {
    let mut case = random_cue(0, wait_ms(10));
    case.score.initial_bpm_1024 = 160_000; // One tick per millisecond.
    case.score.origin = ScoreOrigin::Sequence;
    case.score.first_events = [0, 50]
        .map(|tick| note_event(tick, SEQUENCE, 99, CUE_NOTE))
        .into();
    let second = frames(50).next_multiple_of(32);
    let onset = control_deadline(10);
    let stop = onset + control_deadline(5);
    let released = stop + RELEASE_FRAMES as usize;
    let mut stream = case.stream(false);
    let pcm = stream.finish((second + released).next_multiple_of(BLOCK_FRAMES));
    assert!(!audible(&pcm[..onset]));
    assert!(audible(&pcm[onset..stop]));
    assert!(!audible(&pcm[released..second + onset]));
    assert!(audible(&pcm[second + onset..second + stop]));
    assert!(!audible(&pcm[second + released..]));
    assert!(stream.block(LiveControls::default()).unwrap().is_none());
}

#[test]
fn shared_random_cue_admission_release_and_isolated_rendering_are_explicit() {
    let random = Step::RandomWait(65535, true, false).build();
    let synth = Synthesizer::default();
    // Admission in the middle of a prepared block cannot claim an early start.
    synth.advance_by(33);
    let player = synth.play(random_cue(10, random));
    for _ in 33..160 {
        synth.advance().unwrap();
        assert!(!player.started());
        assert_eq!(player.shared_frame(), Some(SILENCE));
    }
    synth.advance().unwrap();
    assert!(player.started());
    synth.advance_by(159);
    player.controls(release());
    let completion = (160 + control_deadline(15) + RELEASE_FRAMES as usize).next_multiple_of(160);
    synth.advance_by(completion + 1 - 320);
    assert_eq!(
        player.shared_frame(),
        None,
        "key-off must bypass the long random wait"
    );
    let loaded = random_cue(0, random).load();
    assert!(Stream::new(loaded.clone(), false).is_ok());
    assert!(Stream::in_synthesizer(loaded, true, &synth).is_err());
    let zero = synth.mix([random_cue(0, random_wait(0))]);
    for _ in 0..160 {
        synth.advance().unwrap();
        if zero.streams[0].started() {
            break;
        }
    }
    assert!(zero.streams[0].started());
    assert!(audible(&zero.finish(control_deadline(5) + 2 * 160)));
}
const HELD_NOTE: Note = FULL_VELOCITY.priority(64).polyphony(255);

fn sustained(note: Note, length: u16, ticks: impl IntoIterator<Item = u32>) -> Scenario {
    let mut case = Scenario::default();
    case.program(1, [DIRECT, START_SAMPLE, WAIT_KEY_OFF, End]);
    case.score.first_events = ticks
        .into_iter()
        .map(|tick| note_event(tick, SEQUENCE, length, note))
        .collect();
    case
}

#[test]
fn field_loops_keep_note_onsets_and_held_note_releases_on_time() {
    // The independently written-out passage never crosses a loop boundary.
    let mut written = sustained(HELD_NOTE, 26, [1, 9, 17, 25, 33, 41, 49]);
    written.score.initial_bpm_1024 = 160_000;
    let expected = sequence::render_preview(written.load(), DRY, 1600).unwrap();
    assert!(audible(&expected.pcm));
    let notes = expected.voice_lifetimes;
    assert!(notes.is_sorted_by(|a, b| a.start_frame < b.start_frame));
    assert!(notes.iter().any(|note| note.end_frame.is_some()));

    let mut repeated = sustained(HELD_NOTE, 26, [1]);
    repeated.score.initial_bpm_1024 = 160_000;
    repeated.score.end_tick = 8;
    repeated.score.loop_events = repeated.score.first_events.clone();
    let mut studio = crate::reverb::Studio::new(DRY).unwrap();
    let mut stream = repeated.stream(true);
    let mut actual = Vec::new();
    for _ in 0..10 {
        for buses in stream.next_block(LiveControls::default()) {
            actual.extend(sequence::pcm16(studio.process(buses)));
        }
    }
    assert_eq!(actual, expected.pcm);
}

#[test]
fn existing_voices_follow_each_control_quantum_without_backdating_pcm() {
    let mut case = sustained(FULL_VELOCITY, 90, [0]);
    case.linear_gain(128.);
    case.sample().pcm.fill(12000);
    case.sample().loop_pcm.fill(16000);
    let mut stream = case.stream(false);
    let controls = std::array::from_fn(|quantum| LiveControls {
        volume: quantum as f32 / 4.,
        ..Default::default()
    });
    for _ in 0..10 {
        let output = stream.block_envelope(controls).unwrap().unwrap();
        let levels: Vec<i64> = output
            .chunks_exact(32)
            .map(|quantum| {
                quantum
                    .iter()
                    .flat_map(|frame| frame[0])
                    .map(|v| i64::from(v).abs())
                    .sum()
            })
            .collect();
        assert_eq!(levels.len(), 5);
        assert_eq!(levels[0], 0, "later gain rewrote the silent first quantum");
        assert!(
            levels.is_sorted_by(|a, b| a < b),
            "gain not increasing: {levels:?}"
        );
    }
}

#[test]
fn mono_centers_live_voices_and_preserves_pan_changes_for_stereo() -> Result<()> {
    let score = |centered: bool, sound: bool, selected: bool| {
        let pan = |authored| if centered { 64 } else { authored };
        let note = Note {
            pan: pan(48),
            ..HELD_NOTE
        };
        let mut case = sustained(note, 90, [0]);
        case.stereo(std::f32::consts::FRAC_1_SQRT_2);
        case.score.initial_bpm_1024 = 160_000;
        case.score.controls[0].paired[10] = u16::from(pan(17)) << 7;
        if sound {
            case = case.sound(1, 90, note);
            case.program(2, case.resources.programs[&1].clone());
            let change = set(Register(Controller::Paired(10)), i16::from(pan(113)) << 7);
            case.program(
                1,
                timeline(
                    20,
                    &[(0, &[START_SAMPLE]), (20, &[change, spawn(2, 64, 255)])],
                ),
            );
        } else {
            case.score.first_events.push(Event {
                tick: 20,
                channel: 0,
                kind: EventKind::Pan { value: pan(113) },
            });
        }
        if selected {
            for program in case.resources.programs.values_mut() {
                program.insert(0, select(ControlTarget::Pan));
            }
        }
        case.load()
    };
    for (sound, selected) in [(false, false), (true, false), (false, true), (true, true)] {
        let panned = score(false, sound, selected);
        let mut stereo = Stream::new(panned.clone(), false)?;
        let mut changing = Stream::new(panned.clone(), false)?;
        let mut overridden = Stream::new(panned, false)?;
        // Authored center supplies the expectation without using mono.
        let mut center = Stream::new(score(true, sound, selected), false)?;
        for block in 0..16 {
            let plain = LiveControls::default();
            let stereo = stereo.next_block(plain);
            let center = center.next_block(plain);
            let mono = (3..10).contains(&block);
            let actual = changing.next_block(LiveControls { mono, ..plain });
            let external = overridden.next_block(LiveControls {
                pan: mono.then_some(32),
                ..plain
            });
            if !(3..12).contains(&block) {
                assert_eq!(external, stereo, "cleared override, block {block}");
            } else if (5..10).contains(&block) {
                assert_ne!(external, stereo, "override must remain audible");
                if !selected {
                    assert!(
                        external.iter().any(|buses| buses[0][1] > 0),
                        "authored pan lost"
                    );
                }
            }
            if block < 3 || (5..10).contains(&block) || block >= 12 {
                assert_ne!(stereo, center, "fixture must exercise audible panning");
                assert_eq!(
                    actual,
                    if mono { center } else { stereo },
                    "block {block}, sound={sound}, selected={selected}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn exclusive_group_ends_the_previous_voice_and_cue_release_finishes() -> Result<()> {
    let score = |ticks: Vec<u32>| {
        let mut case = sustained(HELD_NOTE, 90, ticks);
        let exclusive = Step::ExclusiveGroup(5, true).build();
        let held = [exclusive, START_SAMPLE, WAIT_KEY_OFF, StopSample];
        case.program(1, timeline(0, &[(0, &held)]));
        case.load()
    };
    let notes = sequence::render_preview(score(vec![0, 20]), DRY, 2000)?.voice_lifetimes;
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].end_frame, Some(notes[1].start_frame));
    assert_eq!(notes[1].end_frame, None);
    let mut stream = Stream::new(score(vec![0]), false)?;
    assert_eq!(stream.next_block(LiveControls::default()).len(), 160);
    assert!(stream.block(release())?.is_some());
    stream.finish(849 * BLOCK_FRAMES);
    Ok(())
}

#[test]
fn spatial_voices_drain_the_last_sample_and_envelope_release_in_both_channels() {
    for envelope_end in [false, true] {
        for left_delay in [0, 16, 32] {
            let mut case = sound_cue();
            let mut input = vec![if envelope_end { 32000 } else { 0 }; 64];
            input[63] = 32000;
            case.signal(input, envelope_end);
            case.sample().rate = crate::SOURCE_RATE as u16;
            case.tables.mix.spatial = Some(mix::Spatial {
                pan_scale: 1.,
                left_delay: [left_delay; 128],
            });
            let spatial = Step::VolumeCurve(false, true).build();
            let start = [spatial, envelope(0, 32767, 1), START_SAMPLE];
            let last_input = if envelope_end {
                case.program(1, timeline(2, &[(0, &start), (2, &[Release])]));
                control_deadline(2) + frames(1) - 1
            } else {
                case.program(1, timeline(0, &[(0, &start)]));
                63
            };
            let bound = (last_input + 33 + RELEASE_FRAMES as usize).next_multiple_of(160);
            let pcm = case.stream(false).finish(bound);
            for (channel, delay) in [left_delay, 32 - left_delay].into_iter().enumerate() {
                let last = pcm.iter().rposition(|frame| frame[0][channel] != 0);
                assert_eq!(
                    last,
                    Some(last_input + usize::from(delay)),
                    "envelope_end={envelope_end}, channel={channel}"
                );
                assert!(pcm[last.unwrap()][0][channel] > 0);
            }
        }
    }
}

mod live_adsr {
    use super::*;
    const FULL: Command = envelope(0, 32767, 4);

    const START: &[Command] = &[FULL, START_SAMPLE];

    fn render(end: u16, events: &[(u16, &[Command])]) -> Vec<i32> {
        let mut case = sound_cue();
        case.fill(32000);
        case.score.end_tick = u32::MAX;
        case.program(1, timeline(end, events));
        let duration = (control_deadline(end + 4) + BLOCK_FRAMES).next_multiple_of(BLOCK_FRAMES);
        let buses = case.stream(false).finish(duration);
        assert!(buses.iter().all(|frame| frame[0][0] == frame[0][1]));
        let pcm: Vec<_> = buses.into_iter().map(|frame| frame[0][0]).collect();
        assert_eq!(pcm.last(), Some(&0));
        pcm
    }

    #[test]
    fn envelope_changes_affect_only_subsequent_samples() {
        let full = render(15, &[(0, START)]);
        let changed = render(15, &[(0, START), (7, &[envelope(0, 8192, 4)])]);
        let change = control_deadline(7);
        assert_eq!(full[..change], changed[..change]);
        assert!(changed[change] > 0 && changed[change] < full[change]);
    }

    #[test]
    fn delayed_attack_begins_at_the_note_onset() {
        let pcm = render(13, &[(3, &[envelope(2, 32767, 4), START_SAMPLE])]);
        let onset = control_deadline(3);
        let attack = frames(2);
        assert!(!audible(&pcm[..=onset]));
        assert!(pcm[onset + 1] > 0);
        assert!(pcm[onset..=onset + attack].is_sorted());
        assert!(pcm[onset + attack] > 30_000);
    }

    #[test]
    fn retrigger_preserves_played_audio_and_starts_a_fresh_envelope() {
        let base = render(15, &[(0, START), (5, &[Release])]);
        let retrigger = render(15, &[(0, START), (5, &[Release]), (7, &[START_SAMPLE])]);
        let onset = control_deadline(7);
        assert_eq!(base[..onset], retrigger[..onset]);
        assert!(retrigger[onset] > base[onset]);
        assert!(retrigger[onset] > 30_000);
    }

    #[test]
    fn release_before_start_does_not_release_the_future_sample() {
        let baseline = render(8, &[(0, START)]);
        assert_eq!(render(8, &[(0, &[FULL, Release, START_SAMPLE])]), baseline);
    }

    #[test]
    fn repeated_release_keeps_its_endpoint_and_replacement_can_release_again() {
        let baseline = render(13, &[(0, START), (3, &[Release]), (5, &[])]);
        let repeated = render(13, &[(0, START), (3, &[Release, Release]), (5, &[Release])]);
        assert_eq!(repeated, baseline);
        let replaced = render(13, &[(0, START), (3, &[Release]), (5, &[FULL, Release])]);
        let replacement = control_deadline(5);
        assert_eq!(replaced[..replacement], baseline[..replacement]);
        assert!(replaced[replacement] > baseline[replacement]);
        let endpoint = replacement + frames(4) + RELEASE_FRAMES as usize;
        assert!(!audible(&replaced[endpoint..]));
    }
}

#[test]
fn finite_preview_keeps_reverb_after_the_source_finishes() -> Result<()> {
    let mut case = Scenario::default().sound(1, 99, FULL_VELOCITY);
    case.program(
        1,
        [
            DIRECT,
            VolumeControl { value: 16383 },
            Auxiliary { bus: 0, value: 127 },
            START_SAMPLE,
            End,
        ],
    );
    case.signal(vec![16000; 32], false);
    case.sample().rate = crate::SOURCE_RATE as u16;
    case.linear_gain(127.);
    case.reverbs = [[0.5, 0.5, 1., 0.5, 0.02]; 2];
    let loaded = case.load();
    let source_frames = Stream::new(loaded.clone(), false)?.finish(1599).len();
    let preview = sequence::render_preview(loaded.clone(), loaded.reverbs, 4096)?;
    assert_eq!(preview.pcm.len(), 4096 * 2);
    assert!(
        audible(&preview.pcm[(source_frames + 320) * 2..]),
        "preview discarded effect tail"
    );
    assert_eq!(preview.notes, 1);
    assert_eq!(preview.maximum_voices, 1);
    assert_eq!(preview.voice_lifetimes.len(), 1);
    assert!(preview.voice_lifetimes[0].end_frame.is_some());
    Ok(())
}
