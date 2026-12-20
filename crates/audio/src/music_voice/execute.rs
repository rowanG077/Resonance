//! Cookers and players share the editable instrument commands. Each command
//! declares its operands, dependencies, preparation checks and voice action.
use super::{HostRequest, Sweep, Voice, Wait, pan_ramp};
use crate::{
    data::{
        Command, Comparison, Controller, Envelope, Interpolation, MessageTarget, Operand, PanAxis,
        Variable,
    },
    envelope::Generator,
    modulation, resample,
};
use anyhow::{Context, Result, ensure};

// The bank reader follows each `link` to collect programs. Admission verifies
// these same links and executes each `check` once. The mixer uses only the
// voice action after =>. It borrows curves without allocating or cloning.
macro_rules! instructions {
    ($voice:ident, $controls:ident, $read:ident, $defined:ident;
     $resources:ident, $local:ident, $spatial:ident;
     $(
        $(#[$meta:meta])* $variant:ident $({
            $($(#[$attr:meta])* $field:ident: $ty:ty
                $(as $mode:ident)? $(= $default:ident)?),+ $(,)?
        })?
        $(link $link:ident ($program:ident, $pc:ident))?
        $(check($($checked:ident),+) $check:block)?
        => $apply:expr,
    )*) => {
        // Expand in data so the public asset type retains its schema identity.
        macro_rules! command_schema {
            () => {
                #[cfg_attr(test, derive(PartialEq))]
                #[asset(omit_none)]
                #[serde(tag = "operation", rename_all = "snake_case")]
                pub enum Command {
                    $($(#[$meta])* $variant $({
                        $($(#[$attr])* $(#[serde($default, skip_serializing_if = "is_default")])?
                            $field: $ty),+
                    })?),*
                }

                // Constructors mirror the variants. Some operations are editable only.
                #[cfg(any(test, feature = "cook", feature = "test-support"))]
                #[allow(non_snake_case, dead_code)]
                pub(crate) mod op {
                    use super::*;
                    $($(pub const fn $variant($($field: $ty),+) -> Command {
                        Command::$variant { $($field),+ }
                    })?)*
                }

                impl Command {
                    pub(crate) fn program_target(&self) -> Option<(u16, usize, Link)> {
                        match *self {
                            $($(Self::$variant { $program, $pc, .. } =>
                                Some(($program, usize::from($pc), Link::$link)),)?)*
                            _ => None,
                        }
                    }

                    fn validate(
                        &self, $resources: &Resources, length: usize, $spatial: &mut bool,
                    ) -> Result<()> {
                        if let Some((id, pc, link)) = self.program_target() {
                            $resources.check_target(id, pc, link)?;
                        }
                        let $local = |pc: usize| {
                            ensure!(pc < length, "instrument loop target is out of bounds");
                            Ok(())
                        };
                        match *self {
                            $($(Self::$variant { $($checked),+, .. } => $check,)?)*
                            _ => {}
                        }
                        Ok(())
                    }
                }
            };
        }
        pub(crate) use command_schema;

        impl Voice<'_> {
            fn apply(&mut $voice, command: &Command, $controls: &mut super::Controls)
                -> Result<Option<HostRequest>>
            {
                let $read = |register| $voice.variable(register, $controls);
                let $defined = |id| $voice.resources.programs.contains_key(&id);
                match command {
                    $(Command::$variant $({ $($field),+ })? => {
                        $($(let $field = instructions!(@operand $field $($mode)?);)+)?
                        $apply
                    })*
                }
                Ok(None)
            }
        }
    };
    (@operand $field:ident borrowed) => { $field.as_deref() };
    (@operand $field:ident) => { *$field };
}

instructions! {
    self, controls, read, defined; resources, local, spatial;

    VoiceHandle { destination: Variable, child: bool = default }
    check(destination) { destination.validate_write()? } => {
        let handle = if child { self.last_child } else { self.handle };
        self.set_variable(destination, handle as i32, controls);
    },
    SendMessage { target: MessageTarget, value: Variable }
    check(target, value) {
        value.validate()?;
        match target {
            MessageTarget::Handle(variable) => variable.validate()?,
            MessageTarget::Macro(id) => {
                ensure!(id != u16::MAX, "host message callbacks are not implemented")
            }
        }
    } => {
        let target = match target {
            MessageTarget::Handle(var) => {
                super::MessageTarget::Handle(read(var) as u32)
            }
            MessageTarget::Macro(id) => super::MessageTarget::Macro(id),
        };
        return Ok(Some(HostRequest::Message((target, read(value)))));
    },
    ReceiveMessage { destination: Variable }
    check(destination) { destination.validate_write()? } => {
        let value = self.program.messages.pop_front().unwrap_or(0);
        self.set_variable(destination, value, controls);
    },
    MessageTrap { program: u16, instruction: usize }
    link Conditional(program, instruction) => {
        if defined(program) {
            self.program.message_trap = Some((program, instruction));
        }
    },
    ClearMessageTrap => self.program.message_trap = None,
    Noop => {},
    End => self.finish_program(),
    SetVariable { destination: Variable, value: i16 }
    check(destination) { destination.validate_write()? } =>
        self.set_variable(destination, i32::from(value), controls),
    Calculate {
        destination: Variable,
        #[serde(rename = "arithmetic")]
        operation: Arithmetic,
        left: Variable,
        right: Operand,
    }
    check(destination, left, right) {
        destination.validate_write()?;
        left.validate()?;
        right.validate()?;
    } => {
        let left = read(left) as i16;
        let right = self.operand(right, controls);
        let value = operation.evaluate(left, right);
        self.set_variable(destination, i32::from(value), controls);
    },
    Branch {
        comparison: Comparison,
        left: Variable,
        right: Variable,
        invert: bool = default,
        instruction: usize,
    }
    check(left, right, instruction) {
        left.validate()?;
        right.validate()?;
        local(instruction)?;
    } => {
        let (left, right) = (read(left), read(right));
        let passes = match comparison {
            Comparison::Equal => left == right,
            Comparison::Less => left < right,
        };
        if passes != invert {
            self.program.address.1 = instruction;
        }
    },
    Jump { program: u16, instruction: usize }
    link Jump(program, instruction) => self.program.address = (program, instruction),
    SpawnMacro {
        program: u16,
        instruction: u16,
        key_offset: i8 = default,
        priority: u8,
        max_voices: u8,
    }
    link Child(program, instruction) => {
        self.last_child = u32::MAX;
        if defined(program) {
            return Ok(Some(HostRequest::Spawn {
                note: crate::data::Note {
                    macro_id: program,
                    key: crate::control::transpose(self.note.key, key_offset),
                    velocity: (self.volume >> 16).min(127) as u8,
                    pan: (self.pan.value() >> 16).clamp(0, 127) as u8,
                    priority,
                    max_voices,
                },
                instruction,
            }));
        }
    },
    RandomBranch { minimum: u8, program: u16, instruction: usize }
    link Conditional(program, instruction) => {
        if self.random.next() as u8 >= minimum && defined(program) {
            self.program.address = (program, instruction);
        }
    },
    Loop {
        instruction: usize,
        count: u16,
        key_off: bool = default,
        sample_end: bool = default,
    }
    check(instruction) { local(instruction)? } =>
        self.repeat(instruction, count, key_off, sample_end, false),
    RandomLoop {
        instruction: usize,
        /// Exclusive upper bound, sampled only when entering the loop.
        count: u16,
        key_off: bool = default,
        sample_end: bool = default,
    }
    check(instruction, count) {
        local(instruction)?;
        ensure!(count != 0, "random loop requires a nonzero bound");
    } => self.repeat(instruction, count, key_off, sample_end, true),
    Envelope { envelope: Envelope }
    check(envelope) {
        match envelope {
            Envelope::Ordinary(p) => ensure!(p.sustain <= 32767, "invalid ordinary sustain"),
            Envelope::Dls(p) => {
                ensure!(p.sustain <= 193, "invalid DLS logarithmic sustain");
                p.timing.validate()?;
            }
        }
    } => {
        self.envelope = match envelope {
            Envelope::Ordinary(p) => Generator::new(p),
            Envelope::Dls(p) => Generator::logarithmic(
                p.resolve(self.note.velocity, self.note.key)?,
                &self.tables.dls,
            )?,
        };
    },
    PitchEnvelope { envelope: dls::Timing, sustain: u16, depth_8: i16 }
    check(envelope, sustain) {
        ensure!(sustain <= 193, "invalid pitch envelope sustain");
        envelope.validate()?;
    } => {
        let parameters = envelope.resolve(sustain, self.note.velocity, self.note.key)?;
        self.automation.pitch_envelope = Some((
            crate::dls::Envelope::new(parameters, &self.tables.dls)?,
            depth_8,
        ));
    },
    StartSample { sample: u16 }
    check(sample) { resources.sample(sample)?; } => {
        let cursor = resample::SampleCursor::new(self.resources.sample(sample)?)?;
        let (mode, set) = self.interpolation;
        let mode = match mode {
            Interpolation::Polyphase => {
                resample::Mode::Polyphase(&self.tables.coefficients.0[usize::from(set)])
            }
            Interpolation::Linear => resample::Mode::Linear,
            Interpolation::Direct => resample::Mode::Direct,
        };
        // The control quantum sets the final pitch (including sweeps)
        // before consuming the first sample.
        self.source = Some(super::Source {
            cursor,
            filter: resample::Resampler::new(mode, 0),
            delay: self.automation.interaural_delay.then(Default::default),
        });
        self.envelope.restart();
    },
    StopSample => self.source = None,
    Release => self.release_envelopes(),
    PitchOffset {
        from_original: bool = default,
        semitones: i8,
        cents: i8 = default,
        wait_ms: u16 = default,
        from_start: bool = default,
    } => {
        let base = if from_original { self.note.key } else { self.key };
        self.key = crate::control::transpose(base, semitones);
        self.cents = cents;
        self.pitch_wait(wait_ms, from_start)?;
    },
    SetNote {
        key: u8,
        cents: i8 = default,
        wait_ms: u16 = default,
        from_start: bool = default,
    }
    check(key) { ensure!(key < 128, "invalid instrument key") } => {
        self.key = key;
        self.cents = cents;
        self.pitch_wait(wait_ms, from_start)?;
    },
    RandomNote {
        low: u8,
        high: u8,
        cents: i8 = default,
        random_cents: bool = default,
        relative: bool = default,
    } => {
        let (low, high) = if relative {
            (
                self.key.saturating_sub(low),
                self.key.saturating_add(high).min(127),
            )
        } else {
            (low.min(high), high.max(low))
        };
        let random = &self.random;
        self.cents = if random_cents {
            (random.below(201) as i16 - 100) as i8
        } else {
            cents
        };
        let span = u16::from(high) - u16::from(low) + 1;
        self.key = ((u16::from(low) + random.below(span)) & 127) as u8;
    },
    PanRamp { axis: PanAxis, initial: u8, delta: i8, milliseconds: u16 } => {
        // Surround automation has no stereo output.
        if axis == PanAxis::Pan {
            self.pan = pan_ramp(initial, delta, milliseconds);
        }
    },
    ScaleVolume { from_velocity: bool = default, factor: u16 } => {
        let start = self.volume_source(from_velocity);
        self.volume = scale_volume(start, factor);
    },
    SetVolume {
        factor: u8,
        offset: u8 = default,
        curve: Option<Box<VolumeCurve>> as borrowed,
        from_velocity: bool = default,
    } => {
        let scaled = self.volume_source(from_velocity) * u32::from(factor) / 127;
        self.volume = curve_level(scaled, offset, curve);
    },
    FadeVolume {
        factor: u8,
        offset: u8 = default,
        curve: Option<Box<VolumeCurve>> as borrowed,
        milliseconds: u16,
        from_silence: bool = default,
    } => {
        let scaled = (self.volume * u32::from(factor)) >> 7;
        let target = curve_level(scaled, offset, curve) as i32;
        if from_silence {
            self.volume = 0;
        }
        self.volume_ramp = Some(super::VolumeRamp::new(self.volume, target, milliseconds));
    },
    Auxiliary { bus: u8, value: u8 }
    check(bus, value) {
        ensure!(bus < 2 && value < 128, "invalid instrument auxiliary control")
    } =>
        self.automation.auxiliary_override[usize::from(bus)] = Some(value),
    VolumeControl { value: u16 }
    check(value) {
        ensure!(value < 16384, "invalid volume selector")
    } => self.automation.volume_control = Some(value),
    /// Replace a controller route with a scaled signed variable or constant.
    SelectControl { target: ControlTarget, source: Operand, scale: i32 }
    check(source) { source.validate()? } =>
        self.automation.selectors[target as usize] = Some((source, scale)),
    SetAge { value: u16 } => self.set_age(i32::from(value), self.priority_age.duration),
    AddAge { value: i16 } => self.set_age(
        self.priority_age.value() + i32::from(value),
        self.priority_age.duration,
    ),
    AgePeriod { milliseconds: u32 } => self.set_age(
        self.priority_age.value(),
        crate::volume::frames_from_millis(u64::from(milliseconds))?,
    ),
    PitchSweep {
        slot: SweepSlot = default,
        step_hz: i16,
        period: u8,
        wait_ms: u16,
    } => {
        self.automation.pitch_sweeps[slot as usize] = Sweep::new(step_hz, period);
        self.pitch_wait(wait_ms, false)?;
    },
    KeyOffTrap { program: u16, instruction: usize }
    link Jump(program, instruction) => {
        self.program.key_off_trap = Some((program, instruction));
    },
    ClearKeyOffTrap => self.program.key_off_trap = None,
    Wait {
        milliseconds: Option<u16>,
        from_start: bool = default,
        key_off: bool = default,
        sample_end: bool = default,
    } => self.schedule(milliseconds, Clock::Milliseconds(from_start), key_off, sample_end)?,
    BeatWait {
        ticks: Option<u16>,
        key_off: bool = default,
        sample_end: bool = default,
    } => self.schedule(ticks, Clock::Beat, key_off, sample_end)?,
    /// Uniform duration below the bound, drawn from the shared synthesizer.
    RandomWait { upper_ms: u16, key_off: bool = default, sample_end: bool = default }
        => self.schedule(Some(upper_ms), Clock::Random, key_off, sample_end)?,
    Priority { value: u8 } => self.note.priority = value,
    /// End or release older voices in the same group.
    ExclusiveGroup { group: u8, kill: bool = default } => {
        self.exclusive_group = group;
        if group != 0 {
            return Ok(Some(HostRequest::Group { group, kill }));
        }
    },
    VolumeCurve { alternate: bool = default, interaural_delay: bool = default }
    check(interaural_delay) { *spatial |= interaural_delay; } => {
        self.automation.alternate_volume = alternate;
        self.automation.interaural_delay = interaural_delay;
    },
    Interpolation { mode: Interpolation, coefficients: u8 }
    check(coefficients) {
        ensure!(coefficients < 4, "invalid interpolation coefficients")
    } => {
        // Loops can repeat the current selection without resetting source state.
        let selected = (mode, coefficients);
        ensure!(
            self.source.is_none() || self.interpolation == selected,
            "changing an active source mode is not implemented"
        );
        self.interpolation = selected;
    },
    ModulationDepth { semitones: i8, cents: i8 = default } =>
        self.automation.vibrato.modulation_depth_8 = crate::data::pitch_depth(semitones, cents),
    Vibrato {
        period_ms: u16,
        /// Unsigned 8.8 semitones after authored sign normalization.
        depth_8: u16,
        /// Start half a cycle ahead.
        reverse: bool = default,
        scale_by_modulation: bool = default,
    } => {
        self.automation.vibrato.depth_8 = i32::from(depth_8);
        self.automation.vibrato.scale_by_modulation = scale_by_modulation;
        self.automation.vibrato.oscillator.set(period_ms, reverse);
    },
    Lfo { period_ms: u16 } => self.automation.lfo.set(period_ms, false),
    TremoloInput { input: TremoloInput } => self.automation.tremolo_input = input,
    Tremolo { scale: u16, modulation_scale: u16 } => {
        self.automation.tremolo = modulation::Tremolo::new(scale, modulation_scale)
    },
}

enum Clock {
    Milliseconds(bool),
    Beat,
    Random,
}

impl Voice<'_> {
    pub(super) fn commands(
        &mut self,
        controls: &mut super::Controls,
        fuel: &mut usize,
    ) -> Result<Option<HostRequest>> {
        while self.commands_ready() {
            if self.program.wait.until != 0 {
                self.wait_reference = self.program.wait.until.min(self.frame);
            }
            let (id, pc) = self.program.address;
            ensure!(
                *fuel > 0,
                "music program {id} instruction budget exhausted at {pc}"
            );
            *fuel -= 1;
            let command = self
                .resources
                .program(id)?
                .get(pc)
                .with_context(|| format!("music program {id} instruction {pc}"))?;
            self.program.address.1 += 1;
            self.program.wait = Wait::default();
            if let Some(request) = self.apply(command, controls)? {
                return Ok(Some(request));
            }
        }
        Ok(None)
    }

    fn repeat(
        &mut self,
        instruction: usize,
        count: u16,
        key_off: bool,
        sample_end: bool,
        random: bool,
    ) {
        // Draw on entry even if the loop will immediately be interrupted.
        let remaining = match self.program.loop_remaining {
            0 if random => self.random.below(count),
            0 => count,
            u16::MAX => u16::MAX,
            n => n - 1,
        };
        self.program.loop_remaining = 0;
        if remaining != 0 && !self.interrupted(key_off, sample_end) {
            self.program.loop_remaining = remaining;
            self.program.address.1 = instruction;
        }
    }

    // Bypassed waits leave the beat reference intact and consume no random values.
    fn schedule(
        &mut self,
        units: Option<u16>,
        clock: Clock,
        key_off: bool,
        sample_end: bool,
    ) -> Result<()> {
        if units == Some(0) || self.interrupted(key_off, sample_end) {
            return Ok(());
        }
        let until = match (units, clock) {
            (None, _) => u64::MAX,
            (Some(ticks), Clock::Beat) => {
                // Scores use 384 ticks per quarter note. Sample tempo when issued.
                let duration = (u64::from(ticks) * 60 * 1024 * u64::from(crate::SOURCE_RATE))
                    .div_ceil(u64::from(self.bpm_1024) * 384);
                self.wait_reference
                    .checked_add(duration)
                    .context("beat wait overflow")?
            }
            (Some(n), clock) => {
                let start = match clock {
                    Clock::Milliseconds(true) => self.macro_started_at.unwrap(),
                    _ => self.frame,
                };
                let ms = if matches!(clock, Clock::Random) {
                    self.random.below(n)
                } else {
                    n
                };
                // Each instrument control tick represents one millisecond and renders 32 frames.
                start
                    .checked_add(u64::from(ms) * crate::CONTROL_FRAMES as u64)
                    .context("wait deadline overflow")?
            }
        };
        self.program.wait = Wait {
            until,
            key_off,
            sample_end,
        };
        Ok(())
    }

    fn pitch_wait(&mut self, ms: u16, from_start: bool) -> Result<()> {
        self.schedule(
            (ms != u16::MAX).then_some(ms),
            Clock::Milliseconds(from_start),
            false,
            false,
        )
    }

    fn volume_source(&self, from_velocity: bool) -> u32 {
        if from_velocity {
            u32::from(self.note.velocity) << 16
        } else {
            self.volume
        }
    }

    // A Loaded score has already checked every register, operand and write
    // destination. The interpreter only applies live MIDI saturation here.
    pub(super) fn control(
        &self,
        target: crate::data::ControlTarget,
        default: u16,
        controls: &super::Controls,
    ) -> u16 {
        self.automation.selectors[target as usize].map_or(default, |(source, scale)| {
            crate::control::signed(self.operand(source, controls), scale)
        })
    }

    fn operand(&self, operand: Operand, controls: &super::Controls) -> i16 {
        match operand {
            Operand::Variable(variable) => self.variable(variable, controls) as i16,
            Operand::Constant(value) => value,
        }
    }

    fn variable(&self, variable: Variable, controls: &super::Controls) -> i32 {
        match variable {
            Variable::Controller(controller) => i32::from(match controller {
                Controller::Paired(index) => controls.paired[usize::from(index)],
                Controller::PitchBend => controls.pitch_bend,
                Controller::Surround => controls.surround,
                Controller::Lfo => self.automation.lfo_control(),
            }),
            Variable::Local(index) => self.program.variables[usize::from(index)],
            Variable::Global(index) => self.random.variable(index),
        }
    }

    fn set_variable(&mut self, variable: Variable, value: i32, controls: &mut super::Controls) {
        match variable {
            Variable::Controller(controller) => {
                let value = (value as i16).clamp(0, 16383) as u16;
                match controller {
                    Controller::Paired(index) => controls.paired[usize::from(index)] = value,
                    Controller::PitchBend => controls.pitch_bend = value,
                    Controller::Surround => controls.surround = value,
                    Controller::Lfo => {}
                }
            }
            Variable::Local(index) => self.program.variables[usize::from(index)] = value,
            Variable::Global(index) => self.random.set_variable(index, value),
        }
    }
}

fn curve_level(scaled: u32, offset: u8, curve: Option<&crate::data::VolumeCurve>) -> u32 {
    let value = (scaled + (u32::from(offset) << 16)).min(127 << 16);
    curve.map_or(value, |curve| curve.translate(value))
}

fn scale_volume(volume: u32, factor: u16) -> u32 {
    ((u64::from(volume >> 5) * u64::from(factor)) >> 7).min(127 << 16) as u32
}

#[cfg(test)]
mod tests {
    use super::scale_volume;

    #[test]
    fn volume_scaling_preserves_ordinary_gain_and_saturates_monotonically() {
        let maximum = 127 << 16;
        for volume in [0, 1 << 16, 64 << 16, maximum] {
            assert_eq!(scale_volume(volume, 0), 0);
            assert_eq!(scale_volume(volume, 2048), volume / 2);
            assert_eq!(scale_volume(volume, 4096), volume);
            let mut previous = 0;
            for factor in 0..=u16::MAX {
                let scaled = scale_volume(volume, factor);
                assert!((previous..=maximum).contains(&scaled));
                previous = scaled;
            }
        }
        assert_eq!(scale_volume(maximum, u16::MAX), maximum);
    }
}
