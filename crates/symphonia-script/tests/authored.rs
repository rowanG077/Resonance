use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::vm::{
    AuthoredBindings, Fault, Host, Memory, NativeResult, RunEvent, Vm, VmError,
};
use symphonia_script::{
    Op::{self, *},
    Program, Width,
    authored::*,
};

#[path = "authored/screens.rs"]
mod screens;

const WAIT: NativeDeclaration = NativeDeclaration {
    name: "wait",
    opcode: 1,
    parameters: &[Type::Ticks],
    result: Some(Type::I32),
    suspends: true,
};
const MESSAGE: NativeDeclaration = NativeDeclaration {
    name: "message",
    opcode: 2,
    parameters: &[Type::Message],
    result: None,
    suspends: false,
};

#[derive(Default)]
struct TestHost {
    calls: Vec<i32>,
}
impl Host for TestHost {
    const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::new()
        .register_typed(WAIT, |host: &mut Self, args, _| {
            host.calls.push(args[0]);
            Ok(NativeResult::Suspend)
        })
        .register_typed(MESSAGE, |host: &mut Self, args, _| {
            host.calls.push(args[0]);
            Ok(NativeResult::Continue(None))
        });
}

fn function(name: &str, entry: u32, parameters: u16, locals: u16, results: u16) -> Function {
    Function {
        name: name.into(),
        entry,
        parameters,
        parameter_layout: ValueLayout::Sequence(vec![
            ValueLayout::Scalar(Type::I32);
            usize::from(parameters)
        ]),
        locals,
        results,
        is_task: true,
        public: true,
    }
}

fn task(code: Vec<Op>, locals: u16, results: u16) -> Module {
    Module {
        code,
        functions: vec![function("main", 0, 0, locals, results)],
        ..Module::default()
    }
}

#[track_caller]
fn shared(module: Module) -> Arc<Program> {
    Arc::new(Program::from_authored(module).unwrap())
}

#[track_caller]
fn start(module: Module) -> Vm {
    Vm::new(shared(module), 0).unwrap()
}

// Build a single native call using the same scalar pushes as a compiled task.
// Leave argument words unchecked so negative cases reach the VM boundary.
fn call(declaration: NativeDeclaration, words: &[i32]) -> Module {
    let results = declaration.result.map_or(0, |ty| ty.slots() as u16);
    let mut code: Vec<_> = words
        .iter()
        .flat_map(|&word| [Push(word), ArgumentValues(1)])
        .collect();
    code.extend([AuthoredNative(declaration.opcode), ReturnValues(results)]);
    Module {
        natives: vec![declaration],
        ..task(code, 0, results)
    }
}

#[track_caller]
fn run(vm: &mut Vm, host: &mut impl Host, budget: u32) -> Result<RunEvent, VmError> {
    vm.run(host, &mut Memory::default(), budget)
        .map(|result| result.event)
}

#[test]
fn external_parameter_metadata_rejects_empty_native_layouts_before_vm_activation() {
    fn parameter(ty: Type, slots: u16) -> Module {
        let mut main = function("main", 0, slots, slots, 0);
        main.parameter_layout = ValueLayout::Scalar(ty);
        Module {
            code: vec![ReturnValues(0)],
            functions: vec![main],
            ..Module::default()
        }
    }
    const EMPTY: Type = Type::Record {
        name: "Empty",
        fields: &[],
    };
    let array = |element, len| Type::Array { element, len };
    for ty in [EMPTY, array(&EMPTY, 1), array(&Type::Bool, 0)] {
        assert!(Program::from_authored(parameter(ty, 0)).is_err(), "{ty:?}");
    }
    let program = shared(parameter(array(&Type::Bool, 2), 2));
    assert!(Vm::with_arguments(program.clone(), 0, &[0, 1]).is_ok());
    assert!(Vm::with_arguments(program, 0, &[0, 2]).is_err());
}

#[test]
fn nested_call_frames_keep_private_locals_and_resume_the_existing_native_wait() {
    let mut code = vec![Push(7), ArgumentValues(1), CallFunction(1), StoreLocal(0)];
    for _ in 0..Type::Message.slots() {
        code.extend([Push(0), ArgumentValues(1)]);
    }
    code.extend([AuthoredNative(2), LoadLocal(0), ReturnValues(1)]);
    let helper_entry = code.len() as u32;
    let wait_pc = helper_entry + 6;
    code.extend([
        LoadLocal(0),
        Push(2),
        Binary(BinaryOp::MulI32),
        StoreLocal(1),
        LoadLocal(1),
        ArgumentValues(1),
        AuthoredNative(1),
        StoreLocal(0),
        LoadLocal(1),
        LoadLocal(0),
        Binary(BinaryOp::AddI32),
        ReturnValues(1),
    ]);
    let location = |line| SourceLocation {
        file: "event.sym".into(),
        line,
        column: 5,
    };
    let shared = shared(Module {
        code,
        functions: vec![
            function("main", 0, 0, 1, 1),
            function("double", helper_entry, 1, 2, 1),
        ],
        natives: vec![WAIT, MESSAGE],
        texts: vec!["Bonjour, コレット — café!".into()],
        locations: BTreeMap::from([(2, location(3)), (wait_pc, location(10))]),
        ..Module::default()
    });
    assert_eq!(
        shared.authored().unwrap().texts[0],
        "Bonjour, コレット — café!"
    );
    let mut first = Vm::new(shared.clone(), 0).unwrap();
    let mut second = Vm::new(shared, 0).unwrap();
    let mut memory = Memory::default();
    memory.write(0x20, Width::S32, 42).unwrap();
    let mut host = TestHost::default();
    for vm in [&mut first, &mut second] {
        assert_eq!(
            vm.run(&mut host, &mut memory, 100).unwrap().event,
            RunEvent::Suspended { opcode: 1 }
        );
        let trace = vm.source_trace(wait_pc);
        assert_eq!(
            trace
                .iter()
                .map(|frame| frame.function.as_str())
                .collect::<Vec<_>>(),
            ["double", "main"]
        );
        assert_eq!(trace[1].location.as_ref().unwrap().line, 3);
    }
    first.complete(Some(3), &mut memory).unwrap();
    second.complete(Some(99), &mut memory).unwrap();
    for vm in [&mut first, &mut second] {
        assert_eq!(
            vm.run(&mut host, &mut memory, 100).unwrap().event,
            RunEvent::Halted
        );
        assert_eq!(
            vm.complete(Some(0), &mut memory).unwrap_err().fault,
            Fault::NotSuspended
        );
    }
    assert_eq!(first.result(), Some(vec![17]));
    assert_eq!(second.result(), Some(vec![113]));
    assert_eq!(host.calls, [14, 14, 0, 0]);
    assert_eq!(memory.read(0x20, Width::S32).unwrap(), 42);
}

#[test]
fn fixed_arrays_and_aggregate_returns_share_the_same_frames() {
    let mut vm = start(Module {
        code: vec![
            Push(9),
            Push(4),
            ArgumentValues(2),
            CallFunction(1),
            ReturnValues(2),
            Push(1),
            Push(12),
            StoreLocalIndexed { base: 0, len: 2 },
            Push(0),
            LoadLocalIndexed { base: 0, len: 2 },
            Push(1),
            LoadLocalIndexed { base: 0, len: 2 },
            ReturnValues(2),
        ],
        functions: vec![function("main", 0, 0, 0, 2), function("pair", 5, 2, 2, 2)],
        ..Module::default()
    });
    run(&mut vm, &mut TestHost::default(), 100).unwrap();
    assert_eq!(vm.result(), Some(vec![9, 12]));
    // Only one of the two stacked words belongs to the child frame.
    let mut vm = start(Module {
        code: vec![
            Push(9),
            CallFunction(1),
            ReturnValues(1),
            Push(4),
            ArgumentValues(2),
            ReturnValues(0),
        ],
        functions: vec![function("main", 0, 0, 0, 1), function("child", 3, 0, 0, 0)],
        ..Module::default()
    });
    let error = run(&mut vm, &mut TestHost::default(), 100).unwrap_err();
    assert_eq!((error.pc, error.fault), (4, Fault::ValueUnderflow));
}

#[test]
fn authored_arithmetic_and_indexing_fault_instead_of_inheriting_legacy_wrapping() {
    let bits = |x: f32| x.to_bits() as i32;
    let binary = |op, left, right| vec![Push(left), Push(right), Binary(op)];
    for (mut code, expected) in [
        (binary(BinaryOp::AddI32, i32::MAX, 1), Fault::Overflow),
        (binary(BinaryOp::Shl, 1, 32), Fault::Shift),
        (binary(BinaryOp::DivI32, 1, 0), Fault::DivisionByZero),
        (
            binary(BinaryOp::MulF32, bits(f32::MAX), bits(2.)),
            Fault::NonFinite,
        ),
        (
            vec![Push(bits(2147483648.)), Convert(Conversion::F32ToI32)],
            Fault::Overflow,
        ),
        (
            vec![Push(2), LoadLocalIndexed { base: 0, len: 2 }],
            Fault::Bounds,
        ),
    ] {
        code.push(ReturnValues(1));
        let mut vm = start(task(code, 2, 1));
        let err = run(&mut vm, &mut TestHost::default(), 100).unwrap_err();
        assert_eq!(err.fault, expected, "pc {}", err.pc);
    }
}

#[test]
fn native_declarations_reject_abi_mismatch_and_invalid_deferred_values() {
    const CHOICE: NativeDeclaration = NativeDeclaration {
        result: Some(Type::Bool),
        ..WAIT
    };
    struct ChoiceHost;
    impl Host for ChoiceHost {
        const AUTHORED_NATIVES: AuthoredBindings<Self> =
            AuthoredBindings::new().register_typed(CHOICE, |_, _, _| Ok(NativeResult::Suspend));
    }
    let shared = shared(call(CHOICE, &[1]));
    let mut memory = Memory::default();
    let mut wrong_host = Vm::new(shared.clone(), 0).unwrap();
    let error = wrong_host
        .run(&mut TestHost::default(), &mut memory, 100)
        .unwrap_err();
    assert_eq!(error.fault, Fault::NativeDeclaration(1));
    let vm = Vm::new(shared, 0).unwrap();
    verify_wait(vm, &mut ChoiceHost, memory, 100, CHOICE, [2, 1]);
}

// A rejected value must leave the same native wait open for a valid reply.
#[track_caller]
fn verify_wait(
    mut vm: Vm,
    host: &mut impl Host,
    mut memory: Memory,
    budget: u32,
    native: NativeDeclaration,
    [invalid, valid]: [i32; 2],
) {
    let event = vm.run(host, &mut memory, budget).unwrap().event;
    assert_eq!(
        event,
        RunEvent::Suspended {
            opcode: native.opcode
        }
    );
    let rejected = vm.complete(Some(invalid), &mut memory).unwrap_err();
    assert_eq!(rejected.fault, Fault::Type(native.result.unwrap()));
    vm.complete(Some(valid), &mut memory).unwrap();
    assert_eq!(
        vm.run(host, &mut memory, budget).unwrap().event,
        RunEvent::Halted
    );
    assert_eq!(vm.result(), Some(vec![valid]));
}

#[test]
fn cancelling_a_suspended_frame_invalidates_late_native_completion() {
    let mut vm = start(call(WAIT, &[2]));
    let mut memory = Memory::default();
    let mut host = TestHost::default();
    vm.run(&mut host, &mut memory, 100).unwrap();
    assert!(vm.cancel());
    assert!(!vm.cancel());
    assert_eq!(
        vm.complete(Some(5), &mut memory).unwrap_err().fault,
        Fault::Cancelled
    );
    assert_eq!(
        vm.run(&mut host, &mut memory, 100).unwrap_err().fault,
        Fault::Cancelled
    );
    assert_eq!(host.calls, [2]);
    assert_eq!(vm.value_depth(), 0);
    assert_eq!(vm.argument_depth(), 0);
    assert_eq!(vm.result(), None);
}

#[test]
fn joined_results_resume_once_and_cancellation_invalidates_the_join() {
    struct PendingChild;
    impl Host for PendingChild {
        fn join(&mut self, _: i32) -> Result<Option<Vec<i32>>, String> {
            Ok(None)
        }
    }
    let shared = shared(task(
        vec![Push(7), JoinTask { results: 2 }, ReturnValues(2)],
        0,
        2,
    ));
    let mut memory = Memory::default();
    let mut vm = Vm::new(shared.clone(), 0).unwrap();
    let mut step = |vm: &mut Vm| vm.run(&mut PendingChild, &mut memory, 100).unwrap().event;
    assert_eq!(step(&mut vm), RunEvent::SuspendedTask { handle: 7 });
    assert_eq!(vm.complete_task(&[1]).unwrap_err().fault, Fault::CallShape);
    assert_eq!(vm.value_depth(), 0);
    vm.complete_task(&[2, 3]).unwrap();
    assert_eq!(
        vm.complete_task(&[2, 3]).unwrap_err().fault,
        Fault::TaskCompletion
    );
    assert_eq!(step(&mut vm), RunEvent::Halted);
    assert_eq!(vm.result(), Some(vec![2, 3]));
    let mut vm = Vm::new(shared, 0).unwrap();
    assert_eq!(step(&mut vm), RunEvent::SuspendedTask { handle: 7 });
    vm.cancel();
    assert_eq!(
        vm.complete_task(&[2, 3]).unwrap_err().fault,
        Fault::Cancelled
    );
}

#[test]
fn message_arguments_validate_resource_ids_typed_substitutions_and_padding() {
    let character = Type::TextReference {
        name: "Character",
        kind: TextReferenceKind::Character,
    };
    for (id, argument, padding, expected) in [
        (1, 0, 0, Fault::Type(Type::Message)),
        (0, -1, 0, Fault::Type(character)),
        (0, 1, 1, Fault::Type(Type::Message)),
    ] {
        let mut words = [0; Type::Message.slots()];
        words[..3].copy_from_slice(&[id, argument, padding]);
        let template = MessageTemplate {
            parameters: vec![MessageParameter {
                name: "who".into(),
                ty: character,
            }],
            parts: vec![MessagePart::Argument(0)],
        };
        let mut vm = start(Module {
            texts: vec!["{who}".into()],
            templates: BTreeMap::from([(0, template)]),
            ..call(MESSAGE, &words)
        });
        let mut host = TestHost::default();
        assert_eq!(
            run(&mut vm, &mut host, 100).unwrap_err().fault,
            expected,
            "{words:?}"
        );
        assert!(host.calls.is_empty());
    }
}

#[test]
fn immutable_strings_validate_separately_from_messages_across_calls_and_native_results() {
    const ECHO: NativeDeclaration = NativeDeclaration {
        name: "echo",
        opcode: 3,
        parameters: &[Type::String],
        result: Some(Type::String),
        suspends: false,
    };
    #[derive(Default)]
    struct Echo {
        result: Option<i32>,
        calls: usize,
    }
    impl Host for Echo {
        const AUTHORED_NATIVES: AuthoredBindings<Self> =
            AuthoredBindings::new().register_typed(ECHO, |host: &mut Self, args, _| {
                host.calls += 1;
                Ok(NativeResult::Continue(Some(host.result.unwrap_or(args[0]))))
            });
    }
    let string_fn = |name, entry| Function {
        parameter_layout: ValueLayout::Scalar(Type::String),
        ..function(name, entry, 1, 1, 1)
    };
    let module = || Module {
        code: vec![
            LoadLocal(0),
            ArgumentValues(1),
            CallFunction(1),
            ReturnValues(1),
            LoadLocal(0),
            ArgumentValues(1),
            AuthoredNative(ECHO.opcode),
            ReturnValues(1),
        ],
        functions: vec![string_fn("main", 0), string_fn("helper", 4)],
        natives: vec![ECHO],
        strings: vec!["dialogue".into(), "模型".into()],
        texts: vec!["dialogue".into()],
        ..Module::default()
    };
    let program = shared(module());
    assert_eq!(program.authored().unwrap().strings[1], "模型");
    let invalid_string = Fault::Type(Type::String);
    for value in [-1, 2] {
        let error = Vm::validate_arguments(&program, 0, &[value]).unwrap_err();
        assert_eq!(error.fault, invalid_string, "input {value}");
    }
    let mut vm = Vm::with_arguments(program.clone(), 0, &[1]).unwrap();
    let mut host = Echo::default();
    assert_eq!(run(&mut vm, &mut host, 100).unwrap(), RunEvent::Halted);
    assert_eq!(vm.result(), Some(vec![1]));
    assert_eq!(host.calls, 1);
    let mut invalid = module();
    invalid.code[0] = Push(2);
    for (program, input, result, calls) in [
        (program.clone(), 1, Some(-1), 1),
        (program, 1, Some(2), 1),
        (shared(invalid), 0, None, 0),
    ] {
        let mut vm = Vm::with_arguments(program, 0, &[input]).unwrap();
        let mut host = Echo { result, calls: 0 };
        let error = run(&mut vm, &mut host, 100).unwrap_err();
        assert_eq!(
            error.fault, invalid_string,
            "input {input}, result {result:?}"
        );
        assert_eq!(host.calls, calls);
    }
    let mut duplicate = module();
    duplicate.strings.push("模型".into());
    assert!(Program::from_authored(duplicate).is_err());
}

#[test]
fn string_native_waits_reject_invalid_completion_without_consuming_the_wait() {
    const READ: NativeDeclaration = NativeDeclaration {
        name: "read",
        opcode: 3,
        parameters: &[],
        result: Some(Type::String),
        suspends: true,
    };
    struct Reader;
    impl Host for Reader {
        const AUTHORED_NATIVES: AuthoredBindings<Self> =
            AuthoredBindings::new().register_typed(READ, |_, _, _| Ok(NativeResult::Suspend));
    }
    let vm = start(Module {
        strings: vec!["ready".into()],
        ..call(READ, &[])
    });
    verify_wait(vm, &mut Reader, Memory::default(), 10, READ, [1, 0]);
}

#[test]
fn authored_bindings_reject_scenario_calls_and_preserve_unregistered_wide_ids() {
    let program = |call, opcode| {
        Program::from_authored(Module {
            natives: vec![NativeDeclaration { opcode, ..WAIT }],
            ..task(vec![call, ReturnValues(1)], 0, 1)
        })
    };
    let error = program(Native(1), WAIT.opcode).unwrap_err();
    assert!(error.to_string().contains("scenario instruction"));
    for opcode in [257, 1024, u16::MAX] {
        let program = program(AuthoredNative(opcode), opcode).unwrap();
        let error = Vm::validate_bindings::<TestHost>(&program).unwrap_err();
        assert_eq!(error.fault, Fault::NativeDeclaration(opcode));
    }
}

#[test]
fn named_bindings_allocate_free_opcodes_and_keep_their_handlers() {
    struct NamedHost;
    impl Host for NamedHost {
        const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::new()
            .register_typed(WAIT, |_, _, _| Ok(NativeResult::Suspend))
            .named_function(
                "add",
                &["left", "right"],
                &[Type::I32, Type::I32],
                Some(Type::I32),
                false,
                |_, a, _| Ok(NativeResult::Continue(Some(a[0] + a[1]))),
            )
            .named_function_values(
                "double",
                &["value"],
                &[Type::I32],
                Some(Type::I32),
                false,
                |_, a, _| Ok(NativeResult::Continue(Some(a[0].as_scalar()? * 2))),
            );
    }
    let natives: Vec<_> = NamedHost::AUTHORED_NATIVES.declarations().collect();
    assert_eq!(natives[1], WAIT);
    assert_eq!(
        NamedHost::AUTHORED_NATIVES
            .signatures()
            .map(|(_, names)| names)
            .collect::<Vec<_>>(),
        [&["left", "right"][..], &[], &["value"]]
    );
    assert_eq!(
        natives
            .iter()
            .map(|d| (d.name, d.opcode))
            .collect::<Vec<_>>(),
        [("add", 0), ("wait", 1), ("double", 2)]
    );
    let program = shared(Module {
        natives,
        ..task(
            vec![
                Push(3),
                ArgumentValues(1),
                Push(4),
                ArgumentValues(1),
                AuthoredNative(0),
                ArgumentValues(1),
                AuthoredNative(2),
                ReturnValues(1),
            ],
            0,
            1,
        )
    });
    let mut vm = Vm::with_arguments(program, 0, &[]).unwrap();
    assert_eq!(run(&mut vm, &mut NamedHost, 32).unwrap(), RunEvent::Halted);
    assert_eq!(vm.result(), Some(vec![14]));
}

#[test]
fn authored_native_signatures_reject_legacy_resultless_branches() {
    const MISSING: NativeDeclaration = NativeDeclaration {
        name: "missing_result",
        opcode: 3,
        parameters: &[],
        result: Some(Type::I32),
        suspends: false,
    };
    struct NoResult;
    impl Host for NoResult {
        const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::new()
            .register_typed(MISSING, |_, _, _| Ok(NativeResult::NoStackValue));
    }
    let mut vm = start(call(MISSING, &[]));
    assert_eq!(
        run(&mut vm, &mut NoResult, 10).unwrap_err().fault,
        Fault::NativeResult
    );
}
