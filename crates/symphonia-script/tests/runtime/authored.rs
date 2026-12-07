use crate::observe;
use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::vm::{AuthoredBindings, Fault, Host, NativeResult, RunEvent, Vm};
use symphonia_script::{
    Op::{self, *},
    Program,
    authored::{NativeDeclaration as Signature, *},
};

mod screens;

const WAIT: Signature =
    Signature::function("wait", 1, &[Type::Ticks], Some(Type::I32)).suspending();
const MESSAGE: Signature = Signature::function("message", 2, &[Type::Message], None);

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
fn call(declaration: Signature, words: &[i32]) -> Module {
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

use crate::support::Session;
fn session() -> Session<TestHost> {
    Session::default()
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
    assert!(Vm::with_values(program.clone(), 0, &[0.into(), 1.into()]).is_ok());
    assert!(Vm::with_values(program, 0, &[0.into(), 2.into()]).is_err());
}

#[test]
fn a_child_cannot_pass_arguments_from_its_parent_frame() {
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
    let error = session().fault(&mut vm, 100);
    assert_eq!((error.pc, error.fault), (4, Fault::ValueUnderflow));
}

#[test]
fn native_declarations_reject_abi_mismatch_and_invalid_deferred_values() {
    const CHOICE: Signature = Signature {
        result: Some(Type::Bool),
        ..WAIT
    };
    struct ChoiceHost;
    impl Host for ChoiceHost {
        const AUTHORED_NATIVES: AuthoredBindings<Self> =
            AuthoredBindings::new().register_typed(CHOICE, |_, _, _| Ok(NativeResult::Suspend));
    }
    let shared = shared(call(CHOICE, &[1]));
    let mut env = session();
    let mut wrong_host = Vm::new(shared.clone(), 0).unwrap();
    let error = env.fault(&mut wrong_host, 100);
    assert_eq!(error.fault, Fault::NativeDeclaration(1));
    let vm = Vm::new(shared, 0).unwrap();
    verify_wait(
        vm,
        Session {
            host: ChoiceHost,
            memory: env.memory,
        },
        100,
        CHOICE,
        [2, 1],
    );
}

// A rejected value must leave the same native wait open for a valid reply.
#[track_caller]
fn verify_wait(
    mut vm: Vm,
    mut env: Session<impl Host>,
    budget: u32,
    native: Signature,
    [invalid, valid]: [i32; 2],
) {
    let opcode = native.opcode;
    assert_eq!(env.event(&mut vm, budget), RunEvent::Suspended { opcode });
    let rejected = env.reply(&mut vm, Some(invalid)).unwrap_err();
    assert_eq!(rejected, Fault::Type(native.result.unwrap()));
    env.reply(&mut vm, Some(valid)).unwrap();
    assert_eq!(env.event(&mut vm, budget), RunEvent::Halted);
    assert_eq!(vm.result(), Some(vec![valid]));
}

#[test]
fn cancelling_a_suspended_frame_invalidates_late_native_completion() {
    let mut vm = start(call(WAIT, &[2]));
    let mut env = session();
    env.event(&mut vm, 100);
    assert!(vm.cancel());
    assert!(!vm.cancel());
    assert_eq!(env.reply(&mut vm, Some(5)).unwrap_err(), Fault::Cancelled);
    assert_eq!(env.fault(&mut vm, 100).fault, Fault::Cancelled);
    assert_eq!(env.host.calls, [2]);
    assert_eq!(vm.value_depth(), 0);
    assert_eq!(vm.argument_depth(), 0);
    assert_eq!(vm.result(), None);
}

#[test]
fn joined_results_resume_once_and_cancellation_invalidates_the_join() {
    struct PendingChild;
    impl Host for PendingChild {
        fn join_values(&mut self, _: i32) -> Result<Option<Vec<ScriptValue>>, String> {
            Ok(None)
        }
    }
    let shared = shared(task(
        vec![Push(7), JoinTask { results: 2 }, ReturnValues(2)],
        0,
        2,
    ));
    let mut env = Session::new(PendingChild);
    let mut vm = Vm::new(shared.clone(), 0).unwrap();
    let pair = [2, 3].map(ScriptValue::from);
    let joined = RunEvent::SuspendedTask { handle: 7 };
    observe!("first join";
        env.event(&mut vm, 100) => joined;
        vm.complete_task_values(&[1.into()]).unwrap_err().fault => Fault::CallShape;
        vm.value_depth() => 0;
    );
    vm.complete_task_values(&pair).unwrap();
    observe!("completed join";
        vm.complete_task_values(&pair).unwrap_err().fault => Fault::TaskCompletion;
        env.event(&mut vm, 100) => RunEvent::Halted;
        vm.result() => Some(vec![2, 3]);
    );
    let mut vm = Vm::new(shared, 0).unwrap();
    assert_eq!(env.event(&mut vm, 100), joined);
    vm.cancel();
    assert_eq!(
        vm.complete_task_values(&pair).unwrap_err().fault,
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
        let mut env = session();
        assert_eq!(env.fault(&mut vm, 100).fault, expected, "{words:?}");
        assert!(env.host.calls.is_empty());
    }
}

#[test]
fn string_native_waits_reject_invalid_completion_without_consuming_the_wait() {
    const READ: Signature = Signature::function("read", 3, &[], Some(Type::String)).suspending();
    struct Reader;
    impl Host for Reader {
        const AUTHORED_NATIVES: AuthoredBindings<Self> =
            AuthoredBindings::new().register_typed(READ, |_, _, _| Ok(NativeResult::Suspend));
    }
    let vm = start(Module {
        strings: vec!["ready".into()],
        ..call(READ, &[])
    });
    verify_wait(vm, Session::new(Reader), 10, READ, [1, 0]);
}

#[test]
fn authored_bindings_reject_scenario_calls_and_preserve_unregistered_wide_ids() {
    let program = |call, opcode| {
        Program::from_authored(Module {
            natives: vec![Signature { opcode, ..WAIT }],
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
fn authored_native_signatures_reject_legacy_resultless_branches() {
    const MISSING: Signature = Signature::function("missing_result", 3, &[], Some(Type::I32));
    struct NoResult;
    impl Host for NoResult {
        const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::new()
            .register_typed(MISSING, |_, _, _| Ok(NativeResult::NoStackValue));
    }
    let mut vm = start(call(MISSING, &[]));
    assert_eq!(
        Session::new(NoResult).fault(&mut vm, 10).fault,
        Fault::NativeResult
    );
}
