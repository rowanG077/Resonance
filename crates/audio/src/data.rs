//! Cooked musical data. No original bank offsets, bytecode words or pointers.
use crate::{dls, envelope, music_voice::Controls, sample::Sample};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use symphonia_script::{asset, schema::is_default};

// Instrument operands use the same external tag convention in editable assets.
macro_rules! operands {
    ($($(#[$attr:meta])* $name:ident $variants:tt)*) => {$(
        $(#[$attr])*
        #[asset(Copy, PartialEq, Eq, snake_case)]
        pub enum $name $variants
    )*};
}
operands! {
    Variable { Local(u8), Global(u8), Controller(Controller) }
    Controller { Paired(u8), PitchBend, Surround, Lfo }
    Operand { Variable(Variable), Constant(i16) }
    Arithmetic { Add, Subtract, Multiply, Divide }
    Comparison { Equal, Less }
    PanAxis { Pan, Surround }
    MessageTarget { Handle(Variable), Macro(u16) }
    Interpolation { Polyphase, Linear, Direct }
    ControlTarget {
        Volume, Pan, SurroundPan, PreAuxiliaryA, PostAuxiliaryA, PreAuxiliaryB, PostAuxiliaryB
    }
    #[derive(Default)]
    TremoloInput { #[default] Midpoint, Zero, Lfo }
    #[derive(Default)]
    SweepSlot { #[default] First, Second }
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

#[asset(Copy, PartialEq, Eq)]
pub struct Note {
    #[serde(rename = "program")]
    pub macro_id: u16,
    #[initial(60)]
    pub key: u8,
    #[initial(127)]
    pub velocity: u8,
    #[initial(64)]
    pub pan: u8,
    #[initial(10)]
    pub priority: u8,
    #[initial(255)]
    pub max_voices: u8,
}

#[cfg_attr(test, derive(PartialEq))]
#[asset(Copy)]
#[serde(tag = "kind", content = "parameters", rename_all = "snake_case")]
pub enum Envelope {
    Ordinary(envelope::Parameters),
    Dls(dls::Definition),
}

/// Pitch and selector amounts give the fractional part the sign of the whole.
pub(crate) fn signed_fraction(whole: i32, fraction: i32) -> i32 {
    if whole < 0 {
        whole - fraction
    } else {
        whole + fraction
    }
}

pub(crate) fn pitch_depth(semitones: i8, cents: i8) -> i16 {
    signed_fraction(i32::from(semitones) * 256, i32::from(cents) * 256 / 100) as i16
}

impl ControlTarget {
    pub(crate) const COUNT: usize = Self::PostAuxiliaryB as usize + 1;
}

#[cfg_attr(test, derive(PartialEq))]
#[asset(Copy)]
pub struct VolumeCurve(#[serde(with = "crate::package::array")] pub [u8; 128]);

impl VolumeCurve {
    /// Interpolate a clamped 16.16 input. Authored output may exceed 127.
    pub(crate) fn translate(&self, volume: u32) -> u32 {
        crate::volume::table_gain(&self.0, volume) as u32
    }
}

// One definition drives import, serialization, validation and playback. Cooked
// commands keep public named fields and their serialized order. A field marked
// `= default` is omitted at its default value. Import owns the operands.
// Playback borrows large curves from the score.
macro_rules! commands {
    (borrow $curve:ident; $(
        $(#[$meta:meta])* $variant:ident $({
            $($(#[$attr:meta])* $field:ident: $ty:ty $(as $mode:ident)? $(= $default:ident)?),+ $(,)?
        })?,
    )*) => {
        #[cfg_attr(test, derive(PartialEq))]
        #[asset(Copy, omit_none)]
        #[serde(tag = "operation", rename_all = "snake_case")]
        pub enum Command {
            $($(#[$meta])* $variant $({
                $($(#[$attr])* $(#[serde($default, skip_serializing_if = "is_default")])?
                    $field: $ty),+
            })?),*
        }

        #[derive(Clone, Copy)]
        pub(crate) enum Op<$curve> {
            $($variant $(($($ty),+))?),*
        }

        impl Command {
            pub(crate) fn operation(&self) -> Op<&$curve> {
                match self {
                    $(Self::$variant $({ $($field),+ })? =>
                        Op::$variant $(($(commands!(@get $field $($mode)?)),+))?),*
                }
            }
        }

        #[cfg(any(test, feature = "cook", feature = "test-support"))]
        impl Op<$curve> {
            pub(crate) const fn build(self) -> Command {
                match self {
                    $(Op::$variant $(($($field),+))? => Command::$variant $({ $($field),+ })?),*
                }
            }
        }
    };
    (@get $field:ident borrowed) => { $field.as_ref() };
    (@get $field:ident) => { *$field };
}

commands! {
    borrow VolumeCurve;
    VoiceHandle { destination: Variable, child: bool = default },
    SendMessage { target: MessageTarget, value: Variable },
    ReceiveMessage { destination: Variable },
    MessageTrap { program: u16, instruction: usize },
    ClearMessageTrap,
    Noop,
    End,
    SetVariable { destination: Variable, value: i16 },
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
        invert: bool = default,
        instruction: usize,
    },
    Jump { program: u16, instruction: usize },
    SpawnMacro {
        program: u16,
        instruction: u16,
        key_offset: i8 = default,
        priority: u8,
        max_voices: u8,
    },
    RandomBranch { minimum: u8, program: u16, instruction: usize },
    Loop {
        instruction: usize,
        count: u16,
        key_off: bool = default,
        sample_end: bool = default,
    },
    RandomLoop {
        instruction: usize,
        /// Exclusive upper bound, sampled only when entering the loop.
        count: u16,
        key_off: bool = default,
        sample_end: bool = default,
    },
    Envelope { envelope: Envelope },
    PitchEnvelope { envelope: dls::Timing, sustain: u16, depth_8: i16 },
    StartSample { sample: u16 },
    StopSample,
    Release,
    PitchOffset {
        from_original: bool = default,
        semitones: i8,
        cents: i8 = default,
        wait_ms: u16 = default,
        from_start: bool = default,
    },
    SetNote {
        key: u8,
        cents: i8 = default,
        wait_ms: u16 = default,
        from_start: bool = default,
    },
    RandomNote {
        low: u8,
        high: u8,
        cents: i8 = default,
        random_cents: bool = default,
        relative: bool = default,
    },
    PanRamp { axis: PanAxis, initial: u8, delta: i8, milliseconds: u16 },
    ScaleVolume { from_velocity: bool = default, factor: u16 },
    SetVolume {
        factor: u8,
        offset: u8 = default,
        curve: Option<VolumeCurve> as borrowed,
        from_velocity: bool = default,
    },
    FadeVolume {
        factor: u8,
        offset: u8 = default,
        curve: Option<VolumeCurve> as borrowed,
        milliseconds: u16,
        from_silence: bool = default,
    },
    Auxiliary { bus: u8, value: u8 },
    VolumeControl { value: u16 },
    /// Replace a controller route with a scaled signed variable or constant.
    SelectControl { target: ControlTarget, source: Operand, scale: i32 },
    SetAge { value: u16 },
    AddAge { value: i16 },
    AgePeriod { milliseconds: u32 },
    PitchSweep {
        slot: SweepSlot = default,
        step_hz: i16,
        period: u8,
        wait_ms: u16,
    },
    KeyOffTrap { program: u16, instruction: usize },
    ClearKeyOffTrap,
    Wait {
        milliseconds: Option<u16>,
        from_start: bool = default,
        key_off: bool = default,
        sample_end: bool = default,
    },
    BeatWait {
        ticks: Option<u16>,
        key_off: bool = default,
        sample_end: bool = default,
    },
    /// Uniform duration below the authored bound, drawn from the shared synthesizer.
    RandomWait { upper_ms: u16, key_off: bool = default, sample_end: bool = default },
    Priority { value: u8 },
    /// Starting this group ends or releases older voices in the same group.
    ExclusiveGroup { group: u8, kill: bool = default },
    VolumeCurve { alternate: bool = default, interaural_delay: bool = default },
    Interpolation { mode: Interpolation, coefficients: u8 },
    ModulationDepth { semitones: i8, cents: i8 = default },
    Vibrato {
        period_ms: u16,
        /// Unsigned 8.8 semitones after authored sign normalization.
        depth_8: u16,
        /// Start half a cycle ahead.
        reverse: bool = default,
        scale_by_modulation: bool = default,
    },
    Lfo { period_ms: u16 },
    TremoloInput { input: TremoloInput },
    Tremolo { scale: u16, modulation_scale: u16 },
}

pub struct Resources {
    pub programs: BTreeMap<u16, Vec<Command>>,
    pub samples: BTreeMap<u16, std::sync::Arc<Sample>>,
}

impl Variable {
    fn validate(self) -> Result<()> {
        match self {
            Self::Local(16..) | Self::Global(16..) => {
                bail!("macro variable index exceeds register bank")
            }
            Self::Controller(Controller::Paired(32..)) => {
                bail!("paired controller index exceeds bank")
            }
            _ => Ok(()),
        }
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

impl Op<&VolumeCurve> {
    pub(crate) fn program_target(self) -> Option<(u16, usize, Link)> {
        match self {
            Op::Jump(id, pc) | Op::KeyOffTrap(id, pc) => Some((id, pc, Link::Jump)),
            Op::RandomBranch(_, id, pc) | Op::MessageTrap(id, pc) => {
                Some((id, pc, Link::Conditional))
            }
            Op::SpawnMacro(id, pc, ..) => Some((id, usize::from(pc), Link::Child)),
            _ => None,
        }
    }

    fn validate(self, resources: &Resources, program_length: usize) -> Result<()> {
        if let Some((id, pc, link)) = self.program_target() {
            return match resources.programs.get(&id) {
                Some(program) if pc < program.len() => Ok(()),
                Some(_) => bail!(match link {
                    Link::Jump => "instrument jump target is out of bounds",
                    Link::Conditional => "instrument conditional target is out of bounds",
                    Link::Child => "child macro entry is out of bounds",
                }),
                None if matches!(link, Link::Jump) => bail!("missing instrument program"),
                None => Ok(()),
            };
        }
        match self {
            Op::SetVariable(destination, _)
            | Op::VoiceHandle(destination, _)
            | Op::ReceiveMessage(destination) => destination.validate_write()?,
            Op::SendMessage(target, value) => {
                value.validate()?;
                match target {
                    MessageTarget::Handle(variable) => variable.validate()?,
                    MessageTarget::Macro(id) => {
                        ensure!(id != u16::MAX, "host message callbacks are not implemented")
                    }
                }
            }
            Op::Calculate(destination, _, left, right) => {
                destination.validate_write()?;
                left.validate()?;
                if let Operand::Variable(variable) = right {
                    variable.validate()?;
                }
            }
            Op::SelectControl(_, Operand::Variable(variable), _) => variable.validate()?,
            Op::StartSample(sample) => {
                resources.sample(sample)?;
            }
            op @ (Op::Loop(instruction, ..)
            | Op::RandomLoop(instruction, ..)
            | Op::Branch(_, _, _, _, instruction)) => {
                if let Op::Branch(_, left, right, ..) = op {
                    left.validate()?;
                    right.validate()?;
                }
                ensure!(
                    instruction < program_length,
                    "instrument loop target is out of bounds"
                );
                ensure!(
                    !matches!(op, Op::RandomLoop(_, 0, ..)),
                    "random loop requires a nonzero bound"
                );
            }
            Op::Interpolation(_, 4..) => bail!("invalid interpolation coefficients"),
            Op::PitchEnvelope(envelope, sustain, _) => {
                ensure!(sustain <= 193, "invalid pitch envelope sustain");
                envelope.validate()?;
            }
            Op::SetNote(128.., ..) => bail!("invalid instrument key"),
            Op::Auxiliary(2.., _) | Op::Auxiliary(_, 128..) => {
                bail!("invalid instrument auxiliary control")
            }
            Op::VolumeControl(16384..) => bail!("invalid volume selector"),
            Op::Envelope(Envelope::Ordinary(p)) if p.sustain > 32767 => {
                bail!("invalid ordinary sustain")
            }
            Op::Envelope(Envelope::Dls(p)) => {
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
            (1..=65536).contains(&self.programs.len()) && self.samples.len() <= 65536,
            "invalid music resource count"
        );
        ensure!(
            self.programs.values().map(Vec::len).sum::<usize>() <= 1_000_000,
            "music program budget exceeded"
        );
        for (&program_id, program) in &self.programs {
            ensure!(
                (1..=65536).contains(&program.len()),
                "invalid instrument program length"
            );
            for (instruction, command) in program.iter().enumerate() {
                let op = command.operation();
                op.validate(self, program.len()).with_context(|| {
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
        let mut attack = wide;
        attack.attack_timecents = i32::MAX;
        attack.attack_velocity_scale = i32::MAX;
        let mut decay = wide;
        decay.decay_timecents = i32::MAX;
        decay.decay_key_scale = i32::MAX;
        for (timing, valid) in [(wide, true), (attack, false), (decay, false)] {
            assert!(timing.resolve(0, 0, 0).is_ok());
            let definition = dls::Definition {
                timing,
                sustain: 96,
            };
            for command in [
                Op::Envelope(Envelope::Dls(definition)).build(),
                Op::PitchEnvelope(timing, 96, 16).build(),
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

// Score events carry a typed control change or a note allocation. Keep the
// validation and channel write together for each control.
macro_rules! score_controls {
    ($controls:ident; $(
        $kind:ident { $($field:ident: $ty:ty),+ } => $apply:expr, $valid:expr, $error:literal;
    )+) => {
        #[derive(Clone, Debug)]
        pub enum EventKind {
            Notes {
                source: VoiceSource,
                voices: Vec<Note>,
                /// Arrangement duration. Effects end through macros or release controls.
                length: u16,
            },
            $($kind { $($field: $ty),+ }),+
        }
        impl EventKind {
            pub(crate) fn apply(&self, $controls: &mut Controls) -> Option<(VoiceSource, &[Note], u16)> {
                match *self {
                    Self::Notes { source, ref voices, length } => return Some((source, voices, length)),
                    $(Self::$kind { $($field),+ } => $apply),+
                }
                None
            }

            fn validate(&self, origin: ScoreOrigin, resources: &Resources) -> Result<()> {
                match *self {
                    Self::Notes { source, ref voices, .. } => {
                        ensure!(source.origin() == origin, "note allocation source differs from score origin");
                        ensure!(voices.len() <= 64, "note exceeds voice budget");
                        for note in voices {
                            ensure!(note.valid(), "invalid note controls");
                            resources.program(note.macro_id)?;
                        }
                    }
                    $(Self::$kind { $($field),+ } => ensure!($valid, $error)),+
                }
                Ok(())
            }
        }
    };
}

score_controls! {
    channel;
    Volume { value: u8 } => channel.set_coarse(7, value), value < 128, "invalid channel control";
    Pan { value: u8 } => channel.set_coarse(10, value), value < 128, "invalid channel control";
    Expression { value: u8 } => channel.set_coarse(11, value), value < 128, "invalid channel control";
    Auxiliary { bus: u8, value: u8 } => channel.post[usize::from(bus)] = value,
        bus < 2 && value < 128, "invalid auxiliary control";
    PitchBend { value: u16 } => channel.pitch_bend = value,
        value < 16384, "invalid high-resolution control";
    Modulation { value: u16 } => channel.paired[1] = value,
        value < 16384, "invalid high-resolution control";
}

impl Note {
    pub(crate) fn valid(self) -> bool {
        [self.key, self.velocity, self.pan]
            .into_iter()
            .all(|v| v < 128)
    }
}

#[derive(Clone, Debug)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoreOrigin {
    /// Arrangement events run in newest-sequence-first order.
    Sequence,
    /// Entry notes allocate in request order before arrangement events.
    SoundEffect,
}

/// Allocation limits apply to the authored instrument or sound, across cues.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone)]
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
        let tempo = 1..=1024 * 1000;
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
            tempo.contains(&self.initial_bpm_1024),
            "invalid initial tempo"
        );
        ensure!(
            self.tempos.len() <= 1_000_000
                && self.tempos.is_sorted_by_key(|t| t.tick)
                && self.tempos.iter().all(|t| tempo.contains(&t.bpm_1024)),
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
                events.len() <= 1_000_000 && events.is_sorted_by_key(|e| e.tick),
                "invalid score event order"
            );
            for event in events {
                ensure!(
                    event.channel < 16 && (start..=self.end_tick).contains(&event.tick),
                    "invalid score event location"
                );
                event.kind.validate(self.origin, resources)?;
            }
        }
        Ok(())
    }
}
