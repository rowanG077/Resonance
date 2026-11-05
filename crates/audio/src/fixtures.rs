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
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

pub(super) const NOTE: Note = Note {
    macro_id: 1,
    key: 60,
    velocity: 100,
    pan: 64,
    priority: 1,
    max_voices: 1,
};
pub(super) const FULL_VELOCITY: Note = Note {
    velocity: 127,
    ..NOTE
};
pub(super) const SEQUENCE: VoiceSource = VoiceSource::Sequence {
    group: 0,
    program: 0,
    drums: false,
};

pub(super) fn note_event(tick: u32, source: VoiceSource, length: u16, note: Note) -> Event {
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

pub(super) const DIRECT: Command = Command::Interpolation {
    mode: Interpolation::Direct,
    coefficients: 0,
};
pub(super) const START_SAMPLE: Command = Command::StartSample { sample: 2 };
pub(super) const WAIT_KEY_OFF: Command = Command::Wait {
    milliseconds: None,
    from_start: false,
    key_off: true,
    sample_end: false,
};
pub(super) const WAIT_FOREVER: Command = Command::Wait {
    milliseconds: None,
    from_start: false,
    key_off: false,
    sample_end: false,
};
pub(super) fn wait_ms(milliseconds: u16) -> Command {
    Command::Wait {
        milliseconds: Some(milliseconds),
        from_start: false,
        key_off: false,
        sample_end: false,
    }
}

/// The editable command format is also the oracle for imported programs.
#[track_caller]
pub(super) fn authored(document: serde_json::Value) -> Vec<Command> {
    serde_json::from_value(document).unwrap()
}

/// Write a direct-play voice in absolute milliseconds. Every row is a control
/// boundary, including an empty row used to preserve a wait in a reference run.
pub(super) fn timeline(end: u16, events: &[(u16, &[Command])]) -> Vec<Command> {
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

pub(super) const DRY: [[f32; 5]; 2] = [[0., 0., 1., 0., 0.]; 2];
pub(super) const SILENCE: BusFrame = [[0; 2]; 3];

/// All inputs to one validated score. The short loop has distinct samples on
/// both sides of the join so phase errors are audible in exact PCM comparisons.
pub(super) struct Scenario {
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
    pub fn program(&mut self, id: u16, commands: impl Into<Vec<Command>>) {
        self.resources.programs.insert(id, commands.into());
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

    pub fn sound(&mut self, id: u16, length: u16, note: Note) {
        self.score.origin = ScoreOrigin::SoundEffect;
        self.score.first_events =
            vec![note_event(0, VoiceSource::SoundEffect { id }, length, note)];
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

    pub fn editable(self, path: &str) -> crate::package::editable::Program {
        use crate::package::editable::{Program, Sample};
        let sample = &self.resources.samples[&2];
        Program {
            programs: self.resources.programs,
            samples: BTreeMap::from([(
                2,
                Sample {
                    silence: None,
                    path: path.into(),
                    key: sample.key,
                    loop_start: sample.loop_start,
                    loop_length: sample.loop_length,
                },
            )]),
            score: self.score,
            tables: self.tables,
            reverbs: Some(self.reverbs),
        }
    }
}

pub(super) fn select(target: ControlTarget) -> Command {
    Command::SelectControl {
        target,
        source: Operand::Constant(0),
        scale: 0,
    }
}
pub(super) fn set(destination: Variable, value: i16) -> Command {
    Command::SetVariable { destination, value }
}
pub(super) fn branch_equal(left: Variable, right: Variable, instruction: usize) -> Command {
    Command::Branch {
        comparison: Comparison::Equal,
        left,
        right,
        invert: false,
        instruction,
    }
}
pub(super) fn spawn(program: u16, priority: u8, max_voices: u8) -> Command {
    Command::SpawnMacro {
        program,
        instruction: 0,
        key_offset: 0,
        priority,
        max_voices,
    }
}
pub(super) fn message_trap(program: u16) -> Command {
    Command::MessageTrap {
        program,
        instruction: 0,
    }
}
pub(super) fn send(program: u16) -> Command {
    Command::SendMessage {
        target: MessageTarget::Macro(program),
        value: Variable::Local(0),
    }
}
pub(super) fn receive(destination: Variable) -> Command {
    Command::ReceiveMessage { destination }
}

pub(super) fn audible(pcm: &[BusFrame]) -> bool {
    pcm.iter().any(|frame| *frame != SILENCE)
}

pub(super) fn release() -> LiveControls {
    LiveControls {
        release: true,
        ..Default::default()
    }
}

pub(super) fn frames(milliseconds: u64) -> usize {
    crate::volume::frames_from_millis(milliseconds).unwrap() as usize
}

/// Macro waits count in control quanta. Envelope ramps use the source clock.
pub(super) fn control_deadline(milliseconds: u16) -> usize {
    usize::from(milliseconds) * crate::CONTROL_FRAMES
}

#[track_caller]
pub(super) fn expect_error<T>(result: anyhow::Result<T>, expected: &str) {
    let error = result.err().expect("expected an error");
    assert!(
        format!("{error:#}").contains(expected),
        "expected {expected:?}, got {error:#}"
    );
}

impl Synthesizer {
    #[track_caller]
    pub fn play(&self, cue: Arc<Loaded>) -> Stream {
        Stream::in_synthesizer(cue, false, self).unwrap()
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
            self.advance().unwrap();
            *frame = stream.shared_frame().unwrap_or(SILENCE);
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

pub(super) fn playback_score() -> Score {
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

pub(super) fn playback_tables() -> Tables {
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

pub(super) struct TestDir(pub(super) PathBuf);
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl TestDir {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let root = Self(std::env::temp_dir().join(format!(
            "resonance-music-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir(&root.0).unwrap();
        root
    }
}
