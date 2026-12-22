use std::collections::BTreeMap;
use symphonia_script::{
    Op, Program,
    authored::{Module, NativeDeclaration, SCREEN_KIND, Type},
};
use symphonia_script_compiler::{compile, compile_menu_painter, format};

const PUSH: NativeDeclaration = NativeDeclaration {
    name: "game::ui::push",
    opcode: 271,
    parameters: &[Type::Asset(SCREEN_KIND)],
    result: Some(Type::I32),
    suspends: true,
};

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

fn sources(source: &str) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("root".into(), source.into()),
        ("quests".into(), SHARED.into()),
    ])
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
    let reference = symphonia_script_compiler::native_reference(&[PUSH]);
    assert!(reference.contains("Screen<Request, Reply>, request: Request) -> Reply"));
    let formatted = format("root", CALLER).unwrap();
    assert_eq!(formatted, format("root", &formatted).unwrap());
    let caller = module(&formatted);
    assert_eq!(caller.screen_assets[&0], signature);
    assert_eq!(caller.screen_calls, [signature]);
    assert!(caller.code.contains(&Op::CallScreen {
        opcode: PUSH.opcode,
        interface: 0
    }));
    assert!(compile_menu_painter("root", &sources(CHILD), &[]).is_err());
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
    let mut child = module(CHILD);
    let mut caller = module(CALLER);
    let mut bad = child.clone();
    bad.code[0] = Op::End;
    assert!(Program::from_authored(bad).is_err());
    child.functions[0].results = 1;
    assert!(Program::from_authored(child).is_err());
    let mut bad = caller.clone();
    bad.natives[0].name = "game::unrelated";
    assert!(Program::from_authored(bad).is_err());
    let mut bad = caller.clone();
    bad.screen_calls.clear();
    assert!(Program::from_authored(bad).is_err());
    caller.assets[0].kind = "game::items::Item".into();
    assert!(Program::from_authored(caller).is_err());
}
