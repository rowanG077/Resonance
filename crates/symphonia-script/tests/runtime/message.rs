use std::sync::Arc;
use symphonia_script::vm::{Host, Memory, RunEvent, Vm, message::evaluate};
use symphonia_script::{Program, Width, message::Expression};

fn expression(words: &[u16]) -> Expression {
    let mut bytes = crate::bytes(words);
    bytes.extend(crate::bytes(&[0x3000, 0x20ff]));
    Expression::from_native(&bytes).unwrap()
}

struct EmptyHost;
impl Host for EmptyHost {}

#[test]
fn edited_expressions_share_script_arithmetic_reference_and_write_semantics() {
    let mut memory = Memory::default();
    memory.write(100, Width::S16, 32767).unwrap();
    // word++ + word
    let increment = expression(&[0x1100, 100, 0x3001, 0x1100, 100, 0x3031]);
    assert_eq!(evaluate(&increment, &mut memory).unwrap(), -1);
    assert_eq!(memory.read(100, Width::S16).unwrap(), -32768);
    // word[2] = 123 uses signed halfword indexing.
    let assign = expression(&[0x1100, 100, 2, 0x300f, 123, 0x3010]);
    assert_eq!(evaluate(&assign, &mut memory).unwrap(), 123);
    assert_eq!(memory.read(104, Width::S16).unwrap(), 123);
    for (operator, left, right, expected) in [
        (0x3034, -7, 0, -1),
        (0x3031, i32::MAX, 1, i32::MIN),
        (0x3039, 1, 32, 0),
        (0x303a, -4, 32, -1),
    ] {
        let expr = expression(&[0x0200, left as u16, (left >> 16) as u16, right, operator]);
        assert_eq!(evaluate(&expr, &mut memory).unwrap(), expected);
    }
}

#[test]
#[ignore = "requires dialogue audit; compares every original expression without cooking media"]
fn all_imported_message_expressions_match_the_original_vm() {
    let root = std::path::PathBuf::from(
        std::env::var_os("RESONANCE_DIALOGUE_REVIEW").expect("set RESONANCE_DIALOGUE_REVIEW"),
    );
    let audit: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("audit.json")).unwrap()).unwrap();
    let mut checked = 0;
    let mut errors = 0;
    let mut state_expressions = 0;
    for row in audit["expressions"].as_array().unwrap() {
        let bytes: Vec<u8> = serde_json::from_value(row["bytes"].clone()).unwrap();
        let expression = Expression::from_native(&bytes).unwrap();
        let mut source = crate::bytes(&[4, 0, 0, 0]);
        source.extend_from_slice(&bytes);
        let program = Arc::new(Program::decode(&source).unwrap());
        let state = expression.reads_state();
        state_expressions += usize::from(state);
        let patterns: &[u8] = if state { &[0, 1, 0x7f, 0xff] } else { &[0] };
        for &pattern in patterns {
            let mut original = Memory::default();
            // Include negative and oversized indices to exercise bounds and sign extension.
            if state {
                for offset in 0..=u16::MAX {
                    original
                        .write(offset, Width::S8, i32::from(pattern))
                        .unwrap();
                }
            }
            let mut edited = original.clone();
            let mut vm = Vm::new(program.clone(), 0).unwrap();
            let before = vm.run(&mut EmptyHost, &mut original, 1024);
            let after = evaluate(&expression, &mut edited);
            match before {
                Ok(result) => {
                    assert_eq!(result.event, RunEvent::Halted);
                    assert_eq!(after.unwrap(), vm.expression().unwrap(), "{expression:?}");
                }
                Err(_) => {
                    assert!(after.is_err(), "{expression:?}");
                    errors += 1;
                }
            }
            if state {
                let read = |memory: &Memory, offset| memory.read(offset, Width::S8).unwrap();
                for offset in 0..=u16::MAX {
                    assert_eq!(
                        read(&original, offset),
                        read(&edited, offset),
                        "{expression:?} at {offset}"
                    );
                }
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 8543 + state_expressions * 3);
    println!(
        "All {checked} expression/memory comparisons preserve values, errors and every memory byte ({state_expressions} state expressions; {errors} error cases)."
    );
}

#[test]
fn native_message_calls_keep_eager_argument_order_and_the_shared_result_cache() {
    use symphonia_script::vm::{NativeResult, message::evaluate_value_with_host};
    // random_mod(word++) + test_event_bit(word)
    let expression = expression(&[
        0x1100, 100, 0x3001, 0x3000, 0x4000, 0x2065, 0x1100, 100, 0x3000, 0x4000, 0x206a, 0x3031,
    ]);
    let mut memory = Memory::default();
    memory.write(100, Width::S16, 7).unwrap();
    let mut calls = Vec::new();
    let value = evaluate_value_with_host(&expression, &mut memory, None, &mut |name, args, _| {
        calls.push((name.to_owned(), args.to_vec()));
        Ok(NativeResult::value(args[0].as_scalar()? * 10))
    })
    .unwrap();
    assert_eq!(value.as_scalar().unwrap(), 150);
    assert_eq!(
        calls,
        [
            ("random_mod".into(), vec![7.into()]),
            ("test_event_bit".into(), vec![8.into()])
        ]
    );
    assert_eq!(memory.read(100, Width::S16).unwrap(), 8);
    assert_eq!(memory.read(0x20, Width::S32).unwrap(), 80);
}

#[test]
fn a_resultless_native_message_root_uses_the_terminal_depth_alias() {
    use symphonia_script::vm::{Fault, NativeResult, message::evaluate_value_with_host};
    let call = expression(&[0x2047]);
    let mut memory = Memory::default();
    memory.write(0x20, Width::S32, 77).unwrap();
    let evaluate = |expression: &Expression, memory: &mut Memory| {
        evaluate_value_with_host(expression, memory, None, &mut |_, _, _| {
            Ok(NativeResult::NoStackValue)
        })
    };
    let value = evaluate(&call, &mut memory).unwrap();
    assert_eq!(value.as_scalar().unwrap(), -1);
    assert_eq!(memory.read(0x20, Width::S32).unwrap(), 77);
    let nested = expression(&[5, 0x2047, 0x3031]);
    assert!(matches!(
        evaluate(&nested, &mut memory),
        Err(Fault::ValueUnderflow)
    ));
}
