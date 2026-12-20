use crate::compiler::{Target, compile, format};
use crate::{
    Op, Program,
    authored::{Module, NativeDeclaration, SCREEN_KIND, Type},
};

const PUSH: NativeDeclaration = NativeDeclaration::function(
    "game::ui::push",
    271,
    &[Type::Asset(SCREEN_KIND)],
    Some(Type::I32),
)
.suspending();

const SHARED: &str = r#"
    script library;
    pub struct Request { page: i32, pinned: bool }
    pub struct Other { page: i32, pinned: bool }
    pub enum Reply { Cancelled, Pinned(i32, bool) }
"#;
const CALLER: &str = r#"
    script menu;
    use game::ui;
    use quests::Request;
    use quests::Reply;
    asset Details: ui::Screen<Request, Reply> = "menus/quest/details";
    fn matches_link(link: ui::Screen) -> bool {
        return link == Details && !(Details != link);
    }
    task ask(screen: ui::Screen<Request, Reply>) -> Reply {
        return await ui::push(screen, Request { page: 1, pinned: true });
    }
    pub task run() {
        let reply: Reply = await ask(Details);
    }
"#;
const CHILD: &str = r#"
    script menu;
    use quests::Request;
    use quests::Reply;
    pub task run(q: Request) -> Reply {
        while true {
            if q.page > 0 { return Reply::Pinned(q.page, q.pinned); }
            return Reply::Cancelled;
        }
    }
"#;

fn sources(source: &str) -> [(&str, &str); 2] {
    [("root", source), ("quests", SHARED)]
}

fn module(source: &str) -> Module {
    let compiled = compile("root", &sources(source), &[PUSH]).unwrap();
    compiled.program.authored().unwrap().clone()
}

#[test]
fn caller_and_target_share_a_named_contract() {
    let signature = module(CHILD).screen.unwrap();
    assert_eq!(signature.request.name, "quests::Request");
    assert_eq!(signature.result.name, "quests::Reply");
    assert_eq!(signature.request.layout.slots(), Some(2));
    assert_eq!(signature.result.layout.slots(), Some(3));
    let reference = crate::compiler::native_reference(&[PUSH]);
    assert!(reference.contains("Screen<Request, Reply>, request: Request) -> Reply"));
    let formatted = format("root", CALLER).unwrap();
    assert_eq!(formatted, format("root", &formatted).unwrap());
    let caller = module(&formatted);
    crate::observe!("linked screen";
        caller.screen_assets[&0] => signature;
        caller.code.contains(&Op::CallScreen { opcode: PUSH.opcode, interface: signature });
        Target::Painter(&[]).compile("root", &sources(CHILD)).is_err();
    );
}

#[test]
fn reject_erased_handles_mismatched_requests_and_replies() {
    let alias = r#"asset Alias: ui::Screen = "menus/quest/details"; task ask"#;
    for (from, to, reason) in [
        ("Request { page:", "quests::Other { page:", "expected"),
        ("let reply: Reply", "let reply: i32", "expected"),
        (", Request { page: 1, pinned: true }", "", "one request"),
        ("<Request, Reply>", "", "takes no request"),
        ("<Request, Reply> =", " =", "expected"),
        ("await ui::push", "ui::push", "requires await"),
        ("task ask", alias, "conflicting screen"),
    ] {
        let source = CALLER.replace(from, to);
        let error = compile("root", &sources(&source), &[PUSH]).unwrap_err();
        assert!(error.message.contains(reason), "{source}: {error}");
    }
    let missing = CHILD.replace("return Reply::Cancelled;", "break;");
    let error = compile("root", &sources(&missing), &[]).unwrap_err();
    assert!(error.message.contains("must return a value"), "{error}");
}

#[test]
fn transferable_types_are_bounded_and_independent_of_program_local_tables() {
    let source =
        "script menu; pub task run(q: Option<[bool; 2]>) -> Option<[bool; 2]> { return q; }";
    module(source);
    for ty in [
        "string",
        "Message",
        "Option<string>",
        "[i32; 64]",
        "game::ui::Screen",
    ] {
        let bad = source.replace("Option<[bool; 2]>", ty);
        assert!(compile("root", &sources(&bad), &[PUSH]).is_err(), "{bad}");
    }
    let nested = CALLER
        .replace(", Reply>", ", Option<Reply>>")
        .replace("-> Reply", "-> Option<Reply>")
        .replace("let reply: Reply", "let reply: Option<Reply>");
    module(&format("root", &nested).unwrap());
}

#[test]
fn malformed_screen_contracts_are_rejected_before_execution() {
    let wrong = CHILD.replace("-> Reply", "-> i32");
    let asset = CALLER.replace("ui::Screen<Request, Reply> =", "i32 =");
    let native = NativeDeclaration {
        name: "game::unrelated",
        ..PUSH
    };
    for (source, signature) in [(&wrong[..], PUSH), (&asset, PUSH), (CALLER, native)] {
        assert!(
            compile("root", &sources(source), &[signature]).is_err(),
            "{source}"
        );
    }
    let mut contract = (*module(CHILD).screen.unwrap()).clone();
    contract.request.name.clear();
    assert!(contract.validate().is_err());
}

use super::{
    ASSET, REPLY,
    support::{compile_main, patched, start},
};
use crate::{
    authored::{AssetDeclaration, AssetReference, ScreenRequest, VALUE_SLOT_LIMIT},
    vm::{AuthoredBindings, Fault, Host, Memory, NativeResult, NativeValue, RunEvent, Vm},
};
use Op::{Asset, Push, ReturnValues};
use std::sync::Arc;
const NUMBER: i32 = 1.5_f32.to_bits() as i32;
const BUDGET: u32 = 2048;

fn menu_caller() -> Arc<Program> {
    let source = r#"script field;
        struct Reply { delay: Ticks, flags: [bool; 2] }
        struct Response { child: Option<Reply>, waited: i32 }
        asset Child: game::ui::Screen<Option<f32>, Option<Reply>> = "menus/child";
        asset Other: game::Projectile = "other";
        pub task main() -> Response {
            return await finish(9ticks, await game::ui::push(Child, Some(1.5)));
        }
        task finish(delay: Ticks, child: Option<Reply>) -> Response {
            return Response { child: child, waited: await game::reply(delay) };
        }
    "#;
    Arc::new(compile_main(source, &[PUSH, ASSET, REPLY]).unwrap().program)
}

fn screen_pc(program: &Program) -> usize {
    program
        .authored()
        .unwrap()
        .code
        .iter()
        .position(|op| matches!(op, Op::CallScreen { .. }))
        .unwrap()
}

struct MenuHost;

impl Host for MenuHost {
    const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::new()
        .register_typed_values(PUSH, |_, _, _| panic!("untyped push"))
        .register_typed(REPLY, |_, args, _| {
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
        assert_eq!(request.interface.request.name, "Option<f32>");
        assert_eq!(request.interface.result.name, "Option<main::Reply>");
        assert_eq!(request.values, [1, NUMBER].map(NativeValue::from));
        Ok(())
    }
}

fn event(vm: &mut Vm) -> RunEvent {
    vm.run(&mut MenuHost, &mut Memory::default(), BUDGET)
        .unwrap()
        .event
}

#[test]
fn malformed_screen_or_request_never_reaches_the_host() {
    let program = menu_caller();
    let pc = screen_pc(&program);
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
        let bad = patched(&program, |code| {
            code[pc - 3..pc].clone_from_slice(&[screen, Push(tag), payload]);
        });
        let error = start(&bad)
            .run(&mut MenuHost, &mut Memory::default(), BUDGET)
            .unwrap_err();
        assert_eq!((error.pc, error.fault), (pc as u32, expected));
    }
}

#[test]
fn only_a_valid_typed_reply_consumes_the_wait_and_outer_arguments_survive() {
    let program = menu_caller();
    let pc = screen_pc(&program) as u32;
    let screen = MenuHost.resolve_asset(&program.assets()[0]).unwrap();
    let mut vm = start(&program);
    let mut memory = Memory::default();
    let suspended = |opcode| RunEvent::Suspended { opcode };
    assert_eq!(event(&mut vm), suspended(PUSH.opcode));
    assert_eq!(vm.argument_depth(), 1);
    assert_eq!(
        vm.run(&mut MenuHost, &mut memory, BUDGET)
            .unwrap_err()
            .fault,
        Fault::Suspended
    );

    let native = vm.complete(Some(0), &mut memory).unwrap_err().fault;
    assert_eq!(native, Fault::NotSuspended);
    let task = vm
        .complete_task_values(&[0; 4].map(NativeValue::from))
        .unwrap_err();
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
        assert_eq!((error.pc, error.fault), (pc, expected));
        assert_eq!(vm.value_depth(), 0);
    }
    let mut reply = [1, 3, 0, 1].map(NativeValue::from);
    reply[1] = screen.into();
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
    assert_eq!(event(&mut vm), suspended(REPLY.opcode));
    assert_eq!(retry(&mut vm), Fault::ScreenCompletion);
    vm.complete(Some(5), &mut memory).unwrap();
    assert_eq!(event(&mut vm), RunEvent::Halted);
    assert_eq!(vm.result(), Some(vec![1, 3, 0, 1, 5]));
}

#[test]
fn screen_reply_cannot_overflow_the_value_stack_or_partially_extend_it() {
    let depth = VALUE_SLOT_LIMIT - 3;
    let mut vm = start(&patched(&menu_caller(), |code| {
        code.splice(..0, std::iter::repeat_n(Push(3), depth));
    }));
    event(&mut vm);
    let error = vm
        .complete_screen(&[0; 4].map(NativeValue::from))
        .unwrap_err();
    assert_eq!(error.fault, Fault::AuthoredLimit);
    assert_eq!(vm.value_depth(), depth);
}

#[test]
fn invalid_root_reply_faults_before_screen_halts() {
    let program = compile("root", &sources(CHILD), &[]).unwrap().program;
    let bad = patched(&program, |code| {
        *code = vec![Push(1), Push(3), Push(2), ReturnValues(3)]
    });
    let mut vm = Vm::with_values(bad, 0, &[0.into(), 0.into()]).unwrap();
    let error = vm
        .run(&mut MenuHost, &mut Memory::default(), BUDGET)
        .unwrap_err();
    assert_eq!((error.pc, error.fault), (3, Fault::Type(Type::Bool)));
    assert!(vm.result_values().is_none());
}
