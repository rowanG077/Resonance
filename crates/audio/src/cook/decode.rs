//! Compile instrument bytes directly to the native audio command model.
use crate::cook::{
    bank::{Bank, MissingObject, ObjectKind},
    parameters, read,
};
use crate::data::{
    self, Arithmetic, Command, Comparison, ControlTarget, Controller, Envelope, Interpolation, Op,
    Operand, Variable, VolumeCurve,
};
pub use crate::data::{PanAxis as Axis, Resources};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;

fn variable(controller: u8, index: u8) -> Result<Variable> {
    if controller == 0 {
        Ok(if index & 31 < 16 {
            Variable::Local(index & 15)
        } else {
            Variable::Global(index & 15)
        })
    } else {
        Ok(Variable::Controller(match index {
            0..=0x3f => Controller::Paired(index & 31),
            0x80 | 0x81 => Controller::PitchBend,
            0x84 | 0x85 => Controller::Surround,
            0x82 | 0xa0 => Controller::Lfo,
            _ => bail!("macro controller register {index} is not implemented"),
        }))
    }
}

pub fn programs(
    bank: &Bank<'_>,
    roots: impl IntoIterator<Item = u16>,
    sustains: &parameters::Sustains,
) -> Result<Resources> {
    let mut pending: Vec<_> = roots.into_iter().collect();
    let mut resources = Resources {
        programs: BTreeMap::new(),
        samples: BTreeMap::new(),
    };
    while let Some(id) = pending.pop() {
        if resources.programs.contains_key(&id) {
            continue;
        }
        let mut program = Vec::new();
        for instruction in instructions(bank, id, sustains)? {
            let command = instruction?;
            if let Some((target, _, link)) = command.program_target()
                && (matches!(link, data::Link::Jump)
                    || bank.object(ObjectKind::Macro, target).is_ok())
            {
                pending.push(target);
            }
            if let Command::StartSample { sample } = command
                && let std::collections::btree_map::Entry::Vacant(entry) =
                    resources.samples.entry(sample)
            {
                entry.insert(bank.sample(sample)?.into());
            }
            program.push(command);
        }
        resources.programs.insert(id, program);
    }
    resources.validate()?;
    Ok(resources)
}

/// Decode in order so an invalid earlier dependency still reports first.
fn instructions<'a>(
    bank: &'a Bank<'_>,
    id: u16,
    sustains: &'a crate::cook::parameters::Sustains,
) -> Result<impl Iterator<Item = Result<Command>> + 'a> {
    let bytes = bank.object(ObjectKind::Macro, id)?;
    ensure!(
        !bytes.is_empty() && bytes.len().is_multiple_of(8) && bytes.len() <= 65536 * 8,
        "invalid instrument {id} length"
    );
    Ok(bytes
        .as_chunks::<8>()
        .0
        .iter()
        .enumerate()
        .map(move |(pc, bytes)| {
            command(bank, read::u32(bytes, 0)?, read::u32(bytes, 4)?, sustains)
                .with_context(|| format!("instrument {id}, instruction {pc}"))
        }))
}

pub(crate) fn command(
    bank: &Bank<'_>,
    a: u32,
    b: u32,
    sustains: &parameters::Sustains,
) -> Result<Command> {
    // The byte offsets below are positions in the eight-byte bank instruction.
    // Depending on the opcode, an adjacent pair may encode a little-endian word.
    let [dispatch, p1, p2, p3] = a.to_le_bytes();
    let [p4, p5, p6, p7] = b.to_le_bytes();
    let opcode = dispatch & 0x7f; // The dispatch byte reserves its high bit.
    let object = u16::from_le_bytes([p1, p2]);
    let program = u16::from_le_bytes([p2, p3]);
    let instruction = usize::from(b as u16);
    let duration = u16::from_le_bytes([p6, p7]);
    let milliseconds = p5 & 1 != 0;
    let from_start = p4 & 1 != 0;
    let key_off = p1 & 1 != 0;
    let random = p2 & 1 != 0;
    let sample_end = p3 & 1 != 0;
    Ok(match opcode {
        0 => Op::End,
        0x04 | 0x07 => {
            let time = (duration != u16::MAX).then_some(duration);
            let milliseconds = opcode == 7 || milliseconds;
            if random {
                ensure!(
                    milliseconds && !from_start,
                    "random waits require relative milliseconds"
                );
                Op::RandomWait(duration, key_off, sample_end)
            } else if milliseconds {
                Op::Wait(time, from_start, key_off, sample_end)
            } else {
                ensure!(
                    !from_start,
                    "absolute beat waits require the global synthesizer clock"
                );
                Op::BeatWait(time, key_off, sample_end)
            }
        }
        0x05 if random => Op::RandomLoop(instruction, duration, key_off, sample_end),
        0x05 => Op::Loop(instruction, duration, key_off, sample_end),
        0x06 => Op::Jump(program, instruction),
        0x08 => Op::SpawnMacro(program, b as u16, p1 as i8, p6, p7),
        0x0c => {
            let bytes = bank.object(ObjectKind::Table, object)?;
            Op::Envelope(if p3 == 0 {
                Envelope::Ordinary(parameters::ordinary(bytes)?)
            } else {
                Envelope::Dls(parameters::dls(bytes, sustains)?)
            })
        }
        0x0d | 0x0f | 0x14 => {
            let curve_id = u16::from_le_bytes([p3, p4]);
            let curve = if curve_id == u16::MAX {
                None
            } else {
                match bank.volume_curve(curve_id) {
                    Ok(values) => Some(VolumeCurve(values.try_into()?)),
                    Err(error) if error.downcast_ref::<MissingObject>().is_some() => None,
                    Err(error) => return Err(error),
                }
            };
            if opcode == 0x0d {
                Op::SetVolume(p1, p2, curve, p5 != 0)
            } else {
                ensure!(milliseconds, "beat-based volume fades are not implemented");
                Op::FadeVolume(p1, p2, curve, duration, opcode == 0x14)
            }
        }
        0x0e => Op::PanRamp(Axis::Pan, p1, p4 as i8, program),
        0x15 => Op::PanRamp(Axis::Surround, p1, p4 as i8, program),
        // An invalid sample handle leaves the existing voice unchanged.
        0x10 if object == u16::MAX => Op::Noop,
        0x10 => {
            let format = bank.sample_format(object)?;
            ensure!(format == 0, "unsupported instrument sample format {format}");
            // ADPCM decoding begins at its first predictor block; byte offsets
            // in this operation do not select a different playback position.
            Op::StartSample(object)
        }
        0x11 => Op::StopSample,
        0x12 => Op::Release,
        0x13 => Op::RandomBranch(p1, program, instruction),
        0x17 => Op::RandomNote(p1, p3, p2 as i8, p4 != 0, p5 != 0),
        0x18 | 0x19 => {
            let offset = opcode == 0x18;
            let name = if offset { "pitch-offset" } else { "SetNote" };
            ensure!(
                duration == 0 || milliseconds,
                "beat-based {name} waits are not implemented"
            );
            if offset {
                Op::PitchOffset(p3 != 0, p1 as i8, p2 as i8, duration, from_start)
            } else {
                Op::SetNote(p1 & 127, p2 as i8, duration, from_start)
            }
        }
        0x1c => {
            let semitones = p1 as i8;
            let cents = p2 as i8;
            let (depth, reverse) = if duration == 0 {
                (0, false)
            } else {
                ensure!(milliseconds, "beat-based vibrato is not implemented");
                let reverse = semitones < 0 || semitones == 0 && cents < 0;
                let (semitones, cents) = if reverse {
                    (semitones.unsigned_abs(), cents.unsigned_abs())
                } else if cents < 0 {
                    ((semitones - 1) as u8, (100 - i16::from(cents)) as u8)
                } else {
                    (semitones as u8, cents as u8)
                };
                (
                    u16::from(semitones) * 256 + u16::from(cents) * 256 / 100,
                    reverse,
                )
            };
            Op::Vibrato(duration, depth, reverse, p3 & 3 != 0)
        }
        0x1d | 0x1e => {
            ensure!(p5 == 1 && p4 == 0, "unsupported pitch-sweep wait");
            let slot = if opcode == 0x1d {
                data::SweepSlot::First
            } else {
                data::SweepSlot::Second
            };
            Op::PitchSweep(slot, program as i16, p1, duration)
        }
        0x20 => {
            let bytes = bank.pitch_envelope(object)?;
            Op::PitchEnvelope(
                parameters::timing(bytes)?,
                parameters::pitch_sustain(bytes, sustains)?,
                data::pitch_depth(p4 as i8, p5 as i8),
            )
        }
        0x21 => Op::ScaleVolume(p3 != 0, object),
        0x22 => Op::ModulationDepth(p1 as i8, p2 as i8),
        0x23 => Op::Tremolo(object, b as u16),
        0x28 | 0x29 => match (opcode, p1) {
            (0x28, 0) => Op::KeyOffTrap(program, instruction),
            (0x28, 2) => Op::MessageTrap(program, instruction),
            (0x29, 0) => Op::ClearKeyOffTrap,
            (0x29, 2) => Op::ClearMessageTrap,
            _ => bail!("unsupported instrument trap slot {p1}"),
        },
        0x2a => {
            let target = if p1 != 0 {
                data::MessageTarget::Handle(variable(0, p4)?)
            } else {
                ensure!(
                    program != u16::MAX,
                    "host message callbacks are not implemented"
                );
                data::MessageTarget::Macro(program)
            };
            Op::SendMessage(target, variable(0, p5)?)
        }
        0x2b => Op::ReceiveMessage(variable(0, p1)?),
        0x2c => Op::VoiceHandle(variable(0, p1)?, p2 != 0),
        0x30 => Op::AddAge(program as i16),
        0x31 => Op::SetAge(program),
        0x36 => Op::Priority(p1),
        0x38 => Op::AgePeriod(b),
        0x40..=0x4c => {
            let scale = data::signed_fraction(
                i32::from(program as i16) * 65536 / 100,
                i32::from(p6 as i8) * 256 / 100,
            );
            ensure!(p4 == 0, "combined controller selectors are not implemented");
            if p5 != 0 {
                let target = match opcode {
                    0x40 => ControlTarget::Volume,
                    0x41 => ControlTarget::Pan,
                    0x46 => ControlTarget::PostAuxiliaryA,
                    0x47 => ControlTarget::SurroundPan,
                    0x4a => ControlTarget::PreAuxiliaryA,
                    0x4b => ControlTarget::PreAuxiliaryB,
                    0x4c => ControlTarget::PostAuxiliaryB,
                    opcode => bail!("unsupported variable selector destination {opcode:#04x}"),
                };
                let source = if scale == 0 {
                    Operand::Constant(0)
                } else {
                    Operand::Variable(variable(0, p1)?)
                };
                Op::SelectControl(target, source, scale)
            } else {
                let input = match (opcode, p1, scale) {
                    (0x49, _, 0) => data::TremoloInput::Zero,
                    (0x49, 130, 65536) => data::TremoloInput::Lfo,
                    _ => bail!("unsupported controller selector"),
                };
                Op::TremoloInput(input)
            }
        }
        0x50 => {
            ensure!(
                p1 == 0 && b == 0,
                "only LFO 0 with default phase is implemented"
            );
            Op::Lfo(program)
        }
        0x58 => Op::VolumeCurve(p1 != 0, p2 != 0),
        0x59 => Op::ExclusiveGroup(p1, p2 != 0),
        0x5a => {
            let mode = match p1 {
                0 => Interpolation::Polyphase,
                1 => Interpolation::Linear,
                2 => Interpolation::Direct,
                _ => bail!("unsupported interpolation mode"),
            };
            ensure!(p2 < 4, "invalid interpolation coefficients");
            Op::Interpolation(mode, p2)
        }
        0x60..=0x64 => {
            let arithmetic = match opcode {
                0x61 => Arithmetic::Subtract,
                0x62 => Arithmetic::Multiply,
                0x63 => Arithmetic::Divide,
                _ => Arithmetic::Add,
            };
            Op::Calculate(
                variable(p1, p2)?,
                arithmetic,
                variable(p3, p4)?,
                if opcode == 0x64 {
                    Operand::Constant((b >> 8) as i16)
                } else {
                    Operand::Variable(variable(p5, p6)?)
                },
            )
        }
        0x65 => Op::SetVariable(variable(p1, p2)?, b as i16),
        0x70 | 0x71 => {
            let comparison = if opcode == 0x70 {
                Comparison::Equal
            } else {
                Comparison::Less
            };
            Op::Branch(
                comparison,
                variable(p1, p2)?,
                variable(p3, p4)?,
                p5 != 0,
                usize::from(duration),
            )
        }
        opcode => bail!("unsupported instrument opcode {opcode:#04x}"),
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cook::{
        parameters::test_sustains as sustains,
        tests::{expect_program, sources},
    };
    use crate::fixtures::expect_error;
    use serde_json::json;

    use crate::cook::tests::{Instruction, compile, macro_pool, test_bank};
    fn decode(a: u32, b: u32) -> Result<Command> {
        command(&test_bank(&[], &[])?, a, b, &sustains())
    }

    /// Program 8 has two instructions. Test the final legal entry and the
    /// following out-of-range entry together. Program 9 is intentionally absent.
    #[track_caller]
    fn dependency<const N: usize>(
        code: impl Fn(u32) -> [Instruction; N],
        expected: serde_json::Value,
    ) {
        let compile = |entry| {
            let pool = macro_pool(&[(7, &code(entry)), (8, &[(0, 0); 2])]);
            programs(&test_bank(&pool, &[])?, [7], &sustains())
        };
        let compiled = compile(1).unwrap();
        assert_eq!(
            compiled.programs.keys().copied().collect::<Vec<_>>(),
            [7, 8]
        );
        expect_program(&compiled.programs[&7], expected);
        assert!(compile(2).is_err(), "accepted an invalid entry point");
    }

    #[test]
    fn unsupported_commands_report_their_source_location() -> Result<()> {
        let code = [(0x00ffff10, 0), (4, 10 << 16 | 1), (0, 0)];
        let pool = macro_pool(&[(7, &code)]);
        let bank = test_bank(&pool, &[])?;
        let error = programs(&bank, [7], &sustains())
            .err()
            .expect("absolute beat wait accepted");
        let message = format!("{error:#}");
        assert!(message.contains("instrument 7, instruction 1"));
        assert!(message.contains("absolute beat waits require the global synthesizer clock"));
        for (a, b) in [(0x4b, 0x101), (0x42, 0x100)] {
            assert!(
                command(&bank, a, b, &sustains()).is_err(),
                "unsupported {a:#x}, {b:#x}"
            );
        }
        assert!(programs(&bank, [], &sustains()).is_err());
        Ok(())
    }

    #[test]
    fn modulation_commands_lower_depth_phase_and_constant_inputs() -> Result<()> {
        for (semitones, cents, expected_depth, expected_reverse) in [
            (0i8, 10i8, 25, false),
            (0, -10, 25, true),
            (3, -99, 1021, false),
            (-3, -99, 1021, true),
            (-3, 99, 1021, true),
            (-128, -128, 33095, true),
            (127, -128, 32839, false),
            (1, -128, 583, false),
            (1, -1, 258, false),
            (100, 99, 25853, false),
        ] {
            let a = 2 << 24 | u32::from(cents as u8) << 16 | u32::from(semitones as u8) << 8 | 0x1c;
            let b = 200 << 16 | 1 << 8;
            let expected = Command::Vibrato {
                period_ms: 200,
                depth_8: expected_depth,
                reverse: expected_reverse,
                scale_by_modulation: true,
            };
            assert_eq!(decode(a, b)?, expected, "{semitones}, {cents}");
        }
        for (word, expected) in [
            (0x0000_3249, data::TremoloInput::Zero),
            (0x0000_ff49, data::TremoloInput::Zero),
            (0x0064_8249, data::TremoloInput::Lfo),
        ] {
            assert_eq!(
                decode(word, 0)?,
                Command::TremoloInput { input: expected },
                "{word:#x}"
            );
        }
        assert!(decode(0x0064_3249, 0).is_err());
        assert!(decode(0x0000_3249, 1).is_err());
        Ok(())
    }

    #[test]
    fn volume_curves_lower_for_set_and_both_fades() -> Result<()> {
        let mut pool = [0u32, 16, 0, 0, 136, 88 << 16]
            .into_iter()
            .flat_map(u32::to_be_bytes)
            .collect::<Vec<_>>();
        let levels = std::array::from_fn(|i| 255 - i as u8);
        pool.extend_from_slice(&levels);
        pool.extend_from_slice(&u32::MAX.to_be_bytes());
        let bank = test_bank(&pool, &[])?;
        let curve = Some(VolumeCurve(levels));
        let set = Command::SetVolume {
            factor: 50,
            offset: 3,
            curve,
            from_velocity: true,
        };
        let fade = |from_silence| Command::FadeVolume {
            factor: 50,
            offset: 3,
            curve,
            milliseconds: 10000,
            from_silence,
        };
        for (opcode, expected) in [(0x0d, set), (0x0f, fade(false)), (0x14, fade(true))] {
            let a = 88 << 24 | 3 << 16 | 50 << 8 | opcode;
            let b = 10000 << 16 | 1 << 8;
            assert_eq!(
                command(&bank, a, b, &sustains())?,
                expected,
                "opcode {opcode:#x}"
            );
            if opcode != 0x0d {
                assert!(command(&bank, a, b & !0x100, &sustains()).is_err());
            }
        }
        assert!(matches!(
            command(&bank, 89 << 24 | 0x0d, 0, &sustains())?,
            Command::SetVolume { curve: None, .. }
        ));
        pool.truncate(144);
        pool[16..20].copy_from_slice(&128u32.to_be_bytes());
        pool.extend_from_slice(&u32::MAX.to_be_bytes());
        let truncated = test_bank(&pool, &[])?;
        assert!(command(&truncated, 88 << 24 | 0x0d, 0, &sustains()).is_err());
        Ok(())
    }

    #[test]
    fn pan_ramps_decode_signed_deltas_and_both_axes() -> Result<()> {
        for (code, axis) in [(0x0e, Axis::Pan), (0x15, Axis::Surround)] {
            let expected = Command::PanRamp {
                axis,
                initial: 98,
                delta: -68,
                milliseconds: 15000,
            };
            assert_eq!(decode(15000 << 16 | 98 << 8 | code, 0xbc)?, expected);
        }
        Ok(())
    }

    #[test]
    fn random_operands_lower_and_missing_conditional_targets_remain_legal() -> Result<()> {
        let mut code = [
            (8 << 16 | 118 << 8 | 0x13, 9),
            (66 << 24 | 0xf9 << 16 | 53 << 8 | 0x17, 0x0101),
            (0x01010105, 5 << 16 | 3),
            (0, 0),
        ];
        let compiled = compile(7, &code)?;
        assert_eq!(compiled.programs.len(), 1);
        expect_program(
            &compiled.programs[&7],
            json!([
                {"operation":"random_branch", "minimum":118, "program":8, "instruction":9},
                {"operation":"random_note", "low":53, "high":66, "cents":-7,
                 "relative":true, "random_cents":true},
                {"operation":"random_loop", "instruction":3, "count":5,
                 "key_off":true, "sample_end":true},
                {"operation":"end"}
            ]),
        );
        code[0].0 = 7 << 16 | 118 << 8 | 0x13;
        let error = compile(7, &code)
            .err()
            .expect("out-of-range target accepted");
        let message = format!("{error:#}");
        assert!(message.contains("instrument 7 instruction 0"));
        assert!(message.contains("instrument conditional target is out of bounds"));
        Ok(())
    }

    #[test]
    fn handle_messages_lower_selectors_and_optional_trap_dependencies() -> Result<()> {
        dependency(
            |entry| {
                [
                    (8 << 16 | 2 << 8 | 0x28, entry),
                    (9 << 16 | 2 << 8 | 0x28, 0xffff_ffff),
                    (7 << 16 | 0xf1 << 8 | 0xac, 0),
                    (0xff << 8 | 0x2b, 0),
                    (0xff << 8 | 0x2a, 0xe1 << 8 | 0xf2),
                    (123 << 16 | 0x2a, 0xf0 << 8),
                    (2 << 8 | 0x29, 0),
                    (0, 0),
                ]
            },
            json!([
                {"operation":"message_trap", "program":8, "instruction":1},
                {"operation":"message_trap", "program":9, "instruction":65535},
                {"operation":"voice_handle", "destination":{"global":1}, "child":true},
                {"operation":"receive_message", "destination":{"global":15}},
                {"operation":"send_message", "target":{"handle":{"global":2}}, "value":{"local":1}},
                {"operation":"send_message", "target":{"macro":123}, "value":{"global":0}},
                {"operation":"clear_message_trap"},
                {"operation":"end"}
            ]),
        );
        expect_error(decode(0xffff_002a, 0), "host message");
        assert!(decode(0x128, 0).is_err());
        Ok(())
    }

    #[test]
    fn child_macros_keep_operands_entry_points_and_optional_dependency_closure() {
        dependency(
            |entry| {
                [
                    (8 << 16 | 0x81 << 8 | 0x88, 3 << 24 | 17 << 16 | entry),
                    (9 << 16 | 127 << 8 | 8, 255 << 24 | 255 << 16 | 65535),
                    (0, 0),
                ]
            },
            json!([
                {"operation":"spawn_macro", "program":8, "instruction":1,
                 "key_offset":-127, "priority":17, "max_voices":3},
                {"operation":"spawn_macro", "program":9, "instruction":65535,
                 "key_offset":127, "priority":255, "max_voices":255},
                {"operation":"end"}
            ]),
        );
    }

    #[test]
    fn variable_commands_compile_signed_register_operations() -> Result<()> {
        use crate::fixtures::set;
        use Variable::{Controller as Register, Global};
        assert_eq!(decode(0xf1 << 16 | 0x65, 0xfffe)?, set(Global(1), -2));
        for (opcode, operation) in [
            (0x60, "add"),
            (0x61, "subtract"),
            (0x62, "multiply"),
            (0x63, "divide"),
        ] {
            let command = decode(2 << 16 | opcode, 0x11 << 16 | 1)?;
            let Command::Calculate {
                operation: actual, ..
            } = command
            else {
                panic!("expected calculation")
            };
            assert_eq!(serde_json::to_value(actual)?, operation);
            expect_program(
                &[command],
                json!([{
                    "operation":"calculate", "arithmetic":operation, "destination":{"local":2},
                    "left":{"local":1}, "right":{"variable":{"global":1}}
                }]),
            );
        }
        let add = decode(0x22 << 16 | 0x64, 0xfff9 << 8 | 0x10)?;
        let branch = decode(0x11 << 16 | 0x71, 5 << 16 | 1 << 8 | 2)?;
        expect_program(
            &[add, branch],
            json!([
                {"operation":"calculate", "arithmetic":"add", "destination":{"local":2},
                 "left":{"global":0}, "right":{"constant":-7}},
                {"operation":"branch", "comparison":"less", "left":{"global":1},
                 "right":{"local":2}, "invert":true, "instruction":5}
            ]),
        );
        for index in 0u8..64 {
            let command = decode(u32::from(index) << 16 | 1 << 8 | 0x65, 7001)?;
            let pair = index & 31;
            assert_eq!(command, set(Register(Controller::Paired(pair)), 7001));
            let resources = Resources {
                programs: BTreeMap::from([(1, vec![command])]),
                samples: BTreeMap::new(),
            };
            assert_eq!(resources.validate().is_ok(), pair != 6, "index {index}");
        }
        for (selectors, expected) in [
            ([0x80, 0x81], Controller::PitchBend),
            ([0x84, 0x85], Controller::Surround),
            ([0x82, 0xa0], Controller::Lfo),
        ] {
            for selector in selectors {
                assert_eq!(
                    serde_json::to_value(variable(1, selector)?)?,
                    serde_json::to_value(Register(expected))?
                );
            }
        }
        assert!(decode(0x83 << 16 | 1 << 8 | 0x65, 3).is_err());
        Ok(())
    }

    #[test]
    fn sample_starts_ignore_adpcm_offsets_and_reject_unsupported_formats() -> Result<()> {
        for format in [0, 1, 2] {
            let mut samples = [0; 36];
            samples[..2].copy_from_slice(&7u16.to_be_bytes());
            samples[16] = format;
            samples[32..].copy_from_slice(&u32::MAX.to_be_bytes());
            let bank = test_bank(&[], &samples)?;
            for mode in [0, 1, 2, 255] {
                for offset in [0, 1, u32::MAX] {
                    let result = command(&bank, mode << 24 | 7 << 8 | 0x10, offset, &sustains());
                    if format == 0 {
                        assert!(matches!(result?, Command::StartSample { sample: 7 }));
                    } else {
                        assert!(result.unwrap_err().to_string().contains("sample format"));
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn invalid_sample_noop_ignores_offsets_without_removing_branch_slots() -> Result<()> {
        for mode in [0, 1, 2, 255] {
            let code = [
                (mode << 24 | 0x00ffff10, u32::MAX),
                (7 << 16 | 0x06, 3), // Skip the second no-op.
                (0x00ffff10, 0),
                (0, 0),
            ];
            let compiled = compile(7, &code)?;
            assert!(compiled.samples.is_empty());
            expect_program(
                &compiled.programs[&7],
                json!([
                    {"operation":"noop"},
                    {"operation":"jump", "program":7, "instruction":3},
                    {"operation":"noop"},
                    {"operation":"end"}
                ]),
            );
        }
        Ok(())
    }

    fn sound_notes(bank: &Bank<'_>, id: u16) -> Result<Vec<data::Note>> {
        let sound = bank.sound(id)?;
        crate::cook::instrument::resolve(
            bank,
            crate::cook::bank::Page {
                object: sound.object,
                priority: sound.priority,
                max_voices: sound.max_voices,
            },
            sound.key,
            sound.volume,
            sound.pan,
        )
    }

    fn sound_commands(bank: &Bank<'_>, sound: u16, program: u16) -> Result<Vec<Command>> {
        let voices = sound_notes(bank, sound)?;
        assert!(voices.iter().any(|voice| voice.macro_id == program));
        instructions(bank, program, &sustains())?.collect()
    }

    #[test]
    #[ignore = "requires original se.snd; command and sound-route checks only, no samples or playback"]
    fn looping_sounds_repeat_their_existing_interpolation_selection() -> Result<()> {
        let bytes = std::fs::read(sources().join("se.snd"))?;
        let bank = Bank::parse(&bytes)?;
        for (sound, program, selection, loop_at) in [
            (398, 444, 3, 11),
            (256, 525, 4, 9),
            (256, 526, 3, 9),
            (177, 831, 3, 9),
            (385, 831, 3, 9),
            (280, 849, 4, 7),
        ] {
            let commands = sound_commands(&bank, sound, program)?;
            assert!(
                matches!(commands[loop_at], Command::Loop { instruction, count, .. }
                if instruction <= selection && count > 0)
            );
            assert!(matches!(
                commands[selection],
                Command::Interpolation {
                    mode: crate::data::Interpolation::Polyphase,
                    coefficients: 2,
                }
            ));
            let retained = &commands[selection + 1..loop_at];
            assert!(
                retained
                    .iter()
                    .any(|op| matches!(op, Command::StartSample { .. }))
            );
            assert!(
                !retained
                    .iter()
                    .any(|op| matches!(op, Command::StopSample | Command::Interpolation { .. }))
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires extracted retail sound banks; command lowering only, no samples or audio output"]
    fn signed_vibratos_lower_on_their_sound_entry_routes() -> Result<()> {
        let root = sources();
        for (file, sound, program, period, depth, reverse, scaled) in [
            ("se_ev07.snd", 500, 281, 200, 25, true, true),
            ("se.snd", 416, 486, 45, 1021, false, false),
        ] {
            let bytes = std::fs::read(root.join(file))?;
            let bank = Bank::parse(&bytes)?;
            let commands = sound_commands(&bank, sound, program)?;
            assert!(
                matches!(commands[5], Command::Vibrato { period_ms, depth_8, reverse: phase, scale_by_modulation }
                    if (period_ms, depth_8, phase, scale_by_modulation) == (period, depth, reverse, scaled))
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires original se.snd; parses commands without samples or audio output"]
    fn volume_curve_program_lowers_completely() -> Result<()> {
        let bytes = std::fs::read(sources().join("se.snd"))?;
        let bank = Bank::parse(&bytes)?;
        for id in [178, 387] {
            assert_eq!(bank.sound(id)?.object, 840);
        }
        let commands = instructions(&bank, 840, &sustains())?.collect::<Result<Vec<_>>>()?;
        let Command::FadeVolume {
            curve: Some(curve),
            factor: 50,
            milliseconds: 10000,
            ..
        } = commands[12]
        else {
            panic!("missing authored custom fade");
        };
        assert_eq!(&curve.0[..8], &[184, 11, 136, 19, 153, 9, 244, 1]);
        assert!(matches!(
            commands[10],
            Command::KeyOffTrap {
                instruction: 22,
                ..
            }
        ));
        assert!(matches!(
            commands[11],
            Command::Wait {
                milliseconds: None,
                key_off: true,
                ..
            }
        ));
        Ok(())
    }

    #[test]
    #[ignore = "requires extracted retail sound banks; no audio output"]
    fn field_sound_programs_compile_completely() -> Result<()> {
        use std::fs;
        let sources = sources();
        let mut sounds = 0;
        let mut commands = 0;
        let resident_bytes = fs::read(sources.join("se.snd"))?;
        let resident = Bank::parse(&resident_bytes)?;
        let instrument_bytes = fs::read(sources.join("inst.snd"))?;
        let instruments = Bank::parse(&instrument_bytes)?;
        for source in std::iter::once("se.snd".to_string())
            .chain((0..8).map(|index| format!("se_ev{index:02}.snd")))
        {
            let bytes = fs::read(sources.join(&source))?;
            let mut bank = Bank::parse(&bytes)?;
            bank.inherit_objects(&resident);
            bank.inherit_objects(&instruments);
            bank.inherit_samples(&instruments);
            bank.inherit_samples(&resident);
            for id in bank.sound_ids() {
                let notes = sound_notes(&bank, id)?;
                let compiled = programs(
                    &bank,
                    notes.into_iter().map(|note| note.macro_id),
                    &sustains(),
                )
                .with_context(|| format!("{source} sound {id}"))?;
                commands += compiled.programs.values().map(Vec::len).sum::<usize>();
                sounds += 1;
            }
        }
        ensure!(sounds > 0 && commands > 0, "sound corpus is empty");
        println!("Compiled {commands} commands in {sounds} field sound declarations");
        Ok(())
    }
}
