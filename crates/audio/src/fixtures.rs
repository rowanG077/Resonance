//! Test inputs shared by the package reader, sequencer and playback tests.
use crate::{
    BLOCK_FRAMES, CONTROLS_PER_BLOCK,
    data::{
        Command, Comparison, ControlTarget, Event, EventKind, Interpolation, MessageTarget, Note,
        Operand, Resources, Score, ScoreOrigin, Variable, VoiceSource,
    },
    dls, mix, modulation,
    music_voice::{Controls, Tables},
    package::Loaded,
    resample,
    sample::Sample,
    sequence::{BusFrame, LiveControls, shared::Synthesizer, stream::Stream},
};
use std::{collections::BTreeMap, sync::Arc};

pub const NOTE: Note = Note {
    macro_id: 1,
    key: 60,
    velocity: 100,
    pan: 64,
    priority: 1,
    max_voices: 1,
};
pub const FULL_VELOCITY: Note = Note {
    velocity: 127,
    ..NOTE
};
pub const SEQUENCE: VoiceSource = channel(0, 0);
pub const fn channel(group: u16, program: u8) -> VoiceSource {
    VoiceSource::Sequence {
        group,
        program,
        drums: false,
    }
}

impl Note {
    pub const fn velocity(mut self, velocity: u8) -> Self {
        self.velocity = velocity;
        self
    }
    pub const fn program(mut self, id: u16) -> Self {
        self.macro_id = id;
        self
    }
    pub const fn polyphony(mut self, limit: u8) -> Self {
        self.max_voices = limit;
        self
    }
    pub const fn priority(mut self, priority: u8) -> Self {
        self.priority = priority;
        self
    }
}

pub fn note_event(tick: u32, source: VoiceSource, length: u16, note: Note) -> Event {
    Event {
        tick,
        channel: 0,
        kind: EventKind::Notes {
            source,
            voices: vec![note],
            length,
        },
    }
}

/// Owned, typed instructions for test scores. Importer tests use their own
/// explicit named-field commands and the editable wire format as oracles.
pub(crate) type Step = crate::data::Op<crate::data::VolumeCurve>;
pub fn jump(program: u16, instruction: usize) -> Command {
    Step::Jump(program, instruction).build()
}
pub fn level(offset: u8) -> Command {
    Step::SetVolume(0, offset, None, false).build()
}
pub fn interpolation(mode: Interpolation, coefficients: u8) -> Command {
    Step::Interpolation(mode, coefficients).build()
}
pub fn copy_register(destination: Variable, source: Variable) -> Command {
    Step::Calculate(
        destination,
        crate::data::Arithmetic::Add,
        source,
        Operand::Constant(0),
    )
    .build()
}

pub const DIRECT: Command = Step::Interpolation(Interpolation::Direct, 0).build();
pub const START_SAMPLE: Command = Step::StartSample(2).build();
pub const WAIT_KEY_OFF: Command = Step::Wait(None, false, true, false).build();
pub const WAIT_FOREVER: Command = Step::Wait(None, false, false, false).build();
pub fn wait_ms(milliseconds: u16) -> Command {
    Step::Wait(Some(milliseconds), false, false, false).build()
}

/// The editable command format is also the oracle for imported programs.
#[track_caller]
pub fn authored(document: serde_json::Value) -> Vec<Command> {
    serde_json::from_value(document).unwrap()
}

/// Write a direct-play voice in absolute milliseconds. Every row is a control
/// boundary, including an empty row used to preserve a wait in a reference run.
pub fn timeline(end: u16, events: &[(u16, &[Command])]) -> Vec<Command> {
    let mut program = vec![DIRECT];
    let mut now = 0;
    for (at, commands) in events.iter().copied().chain([(end, &[Command::End][..])]) {
        assert!(
            at >= now,
            "event time moved backwards from {now} ms to {at} ms"
        );
        if at > now {
            program.push(wait_ms(at - now));
        }
        program.extend_from_slice(commands);
        now = at;
    }
    program
}

pub const DRY: [[f32; 5]; 2] = [[0., 0., 1., 0., 0.]; 2];
pub const SILENCE: BusFrame = [[0; 2]; 3];

/// All inputs to one validated score. The short loop has distinct samples on
/// both sides of the join so phase errors are audible in exact PCM comparisons.
pub struct Scenario {
    pub resources: Resources,
    pub score: Score,
    pub tables: Tables,
    pub reverbs: [[f32; 5]; 2],
}
impl Default for Scenario {
    fn default() -> Self {
        Self {
            resources: Resources {
                programs: BTreeMap::from([(1, vec![START_SAMPLE, Command::End])]),
                samples: BTreeMap::from([(
                    2,
                    Arc::new(Sample {
                        key: 60,
                        rate: 32000,
                        pcm: vec![10, 20, 30, 40],
                        loop_pcm: vec![50, 60],
                        loop_start: 2,
                        loop_length: 2,
                    }),
                )]),
            },
            score: playback_score(),
            tables: playback_tables(),
            reverbs: DRY,
        }
    }
}

impl Scenario {
    pub fn coefficients(&mut self, bank: usize, step: i16) {
        self.tables.coefficients.0[bank] = std::array::from_fn(|i| {
            let shift = i as i16 * step;
            [0, 0, 32767 - shift, shift]
        });
    }

    pub fn opening(&mut self) -> &mut Vec<Command> {
        self.resources.programs.get_mut(&1).unwrap()
    }
    pub fn program(&mut self, id: u16, commands: impl Into<Vec<Command>>) {
        self.resources.programs.insert(id, commands.into());
    }

    pub fn layers<const N: usize>(&mut self, note: Note, programs: [u16; N]) {
        *self.voices() = programs
            .map(|id| note.program(id).polyphony(N as u8))
            .into();
    }

    pub fn sample(&mut self) -> &mut Sample {
        Arc::make_mut(self.resources.samples.get_mut(&2).unwrap())
    }

    pub fn fill(&mut self, value: i16) {
        let sample = self.sample();
        sample.pcm.fill(value);
        sample.loop_pcm.fill(value);
    }

    pub fn signal(&mut self, pcm: Vec<i16>, looping: bool) {
        let sample = self.sample();
        sample.loop_pcm = if looping { pcm.clone() } else { vec![] };
        sample.loop_start = 0;
        sample.loop_length = sample.loop_pcm.len() as u32;
        sample.pcm = pcm;
    }

    pub fn sound(mut self, id: u16, length: u16, note: Note) -> Self {
        self.score.origin = ScoreOrigin::SoundEffect;
        self.score.first_events =
            vec![note_event(0, VoiceSource::SoundEffect { id }, length, note)];
        self
    }

    pub fn voices(&mut self) -> &mut Vec<Note> {
        let EventKind::Notes { voices, .. } = &mut self.score.first_events[0].kind else {
            panic!("expected opening notes")
        };
        voices
    }

    /// Replace the flat test fader with a linear MIDI gain curve.
    pub fn linear_gain(&mut self, full_scale: f32) {
        self.tables.mix.volume = std::array::from_fn(|i| (i as f32 / full_scale).min(1.));
        self.tables.mix.volume_16_scale = 1. / (127 << 16) as f32;
        self.tables.mix.controller_14_scale = 1. / 16383.;
    }

    pub fn stereo(&mut self, center: f32) {
        self.tables.mix.pan = [0., center, 1., 1.];
        self.tables.mix.pan_16_scale = 1. / (63 << 16) as f32;
    }

    pub fn prepare(self) -> anyhow::Result<Loaded> {
        Loaded::new(self.resources, self.score, self.tables, self.reverbs)
    }

    #[track_caller]
    pub fn load(self) -> Arc<Loaded> {
        Arc::new(self.prepare().unwrap())
    }

    #[track_caller]
    pub fn stream(self, looping: bool) -> Stream {
        Stream::new(self.load(), looping).unwrap()
    }

    #[track_caller]
    pub fn start(self) -> (Synthesizer, Stream) {
        let synth = Synthesizer::default();
        let stream = synth.play(self);
        (synth, stream)
    }
}

/// One authored cue, with the same program and instrument as the default scenario.
pub fn editable(path: &str) -> serde_json::Value {
    serde_json::json!({
        "kind": "synthesized",
        "programs": {"1":[START_SAMPLE, Command::End]},
        "samples": {"2":{"path":path,"loop_start":2,"loop_length":2}},
        "voices":[{"group":3,"notes":[{"program":1}]}],
        "duration_ticks":100, "reverbs": crate::reverb::Presets::from(DRY)
    })
}

pub fn with_tables(
    mut read: impl FnMut(&str, usize) -> anyhow::Result<Arc<[u8]>>,
) -> impl FnMut(&str, usize) -> anyhow::Result<Arc<[u8]>> {
    move |path, limit| match path {
        crate::effect::recipe::TABLES => Ok(serde_json::to_vec(&playback_tables())?.into()),
        _ => read(path, limit),
    }
}

pub fn select(target: ControlTarget) -> Command {
    Step::SelectControl(target, Operand::Constant(0), 0).build()
}
pub fn set(destination: Variable, value: i16) -> Command {
    Command::SetVariable { destination, value }
}
pub fn branch_equal(left: Variable, right: Variable, instruction: usize) -> Command {
    Step::Branch(Comparison::Equal, left, right, false, instruction).build()
}
pub fn spawn(program: u16, priority: u8, max_voices: u8) -> Command {
    Step::SpawnMacro(program, 0, 0, priority, max_voices).build()
}
pub fn message_trap(program: u16) -> Command {
    Step::MessageTrap(program, 0).build()
}
pub fn send(program: u16) -> Command {
    Step::SendMessage(MessageTarget::Macro(program), Variable::Local(0)).build()
}
pub fn receive(destination: Variable) -> Command {
    Command::ReceiveMessage { destination }
}

pub fn audible<T: Default + PartialEq>(pcm: &[T]) -> bool {
    pcm.iter().any(|frame| *frame != T::default())
}

pub const fn envelope(attack_ms: u16, sustain: u16, release_ms: u16) -> Command {
    use crate::{data::Envelope::Ordinary, envelope::Parameters};
    Step::Envelope(Ordinary(Parameters {
        attack_ms,
        decay_ms: 0,
        sustain,
        release_ms,
    }))
    .build()
}

pub fn priority(value: u16) -> LiveControls {
    LiveControls {
        priority: Some(value),
        ..Default::default()
    }
}

pub fn release() -> LiveControls {
    LiveControls {
        release: true,
        ..Default::default()
    }
}

pub fn frames(milliseconds: u64) -> usize {
    crate::volume::frames_from_millis(milliseconds).unwrap() as usize
}

/// Macro waits count in control quanta. Envelope ramps use the source clock.
pub fn control_deadline(milliseconds: u16) -> usize {
    usize::from(milliseconds) * crate::CONTROL_FRAMES
}

#[track_caller]
pub fn expect_error<T>(result: anyhow::Result<T>, expected: &str) {
    let error = result.err().expect("expected an error");
    assert!(
        format!("{error:#}").contains(expected),
        "expected {expected:?}, got {error:#}"
    );
}

impl From<Scenario> for Arc<Loaded> {
    fn from(case: Scenario) -> Self {
        case.load()
    }
}

impl Synthesizer {
    #[track_caller]
    pub fn play(&self, cue: impl Into<Arc<Loaded>>) -> Stream {
        Stream::in_synthesizer(cue.into(), false, self).unwrap()
    }

    #[track_caller]
    pub fn next(&self, stream: &Stream) -> Option<BusFrame> {
        self.advance().unwrap();
        stream.shared_frame()
    }

    #[track_caller]
    pub fn advance_by(&self, count: usize) {
        for _ in 0..count {
            self.advance().unwrap();
        }
    }

    #[track_caller]
    pub fn block(&self, stream: &Stream) -> [BusFrame; BLOCK_FRAMES] {
        let mut block = [SILENCE; BLOCK_FRAMES];
        for frame in &mut block {
            *frame = self.next(stream).unwrap_or(SILENCE);
        }
        block
    }
}

impl Stream {
    #[track_caller]
    pub fn controls(&self, controls: LiveControls) {
        self.set_shared_controls([controls; CONTROLS_PER_BLOCK])
            .unwrap();
    }

    #[track_caller]
    pub fn next_block(&mut self, controls: LiveControls) -> Vec<BusFrame> {
        self.block(controls).unwrap().expect("stream ended early")
    }

    #[track_caller]
    pub fn finish(&mut self, limit: usize) -> Vec<BusFrame> {
        let mut pcm = Vec::new();
        while let Some(block) = self.block(LiveControls::default()).unwrap() {
            pcm.extend(block);
            assert!(pcm.len() <= limit, "stream exceeded {limit} frames");
        }
        pcm
    }
}

/// Immediate full-level source used by live and offline transport traces.
pub fn sustained_tone(tail: impl IntoIterator<Item = Command>) -> Vec<Command> {
    let mut program = vec![DIRECT, envelope(0, 32767, 0), START_SAMPLE];
    program.extend(tail);
    program
}

pub fn playback_score() -> Score {
    Score {
        origin: ScoreOrigin::Sequence,
        initial_bpm_1024: 120 * 1024,
        loop_start_tick: 0,
        end_tick: 100,
        tempos: vec![],
        controls: [Controls::default(); 16],
        first_events: vec![],
        loop_events: vec![],
    }
}

pub fn playback_tables() -> Tables {
    Tables {
        mix: mix::Tables {
            volume: [1.; 129],
            alternate_volume: [1.; 129],
            pan: [1.; 4],
            volume_16_scale: 1.,
            controller_14_scale: 1.,
            pan_16_scale: 1.,
            spatial: None,
        },
        dls: dls::Tables {
            attenuation: [0; 194],
        },
        modulation: modulation::Tables {
            sine: [0; 1024],
            tremolo: [1.; 5],
        },
        coefficients: resample::Coefficients([[[0; 4]; 128]; 4]),
    }
}

/// Assert lengths explicitly so an early EOF cannot pass as a silent tail.
pub trait TestPcm: Iterator<Item = [f32; 2]> + Sized {
    #[track_caller]
    fn expect_output(&mut self, frames: usize, expected: [f32; 2]) {
        for frame in 0..frames {
            assert_eq!(self.next(), Some(expected), "PCM frame {frame}");
        }
    }

    #[track_caller]
    fn samples(&mut self, count: usize) -> Vec<f32> {
        let samples: Vec<_> = self.take(count / 2).flatten().collect();
        assert_eq!(samples.len(), count, "short PCM window");
        samples
    }
}
impl<T: Iterator<Item = [f32; 2]>> TestPcm for T {}

/// Advance one effect on the production synth clock. Multiple takes can
/// share the same synthesizer to probe the voice budget and random state.
pub struct CuePlayer {
    pub stream: crate::effect::Stream,
    pub synth: Synthesizer,
}
impl CuePlayer {
    pub fn new(sound: crate::effect::Prepared) -> anyhow::Result<Self> {
        Self::start(&Synthesizer::default(), sound)
    }
    pub fn start(synth: &Synthesizer, sound: crate::effect::Prepared) -> anyhow::Result<Self> {
        Ok(Self {
            stream: crate::effect::Stream::in_synthesizer(sound, synth)?,
            synth: synth.clone(),
        })
    }
    pub fn tick(&mut self) -> anyhow::Result<Option<BusFrame>> {
        self.controlled(LiveControls::default())
    }
    pub fn controlled(&mut self, controls: LiveControls) -> anyhow::Result<Option<BusFrame>> {
        self.stream
            .set_shared_controls([controls; CONTROLS_PER_BLOCK])?;
        self.read()
    }
    pub fn read(&mut self) -> anyhow::Result<Option<BusFrame>> {
        self.synth.advance()?;
        Ok(self.stream.shared_frame())
    }
}
