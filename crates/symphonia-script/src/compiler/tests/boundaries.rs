//! Cross the external ABI with compiled callers. Fixtures that represent
//! invalid VM operands reuse the source program's checked declarations.
use super::*;
use crate::{Op, observe};

#[test]
fn a_child_cannot_pass_arguments_from_its_parent_frame() {
    let program = script(
        "script field; fn main() -> i32 { return 9 + child(); } fn child() -> i32 { return 4; }",
    );
    let child = program.authored().unwrap().functions[1].entry;
    let broken = support::patched(&program, |code| {
        code[child as usize + 1] = Op::ArgumentValues(2);
    });
    let error = start(&broken)
        .run(&mut TestHost::default(), &mut Memory::default(), 100)
        .unwrap_err();
    assert_eq!((error.pc, error.fault), (child + 1, Fault::ValueUnderflow));
}

#[test]
fn native_declarations_check_wide_opcodes_and_reject_mismatched_results() {
    let source = "script field; task main() { await game::reply(1ticks); }";
    for (opcode, result) in [
        (REPLY.opcode, Some(Type::Bool)),
        (257, REPLY.result),
        (1024, REPLY.result),
        (u16::MAX, REPLY.result),
    ] {
        let native = Native {
            opcode,
            result,
            ..REPLY
        };
        let program = compile_main(source, &[native]).unwrap().program;
        let error = Vm::validate_bindings::<TestHost>(&program).unwrap_err();
        assert_eq!(error.fault, Fault::NativeDeclaration(native.opcode));
        let error = run(&Arc::new(program), &mut TestHost::default(), 100).unwrap_err();
        assert_eq!(error, Fault::NativeDeclaration(native.opcode));
    }
}

#[test]
fn invalid_deferred_values_leave_the_call_open_for_a_valid_reply() {
    const CHOICE: Native = Native::function("choice", 1, &[], Some(Type::Bool)).suspending();
    const READ: Native = Native::function("read", 3, &[], Some(Type::String)).suspending();
    struct Reader;
    impl Host for Reader {
        const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::new()
            .register_typed(CHOICE, |_, _, _| Ok(NativeResult::Suspend))
            .register_typed(READ, |_, _, _| Ok(NativeResult::Suspend));
    }
    for (native, body, invalid, valid) in [
        (CHOICE, "bool { return await choice(); }", 2, 1),
        (
            READ,
            r#"string { let first = "ready"; return await read(); }"#,
            1,
            0,
        ),
    ] {
        let source = format!("script field; task main() -> {body}");
        let mut vm = start(&Arc::new(support::compile_for::<Reader>(&source).program));
        let mut memory = Memory::default();
        observe!(body;
            vm.run(&mut Reader, &mut memory, 100).unwrap().event => RunEvent::Suspended { opcode: native.opcode };
            vm.complete(Some(invalid), &mut memory).unwrap_err().fault => Fault::Type(native.result.unwrap());
            vm.complete(Some(valid), &mut memory).is_ok();
            vm.run(&mut Reader, &mut memory, 100).unwrap().event => RunEvent::Halted;
            vm.result() => Some(vec![valid]);
        );
    }
}

#[test]
fn message_arguments_validate_resource_ids_typed_substitutions_and_padding() {
    let source = r#"script field;
        message who(name: game::text::Character) = "{name}";
        fn main(person: game::text::Character) { game::text(who(person)); }
    "#;
    let program = compile_main(source, &[TEXT, CHARACTER]).unwrap().program;
    for (id, argument, padding, expected) in [
        (1, 0, 0, Fault::Type(Type::Message)),
        (0, -1, 0, Fault::Type(CHARACTER_TYPE)),
        (0, 1, 1, Fault::Type(Type::Message)),
    ] {
        let mut words = [0; Type::Message.slots()];
        words[..3].copy_from_slice(&[id, argument, padding]);
        let mut host = TestHost::default();
        let bad = support::bad_arguments(&program, TEXT, &words);
        assert_eq!(
            run_with(&bad, &mut host, 100, &[0.into()]),
            Err(expected),
            "{words:?}"
        );
        assert!(host.records.is_empty());
    }
}
