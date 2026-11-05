//! Cooked musical data. No original bank offsets, bytecode words or pointers.
use crate::{dls, envelope, music_voice::Controls, sample::Sample};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

pub(crate) fn default_u8<const VALUE: u8>() -> u8 {
    VALUE
}
pub(crate) fn is_u8<const VALUE: u8>(value: &u8) -> bool {
    *value == VALUE
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum Variable {
    Local(u8),
    Global(u8),
    Controller(Controller),
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum Controller {
    Paired(u8),
    PitchBend,
    Surround,
    Lfo,
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum Operand {
    Variable(Variable),
    Constant(i16),
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
}

impl Arithmetic {
    pub(crate) fn evaluate(self, left: i16, right: i16) -> i16 {
        let (left, right) = (i32::from(left), i32::from(right));
        match self {
            Self::Add => left + right,
            Self::Subtract => left - right,
            Self::Multiply => left * right,
            Self::Divide => left.checked_div(right).unwrap_or(0),
        }
        .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    }
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    Equal,
    Less,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct Note {
    #[serde(rename = "program")]
    pub macro_id: u16,
    #[serde(default = "default_u8::<60>", skip_serializing_if = "is_u8::<60>")]
    pub key: u8,
    #[serde(default = "default_u8::<127>", skip_serializing_if = "is_u8::<127>")]
    pub velocity: u8,
    #[serde(default = "default_u8::<64>", skip_serializing_if = "is_u8::<64>")]
    pub pan: u8,
    #[serde(default = "default_u8::<10>", skip_serializing_if = "is_u8::<10>")]
    pub priority: u8,
    #[serde(default = "default_u8::<255>", skip_serializing_if = "is_u8::<255>")]
    pub max_voices: u8,
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", content = "parameters", rename_all = "snake_case")]
pub enum Envelope {
    Ordinary(envelope::Parameters),
    Dls(dls::Definition),
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    Polyphase,
    Linear,
    Direct,
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum PanAxis {
    Pan,
    Surround,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ControlTarget {
    Volume,
    Pan,
    SurroundPan,
    PreAuxiliaryA,
    PostAuxiliaryA,
    PreAuxiliaryB,
    PostAuxiliaryB,
}

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TremoloInput {
    #[default]
    Midpoint,
    Zero,
    Lfo,
}

impl ControlTarget {
    pub(crate) const COUNT: usize = Self::PostAuxiliaryB as usize + 1;
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum SweepSlot {
    #[default]
    First,
    Second,
}

impl SweepSlot {
    fn is_first(&self) -> bool {
        matches!(self, Self::First)
    }
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct VolumeCurve(#[serde(with = "crate::package::array")] pub [u8; 128]);

impl VolumeCurve {
    /// Interpolate a clamped 16.16 input. Authored output may exceed 127.
    pub(crate) fn translate(&self, volume: u32) -> u32 {
        let index = (volume >> 16) as usize;
        let current = i32::from(self.0[index]);
        let next = i32::from(self.0[(index + 1).min(127)]);
        ((current << 16) + (volume & 65535) as i32 * (next - current)) as u32
    }
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum MessageTarget {
    Handle(Variable),
    Macro(u16),
}

#[cfg_attr(test, derive(PartialEq))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Command {
    VoiceHandle {
        destination: Variable,
        #[serde(default, skip_serializing_if = "is_default")]
        child: bool,
    },
    SendMessage {
        target: MessageTarget,
        value: Variable,
    },
    ReceiveMessage {
        destination: Variable,
    },
    MessageTrap {
        program: u16,
        instruction: usize,
    },
    ClearMessageTrap,
    Noop,
    End,
    SetVariable {
        destination: Variable,
        value: i16,
    },
    Calculate {
        destination: Variable,
        #[serde(rename = "arithmetic")]
        operation: Arithmetic,
        left: Variable,
        right: Operand,
    },
    Branch {
        comparison: Comparison,
        left: Variable,
        right: Variable,
        #[serde(default, skip_serializing_if = "is_default")]
        invert: bool,
        instruction: usize,
    },
    Jump {
        program: u16,
        instruction: usize,
    },
    SpawnMacro {
        program: u16,
        instruction: u16,
        #[serde(default, skip_serializing_if = "is_default")]
        key_offset: i8,
        priority: u8,
        max_voices: u8,
    },
    RandomBranch {
        minimum: u8,
        program: u16,
        instruction: usize,
    },
    Loop {
        instruction: usize,
        count: u16,
        #[serde(default, skip_serializing_if = "is_default")]
        key_off: bool,
        #[serde(default, skip_serializing_if = "is_default")]
        sample_end: bool,
    },
    RandomLoop {
        instruction: usize,
        /// Exclusive upper bound, sampled only when entering the loop.
        count: u16,
        #[serde(default, skip_serializing_if = "is_default")]
        key_off: bool,
        #[serde(default, skip_serializing_if = "is_default")]
        sample_end: bool,
    },
    Envelope {
        envelope: Envelope,
    },
    PitchEnvelope {
        envelope: dls::Timing,
        sustain: u16,
        depth_8: i16,
    },
    StartSample {
        sample: u16,
    },
    StopSample,
    Release,
    PitchOffset {
        #[serde(default, skip_serializing_if = "is_default")]
        from_original: bool,
        semitones: i8,
        #[serde(default, skip_serializing_if = "is_default")]
        cents: i8,
        #[serde(default, skip_serializing_if = "is_default")]
        wait_ms: u16,
        #[serde(default, skip_serializing_if = "is_default")]
        from_start: bool,
    },
    SetNote {
        key: u8,
        #[serde(default, skip_serializing_if = "is_default")]
        cents: i8,
        #[serde(default, skip_serializing_if = "is_default")]
        wait_ms: u16,
        #[serde(default, skip_serializing_if = "is_default")]
        from_start: bool,
    },
    RandomNote {
        low: u8,
        high: u8,
        #[serde(default, skip_serializing_if = "is_default")]
        cents: i8,
        #[serde(default, skip_serializing_if = "is_default")]
        random_cents: bool,
        #[serde(default, skip_serializing_if = "is_default")]
        relative: bool,
    },
    PanRamp {
        axis: PanAxis,
        initial: u8,
        delta: i8,
        milliseconds: u16,
    },
    ScaleVolume {
        #[serde(default, skip_serializing_if = "is_default")]
        from_velocity: bool,
        factor: u16,
    },
    SetVolume {
        factor: u8,
        #[serde(default, skip_serializing_if = "is_default")]
        offset: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        curve: Option<VolumeCurve>,
        #[serde(default, skip_serializing_if = "is_default")]
        from_velocity: bool,
    },
    FadeVolume {
        factor: u8,
        #[serde(default, skip_serializing_if = "is_default")]
        offset: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        curve: Option<VolumeCurve>,
        milliseconds: u16,
        #[serde(default, skip_serializing_if = "is_default")]
        from_silence: bool,
    },
    Auxiliary {
        bus: u8,
        value: u8,
    },
    VolumeControl {
        value: u16,
    },
    /// Replace a controller route with a scaled signed variable or constant.
    SelectControl {
        target: ControlTarget,
        source: Operand,
        scale: i32,
    },
    SetAge {
        value: u16,
    },
    AddAge {
        value: i16,
    },
    AgePeriod {
        milliseconds: u32,
    },
    PitchSweep {
        #[serde(default, skip_serializing_if = "SweepSlot::is_first")]
        slot: SweepSlot,
        step_hz: i16,
        period: u8,
        wait_ms: u16,
    },
    KeyOffTrap {
        program: u16,
        instruction: usize,
    },
    ClearKeyOffTrap,
    Wait {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        milliseconds: Option<u16>,
        #[serde(default, skip_serializing_if = "is_default")]
        from_start: bool,
        #[serde(default, skip_serializing_if = "is_default")]
        key_off: bool,
        #[serde(default, skip_serializing_if = "is_default")]
        sample_end: bool,
    },
    BeatWait {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ticks: Option<u16>,
        #[serde(default, skip_serializing_if = "is_default")]
        key_off: bool,
        #[serde(default, skip_serializing_if = "is_default")]
        sample_end: bool,
    },
    /// Uniform duration below the authored bound, drawn from the shared synthesizer.
    RandomWait {
        upper_ms: u16,
        #[serde(default, skip_serializing_if = "is_default")]
        key_off: bool,
        #[serde(default, skip_serializing_if = "is_default")]
        sample_end: bool,
    },
    Priority {
        value: u8,
    },
    /// Starting this group ends or releases older voices in the same group.
    ExclusiveGroup {
        group: u8,
        #[serde(default, skip_serializing_if = "is_default")]
        kill: bool,
    },
    VolumeCurve {
        #[serde(default, skip_serializing_if = "is_default")]
        alternate: bool,
        #[serde(default, skip_serializing_if = "is_default")]
        interaural_delay: bool,
    },
    Interpolation {
        mode: Interpolation,
        coefficients: u8,
    },
    ModulationDepth {
        semitones: i8,
        #[serde(default, skip_serializing_if = "is_default")]
        cents: i8,
    },
    Vibrato {
        period_ms: u16,
        /// Unsigned 8.8 semitones after authored sign normalization.
        depth_8: u16,
        /// Start half a cycle ahead.
        #[serde(default, skip_serializing_if = "is_default")]
        reverse: bool,
        #[serde(default, skip_serializing_if = "is_default")]
        scale_by_modulation: bool,
    },
    Lfo {
        period_ms: u16,
    },
    TremoloInput {
        input: TremoloInput,
    },
    Tremolo {
        scale: u16,
        modulation_scale: u16,
    },
}

pub struct Resources {
    pub programs: BTreeMap<u16, Vec<Command>>,
    pub samples: BTreeMap<u16, std::sync::Arc<Sample>>,
}

impl Variable {
    fn validate(self) -> Result<()> {
        match self {
            Self::Local(index) | Self::Global(index) => {
                ensure!(index < 16, "macro variable index exceeds register bank")
            }
            Self::Controller(Controller::Paired(index)) => {
                ensure!(index < 32, "paired controller index exceeds bank")
            }
            Self::Controller(_) => {}
        }
        Ok(())
    }

    fn validate_write(self) -> Result<()> {
        ensure!(
            !matches!(self, Self::Controller(Controller::Paired(6))),
            "RPN data-entry controller writes are not implemented"
        );
        self.validate()
    }
}

/// Shared by the bank reader and editable package validation. Optional
/// instruments may be absent, but their entry points must be valid if present.
pub(crate) enum Link {
    Jump,
    Conditional,
    Child,
}

impl Command {
    pub(crate) fn program_target(&self) -> Option<(u16, usize, Link)> {
        match *self {
            Self::Jump {
                program,
                instruction,
            }
            | Self::KeyOffTrap {
                program,
                instruction,
            } => Some((program, instruction, Link::Jump)),
            Self::RandomBranch {
                program,
                instruction,
                ..
            }
            | Self::MessageTrap {
                program,
                instruction,
            } => Some((program, instruction, Link::Conditional)),
            Self::SpawnMacro {
                program,
                instruction,
                ..
            } => Some((program, usize::from(instruction), Link::Child)),
            _ => None,
        }
    }

    fn validate(&self, resources: &Resources, program_length: usize) -> Result<()> {
        if let Some((id, pc, link)) = self.program_target() {
            let Some(program) = resources.programs.get(&id) else {
                ensure!(!matches!(link, Link::Jump), "missing instrument program");
                return Ok(());
            };
            ensure!(
                pc < program.len(),
                "{}",
                match link {
                    Link::Jump => "instrument jump target is out of bounds",
                    Link::Conditional => "instrument conditional target is out of bounds",
                    Link::Child => "child macro entry is out of bounds",
                }
            );
            return Ok(());
        }
        match *self {
            Self::SetVariable { destination, .. }
            | Self::VoiceHandle { destination, .. }
            | Self::ReceiveMessage { destination } => destination.validate_write()?,
            Self::SendMessage { target, value } => {
                value.validate()?;
                match target {
                    MessageTarget::Handle(variable) => variable.validate()?,
                    MessageTarget::Macro(id) => {
                        ensure!(id != u16::MAX, "host message callbacks are not implemented")
                    }
                }
            }
            Self::Calculate {
                destination,
                left,
                right,
                ..
            } => {
                destination.validate_write()?;
                left.validate()?;
                if let Operand::Variable(variable) = right {
                    variable.validate()?;
                }
            }
            Self::SelectControl {
                source: Operand::Variable(variable),
                ..
            } => variable.validate()?,
            Self::StartSample { sample } => {
                resources.sample(sample)?;
            }
            Self::Loop { instruction, .. }
            | Self::RandomLoop { instruction, .. }
            | Self::Branch { instruction, .. } => {
                if let Self::Branch { left, right, .. } = *self {
                    left.validate()?;
                    right.validate()?;
                }
                ensure!(
                    instruction < program_length,
                    "instrument loop target is out of bounds"
                );
                ensure!(
                    !matches!(self, Self::RandomLoop { count: 0, .. }),
                    "random loop requires a nonzero bound"
                );
            }
            Self::Interpolation { coefficients, .. } => {
                ensure!(coefficients < 4, "invalid interpolation coefficients")
            }
            Self::PitchEnvelope {
                envelope, sustain, ..
            } => {
                ensure!(sustain <= 193, "invalid pitch envelope sustain");
                envelope.validate()?;
            }
            Self::SetNote { key, .. } => {
                ensure!(key < 128, "invalid instrument key")
            }
            Self::Auxiliary { bus, value } => ensure!(
                bus < 2 && value < 128,
                "invalid instrument auxiliary control"
            ),
            Self::VolumeControl { value } => {
                ensure!(value < 16384, "invalid volume selector")
            }
            Self::Envelope {
                envelope: Envelope::Ordinary(p),
            } => ensure!(p.sustain <= 32767, "invalid ordinary sustain"),
            Self::Envelope {
                envelope: Envelope::Dls(p),
            } => {
                ensure!(p.sustain <= 193, "invalid DLS logarithmic sustain");
                p.timing.validate()?;
            }
            _ => {}
        }
        Ok(())
    }
}

impl Resources {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.programs.is_empty()
                && self.programs.len() <= 65536
                && self.samples.len() <= 65536,
            "invalid music resource count"
        );
        ensure!(
            self.programs.values().map(Vec::len).sum::<usize>() <= 1_000_000,
            "music program budget exceeded"
        );
        for (&program_id, program) in &self.programs {
            ensure!(
                !program.is_empty() && program.len() <= 65536,
                "invalid instrument program length"
            );
            for (instruction, command) in program.iter().enumerate() {
                command.validate(self, program.len()).with_context(|| {
                    format!("instrument {program_id} instruction {instruction}")
                })?;
            }
        }
        let mut total = 0usize;
        for sample in self.samples.values() {
            ensure!(
                sample.key < 128 && sample.rate > 0 && !sample.pcm.is_empty(),
                "invalid instrument sample"
            );
            total = total
                .checked_add(sample.pcm.len())
                .and_then(|n| n.checked_add(sample.loop_pcm.len()))
                .context("sample size overflow")?;
            ensure!(total <= 32_000_000, "instrument sample budget exceeded");
            crate::resample::SampleCursor::new(sample)?;
        }
        Ok(())
    }
    pub fn program(&self, id: u16) -> Result<&[Command]> {
        self.programs
            .get(&id)
            .map(Vec::as_slice)
            .context("missing instrument program")
    }
    pub fn sample(&self, id: u16) -> Result<&Sample> {
        self.samples
            .get(&id)
            .map(std::sync::Arc::as_ref)
            .context("missing instrument sample")
    }
}

#[cfg(test)]
mod envelope_validation_tests {
    use super::*;

    #[test]
    fn preparation_checks_all_note_timings_and_keeps_valid_long_envelopes() {
        let wide = dls::Timing {
            attack_timecents: 1_600_000_000,
            decay_timecents: 0,
            release_ms: 100,
            attack_velocity_scale: 1_600_000_000,
            decay_key_scale: i32::MIN,
        };
        for (timing, valid) in [
            (wide, true),
            (
                dls::Timing {
                    attack_timecents: i32::MAX,
                    attack_velocity_scale: i32::MAX,
                    ..wide
                },
                false,
            ),
            (
                dls::Timing {
                    decay_timecents: i32::MAX,
                    decay_key_scale: i32::MAX,
                    ..wide
                },
                false,
            ),
        ] {
            assert!(timing.resolve(0, 0, 0).is_ok());
            for command in [
                Command::Envelope {
                    envelope: Envelope::Dls(dls::Definition {
                        timing,
                        sustain: 96,
                    }),
                },
                Command::PitchEnvelope {
                    envelope: timing,
                    sustain: 96,
                    depth_8: 16,
                },
            ] {
                let resources = Resources {
                    programs: BTreeMap::from([(7, vec![command])]),
                    samples: BTreeMap::new(),
                };
                let result = resources.validate();
                if valid {
                    result.unwrap();
                } else {
                    let error = format!("{:#}", result.unwrap_err());
                    assert!(error.contains("instrument 7 instruction 0"));
                    assert!(error.contains("DLS duration exceeds the source clock"));
                }
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventKind {
    Notes {
        source: VoiceSource,
        voices: Vec<Note>,
        /// Arrangement duration. Sound effects end through their macros or release controls.
        length: u16,
    },
    Volume {
        value: u8,
    },
    Pan {
        value: u8,
    },
    Expression {
        value: u8,
    },
    Auxiliary {
        bus: u8,
        value: u8,
    },
    PitchBend {
        value: u16,
    },
    Modulation {
        value: u16,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub tick: u32,
    pub channel: u8,
    pub kind: EventKind,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Tempo {
    pub tick: u32,
    pub bpm_1024: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreOrigin {
    /// Arrangement events run in newest-sequence-first order.
    Sequence,
    /// Entry notes allocate in request order before arrangement events.
    SoundEffect,
}

/// Allocation limits apply to the authored instrument or sound, across cues.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VoiceSource {
    Sequence {
        group: u16,
        program: u8,
        drums: bool,
    },
    SoundEffect {
        id: u16,
    },
}

impl VoiceSource {
    pub fn origin(self) -> ScoreOrigin {
        match self {
            Self::Sequence { .. } => ScoreOrigin::Sequence,
            Self::SoundEffect { .. } => ScoreOrigin::SoundEffect,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Score {
    pub origin: ScoreOrigin,
    pub initial_bpm_1024: u32,
    pub loop_start_tick: u32,
    /// Inclusive time at which all queued events have finished and looping may resume.
    pub end_tick: u32,
    pub tempos: Vec<Tempo>,
    pub controls: [Controls; 16],
    pub first_events: Vec<Event>,
    pub loop_events: Vec<Event>,
}

impl Score {
    pub fn validate(&self, resources: &Resources) -> Result<()> {
        if self.origin == ScoreOrigin::SoundEffect {
            ensure!(
                self.tempos.is_empty()
                    && self.loop_events.is_empty()
                    && self.first_events.iter().all(|event| {
                        event.tick == 0 && matches!(&event.kind, EventKind::Notes { .. })
                    }),
                "sound effects require entry notes; timed events belong to sequences"
            );
        }
        ensure!(
            self.origin == ScoreOrigin::SoundEffect || self.loop_start_tick < self.end_tick,
            "invalid musical loop interval"
        );
        ensure!(
            (1..=1024 * 1000).contains(&self.initial_bpm_1024),
            "invalid initial tempo"
        );
        ensure!(
            self.tempos.len() <= 1_000_000
                && self.tempos.windows(2).all(|w| w[0].tick <= w[1].tick)
                && self
                    .tempos
                    .iter()
                    .all(|t| (1..=1024 * 1000).contains(&t.bpm_1024)),
            "invalid tempo stream"
        );
        for control in self.controls {
            control.validate()?;
        }
        for (events, start) in [
            (&self.first_events, 0),
            (&self.loop_events, self.loop_start_tick),
        ] {
            ensure!(
                events.len() <= 1_000_000 && events.windows(2).all(|w| w[0].tick <= w[1].tick),
                "invalid score event order"
            );
            for event in events {
                ensure!(
                    event.channel < 16 && (start..=self.end_tick).contains(&event.tick),
                    "invalid score event location"
                );
                match &event.kind {
                    EventKind::Notes { source, voices, .. } => {
                        ensure!(
                            source.origin() == self.origin,
                            "note allocation source differs from score origin"
                        );
                        ensure!(voices.len() <= 64, "note exceeds voice budget");
                        for note in voices {
                            ensure!(
                                note.key < 128 && note.velocity < 128 && note.pan < 128,
                                "invalid note controls"
                            );
                            resources.program(note.macro_id)?;
                        }
                    }
                    EventKind::Volume { value }
                    | EventKind::Pan { value }
                    | EventKind::Expression { value } => {
                        ensure!(*value < 128, "invalid channel control")
                    }
                    EventKind::Auxiliary { bus, value } => {
                        ensure!(*bus < 2 && *value < 128, "invalid auxiliary control")
                    }
                    EventKind::PitchBend { value } | EventKind::Modulation { value } => {
                        ensure!(*value < 16384, "invalid high-resolution control")
                    }
                }
            }
        }
        Ok(())
    }
}
