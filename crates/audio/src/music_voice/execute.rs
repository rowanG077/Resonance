//! Typed instrument operations compiled by the importer.
use super::{HostRequest, Sweep, Voice, Wait, pan_ramp};
use crate::{
    data::{
        Comparison, Controller, Envelope as Definition, Interpolation as Mode, MessageTarget,
        Op::*, Operand, PanAxis, Variable,
    },
    envelope::Generator,
    modulation, resample,
};
use anyhow::{Context, Result, ensure};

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
                .with_context(|| format!("music program {id} instruction {pc}"))?
                .operation();
            self.program.address.1 += 1;
            self.program.wait = Wait::default();
            let read = |register| self.variable(register, controls);
            let defined = |id| self.resources.programs.contains_key(&id);
            match command {
                Noop => {}
                End => self.finish_program(),
                SetVariable(destination, value) => {
                    self.set_variable(destination, i32::from(value), controls)
                }
                VoiceHandle(destination, child) => {
                    let handle = if child { self.last_child } else { self.handle };
                    self.set_variable(destination, handle as i32, controls);
                }
                SendMessage(target, value) => {
                    let target = match target {
                        MessageTarget::Handle(var) => {
                            super::MessageTarget::Handle(read(var) as u32)
                        }
                        MessageTarget::Macro(id) => super::MessageTarget::Macro(id),
                    };
                    return Ok(Some(HostRequest::Message((target, read(value)))));
                }
                ReceiveMessage(destination) => {
                    let value = self.program.messages.pop_front().unwrap_or(0);
                    self.set_variable(destination, value, controls);
                }
                MessageTrap(program, instruction) => {
                    if defined(program) {
                        self.program.message_trap = Some((program, instruction));
                    }
                }
                ClearMessageTrap => self.program.message_trap = None,
                Calculate(destination, operation, left, right) => {
                    let left = read(left) as i16;
                    let right = self.operand(right, controls);
                    let value = operation.evaluate(left, right);
                    self.set_variable(destination, i32::from(value), controls);
                }
                Branch(comparison, left, right, invert, instruction) => {
                    let (left, right) = (read(left), read(right));
                    let passes = match comparison {
                        Comparison::Equal => left == right,
                        Comparison::Less => left < right,
                    };
                    if passes != invert {
                        self.program.address.1 = instruction;
                    }
                }
                SpawnMacro(program, instruction, key_offset, priority, max_voices) => {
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
                }
                Jump(program, instruction) => self.program.address = (program, instruction),
                RandomBranch(minimum, program, instruction) => {
                    if self.random.next() as u8 >= minimum && defined(program) {
                        self.program.address = (program, instruction);
                    }
                }
                Loop(instruction, count, key_off, sample_end)
                | RandomLoop(instruction, count, key_off, sample_end) => {
                    // Draw on entry even if the loop will immediately be interrupted.
                    let remaining = match self.program.loop_remaining {
                        0 if matches!(command, RandomLoop(..)) => self.random.below(count),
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
                Envelope(envelope) => {
                    self.envelope = match envelope {
                        Definition::Ordinary(p) => Generator::new(p),
                        Definition::Dls(p) => Generator::logarithmic(
                            p.resolve(self.note.velocity, self.note.key)?,
                            &self.tables.dls,
                        )?,
                    };
                }
                PitchEnvelope(envelope, sustain, depth_8) => {
                    let parameters =
                        envelope.resolve(sustain, self.note.velocity, self.note.key)?;
                    self.automation.pitch_envelope = Some((
                        crate::dls::Envelope::new(parameters, &self.tables.dls)?,
                        depth_8,
                    ));
                }
                StartSample(sample) => {
                    let cursor = resample::SampleCursor::new(self.resources.sample(sample)?)?;
                    let (mode, set) = self.interpolation;
                    let mode = match mode {
                        Mode::Polyphase => {
                            resample::Mode::Polyphase(&self.tables.coefficients.0[usize::from(set)])
                        }
                        Mode::Linear => resample::Mode::Linear,
                        Mode::Direct => resample::Mode::Direct,
                    };
                    // The control quantum sets the final pitch (including sweeps)
                    // before consuming the first sample.
                    self.source = Some(super::Source {
                        cursor,
                        filter: resample::Resampler::new(mode, 0),
                        delay: self.automation.interaural_delay.then(Default::default),
                    });
                    self.envelope.restart();
                }
                StopSample => self.source = None,
                Release => self.release_envelopes(),
                PitchOffset(from_original, semitones, cents, wait_ms, from_start) => {
                    let base = if from_original {
                        self.note.key
                    } else {
                        self.key
                    };
                    self.key = crate::control::transpose(base, semitones);
                    self.cents = cents;
                    self.pitch_wait(wait_ms, from_start)?;
                }
                SetNote(key, cents, wait_ms, from_start) => {
                    self.key = key;
                    self.cents = cents;
                    self.pitch_wait(wait_ms, from_start)?;
                }
                RandomNote(low, high, cents, random_cents, relative) => {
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
                    self.key = ((u16::from(low)
                        + random.below(u16::from(high) - u16::from(low) + 1))
                        & 127) as u8;
                }
                PanRamp(PanAxis::Pan, initial, delta, milliseconds) => {
                    self.pan = pan_ramp(initial, delta, milliseconds);
                }
                PanRamp(PanAxis::Surround, ..) => {} // Surround automation has no stereo output.
                ScaleVolume(from_velocity, factor) => {
                    let start = self.volume_source(from_velocity);
                    self.volume = scale_volume(start, factor);
                }
                SetVolume(factor, offset, curve, from_velocity) => {
                    let scaled = self.volume_source(from_velocity) * u32::from(factor) / 127;
                    self.volume = curve_level(scaled, offset, curve);
                }
                FadeVolume(factor, offset, curve, milliseconds, from_silence) => {
                    let scaled = (self.volume * u32::from(factor)) >> 7;
                    let target = curve_level(scaled, offset, curve) as i32;
                    if from_silence {
                        self.volume = 0;
                    }
                    self.volume_ramp =
                        Some(super::VolumeRamp::new(self.volume, target, milliseconds));
                }
                Auxiliary(bus, value) => {
                    self.automation.auxiliary_override[usize::from(bus)] = Some(value);
                }
                VolumeControl(value) => self.automation.volume_control = Some(value),
                SelectControl(target, source, scale) => {
                    self.automation.selectors[target as usize] = Some((source, scale));
                }
                SetAge(value) => self.set_age(i32::from(value), self.priority_age.duration),
                AddAge(value) => self.set_age(
                    self.priority_age.value() + i32::from(value),
                    self.priority_age.duration,
                ),
                AgePeriod(ms) => self.set_age(
                    self.priority_age.value(),
                    crate::volume::frames_from_millis(u64::from(ms))?,
                ),
                PitchSweep(slot, step_hz, period, wait_ms) => {
                    self.automation.pitch_sweeps[slot as usize] = Sweep::new(step_hz, period);
                    self.pitch_wait(wait_ms, false)?;
                }
                KeyOffTrap(program, instruction) => {
                    self.program.key_off_trap = Some((program, instruction));
                }
                ClearKeyOffTrap => self.program.key_off_trap = None,
                Wait(units, from_start, key_off, sample_end) => {
                    self.schedule(units, Clock::Milliseconds(from_start), key_off, sample_end)?;
                }
                BeatWait(units, key_off, sample_end) => {
                    self.schedule(units, Clock::Beat, key_off, sample_end)?;
                }
                RandomWait(upper, key_off, sample_end) => {
                    self.schedule(Some(upper), Clock::Random, key_off, sample_end)?;
                }
                Priority(value) => self.note.priority = value,
                ExclusiveGroup(group, kill) => {
                    self.exclusive_group = group;
                    if group != 0 {
                        return Ok(Some(HostRequest::Group { group, kill }));
                    }
                }
                VolumeCurve(alternate, interaural_delay) => {
                    self.automation.alternate_volume = alternate;
                    self.automation.interaural_delay = interaural_delay;
                }
                Interpolation(mode, coefficients) => {
                    // Loops can repeat the current selection without resetting source state.
                    let selected = (mode, coefficients);
                    ensure!(
                        self.source.is_none() || self.interpolation == selected,
                        "changing an active source mode is not implemented"
                    );
                    self.interpolation = selected;
                }
                ModulationDepth(semitones, cents) => {
                    self.automation.vibrato.modulation_depth_8 =
                        crate::data::pitch_depth(semitones, cents);
                }
                Vibrato(period_ms, depth_8, reverse, scale_by_modulation) => {
                    self.automation.vibrato.depth_8 = i32::from(depth_8);
                    self.automation.vibrato.scale_by_modulation = scale_by_modulation;
                    self.automation.vibrato.oscillator.set(period_ms, reverse);
                }
                Lfo(period_ms) => self.automation.lfo.set(period_ms, false),
                TremoloInput(input) => self.automation.tremolo_input = input,
                Tremolo(scale, modulation_scale) => {
                    self.automation.tremolo = modulation::Tremolo::new(scale, modulation_scale)
                }
            }
        }
        Ok(None)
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
