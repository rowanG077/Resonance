use super::*;
use Op::{ArgumentValues, Asset, Push, ReturnValues};
use ValueLayout::{Array, Scalar, Sequence, Variants};
use symphonia_script_vm::{NativeValue, VmError};

const PUSH: NativeDeclaration = NativeDeclaration {
    name: "game::ui::push",
    opcode: 271,
    parameters: &[Type::Asset(SCREEN_KIND)],
    ..WAIT
};
const NUMBER: i32 = 1.5_f32.to_bits() as i32;

struct MenuHost;

impl Host for MenuHost {
    const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::new()
        .register_typed_values(PUSH, |_, _, _| panic!("untyped push"))
        .register_typed(WAIT, |_, args, _| {
            assert_eq!(args, [9]);
            Ok(NativeResult::Suspend)
        });

    fn resolve_asset(&self, declaration: &AssetDeclaration) -> Result<AssetReference, String> {
        Ok(AssetReference {
            family: declaration.kind.clone(),
            key: declaration.path.clone(),
        })
    }

    fn validate_asset(&self, asset: &AssetReference, kind: &str) -> Result<(), String> {
        if asset.family != kind {
            return Err("wrong asset family".into());
        }
        Ok(())
    }

    fn call_screen(
        &mut self,
        screen: &AssetReference,
        request: ScreenRequest,
    ) -> Result<(), String> {
        assert_eq!(screen.key, "menus/child");
        assert_eq!(request.interface, contract());
        assert_eq!(request.values, [1, NUMBER].map(NativeValue::from));
        Ok(())
    }
}

fn contract() -> Arc<ScreenInterface> {
    let optional = |name: &str, payload| ScreenType {
        name: name.into(),
        layout: Variants(BTreeMap::from([(0, Sequence(vec![])), (1, payload)])),
    };
    let flags = Array {
        element: Box::new(Scalar(Type::Bool)),
        len: 2,
    };
    Arc::new(ScreenInterface {
        request: optional("Option<f32>", Scalar(Type::F32)),
        result: optional("Option<Reply>", Sequence(vec![Scalar(Type::Ticks), flags])),
    })
}

fn caller(screen: Op, tag: i32, payload: Op) -> Module {
    let interface = contract();
    let asset = |index, kind: &str, path: &str| AssetDeclaration {
        index,
        kind: kind.into(),
        path: path.into(),
    };
    Module {
        functions: vec![function("main", 0, 0, 0, 5)],
        assets: vec![
            asset(0, SCREEN_KIND, "menus/child"),
            asset(1, "Other", "other"),
        ],
        screen_assets: BTreeMap::from([(0, interface.clone())]),
        screen_calls: vec![interface],
        natives: vec![PUSH, WAIT],
        code: vec![
            // The first argument belongs to the later wait.
            Push(9),
            ArgumentValues(1),
            screen,
            Push(tag),
            payload,
            Op::CallScreen {
                opcode: PUSH.opcode,
                interface: 0,
            },
            Op::AuthoredNative(WAIT.opcode),
            ReturnValues(5),
        ],
        ..Module::default()
    }
}

fn start(module: Module) -> Vm {
    Vm::new(Arc::new(Program::from_authored(module).unwrap()), 0).unwrap()
}

fn run(vm: &mut Vm) -> Result<RunEvent, VmError> {
    vm.run(&mut MenuHost, &mut Memory::default(), 2048)
        .map(|out| out.event)
}

#[test]
fn malformed_screen_or_request_never_reaches_the_host() {
    let nan = f32::NAN.to_bits() as i32;
    for (screen, tag, payload, expected) in [
        (Push(0), 0, Push(0), Fault::Type(Type::Asset(SCREEN_KIND))),
        (
            Asset(1),
            0,
            Push(0),
            Fault::Host("wrong asset family".into()),
        ),
        (Asset(0), 2, Push(0), Fault::CallShape),
        (Asset(0), 0, Push(1), Fault::CallShape),
        (Asset(0), 0, Asset(1), Fault::CallShape),
        (Asset(0), 1, Push(nan), Fault::Type(Type::F32)),
    ] {
        let mut vm = start(caller(screen, tag, payload));
        let error = run(&mut vm).unwrap_err();
        assert_eq!((error.pc, error.fault), (5, expected));
    }
}

#[test]
fn only_a_valid_typed_reply_consumes_the_wait_and_outer_arguments_survive() {
    let module = caller(Asset(0), 1, Push(NUMBER));
    let screen = MenuHost.resolve_asset(&module.assets[0]).unwrap();
    let mut vm = start(module);
    let suspended = |opcode| RunEvent::Suspended { opcode };
    assert_eq!(run(&mut vm), Ok(suspended(PUSH.opcode)));
    assert_eq!(vm.argument_depth(), 1);
    assert_eq!(run(&mut vm).unwrap_err().fault, Fault::Suspended);

    let mut memory = Memory::default();
    let native = vm.complete(Some(0), &mut memory).unwrap_err();
    assert_eq!(native.fault, Fault::NotSuspended);
    let task = vm.complete_task(&[0; 4]).unwrap_err();
    assert_eq!(task.fault, Fault::TaskCompletion);
    for (words, expected) in [
        (&[0][..], Fault::CallShape),
        (&[0; 5], Fault::CallShape),
        (&[2, 0, 0, 0], Fault::CallShape),
        (&[0, 0, 1, 0], Fault::CallShape),
        (&[1, -1, 1, 0], Fault::Type(Type::Ticks)),
        (&[1, 3, 0, 2], Fault::Type(Type::Bool)),
    ] {
        let reply: Vec<_> = words.iter().copied().map(NativeValue::from).collect();
        let error = vm.complete_screen(&reply).unwrap_err();
        assert_eq!((error.pc, error.fault), (5, expected));
        assert_eq!(vm.value_depth(), 0);
    }
    let mut reply = [1, 3, 0, 1].map(NativeValue::from);
    reply[1] = NativeValue::Asset(screen);
    assert!(matches!(
        vm.complete_screen(&reply).unwrap_err().fault,
        Fault::ResourceValue(_)
    ));
    reply[1] = 3.into();
    let retry = |vm: &mut Vm| vm.complete_screen(&reply).unwrap_err().fault;
    let mut cancelled = vm.clone();
    assert!(cancelled.cancel());
    assert_eq!(retry(&mut cancelled), Fault::Cancelled);
    vm.complete_screen(&reply).unwrap();
    assert_eq!(retry(&mut vm), Fault::ScreenCompletion);
    assert_eq!(run(&mut vm), Ok(suspended(WAIT.opcode)));
    assert_eq!(retry(&mut vm), Fault::ScreenCompletion);
    vm.complete(Some(5), &mut memory).unwrap();
    assert_eq!(run(&mut vm), Ok(RunEvent::Halted));
    assert_eq!(vm.result(), Some(vec![1, 3, 0, 1, 5]));
}

#[test]
fn screen_reply_cannot_overflow_the_value_stack_or_partially_extend_it() {
    let mut module = caller(Asset(0), 1, Push(NUMBER));
    let depth = VALUE_SLOT_LIMIT - 3;
    module.code.splice(..0, std::iter::repeat_n(Push(3), depth));
    let mut vm = start(module);
    run(&mut vm).unwrap();
    let error = vm
        .complete_screen(&[0; 4].map(NativeValue::from))
        .unwrap_err();
    assert_eq!(error.fault, Fault::AuthoredLimit);
    assert_eq!(vm.value_depth(), depth);
}

#[test]
fn invalid_root_reply_faults_before_screen_halts() {
    let interface = contract();
    let mut entry = function("run", 0, 2, 2, 4);
    entry.parameter_layout = Sequence(vec![interface.request.layout.clone()]);
    let program = Program::from_authored(Module {
        functions: vec![entry],
        screen: Some(interface),
        code: vec![Push(1), Push(3), Push(1), Push(2), ReturnValues(4)],
        ..Module::default()
    })
    .unwrap();
    let mut vm = Vm::with_arguments(Arc::new(program), 0, &[0, 0]).unwrap();
    let error = run(&mut vm).unwrap_err();
    assert_eq!((error.pc, error.fault), (4, Fault::Type(Type::Bool)));
    assert!(vm.result_values().is_none());
}
