//! Normalize the coordinate systems used by actor and particle scripts.
//! Geometry and animation already reflect Steam's model Z axis. Ordinary
//! actor tilts use that model basis too. World position and heading do not.
use super::Script;
use crate::prelude::*;
use symphonia_script::{NativeCall, Op};

const RESULT: u16 = 0x20;

pub(super) fn normalize(script: &mut Script) -> Result<()> {
    let program = &script.program;
    let natives = [
        NativeCall::GetActorProperty,
        NativeCall::SetActorProperty,
        NativeCall::SetEffectProperty,
    ];
    let mut replacements = BTreeMap::new();
    for call in script.resolved(&natives, None)? {
        let arguments = call
            .arguments
            .context("actor property arguments cross a branch")?;
        let pc = call.pc;
        let property = arguments[1].value;
        if call.native == NativeCall::SetEffectProperty {
            // Swap Y and Z for world quads before applying rotations.
            // Keep camera sprites in their local basis.
            if property == Some(symphonia_constants::EffectProperty::Orientation.into())
                && arguments[2].value == Some(0)
            {
                let end = arguments[2]
                    .end
                    .context("missing sprite orientation expression")?;
                requirements!("expected a literal world orientation at {pc:#x}" =>
                    program.instruction(end - 1) == Some((Op::Push(0), end))
                );
                replacements.insert(end - 1, vec![2]);
            }
            continue;
        }
        // The wing controllers use the same local spine attachment angles
        // as GameCube and automatic flight (-180, -90). Reflecting the
        // scripted tilt a second time turns the feather fan upside down.
        if matches!(arguments[0].value, Some(90021..=90026 | 90030)) {
            continue;
        }
        let setter = call.native == NativeCall::SetActorProperty;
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
        declare!(replacements, argument => code, "actor property argument has conflicting owners");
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
            let original = value_origin.as_ref();
            ensure!(
                original.is_some() || expression_discarded,
                "actor tilt value at PC {pc:#x} is not a pure expression and its expression remains live"
            );
            native!(end = end.context("actor tilt value has no expression end")? =>
                program.instruction(end) == Some((Op::Calculate(0), value_arg)),
                "actor tilt value is not adjacent to its argument");
            declare!(replacements, end => vec![0x3033, 0x3000],
                "actor tilt expression has conflicting owners");
            let mut code = vec![0x4000];
            if let Some(original) = original {
                code.extend_from_slice(original);
                code.push(0x3000);
            }
            declare!(replacements, value_arg => code, "actor tilt argument has conflicting owners");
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
    use crate::script::trial::*;

    fn normalize(bytes: &[u8]) -> Result<Vec<u8>> {
        let mut script = Script::read(bytes)?;
        super::normalize(&mut script)?;
        Ok(script.analysis.data.to_vec())
    }

    fn run(
        code: Vec<u16>,
        property: i32,
        old: i32,
        calls: &[(NativeCall, &[i32])],
    ) -> Result<(Trace, Memory, Vm)> {
        let bytes = normalize(&fixture(code))?;
        let program = Arc::new(Program::decode_utf8(&bytes)?);
        let memory = memory(&[(0x100, 1234), (0x104, property), (0x108, -75)])?;
        execute(&program, memory, 1000, old, calls)
    }
    const PROPERTY: &[u16] = &[0x1200, 0x104];
    const VALUE: &[u16] = &[0x1200, 0x108, 1, 0x3033];

    fn source(property: &[u16], value: Option<&[u16]>, discard: bool) -> Vec<u16> {
        let caller = vec![99, 0x3000, 0x4000, 0x1200, 0x100];
        let mut code = match value {
            Some(value) => invoke(caller, 0x201d, &[&[7], property, value]),
            None => invoke(caller, 0x201c, &[&[7], property]),
        };
        if discard {
            code.push(0x3000);
        }
        code.push(0x20ff);
        code
    }

    fn properties(setter: bool) -> Result<()> {
        let old = if setter { 12 } else { 75 };
        for dynamic in [false, true] {
            for (property, sign) in [(35, -1), (36, -1), (8, 1)] {
                let literal = [property];
                let argument = if dynamic { PROPERTY } else { &literal };
                let code = source(argument, setter.then_some(VALUE), false);
                let property = i32::from(property);
                let stored = -75 * sign;
                let values = [7, property, stored];
                let call = if setter {
                    (SetActorProperty, &values[..])
                } else {
                    (GetActorProperty, &values[..2])
                };
                let (host, memory, vm) = run(code, property, old, &[call])?;
                if setter {
                    assert_eq!(host.value, stored);
                    assert_eq!(memory.read(0x108, Width::S32)?, -75);
                }
                assert_eq!(memory.read(RESULT, Width::S32)?, old * sign);
                assert_eq!(memory.read(0x100, Width::S32)?, 1234);
                caller(&vm, 2, if setter { -75 } else { property });
            }
        }
        Ok(())
    }
    #[test]
    fn reflected_setter_preserves_source_return_expression_and_caller_stacks() -> Result<()> {
        properties(true)
    }
    #[test]
    fn reflected_getter_preserves_source_return_and_property_expression() -> Result<()> {
        properties(false)
    }
    #[test]
    fn known_noncoordinate_property_is_byte_identical() -> Result<()> {
        let bytes = fixture(source(&[8], Some(VALUE), false));
        assert_eq!(normalize(&bytes)?, bytes);
        Ok(())
    }
    #[test]
    fn wing_attachment_keeps_its_scripted_tilt() -> Result<()> {
        let wing = 90021_u32;
        let actor = [0x0200, wing as u16, (wing >> 16) as u16];
        let mut code = invoke(Vec::new(), 0x201d, &[&actor, &[36], &[0x00a6]]); // TiltY = -90
        code.push(0x20ff);
        let bytes = fixture(code);
        assert_eq!(normalize(&bytes)?, bytes);
        Ok(())
    }
    #[test]
    fn impure_dynamic_property_is_rejected_without_repeating_side_effects() {
        let code = source(&[0x1200, 0x104, 0x3001], None, false); // property++
        let error = normalize(&fixture(code)).unwrap_err();
        assert!(error.to_string().contains("not a pure expression"));
    }

    #[test]
    fn native_value_is_sampled_once_before_coordinate_conversion() -> Result<()> {
        // Installed field270: ConfigureSession(11,0)*15%360.
        let code = [
            11, 0x3000, 0x4000, 0, 0x3000, 0x4000, 0x206d, 15, 0x3033, 0x0100, 360, 0x3035,
        ];
        let calls: &[(NativeCall, &[i32])] = &[
            (ConfigureSession, &[11, 0]),
            (SetActorProperty, &[7, 35, -45]),
        ];
        let (_, memory, vm) = run(source(&[35], Some(&code), false), 35, 12, calls)?;
        assert_eq!(memory.read(RESULT, Width::S32)?, -12);
        caller(&vm, 2, 45);
        Ok(())
    }
    #[test]
    fn nested_native_value_with_discarded_expression_is_evaluated_once() -> Result<()> {
        // Installed field408: SetActorProperty(actor,35,
        // GetActorProperty(actor,35)+RandomMod(10)); expression-end.
        let code = [
            7, 0x3000, 0x4000, 35, 0x3000, 0x4000, 0x201c, 10, 0x3000, 0x4000, 0x2065, 0x3031,
        ];
        let calls: &[(NativeCall, &[i32])] = &[
            (GetActorProperty, &[7, 35]),
            (RandomMod, &[10]),
            (SetActorProperty, &[7, 35, 8]),
        ];
        let (host, memory, vm) = run(source(&[35], Some(&code), true), 35, 12, calls)?;
        assert_eq!(host.value, 8);
        assert_eq!(memory.read(RESULT, Width::S32)?, -12);
        assert_eq!(memory.read(0x100, Width::S32)?, 1234);
        caller(&vm, 1, -12);
        Ok(())
    }
}
