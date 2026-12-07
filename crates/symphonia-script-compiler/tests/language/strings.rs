use crate::support::{compile_for, run, run_with};
use std::sync::Arc;
use symphonia_script::vm::{AuthoredBindings, Fault, Host, NativeResult, Vm};
use symphonia_script::{
    Op, Program,
    authored::{NativeDeclaration, Type},
};
use symphonia_script_compiler::{compile, format};

const TAKE: NativeDeclaration = NativeDeclaration::function(
    "native::take",
    1,
    &[Type::String, Type::I32, Type::Message],
    None,
);
#[derive(Default)]
struct Capture(Vec<i32>);
impl Host for Capture {
    const AUTHORED_NATIVES: AuthoredBindings<Self> =
        AuthoredBindings::new().register_typed(TAKE, |host, args, _| {
            host.0 = args.to_vec();
            Ok(NativeResult::Continue(None))
        });
}

#[test]
fn imported_constants_use_scalar_arguments_and_strings_stay_separate_from_messages() {
    let sources = [
        (
            "symbols",
            r#"script library;
            pub const Tail: string = "Bone_sippo01";
            pub const Wing: string = "羽";
            pub const TailAlias: string = Tail;
            pub const TailVisible: i32 = 147;
        "#,
        ),
        (
            "main",
            r#"script model;
            use symbols;
            use native;
            pub fn main() -> i32 {
                let text: string = name();
                let mut flag = symbols::TailVisible;
                flag += 1;
                native::take(text, symbols::TailVisible, "Bone_sippo01");
                if text != "Bone_sippo01" || symbols::Tail != symbols::TailAlias {
                    return 0;
                }
                return flag;
            }
            fn name() -> string { return symbols::Tail; }
        "#,
        ),
    ];
    let program = Arc::new(compile("main", &sources, &[TAKE]).unwrap().program);
    let mut host = Capture::default();
    assert_eq!(run(&program, &mut host, 1000).unwrap(), [148]);
    let module = program.authored().unwrap();
    assert_eq!(module.strings, ["Bone_sippo01", "羽"]);
    assert_eq!(module.texts, ["Bone_sippo01"]);
    assert_eq!(host.0[0..2], [0, 147]);
    assert_eq!(host.0[2..], [0; Type::Message.slots()]);
    for (name, source) in &sources {
        let formatted = format(name, source).unwrap();
        assert_eq!(format(name, &formatted).unwrap(), formatted);
    }
}

#[test]
fn declaration_only_libraries_validate_constants_without_synthetic_executable_code() {
    let source = r#"script library;
        pub struct Node { key: string, }
        pub const TailVisible: i32 = 147;
        pub const Tail = Node{key:"tail"};"#;
    let formatted = format("catalogue", source).unwrap();
    assert!(formatted.contains(r#"pub const Tail = Node { key: "tail" };"#));
    assert_eq!(format("catalogue", &formatted).unwrap(), formatted);
    let catalogue = |source: &str| compile("catalogue", &[("catalogue", source)], &[]);
    let program = Arc::new(catalogue(source).unwrap().program);
    let module = program.authored().unwrap();
    assert!(module.code.is_empty() && module.functions.is_empty());
    assert_eq!(module.strings, ["tail"]);
    let missing = Vm::new(program.clone(), program.entry()).err().unwrap();
    assert_eq!(missing.fault, Fault::Pc);
    for source in [
        "script library; pub const Tail: i32 = \"bad\";",
        "script library; pub const Tail: string = 147;",
        "script field; pub const TailVisible: i32 = 147;",
        "script model; pub const Tail: string = \"tail\";",
        "script library; const Tail: string = \"tail\"; fn main() { let value: Message = Tail; }",
        "script library; fn main() { let value = \"tail\" + \"wing\"; }",
    ] {
        assert!(catalogue(source).is_err(), "{source}");
    }
}

#[test]
fn immutable_strings_validate_separately_from_messages_across_calls_and_native_results() {
    const ECHO: NativeDeclaration =
        NativeDeclaration::function("echo", 3, &[Type::String], Some(Type::String));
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
    let source = r#"script field;
        pub task main(input: string) -> string { return helper(input); }
        fn helper(input: string) -> string { return echo(input); }
        fn literals() {
            let first: string = "dialogue";
            let second: string = "模型";
            let message: Message = "dialogue";
        }
    "#;
    let program = Arc::new(compile_for::<Echo>(source).program);
    let module = || program.authored().unwrap().clone();
    assert_eq!(program.authored().unwrap().strings[1], "模型");
    let invalid_string = Fault::Type(Type::String);
    for value in [-1, 2] {
        let error = Vm::validate_values(&program, 0, &[value.into()], |_, _| Ok(())).unwrap_err();
        assert_eq!(error.fault, invalid_string, "input {value}");
    }
    let mut invalid = module();
    invalid.code[0] = Op::Push(2);
    let invalid = Arc::new(Program::from_authored(invalid).unwrap());
    for (program, input, result, calls, expected) in [
        (&program, 1, None, 1, Ok(vec![1])),
        (&program, 1, Some(-1), 1, Err(invalid_string.clone())),
        (&program, 1, Some(2), 1, Err(invalid_string.clone())),
        (&invalid, 0, None, 0, Err(invalid_string)),
    ] {
        let mut host = Echo { result, calls: 0 };
        let observed = run_with(program, &mut host, 100, &[input.into()]);
        assert_eq!(observed, expected, "input {input}, result {result:?}");
        assert_eq!(host.calls, calls);
    }
    let mut duplicate = module();
    duplicate.strings.push("模型".into());
    assert!(Program::from_authored(duplicate).is_err());
}
