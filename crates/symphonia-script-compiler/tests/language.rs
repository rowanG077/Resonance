mod support;
use std::{collections::BTreeMap, sync::Arc};
use support::{compile_main, native, run, start};
use symphonia_script::authored::{
    MessagePart, NativeDeclaration, State, StateScope, TextReferenceKind, Type, VALUE_SLOT_LIMIT,
};
use symphonia_script::vm::{
    AuthoredBindings, Fault, Host, Memory, NativeResult, NativeValue, RunEvent, Vm,
};
use symphonia_script_compiler::{
    Compilation, ScriptKind, compile, compile_menu_painter, format, script_kind,
};

const WAIT: NativeDeclaration = NativeDeclaration {
    name: "game::wait",
    opcode: 1023,
    parameters: &[Type::Ticks],
    result: None,
    suspends: true,
};
const RECORD: NativeDeclaration = native("game::record", 2, &[Type::I32], None);
const TEXT: NativeDeclaration = native("game::text", 3, &[Type::Message], None);
const ASSET: NativeDeclaration = native("game::emit", 4, &[Type::Asset("game::Projectile")], None);

#[derive(Default)]
struct TestHost {
    records: Vec<i32>,
    waits: Vec<i32>,
    state: symphonia_script::authored::ScriptState,
    menu: BTreeMap<(StateScope, String), i32>,
}
fn record(host: &mut TestHost, args: &[i32], _: &mut Memory) -> Result<NativeResult, String> {
    host.records.push(args[0]);
    Ok(NativeResult::Continue(None))
}

impl Host for TestHost {
    fn load_menu_state(&self, slot: &State) -> Result<Option<i32>, String> {
        Ok(self.menu.get(&(slot.scope, slot.name.clone())).copied())
    }
    fn store_menu_state(&mut self, slot: &State, value: i32) -> Result<(), String> {
        self.menu.insert((slot.scope, slot.name.clone()), value);
        Ok(())
    }
    fn load_state(&self, name: &str) -> Result<Option<NativeValue>, String> {
        Ok(self.state.get(name).cloned())
    }
    fn store_state(&mut self, name: &str, value: NativeValue) -> Result<(), String> {
        self.state.insert(name.into(), value);
        Ok(())
    }
    const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::<Self>::new()
        .register_typed(WAIT, |host, args, _| {
            host.waits.push(args[0]);
            Ok(NativeResult::Suspend)
        })
        .register_typed(RECORD, record)
        .register_typed(TEXT, record)
        .register_typed(ASSET, record);
}
// Each row pairs the diagnostic substring with the complete rejected source.
#[track_caller]
fn reject_cases(cases: &str, natives: &[NativeDeclaration]) {
    assert!(!cases.is_empty());
    for line in cases.lines() {
        let (expected, source) = line.split_once('\t').expect("diagnostic and source");
        let error = compile_main(source, natives).unwrap_err();
        assert!(error.message.contains(expected), "{source}: {error}");
        assert_eq!(error.location.file, "main", "{source}");
        assert!(
            error.location.line > 0 && error.location.column > 0,
            "{source}"
        );
    }
}

fn build(source: &str) -> Compilation {
    support::compile_for::<TestHost>(source)
}
fn script(source: &str) -> Arc<symphonia_script::Program> {
    Arc::new(build(source).program)
}

#[track_caller]
fn formatted(name: &str, source: &str) -> String {
    let output = format(name, source).unwrap();
    assert_eq!(format(name, &output).unwrap(), output);
    output
}

fn execute(source: &str) -> (TestHost, Vec<i32>) {
    let program = script(source);
    let mut vm = start(&program);
    let mut host = TestHost::default();
    let mut memory = Memory::default();
    loop {
        match vm.run(&mut host, &mut memory, 10_000).unwrap().event {
            RunEvent::Halted => break,
            RunEvent::Suspended { .. } => vm.complete(None, &mut memory).unwrap(),
            RunEvent::SuspendedTask { .. } => panic!("test did not install a child-task host"),
        }
    }
    (host, vm.result().unwrap())
}

#[test]
fn readable_task_keeps_its_call_frames_and_locals_across_native_waits() {
    let (host, result) = execute(
        r#"
        script field;
        use game;
        pub task main() -> i32 {
            let mut total = 0;
            for age in 1..4 {
                total += await step(age);
            }
            return total;
        }
        task step(age: i32) -> i32 {
            let before = age * 2;
            await game::wait(ticks(age));
            game::record(before);
            return before + 1;
        }
    "#,
    );
    assert_eq!(host.waits, [1, 2, 3]);
    assert_eq!(host.records, [2, 4, 6]);
    assert_eq!(result, [15]);
}

#[test]
fn external_arguments_are_checked_before_script_execution_including_aggregate_domains() {
    let program = script(
        r#"
        script field;
        pub task main(enabled: bool, delay: Ticks, factor: f32) -> i32 {
            if enabled { return i32(delay) + i32(factor); }
            return 0;
        }
    "#,
    );
    let finite = 3.5f32.to_bits() as i32;
    for (arguments, expected) in [
        ([2, 2, finite], Type::Bool),
        ([1, -1, finite], Type::Ticks),
        ([1, 2, f32::NAN.to_bits() as i32], Type::F32),
        ([1, 2, f32::INFINITY.to_bits() as i32], Type::F32),
        ([1, 2, f32::NEG_INFINITY.to_bits() as i32], Type::F32),
    ] {
        let entry = program.entry();
        for error in [
            Vm::validate_arguments(&program, entry, &arguments).err(),
            Vm::with_arguments(program.clone(), entry, &arguments).err(),
        ] {
            assert_eq!(error.unwrap().fault, Fault::Type(expected), "{arguments:?}");
        }
    }
    let mut vm = Vm::with_arguments(program.clone(), program.entry(), &[1, 2, finite]).unwrap();
    vm.run(&mut TestHost::default(), &mut Memory::default(), 100)
        .unwrap();
    assert_eq!(vm.result(), Some(vec![5]));

    let aggregate = script(
        r#"
        script field;
        enum Choice { Flag(bool), Float(f32), Nothing }
        struct Settings { flags: [bool; 2], delay: Ticks, choice: Option<Choice> }
        pub task main(settings: Settings) {}
    "#,
    );
    for arguments in [
        [1, 0, 2, 1, 1, (-2.0f32).to_bits() as i32],
        [1, 0, 2, 1, 0, 1],
        [1, 0, 2, 0, 0, 0],
    ] {
        Vm::with_arguments(aggregate.clone(), aggregate.entry(), &arguments).unwrap();
    }
    for arguments in [
        [1, 2, 2, 0, 0, 0],  // array bool
        [1, 0, -1, 0, 0, 0], // nested ticks
        [1, 0, 2, 1, 0, 2],  // selected bool payload
        [1, 0, 2, 1, 1, f32::NAN.to_bits() as i32],
        [1, 0, 2, 2, 0, 0], // invalid Option tag
        [1, 0, 2, 1, 3, 0], // invalid enum tag
        [1, 0, 2, 0, 0, 1], // inactive payload padding
    ] {
        assert!(
            Vm::with_arguments(aggregate.clone(), aggregate.entry(), &arguments).is_err(),
            "accepted {arguments:?}"
        );
    }
}

#[test]
fn duration_conversion_and_arithmetic_fault_before_invalid_values_escape() {
    let invalid_ticks = Fault::Type(Type::Ticks);
    for (body, fault) in [
        (
            "let delay = ticks(-1); return delay < 0ticks;",
            invalid_ticks.clone(),
        ),
        (
            "let delay = 2ticks - 3ticks; return delay < 0ticks;",
            invalid_ticks.clone(),
        ),
        (
            "let mut delay = 2ticks; delay -= 3ticks; return delay < 0ticks;",
            invalid_ticks,
        ),
        (
            "let delay = 2147483647ticks + 1ticks; return delay == 0ticks;",
            Fault::Overflow,
        ),
        (
            "let delay = 1ticks / 0ticks; return delay == 0ticks;",
            Fault::DivisionByZero,
        ),
    ] {
        let program = script(&format!("script field; pub fn main() -> bool {{ {body} }}"));
        assert_eq!(
            run(&program, &mut TestHost::default(), 100),
            Err(fault),
            "{body}"
        );
    }
    let (_, result) = execute(
        r#"
        script field;
        pub fn main() -> i32 {
            let mut delay = ticks(3) + 2ticks;
            delay *= 2ticks;
            delay /= 2ticks;
            delay -= 1ticks;
            let remainder = delay % 3ticks;
            return i32(remainder) + (!0 & 15) + i32(ticks(0));
        }
    "#,
    );
    assert_eq!(result, [16]);
}

#[test]
fn enum_constants_pad_short_variants_and_preserve_string_payloads() {
    let (_, result) = execute(
        r#"
        script field;
        enum Caption { Key(string), Artwork(string, string) }
        const captions = [Caption::Key("hp"), Caption::Artwork("hp", "HP")];
        pub fn main() -> [Caption; 2] { return captions; }
    "#,
    );
    assert_eq!(result, [0, 0, 0, 1, 0, 1]);
}

#[test]
fn records_arrays_enums_and_options_have_value_semantics() {
    let (_, result) = execute(
        r#"
        script field;
        struct Point { x: i32, y: i32 }
        enum Result { Value(Point), Missing }
        const EMPTY_ROWS: [[i32; 0]; 2] = [[], []];
        pub fn main() -> i32 {
            let mut rows = 0;
            for row in EMPTY_ROWS { rows += 1; }
            if rows != 2 { return -1; }
            let mut points = [Point { x: 2, y: 3 }, Point { x: 4, y: 5 }];
            let original = points;
            points[1].x = 12;
            let candidate = Result::Value(points[1]);
            let mut sum = 0;
            for point in original { sum += point.x; }
            let maybe: Option<i32> = Some(sum);
            match maybe {
                Some(value) => { sum = value + 1; },
                None => { sum = 0; },
            }
            match candidate {
                Result::Value(point) => { return sum + swap(point).y; },
                Result::Missing => { return 0; },
            }
        }
        fn swap(point: Point) -> Point {
            return Point { y: point.x, x: point.y };
        }
    "#,
    );
    assert_eq!(result, [19]);
}

#[test]
fn utf8_text_and_asset_references_are_module_data_not_vm_strings() {
    let compilation = build(
        r#"
        script field;
        use game;
        message greeting = "こんにちは、Lloyd!\nChosen’s journey.";
        asset bolt: game::Projectile = "effects/bolt";
        pub fn main() { game::text(greeting); game::emit(bolt); }
    "#,
    );
    assert_eq!(
        compilation.program.authored().unwrap().texts,
        ["こんにちは、Lloyd!\nChosen’s journey."]
    );
    assert_eq!(compilation.assets.len(), 1);
    assert_eq!(compilation.assets[0].path, "effects/bolt");
}

#[test]
fn imports_are_transitive_checked_and_recorded() {
    let sources = BTreeMap::from([
        (
            "main".into(),
            "script field; use helpers; pub fn main() -> i32 { return helpers::twice(6); }".into(),
        ),
        (
            "helpers".into(),
            "script library; pub fn twice(x: i32) -> i32 { return x * 2; }".into(),
        ),
    ]);
    let program = Arc::new(compile("main", &sources, &[]).unwrap().program);
    assert_eq!(run(&program, &mut TestHost::default(), 100).unwrap(), [12]);
}

#[test]
fn short_circuiting_loop_control_and_explicit_float_conversions() {
    let (_, result) = execute(
        r#"
        script field;
        pub fn main() -> i32 {
            let mut count = 0;
            let mut total = 0;
            while count < 10 {
                count += 1;
                if count == 2 { continue; }
                if count == 5 { break; }
                if true || 1 / 0 == 3 { total += count; }
                if false && 1 / 0 == 0 { return 99; }
            }
            return total + i32(f32(3) * 2.5);
        }
    "#,
    );
    assert_eq!(result, [15]);
}

#[test]
fn diagnostics_reject_unimplemented_or_unsafe_semantics() {
    reject_cases(include_str!("diagnostics/semantics.tsv"), &[WAIT]);
}

#[test]
fn spawned_tasks_join_through_host_hooks_with_typed_aggregate_results() {
    #[derive(Default)]
    struct TaskHost {
        spawned: Vec<(u16, Vec<i32>)>,
        joins: Vec<i32>,
        ready: Option<Vec<i32>>,
    }
    impl Host for TaskHost {
        fn spawn(&mut self, function: u16, arguments: &[i32]) -> Result<i32, String> {
            self.spawned.push((function, arguments.to_vec()));
            Ok(16 + self.spawned.len() as i32)
        }
        fn join(&mut self, handle: i32) -> Result<Option<Vec<i32>>, String> {
            self.joins.push(handle);
            Ok(self.ready.take())
        }
    }
    let source = r#"
        script field;
        struct Pair { x: i32, y: i32 }
        pub task main() -> i32 {
            let child: Task<Pair> = spawn work(Pair { x: 4, y: 9 });
            let pair = await child;
            let finished: Task = spawn done();
            await finished;
            return pair.x + pair.y;
        }
        task work(pair: Pair) -> Pair { return Pair { x: pair.x * 2, y: pair.y }; }
        task done() {}
    "#;
    let compilation = compile_main(source, &[]).unwrap();
    let program = Arc::new(compilation.program);
    let mut parent = start(&program);
    let mut host = TaskHost::default();
    let mut memory = Memory::default();
    assert_eq!(
        parent.run(&mut host, &mut memory, 100).unwrap().event,
        RunEvent::SuspendedTask { handle: 17 }
    );
    let (function, arguments) = &host.spawned[0];
    let entry = program.authored().unwrap().functions[usize::from(*function)].entry;
    let mut child = Vm::with_arguments(program.clone(), entry, arguments).unwrap();
    assert_eq!(
        child.run(&mut host, &mut memory, 100).unwrap().event,
        RunEvent::Halted
    );
    assert_eq!(child.result(), Some(vec![8, 9]));
    parent.complete_task(&child.result().unwrap()).unwrap();
    // A completed unit child can join immediately without inventing a wait tick.
    host.ready = Some(vec![]);
    assert_eq!(
        parent.run(&mut host, &mut memory, 100).unwrap().event,
        RunEvent::Halted
    );
    assert_eq!(parent.result(), Some(vec![17]));
    assert_eq!(host.joins, [17, 18]);
    assert_eq!(host.spawned.len(), 2);
}

#[test]
fn task_handles_remain_typed_and_local_to_the_owning_task() {
    reject_cases(include_str!("diagnostics/task_handles.tsv"), &[]);
}

#[test]
fn defer_unwinds_lexical_scopes_in_reverse_order_on_every_orderly_exit() {
    let (host, result) = execute(
        r#"
        script field;
        use game;
        pub task main() -> i32 {
            let mut value = 1;
            defer { game::record(value); value = 99; }
            defer { game::record(20); }
            {
                let value = 2;
                defer { game::record(value); }
                defer { game::record(3); }
            }
            for index in 0..3 {
                defer { game::record(30 + index); }
                if index == 0 { continue; }
                if index == 1 { break; }
            }
            while value < 3 {
                defer { game::record(40 + value); }
                value += 1;
                if value == 2 { continue; }
            }
            {
                let mut value = 7;
                defer { game::record(value); value = 70; }
                return value;
            }
        }
    "#,
    );
    assert_eq!(host.records, [3, 2, 30, 31, 42, 43, 7, 20, 3]);
    // Evaluate the return value before cleanup mutates its original local slot.
    assert_eq!(result, [7]);
}

#[test]
fn cleanup_cannot_suspend_spawn_escape_or_capture_later_bindings() {
    reject_cases(include_str!("diagnostics/cleanup.tsv"), &[WAIT, RECORD]);
    let (host, _) = execute(
        r#"
        script field;
        use game;
        fn main() {
            defer {
                defer { game::record(9); }
                for index in 0..3 {
                    if index == 0 { continue; }
                    game::record(index);
                    break;
                }
            }
        }
    "#,
    );
    assert_eq!(host.records, [1, 9]);
}

const CHARACTER_TYPE: Type = Type::TextReference {
    name: "game::text::Character",
    kind: TextReferenceKind::Character,
};
const ITEM_TYPE: Type = Type::TextReference {
    name: "game::text::Item",
    kind: TextReferenceKind::Item,
};
const CHARACTER: NativeDeclaration = native(
    "game::text::character",
    1,
    &[Type::I32],
    Some(CHARACTER_TYPE),
);
const ITEM: NativeDeclaration = native("game::text::item", 2, &[Type::I32], Some(ITEM_TYPE));
const REPORT: NativeDeclaration = native(
    "game::report",
    3,
    &[Type::I32, Type::Message, Type::I32],
    None,
);

#[test]
fn imported_templates_are_fixed_values_returned_from_functions_and_checked_at_native_boundaries() {
    #[derive(Default)]
    struct Messages(Vec<Vec<i32>>);
    impl Host for Messages {
        const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::<Self>::new()
            .register_typed(CHARACTER, |_, args, _| {
                Ok(NativeResult::Continue(Some(args[0])))
            })
            .register_typed(ITEM, |_, args, _| Ok(NativeResult::Continue(Some(args[0]))))
            .register_typed(REPORT, |host, args, _| {
                host.0.push(args.to_vec());
                Ok(NativeResult::Continue(None))
            });
    }
    let sources = BTreeMap::from([
        ("main".into(), r#"
        script field;
            use messages::found;
            use game::text;
            use game;
            pub fn main() {
                game::report(7, describe(text::character(1), text::item(2), -3), 9);
                game::report(11, "{{{who}}}: {count} × {item}.\n世界", 13);
            }
            fn describe(who: text::Character, item: text::Item, count: i32) -> Message {
                let message = found(who, item, count);
                return message;
            }
        "#.into()),
        ("messages".into(), r#"
        script field;
            use game::text;
            pub message found(who: text::Character, item: text::Item, count: i32) = "{{{who}}}: {count} × {item}.\n世界";
            pub message reordered(item: text::Item, who: text::Character, count: i32) = "{{{who}}}: {count} × {item}.\n世界";
        "#.into()),
    ]);
    let compilation = compile("main", &sources, &[CHARACTER, ITEM, REPORT]).unwrap();
    let program = Arc::new(compilation.program);
    let module = program.authored().unwrap();
    assert_eq!(module.texts.len(), 3);
    assert_eq!(module.templates.len(), 2);
    assert_eq!(module.templates[&0].parameters[0].ty, CHARACTER_TYPE);
    assert_eq!(module.templates[&1].parameters[0].ty, ITEM_TYPE);
    assert_eq!(
        module.templates[&0].parts,
        [
            MessagePart::Text("{".into()),
            MessagePart::Argument(0),
            MessagePart::Text("}: ".into()),
            MessagePart::Argument(2),
            MessagePart::Text(" × ".into()),
            MessagePart::Argument(1),
            MessagePart::Text(".\n世界".into()),
        ]
    );
    let mut host = Messages::default();
    run(&program, &mut host, 500).unwrap();
    assert_eq!(
        host.0,
        [
            vec![7, 0, 1, 2, -3, 0, 0, 0, 0, 0, 9],
            vec![11, 2, 0, 0, 0, 0, 0, 0, 0, 0, 13]
        ]
    );
    formatted("messages", &sources["messages"]);
}

#[test]
fn template_placeholders_types_and_bounds_fail_before_activation() {
    reject_cases(
        include_str!("diagnostics/templates.tsv"),
        &[CHARACTER, ITEM],
    );
    let invalid = NativeDeclaration {
        result: Some(Type::Message),
        ..REPORT
    };
    let error = compile_main("script field; fn main() {}", &[invalid]).unwrap_err();
    assert!(error.message.contains("cannot return a Message"));
}

const VIEW: Type = Type::Collection {
    name: "view::Values",
    element: &Type::I32,
    count: "view::count",
    get: "view::get",
};
const VIEW_ALL: NativeDeclaration = native("view::all", 5, &[], Some(VIEW));
const VIEW_COUNT: NativeDeclaration = native("view::count", 0x306, &[VIEW], Some(Type::I32));
const VIEW_GET: NativeDeclaration = native("view::get", 0x307, &[VIEW, Type::I32], Some(Type::I32));

#[test]
fn host_collection_iteration_retains_one_view_and_propagates_lifetime_and_bounds_errors() {
    #[derive(Default)]
    struct ViewHost {
        values: Vec<i32>,
        valid: bool,
        created: usize,
        counted: usize,
        indices: Vec<i32>,
    }
    impl ViewHost {
        fn check(&self, handle: i32) -> Result<(), String> {
            if self.valid && handle == 42 {
                Ok(())
            } else {
                Err("stale view".into())
            }
        }
    }
    impl Host for ViewHost {
        const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::<Self>::new()
            .register_typed(VIEW_ALL, |host, _, _| {
                host.created += 1;
                Ok(NativeResult::Continue(Some(42)))
            })
            .register_typed(VIEW_COUNT, |host, args, _| {
                host.check(args[0])?;
                host.counted += 1;
                let count = i32::try_from(host.values.len()).map_err(|_| "view too large")?;
                Ok(NativeResult::Continue(Some(count)))
            })
            .register_typed(VIEW_GET, |host, args, _| {
                host.check(args[0])?;
                host.indices.push(args[1]);
                let value = host
                    .values
                    .get(args[1] as usize)
                    .ok_or("view index out of range")?;
                Ok(NativeResult::Continue(Some(*value)))
            })
            .register_typed(WAIT, |_, _, _| Ok(NativeResult::Suspend));
    }
    let source = r#"
        script field;
        use view;
        use game;
        pub task main() -> i32 {
            let mut sum = 0;
            for value in view::all() {
                await game::wait(1ticks);
                if value == 2 { continue; }
                sum += value;
                if sum >= 8 { break; }
            }
            return sum;
        }
    "#;
    let compiled = support::compile_for::<ViewHost>(source);
    let program = Arc::new(compiled.program);
    for failure in [None, Some("stale view"), Some("view index out of range")] {
        let mut vm = start(&program);
        let mut host = ViewHost {
            values: vec![1, 2, 3, 4, 5],
            valid: true,
            ..Default::default()
        };
        let mut memory = Memory::default();
        assert!(matches!(
            vm.run(&mut host, &mut memory, 500).unwrap().event,
            RunEvent::Suspended { .. }
        ));
        match failure {
            Some("stale view") => host.valid = false,
            Some(_) => host.values.clear(),
            None => {}
        }
        loop {
            vm.complete(None, &mut memory).unwrap();
            let result = vm.run(&mut host, &mut memory, 500);
            if let Some(message) = failure {
                assert!(result.unwrap_err().to_string().contains(message));
                break;
            }
            if matches!(result.unwrap().event, RunEvent::Halted) {
                break;
            }
        }
        assert_eq!((host.created, host.counted), (1, 1));
        if failure.is_none() {
            assert_eq!(host.indices, [0, 1, 2, 3]);
            assert_eq!(vm.result(), Some(vec![8]));
        }
    }
}

#[test]
fn collection_descriptors_are_checked_before_lowering() {
    let bad_view = |element, get| NativeDeclaration {
        result: Some(Type::Collection {
            name: "view::Bad",
            element,
            count: "view::count",
            get,
        }),
        ..VIEW_ALL
    };
    let suspended = NativeDeclaration {
        suspends: true,
        ..VIEW_GET
    };
    let boolean_count = NativeDeclaration {
        result: Some(Type::Bool),
        ..VIEW_COUNT
    };
    let missing_index = NativeDeclaration {
        parameters: &[VIEW],
        ..VIEW_GET
    };
    for declarations in [
        vec![VIEW_ALL, VIEW_COUNT],
        vec![VIEW_ALL, VIEW_COUNT, suspended],
        vec![VIEW_ALL, boolean_count, VIEW_GET],
        vec![VIEW_ALL, VIEW_COUNT, missing_index],
        vec![bad_view(&Type::I32, "view::count"), VIEW_COUNT, VIEW_GET],
        vec![bad_view(&Type::Message, "view::get"), VIEW_COUNT, VIEW_GET],
    ] {
        let error = compile_main("script field; fn main() {}", &declarations).unwrap_err();
        assert!(error.message.contains("collection"), "{error}");
    }
}

#[test]
fn formatting_preserves_comments_and_utf8_and_is_idempotent() {
    let source = "// café\nscript field;\nuse game;pub task main(){/* keep 日本 */ await game::wait(1ticks);game::text(\"hello\\n世界\");}";
    let formatted = formatted("main", source);
    assert!(formatted.contains("// café"));
    assert!(formatted.contains("/* keep 日本 */"));
    assert!(formatted.contains("世界"));
    build(&formatted);
}

const AUTHORED_KINDS: [ScriptKind; 4] = [
    ScriptKind::Field,
    ScriptKind::Menu,
    ScriptKind::Model,
    ScriptKind::Library,
];

#[test]
fn script_headers_are_required_unambiguous_and_preserved_by_formatting() {
    for kind in AUTHORED_KINDS {
        let source = format!("// Host declaration\nscript {kind};pub task run(){{}}");
        assert_eq!(script_kind("main", &source).unwrap(), kind);
        assert_eq!(compile_main(&source, &[]).unwrap().kind, kind);
        let formatted = formatted("main", &source);
        assert!(formatted.starts_with(&format!("// Host declaration\nscript {kind};\n")));
    }
    for (source, expected) in [
        ("pub fn main() {}", "expected 'script field;'"),
        ("script battle; fn main() {}", "unknown script kind"),
        (
            "script model; script field; fn main() {}",
            "only be declared once",
        ),
        (
            "script model; fn main() {} script model;",
            "only be declared once",
        ),
        ("use game; script field; fn main() {}", "must precede"),
        ("script field fn main() {}", "expected ';'"),
    ] {
        let error = script_kind("main", source).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
        assert!(compile_main(source, &[]).is_err());
        assert!(format("main", source).is_err());
    }
}

#[test]
fn imports_respect_script_kinds_and_libraries_use_the_entry_hosts_natives() {
    for root in AUTHORED_KINDS {
        for imported in AUTHORED_KINDS {
            for import in ["helpers", "helpers::value"] {
                let sources = BTreeMap::from([
                    (
                        "main".into(),
                        format!("script {root}; use {import}; pub task run() {{}}"),
                    ),
                    (
                        "helpers".into(),
                        format!("script {imported}; pub fn value() {{}}"),
                    ),
                ]);
                let result = compile("main", &sources, &[]);
                if root == imported || imported == ScriptKind::Library {
                    assert_eq!(result.unwrap().kind, root);
                } else {
                    let error = result.unwrap_err();
                    assert!(
                        error
                            .message
                            .contains(&format!("{root} script cannot use {imported} module")),
                        "{error}"
                    );
                    assert_eq!(error.location.file, "main");
                }
            }
        }
    }
    let sources = BTreeMap::from([
        (
            "main".into(),
            "script model; use shared; pub fn main() { shared::record(); }".into(),
        ),
        (
            "shared".into(),
            "script library; use game; pub fn record() { game::record(4); }".into(),
        ),
    ]);
    assert!(compile("main", &sources, &[RECORD]).is_ok());
    assert!(compile("main", &sources, &[]).is_err());
}

#[test]
fn menu_entry_requires_a_public_run_task_with_matching_request_and_reply() {
    for entry in [
        "pub task open() {}",
        "task run() {}",
        "pub fn run() {}",
        "pub task run(n: i32) {}",
        "pub task run() -> i32 { return 1; }",
    ] {
        let sources = BTreeMap::from([("screen".into(), format!("script menu; {entry}"))]);
        let error = compile("screen", &sources, &[]).unwrap_err();
        assert!(error.message.contains("pub task run()"), "{error}");
    }
}

#[test]
fn controller_and_painter_share_typed_slots_by_scope_and_qualified_name() {
    let shared = r#"
        script library;
        pub enum Mode { Idle = 5, Open = 9 }
        pub struct Row { count: i32 }
        pub struct View { mode: Mode, rows: [Row; 2] }
        pub instance view: View = View {
            rows: [Row { count: 3 }, Row { count: 4 }], mode: Mode::Idle
        };
        pub visit index: i32 = 0;
        pub session delta: i32 = 0;
        pub encounter active: bool = false;
    "#;
    let control = r#"
        script menu;
        use shared;
        use game;
        state start: i32 = 1;
        fn change_other_row() -> i32 {
            shared::view.rows[0].count = 8;
            return shared::delta;
        }
        pub task run() {
            shared::index = start;
            shared::delta = 2;
            shared::active = true;
            let mut next = shared::view;
            next.mode = shared::Mode::Open;
            shared::view = next;
            shared::view.rows[shared::index].count += change_other_row();
            await game::wait(1ticks);
            shared::active = false;
        }
    "#;
    let paint = r#"
        script menu;
        use shared;
        use game;
        pub task run() {
            game::record(i32(shared::view.mode));
            if shared::active {
                for row in shared::view.rows { game::record(row.count); }
            }
        }
    "#;
    let sources = BTreeMap::from([
        ("shared".into(), shared.into()),
        ("control".into(), control.into()),
        ("paint".into(), paint.into()),
    ]);
    let control = Arc::new(compile("control", &sources, &[WAIT]).unwrap().program);
    let paint = compile_menu_painter("paint", &sources, &[RECORD]).unwrap();
    let paint = Arc::new(paint.program);
    let redraw = |host: &mut TestHost| run(&paint, host, 1000);
    let mut vm = start(&control);
    let mut host = TestHost::default();
    let mut memory = Memory::default();
    redraw(&mut host).unwrap();
    assert!(host.menu.is_empty());
    assert_eq!(
        vm.run(&mut host, &mut memory, 1000).unwrap().event,
        RunEvent::Suspended {
            opcode: WAIT.opcode
        }
    );
    for (scope, key, value) in [
        (StateScope::Instance, "view.rows[1].count", 6),
        (StateScope::Visit, "index", 1),
        (StateScope::Session, "delta", 2),
        (StateScope::Encounter, "active", 1),
    ] {
        assert_eq!(host.menu[&(scope, format!("shared::{key}"))], value);
    }
    redraw(&mut host).unwrap();
    vm.complete(None, &mut memory).unwrap();
    vm.run(&mut host, &mut memory, 1000).unwrap();
    redraw(&mut host).unwrap();
    assert_eq!(host.records, [5, 9, 8, 6, 9]);
    assert!(host.state.is_empty());

    for (scope, name) in [
        (StateScope::Instance, "shared::view.mode"),
        (StateScope::Encounter, "shared::active"),
    ] {
        let key = (scope, name.to_owned());
        let previous = host.menu.insert(key.clone(), 2).unwrap();
        assert_eq!(redraw(&mut host).unwrap_err(), Fault::State(name.into()));
        host.menu.insert(key, previous);
    }
}

#[test]
fn indexed_menu_write_checks_the_whole_row_before_storing() {
    let source = r#"
        script menu;
        struct Row { active: bool, value: i32 }
        session rows: [Row; 2] = [Row { active: false, value: 1 }, Row { active: true, value: 2 }];
        pub task run(index: i32) -> i32 {
            rows[index] = Row { active: false, value: 9 };
            return rows[index].value;
        }
    "#;
    let program = script(source);
    let mut host = TestHost::default();
    let run = |index, host: &mut TestHost| {
        let mut vm = Vm::with_arguments(program.clone(), 0, &[index]).unwrap();
        vm.run(host, &mut Memory::default(), 1000)
            .map(|_| vm.result().unwrap())
    };
    for index in [-1, 2] {
        assert_eq!(run(index, &mut host).unwrap_err().fault, Fault::Bounds);
        assert!(host.menu.is_empty());
    }
    assert_eq!(run(1, &mut host).unwrap(), [9]);
    assert_eq!(host.menu.len(), 2);
}

#[test]
fn menu_scopes_share_the_slot_limit_and_exclude_persistent_state() {
    let values = vec!["0"; VALUE_SLOT_LIMIT - 3].join(",");
    let source = format!(
        "script menu; state saved: i32 = 1; instance index: i32 = 0;
         visit rows: [i32; {}] = [{values}]; session x: i32 = 0; encounter y: i32 = 0;
         pub task run() {{}}",
        VALUE_SLOT_LIMIT - 3
    );
    build(&source);
    let err = compile_main(&(source + "visit extra: bool = false;"), &[]).unwrap_err();
    assert!(err.message.contains("slots"), "{err}");
}

#[test]
fn menu_restrictions_apply_in_imported_libraries() {
    let sources = |declarations: &str, body: &str| {
        let shared = format!(
            "script library; state saved: i32 = 0; {declarations} pub task update() {{ {body} }}"
        );
        let entry = "use shared; pub task run() { await shared::update(); }";
        BTreeMap::from([
            ("shared".into(), shared),
            ("screen".into(), format!("script menu; {entry}")),
            ("field".into(), format!("script field; {entry}")),
        ])
    };
    for keyword in ["instance", "visit", "session", "encounter"] {
        let decl = format!("struct Row {{ n: i32 }} {keyword} rows: [Row; 1] = [Row {{ n: 1 }}];");
        let scripts = sources(&decl, "rows[0].n += 1;");
        compile("screen", &scripts, &[]).unwrap();
        let err = compile_menu_painter("screen", &scripts, &[]).unwrap_err();
        assert_eq!(err.location.file, "shared");
        assert!(err.message.contains("read-only"), "{err}");
        let err = compile("field", &scripts, &[]).unwrap_err();
        assert_eq!(err.location.file, "shared");
        assert!(err.message.contains("menu"), "{err}");
    }
    let read = sources("", "let n = saved;");
    compile("screen", &read, &[]).unwrap();
    let err = compile_menu_painter("screen", &read, &[]).unwrap_err();
    assert!(err.message.contains("persistent script state"), "{err}");

    for (body, expected) in [
        ("saved += 1;", "only read persistent state"),
        ("let child = spawn work(); await child;", "cannot spawn"),
    ] {
        let scripts = sources("task work() {}", body);
        compile("field", &scripts, &[]).unwrap();
        let error = compile("screen", &scripts, &[]).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
        assert_eq!(error.location.file, "shared");
    }
}

#[test]
fn menu_state_requires_typed_constant_defaults_and_matching_writes() {
    for source in [
        "script model; visit n: i32 = 0; pub task run() {}",
        "script library; visit view = 1;",
        "script library; session text: string = \"program index\";",
        "script library; encounter n: i32 = 0; session m: i32 = n;",
        "script library; visit rows: [bool; 1] = [true]; fn set() { rows[0] = 1; }",
        "script library; instance n: i32 = 0; const c: i32 = n;",
        "script library; struct View { x: bool } instance v: View = View { x: 1 };",
        "script library; struct View { x: i32, y: i32 } instance v: View = View { x: 1, x: 2 };",
        "script library; struct View { x: bool } instance v: View = View { x: true }; fn set() { v.x = 1; }",
    ] {
        let sources = BTreeMap::from([("screen".into(), source.into())]);
        assert!(compile("screen", &sources, &[]).is_err(), "{source}");
    }
}

#[test]
fn enum_discriminants_preserve_types_matching_and_checked_entry_arguments() {
    let source = r#"
        script field;
        enum Marker { Hidden = -0x1, Caravan = 11, Tree, UnknownId90 = 90 }
        pub fn main(marker: Marker) -> i32 {
            match marker {
                Marker::Hidden => { return i32(marker); },
                Marker::Caravan => { return i32(Marker::Tree); },
                Marker::Tree => { return i32(Marker::UnknownId90); },
                Marker::UnknownId90 => { return 0; },
            }
        }
    "#;
    let program = script(source);
    for (tag, expected) in [(-1, -1), (11, 12), (12, 90), (90, 0)] {
        let mut vm = Vm::with_arguments(program.clone(), program.entry(), &[tag]).unwrap();
        vm.run(&mut TestHost::default(), &mut Memory::default(), 1000)
            .unwrap();
        assert_eq!(vm.result(), Some(vec![expected]));
    }
    for tag in [0, 1, 10, 13, 91] {
        assert!(Vm::with_arguments(program.clone(), program.entry(), &[tag]).is_err());
    }
    let formatted = formatted("main", source);
    build(&formatted);
}

#[test]
fn enum_discriminants_reject_ambiguous_values_and_unsafe_conversions() {
    for source in [
        "enum Id { A = 2, B = 2 } pub fn main() {}",
        "enum Id { A = 2, B, C = 3 } pub fn main() {}",
        "enum Id { A = 2147483647, B } pub fn main() {}",
        "enum Id { A = 2147483648 } pub fn main() {}",
        "enum Id { A = 1.0 } pub fn main() {}",
        "enum Id { A = 1ticks } pub fn main() {}",
        "enum Id { A(i32) = 7 } pub fn main() -> i32 { return i32(Id::A(9)); }",
        "enum Id { A = 7 } pub fn main() -> Id { return Id(7); }",
        "enum Id { A = 7 } enum Other { A = 7 } pub fn main() -> Id { return Other::A; }",
    ] {
        assert!(
            compile_main(&format!("script field; {source}"), &[]).is_err(),
            "{source}"
        );
    }
}

#[test]
fn typed_state_is_shared_by_declaring_module_across_programs_and_validated_on_read() {
    let mut sources: BTreeMap<String, String> = [(
        "counter".into(),
        r#"
        script library;
        enum Stop { First = 54, Second = 55 }
        state stop: Stop = Stop::First;
        state entries: i32 = 0;
        pub fn enter() -> i32 {
            entries += 1;
            if stop == Stop::First { stop = Stop::Second; }
            return entries + i32(stop);
        }
    "#
        .into(),
    )]
    .into();
    let mut host = TestHost::default();
    for (module, expected) in [("field", 56), ("world", 57), ("field", 58)] {
        sources.insert(
            module.into(),
            "script field; use counter; pub fn main() -> i32 { return counter::enter(); }".into(),
        );
        let program = Arc::new(compile(module, &sources, &[]).unwrap().program);
        assert_eq!(run(&program, &mut host, 1000).unwrap(), [expected]);
    }
    let program = Arc::new(compile("world", &sources, &[]).unwrap().program);
    host.state.insert("counter::stop".into(), 999.into());
    assert_eq!(
        run(&program, &mut host, 1000),
        Err(Fault::State("counter::stop".into()))
    );
}

#[test]
fn persistent_state_rejects_wrong_domains_constants_and_ephemeral_values() {
    for source in [
        "enum Stop { First = 1 } enum Other { First = 1 } state stop: Stop = Other::First;",
        "state text: string = \"unstable program string index\";",
        "state values: [i32; 1] = [0];",
        "state count: i32 = 0; const copied: i32 = count;",
        "state count = 0;",
        "state count: i32 = 0; fn change() { count = true; }",
    ] {
        assert!(
            compile_main(&format!("script library; {source}"), &[]).is_err(),
            "{source}"
        );
    }
    let sources: BTreeMap<String, String> = [
        (
            "private".into(),
            "script library; state count: i32 = 0;".into(),
        ),
        (
            "main".into(),
            "script field; use private; pub fn main() { private::count = 3; }".into(),
        ),
    ]
    .into();
    assert!(
        compile("main", &sources, &[])
            .unwrap_err()
            .message
            .contains("private")
    );
}
