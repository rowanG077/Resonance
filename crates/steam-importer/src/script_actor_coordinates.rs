//! Normalize the coordinate systems used by actor and particle scripts.
//! Geometry and animation already reflect Steam's model Z axis. Ordinary
//! actor tilts use that model basis too. World position and heading do not.
use crate::{script::arguments, script_audio::Script};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use symphonia_script::{NativeCall, Op};

const RESULT: u16 = 0x20;

pub(super) fn normalize(script: &mut Script) -> Result<()> {
    let program = &script.program;
    let mut known = BTreeMap::new();
    for native in [
        NativeCall::GetActorProperty,
        NativeCall::SetActorProperty,
        NativeCall::SetEffectProperty,
    ] {
        known.extend(script.known(native)?);
    }
    if known.is_empty() {
        return Ok(());
    }
    let mut replacements = BTreeMap::new();
    for call in arguments::read(script) {
        let pc = call.pc;
        let Some(values) = known.get(&pc) else {
            continue;
        };
        let property = values[1];
        if call.native == NativeCall::SetEffectProperty {
            // Steam swaps Y and Z for world quads before applying rotations
            // (TOS.exe 0x4dad4a). Keep camera sprites in their local basis.
            if property == Some(symphonia_constants::EffectProperty::Orientation.into())
                && values[2] == Some(0)
            {
                let end = call.arguments.context("missing sprite orientation")?[2]
                    .end
                    .context("missing sprite orientation expression")?;
                ensure!(
                    program.instruction(end - 1) == Some((Op::Push(0), end)),
                    "expected a literal world orientation at {pc:#x}"
                );
                replacements.insert(end - 1, vec![2]);
            }
            continue;
        }
        // The wing controllers use the same local spine attachment angles
        // as GameCube and automatic flight (-180, -90). Reflecting the
        // scripted tilt a second time turns the feather fan upside down.
        if matches!(values[0], Some(90021..=90026 | 90030)) {
            continue;
        }
        let setter = call.native == NativeCall::SetActorProperty;
        let arguments = call
            .arguments
            .context("actor property arguments cross a branch")?;
        if !matches!(property, None | Some(35 | 36)) {
            continue;
        }
        let argument = arguments[1].pc;
        let origin = &arguments[1].expression;
        let factor = if property.is_some() {
            vec![0x00ff]
        } else {
            let source = origin
                .as_ref()
                .with_context(|| format!("actor property at PC {pc:#x} is not a pure expression"))?
                .words
                .clone();
            // 1 - 2 * (property == 35 || property == 36).
            let mut code = vec![1];
            code.extend_from_slice(&source);
            code.extend([35, 0x3020]);
            code.extend(source);
            code.extend([36, 0x3020, 0x3027, 2, 0x3033, 0x3032]);
            code
        };
        // Keep a return-cell reference and the sampled reflection
        // factor below subsequent source expressions. No source
        // memory or expression register is used as scratch.
        let mut code = vec![0x4000, 0, 0x1200, RESULT];
        code.extend_from_slice(&factor);
        if setter {
            code.extend_from_slice(&factor);
        }
        ensure!(
            replacements.insert(argument, code).is_none(),
            "actor property argument has conflicting owners"
        );
        if setter {
            let value_arg = arguments[2].pc;
            let value_origin = &arguments[2].expression;
            let end = arguments[2].end;
            // A following expression-end immediately replaces
            // the argument expression with the native return.
            // In that case even an impure source value needs no
            // replay: reflect its existing scalar exactly once.
            let next = program.instruction(pc).unwrap().1;
            let expression_discarded =
                matches!(program.instruction(next), Some((Op::Calculate(0), _)));
            let original = value_origin.as_ref().map(|v| &v.words);
            ensure!(
                original.is_some() || expression_discarded,
                "actor tilt value at PC {pc:#x} is not a pure expression and its expression remains live"
            );
            let end = end.context("actor tilt value has no expression end")?;
            ensure!(
                program.instruction(end) == Some((Op::Calculate(0), value_arg)),
                "actor tilt value is not adjacent to its argument"
            );
            ensure!(
                replacements.insert(end, vec![0x3033, 0x3000]).is_none(),
                "actor tilt expression has conflicting owners"
            );
            let mut code = vec![0x4000];
            if let Some(original) = original {
                code.extend_from_slice(original);
                code.push(0x3000);
            }
            ensure!(
                replacements.insert(value_arg, code).is_none(),
                "actor tilt argument has conflicting owners"
            );
        }
        // Return the source-basis previous value both on the
        // value stack and in the VM's implicit return cell.
        replacements.insert(
            pc,
            vec![0x2000 | call.native as u16, 0x3033, 0x3010, 0x3031],
        );
    }
    script.apply(replacements)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use symphonia_script::{Program, Width};
    use symphonia_script_vm::{Host, Memory, NativeBindings, NativeResult, RunEvent, Vm};

    fn normalize(bytes: &[u8]) -> Result<Vec<u8>> {
        let mut script = Script::read(bytes)?;
        super::normalize(&mut script)?;
        Ok(script.analysis.data.to_vec())
    }

    #[derive(Default)]
    struct ActorHost {
        value: i32,
        calls: Vec<Vec<i32>>,
        session_reads: usize,
        random_reads: usize,
    }
    impl Host for ActorHost {
        const NATIVES: NativeBindings<Self> = NativeBindings::<Self>::new()
            .register(
                NativeCall::SetActorProperty as u8,
                3,
                true,
                |host, args, _| {
                    host.calls.push(args.to_vec());
                    let old = std::mem::replace(&mut host.value, args[2]);
                    Ok(NativeResult::Continue(Some(old)))
                },
            )
            .register(
                NativeCall::GetActorProperty as u8,
                2,
                true,
                |host, args, _| {
                    host.calls.push(args.to_vec());
                    Ok(NativeResult::Continue(Some(host.value)))
                },
            )
            .register(NativeCall::ConfigureSession as u8, 2, true, |host, _, _| {
                host.session_reads += 1;
                Ok(NativeResult::Continue(Some(3)))
            })
            .register(NativeCall::RandomMod as u8, 1, true, |host, _, _| {
                host.random_reads += 1;
                Ok(NativeResult::Continue(Some(4)))
            });
    }
    fn fixture(code: Vec<u16>) -> Vec<u8> {
        [4u16, 0, 0, 0]
            .into_iter()
            .chain(code)
            .flat_map(u16::to_be_bytes)
            .collect()
    }
    fn run(code: Vec<u16>, property: i32, old: i32) -> Result<(ActorHost, Memory, Vm)> {
        let bytes = normalize(&fixture(code))?;
        let program = Arc::new(Program::decode_utf8(&bytes)?);
        let mut vm = Vm::new(program.clone(), program.entry())?;
        let mut memory = Memory::default();
        memory.write(0x100, Width::S32, 1234)?;
        memory.write(0x104, Width::S32, property)?;
        memory.write(0x108, Width::S32, -75)?;
        let mut host = ActorHost {
            value: old,
            ..Default::default()
        };
        assert_eq!(
            vm.run(&mut host, &mut memory, 1000)?.event,
            RunEvent::Halted
        );
        Ok((host, memory, vm))
    }
    fn source(set: bool, dynamic: bool, property: u16) -> Vec<u16> {
        let mut code = vec![
            99, 0x3000, 0x4000, // pending outer native argument
            0x1200, 0x100, // pending outer assignment reference
            7, 0x3000, 0x4000,
        ];
        if dynamic {
            code.extend([0x1200, 0x104]);
        } else {
            code.push(property);
        }
        code.extend([0x3000, 0x4000]);
        if set {
            code.extend([0x1200, 0x108, 1, 0x3033, 0x3000, 0x4000]);
        }
        code.extend([if set { 0x201d } else { 0x201c }, 0x20ff]);
        code
    }
    #[test]
    fn reflected_setter_preserves_source_return_expression_and_caller_stacks() -> Result<()> {
        for dynamic in [false, true] {
            for property in [35, 36, 8] {
                let reflected = matches!(property, 35 | 36);
                let (host, memory, vm) =
                    run(source(true, dynamic, property), i32::from(property), 12)?;
                assert_eq!(
                    host.calls,
                    [vec![
                        7,
                        i32::from(property),
                        if reflected { 75 } else { -75 }
                    ]]
                );
                assert_eq!(host.value, if reflected { 75 } else { -75 });
                assert_eq!(
                    memory.read(RESULT, Width::S32)?,
                    if reflected { -12 } else { 12 }
                );
                assert_eq!(memory.read(0x100, Width::S32)?, 1234);
                assert_eq!(memory.read(0x108, Width::S32)?, -75);
                assert_eq!(vm.expression(), Some(-75));
                assert_eq!((vm.value_depth(), vm.argument_depth()), (2, 1));
            }
        }
        Ok(())
    }
    #[test]
    fn reflected_getter_preserves_source_return_and_property_expression() -> Result<()> {
        for dynamic in [false, true] {
            for property in [35, 36, 8] {
                let (host, memory, vm) =
                    run(source(false, dynamic, property), i32::from(property), 75)?;
                assert_eq!(host.calls, [vec![7, i32::from(property)]]);
                assert_eq!(
                    memory.read(RESULT, Width::S32)?,
                    if matches!(property, 35 | 36) { -75 } else { 75 }
                );
                assert_eq!(vm.expression(), Some(i32::from(property)));
                assert_eq!(memory.read(0x100, Width::S32)?, 1234);
                assert_eq!((vm.value_depth(), vm.argument_depth()), (2, 1));
            }
        }
        Ok(())
    }
    #[test]
    fn known_noncoordinate_property_is_byte_identical() -> Result<()> {
        let bytes = fixture(source(true, false, 8));
        assert_eq!(normalize(&bytes)?, bytes);
        Ok(())
    }
    #[test]
    fn wing_attachment_keeps_its_scripted_tilt() -> Result<()> {
        let wing = 90021_u32;
        let mut code = vec![0x0200, wing as u16, (wing >> 16) as u16, 0x3000, 0x4000];
        code.extend([36, 0x3000, 0x4000]); // TiltY
        code.extend([0x00a6, 0x3000, 0x4000]); // -90
        code.extend([0x201d, 0x20ff]); // SetActorProperty, halt
        let bytes = fixture(code);
        assert_eq!(normalize(&bytes)?, bytes);
        Ok(())
    }
    #[test]
    fn impure_dynamic_property_is_rejected_without_repeating_side_effects() {
        let mut code = source(false, true, 35);
        let at = code.windows(2).position(|w| w == [0x1200, 0x104]).unwrap();
        code.insert(at + 2, 0x3001); // source property++ must never execute twice
        assert!(
            normalize(&fixture(code))
                .unwrap_err()
                .to_string()
                .contains("not a pure expression")
        );
    }
    #[test]
    fn native_value_is_sampled_once_before_coordinate_conversion() -> Result<()> {
        // Installed field270: ConfigureSession(11,0)*15%360.
        let mut code = source(true, false, 35);
        let start = code.windows(2).position(|w| w == [0x1200, 0x108]).unwrap();
        code.splice(
            start..start + 4,
            [
                11, 0x3000, 0x4000, 0, 0x3000, 0x4000, 0x206d, 15, 0x3033, 0x0100, 360, 0x3035,
            ],
        );
        let (host, memory, vm) = run(code, 35, 12)?;
        assert_eq!(host.session_reads, 1);
        assert_eq!(host.calls, [vec![7, 35, -45]]);
        assert_eq!(memory.read(RESULT, Width::S32)?, -12);
        assert_eq!(vm.expression(), Some(45));
        assert_eq!((vm.value_depth(), vm.argument_depth()), (2, 1));
        Ok(())
    }
    #[test]
    fn nested_native_value_with_discarded_expression_is_evaluated_once() -> Result<()> {
        // Installed field408: SetActorProperty(actor,35,
        // GetActorProperty(actor,35)+RandomMod(10)); expression-end.
        let mut code = source(true, false, 35);
        let start = code.windows(2).position(|w| w == [0x1200, 0x108]).unwrap();
        code.splice(
            start..start + 4,
            [
                7, 0x3000, 0x4000, 35, 0x3000, 0x4000, 0x201c, 10, 0x3000, 0x4000, 0x2065, 0x3031,
            ],
        );
        code.insert(code.len() - 1, 0x3000);
        let (host, memory, vm) = run(code, 35, 12)?;
        assert_eq!(host.random_reads, 1);
        assert_eq!(host.calls, [vec![7, 35], vec![7, 35, 8]]);
        assert_eq!(host.value, 8);
        assert_eq!(memory.read(RESULT, Width::S32)?, -12);
        assert_eq!(memory.read(0x100, Width::S32)?, 1234);
        assert_eq!(vm.expression(), Some(-12));
        assert_eq!((vm.value_depth(), vm.argument_depth()), (1, 1));
        Ok(())
    }
}
