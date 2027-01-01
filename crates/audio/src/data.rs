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

crate::music_voice::execute::command_schema!();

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

impl Operand {
    fn validate(self) -> Result<()> {
        if let Self::Variable(v) = self {
            v.validate()?;
        }
        Ok(())
    }
}

impl Resources {
    fn check_target(&self, id: u16, pc: usize, link: Link) -> Result<()> {
        match self.programs.get(&id) {
            Some(program) if pc < program.len() => Ok(()),
            Some(_) => bail!(match link {
                Link::Jump => "instrument jump target is out of bounds",
                Link::Conditional => "instrument conditional target is out of bounds",
                Link::Child => "child macro entry is out of bounds",
            }),
            None if matches!(link, Link::Jump) => bail!("missing instrument program"),
            None => Ok(()),
        }
    }

    pub fn validate(&self) -> Result<()> {
        self.check_programs().map(drop)
    }

    /// Check every instruction once, retaining the score's spatial-table requirement.
    pub(crate) fn check_programs(&self) -> Result<bool> {
        let mut spatial = false;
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
                command
                    .validate(self, program.len(), &mut spatial)
                    .with_context(|| {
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
        Ok(spatial)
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
                op::Envelope(Envelope::Dls(definition)),
                op::PitchEnvelope(timing, 96, 16),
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
