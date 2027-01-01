mod assets;
mod boundaries;
mod native_values;
mod screen_interface;
mod stdlib;
mod strings;
mod support;
use crate::authored::{
    MessagePart, NativeDeclaration as Native, State, StateScope, TextReferenceKind, Type,
    VALUE_SLOT_LIMIT,
};
use crate::compiler::{Compilation, ScriptKind, Target, compile, format, script_kind};
use crate::vm::{AuthoredBindings, Fault, Host, Memory, NativeResult, NativeValue, RunEvent, Vm};
use std::{collections::BTreeMap, sync::Arc};
use support::{compile_main, run, run_with, start};

const REPLY: Native =
    Native::function("game::reply", 1, &[Type::Ticks], Some(Type::I32)).suspending();
const WAIT: Native = Native::function("game::wait", 1023, &[Type::Ticks], None).suspending();
const RECORD: Native = Native::function("game::record", 2, &[Type::I32], None);
const TEXT: Native = Native::function("game::text", 3, &[Type::Message], None);
const ASSET: Native = Native::function("game::emit", 4, &[Type::Asset("game::Projectile")], None);

#[derive(Default)]
struct TestHost {
    records: Vec<i32>,
    waits: Vec<i32>,
    state: crate::authored::ScriptState,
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
        .register_typed(REPLY, |host, args, _| {
            host.records.push(args[0]);
            Ok(NativeResult::Suspend)
        })
        .register_typed(RECORD, record)
        .register_typed(TEXT, record)
        .register_typed(ASSET, record);
}
// Each row pairs the diagnostic substring with the complete rejected source.
#[track_caller]
fn reject_cases(cases: &str, natives: &[Native]) {
    assert!(!cases.is_empty());
    for line in cases.lines() {
        let (expected, source) = line.split_once('\t').expect("diagnostic and source");
        let error = compile_main(source, natives).unwrap_err();
        assert!(error.message.contains(expected), "{source}: {error}");
        assert_eq!(error.location.file.as_ref(), "main", "{source}");
        assert!(
            error.location.line > 0 && error.location.column > 0,
            "{source}"
        );
    }
}

fn build(source: &str) -> Compilation {
    support::compile_for::<TestHost>(source)
}
fn script(source: &str) -> Arc<crate::Program> {
    Arc::new(build(source).program)
}

#[track_caller]
fn formatted(name: &str, source: &str) -> String {
    let output = format(name, source).unwrap();
    assert_eq!(format(name, &output).unwrap(), output);
    output
}

// A suspended native resumes on the same memory image. The hook can
// change the host while the script is waiting, before any more instructions.
fn drive<H: Host>(
    vm: &mut Vm,
    host: &mut H,
    budget: u32,
    mut on_wait: impl FnMut(&mut H),
) -> Result<(), crate::vm::VmError> {
    let mut memory = Memory::default();
    loop {
        match vm.run(host, &mut memory, budget)?.event {
            RunEvent::Halted => return Ok(()),
            RunEvent::Suspended { .. } => {
                on_wait(host);
                vm.complete(None, &mut memory)?;
            }
            RunEvent::SuspendedTask { .. } => panic!("test did not install a child-task host"),
        }
    }
}

#[track_caller]
fn execute<const N: usize>(expected: [i32; N], source: &str) -> TestHost {
    let mut vm = start(&script(source));
    let mut host = TestHost::default();
    drive(&mut vm, &mut host, 10_000, |_| {}).unwrap();
    assert_eq!(vm.result().unwrap(), expected, "{source}");
    host
}

#[test]
fn readable_task_keeps_its_call_frames_and_locals_across_native_waits() {
    let host = execute(
        [15],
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
}

#[test]
fn named_bindings_allocate_free_opcodes_and_keep_their_handlers() {
    use crate::{observe, vm::NativeHandler};
    const RESERVED: Native =
        Native::function("wait", 1, &[Type::Ticks], Some(Type::I32)).suspending();
    struct NamedHost;
    impl Host for NamedHost {
        const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::new()
            .register_typed(RESERVED, |_, _, _| Ok(NativeResult::Suspend))
            .function(
                "add",
                Some(&["left", "right"]),
                &[Type::I32, Type::I32],
                Some(Type::I32),
                false,
                NativeHandler::Scalar(|_, a, _| Ok(NativeResult::value(a[0] + a[1]))),
            )
            .function(
                "double",
                Some(&["value"]),
                &[Type::I32],
                Some(Type::I32),
                false,
                NativeHandler::Values(|_, a, _| Ok(NativeResult::value(a[0].as_scalar()? * 2))),
            );
    }
    let natives: Vec<_> = NamedHost::AUTHORED_NATIVES.declarations().collect();
    let names = natives.iter().map(|native| native.parameter_names);
    let opcodes = natives.iter().map(|d| (d.name, d.opcode));
    observe!("named bindings";
        natives[1] => RESERVED;
        names.collect::<Vec<_>>() => [&["left", "right"][..], &[], &["value"]];
        opcodes.collect::<Vec<_>>() => [("add", 0), ("wait", 1), ("double", 2)];
    );
    let source = "script field; pub task main() -> i32 { return double(add(3, 4)); }";
    let compiled = compile_main(source, &natives).unwrap();
    assert_eq!(
        run(&Arc::new(compiled.program), &mut NamedHost, 32).unwrap(),
        [14]
    );
}

#[test]
fn nested_call_frames_keep_private_locals_and_resume_the_existing_native_wait() {
    use crate::{Width, observe};
    let program = script(
        r#"script field; use game;
pub task main() -> i32 {
    let value = await double(7);
    game::text("Bonjour, コレット — café!");
    return value;
}
task double(input:i32) -> i32 {
    let doubled = input * 2;
    let delay = ticks(doubled);
    let response = await game::reply(delay);
    return doubled + response;
}"#,
    );
    assert_eq!(
        program.authored().unwrap().texts[0],
        "Bonjour, コレット — café!"
    );
    let mut memory = Memory::default();
    memory.write(0x20, Width::S32, 42).unwrap();
    let mut host = TestHost::default();
    let mut vms = [start(&program), start(&program)];
    for vm in &mut vms {
        let event = vm.run(&mut host, &mut memory, 100).unwrap().event;
        let trace = vm.source_trace(vm.pc() - 1);
        observe!("native wait";
            event => RunEvent::Suspended {opcode:1};
            trace.iter().map(|frame|frame.function.as_str()).collect::<Vec<_>>() => ["main::double","main::main"];
            trace[1].location.as_ref().unwrap().line => 3;
        );
    }
    let mut cancelled = vms[0].clone();
    observe!("cancel pending native";
        cancelled.cancel();
        !cancelled.cancel();
        cancelled.complete(Some(5), &mut memory).unwrap_err().fault => Fault::Cancelled;
        cancelled.run(&mut host, &mut memory, 100).unwrap_err().fault => Fault::Cancelled;
        cancelled.value_depth() => 0;
        cancelled.argument_depth() => 0;
        cancelled.result() => None;
    );
    for (vm, response) in vms.iter_mut().zip([3, 99]) {
        vm.complete(Some(response), &mut memory).unwrap();
    }
    for vm in &mut vms {
        observe!("resume exactly once";
            vm.run(&mut host,&mut memory,100).unwrap().event => RunEvent::Halted;
            vm.complete(Some(0),&mut memory).unwrap_err().fault => Fault::NotSuspended;
        );
    }
    observe!("private frames, shared event memory";
        vms[0].result() => Some(vec![17]);
        vms[1].result() => Some(vec![113]);
        host.records => [14,14,0,0];
        memory.read(0x20,Width::S32).unwrap() => 42;
    );
}

#[test]
fn fixed_arrays_and_aggregate_returns_share_the_same_frames() {
    execute(
        [9, 12],
        "script field;
        pub fn main() -> [i32; 2] { return pair([9,4]); }
        fn pair(values:[i32; 2]) -> [i32; 2] {
            let mut changed = values;
            changed[1] = 12;
            return [changed[0],changed[1]];
        }",
    );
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
        let arguments = arguments.map(NativeValue::from);
        for error in [
            Vm::validate_values(&program, entry, &arguments, |_, _| Ok(())).err(),
            Vm::with_values(program.clone(), entry, &arguments).err(),
        ] {
            assert_eq!(error.unwrap().fault, Fault::Type(expected), "{arguments:?}");
        }
    }
    let mut host = TestHost::default();
    let arguments = [1, 2, finite].map(NativeValue::from);
    assert_eq!(run_with(&program, &mut host, 100, &arguments).unwrap(), [5]);

    let aggregate = script(
        r#"
        script field;
        enum Choice { Flag(bool), Float(f32), Nothing }
        struct Settings { flags: [bool; 2], delay: Ticks, choice: Option<Choice> }
        pub task main(settings: Settings) {}
    "#,
    );
    let activate = |args: [i32; 6]| {
        Vm::with_values(
            aggregate.clone(),
            aggregate.entry(),
            &args.map(NativeValue::from),
        )
    };
    for arguments in [
        [1, 0, 2, 1, 1, (-2.0f32).to_bits() as i32],
        [1, 0, 2, 1, 0, 1],
        [1, 0, 2, 0, 0, 0],
    ] {
        activate(arguments).unwrap();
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
        assert!(activate(arguments).is_err(), "accepted {arguments:?}");
    }
}

#[test]
fn authored_arithmetic_and_indexing_fault_instead_of_inheriting_legacy_wrapping() {
    for (expression, expected) in [
        ("2147483647 + 1", Fault::Overflow),
        ("1 << 32", Fault::Shift),
        ("1 / 0", Fault::DivisionByZero),
        // Largest finite f32, supplied as a decimal literal.
        (
            "340282346638528859811704183484516925440.0 * 2.0",
            Fault::NonFinite,
        ),
        ("i32(2147483648.0)", Fault::Overflow),
        ("[0, 0][2]", Fault::Bounds),
    ] {
        let program = script(&format!(
            "script field; pub task main() {{ let value = {expression}; }}"
        ));
        assert_eq!(
            run(&program, &mut TestHost::default(), 100),
            Err(expected),
            "{expression}"
        );
    }
}

#[test]
fn duration_conversion_and_arithmetic_fault_before_invalid_values_escape() {
    let invalid_ticks = Fault::Type(Type::Ticks);
    for (definition, comparison, fault) in [
        ("let delay = ticks(-1)", "<", invalid_ticks.clone()),
        ("let delay = 2ticks - 3ticks", "<", invalid_ticks.clone()),
        (
            "let mut delay = 2ticks; delay -= 3ticks",
            "<",
            invalid_ticks,
        ),
        (
            "let delay = 2147483647ticks + 1ticks",
            "==",
            Fault::Overflow,
        ),
        ("let delay = 1ticks / 0ticks", "==", Fault::DivisionByZero),
    ] {
        let body = format!("{definition}; return delay {comparison} 0ticks;");
        let program = script(&format!("script field; pub fn main() -> bool {{ {body} }}"));
        let error = run(&program, &mut TestHost::default(), 100).unwrap_err();
        assert_eq!(error, fault, "{body}");
    }
    execute(
        [16],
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
}

#[test]
fn enum_constants_pad_short_variants_and_preserve_string_payloads() {
    execute(
        [0, 0, 0, 1, 0, 1],
        r#"
        script field;
        enum Caption { Key(string), Artwork(string, string) }
        const captions = [Caption::Key("hp"), Caption::Artwork("hp", "HP")];
        pub fn main() -> [Caption; 2] { return captions; }
    "#,
    );
}

#[test]
fn records_arrays_enums_and_options_have_value_semantics() {
    execute(
        [19],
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
    assert_eq!(compilation.program.assets().len(), 1);
    assert_eq!(compilation.program.assets()[0].path, "effects/bolt");
}

#[test]
fn imports_are_transitive_checked_and_recorded() {
    let sources = [
        (
            "main",
            "script field; use helpers; pub fn main() -> i32 { return helpers::twice(6); }",
        ),
        (
            "helpers",
            "script library; pub fn twice(x: i32) -> i32 { return x * 2; }",
        ),
    ];
    let program = Arc::new(compile("main", &sources, &[]).unwrap().program);
    assert_eq!(run(&program, &mut TestHost::default(), 100).unwrap(), [12]);
}

#[test]
fn short_circuiting_loop_control_and_explicit_float_conversions() {
    execute(
        [15],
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
}

#[test]
fn diagnostics_reject_unimplemented_or_unsafe_semantics() {
    reject_cases(include_str!("tests/diagnostics/semantics.tsv"), &[WAIT]);
}

#[test]
fn spawned_tasks_join_through_host_hooks_with_typed_aggregate_results() {
    #[derive(Default)]
    struct TaskHost {
        spawned: Vec<(u16, Vec<NativeValue>)>,
        joins: Vec<i32>,
        ready: Option<Vec<NativeValue>>,
    }
    impl Host for TaskHost {
        fn spawn_values(
            &mut self,
            function: u16,
            arguments: &[NativeValue],
        ) -> Result<i32, String> {
            self.spawned.push((function, arguments.to_vec()));
            Ok(16 + self.spawned.len() as i32)
        }
        fn join_values(&mut self, handle: i32) -> Result<Option<Vec<NativeValue>>, String> {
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
    let mut event =
        |vm: &mut Vm, host: &mut TaskHost| vm.run(host, &mut memory, 100).unwrap().event;
    crate::observe!("scheduled task";
        event(&mut parent, &mut host) => RunEvent::SuspendedTask { handle: 17 };
    );
    let (function, arguments) = &host.spawned[0];
    let entry = program.authored().unwrap().functions[usize::from(*function)].entry;
    let mut child = Vm::with_values(program.clone(), entry, arguments).unwrap();
    assert_eq!(event(&mut child, &mut host), RunEvent::Halted);
    assert_eq!(child.result(), Some(vec![8, 9]));
    let values = child.result_values().unwrap();
    let mut cancelled = parent.clone();
    crate::observe!("complete a join exactly once";
        cancelled.cancel();
        cancelled.complete_task_values(&values).unwrap_err().fault => Fault::Cancelled;
        parent.complete_task_values(&values[..1]).unwrap_err().fault => Fault::CallShape;
        parent.value_depth() => 0;
        parent.complete_task_values(&values).is_ok();
        parent.complete_task_values(&values).unwrap_err().fault => Fault::TaskCompletion;
    );
    // A completed unit child can join immediately without inventing a wait tick.
    host.ready = Some(vec![]);
    crate::observe!("immediate unit join";
        event(&mut parent, &mut host) => RunEvent::Halted;
        parent.result() => Some(vec![17]);
        host.joins => [17, 18];
        host.spawned.len() => 2;
    );
}

#[test]
fn task_handles_remain_typed_and_local_to_the_owning_task() {
    reject_cases(include_str!("tests/diagnostics/task_handles.tsv"), &[]);
}

#[test]
fn defer_unwinds_lexical_scopes_in_reverse_order_on_every_orderly_exit() {
    // Evaluate the return value before cleanup mutates its original local slot.
    let host = execute(
        [7],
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
}

#[test]
fn cleanup_cannot_suspend_spawn_escape_or_capture_later_bindings() {
    reject_cases(
        include_str!("tests/diagnostics/cleanup.tsv"),
        &[WAIT, RECORD],
    );
    let host = execute(
        [],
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
const CHARACTER: Native = Native::function(
    "game::text::character",
    1,
    &[Type::I32],
    Some(CHARACTER_TYPE),
);
const ITEM: Native = Native::function("game::text::item", 2, &[Type::I32], Some(ITEM_TYPE));
const REPORT: Native = Native::function(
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
            .register_typed(CHARACTER, |_, args, _| Ok(NativeResult::value(args[0])))
            .register_typed(ITEM, |_, args, _| Ok(NativeResult::value(args[0])))
            .register_typed(REPORT, |host, args, _| {
                host.0.push(args.to_vec());
                Ok(NativeResult::Continue(None))
            });
    }
    let sources = [
        (
            "main",
            r#"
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
        "#,
        ),
        (
            "messages",
            r#"
        script field;
            use game::text;
            pub message found(who: text::Character, item: text::Item, count: i32) = "{{{who}}}: {count} × {item}.\n世界";
            pub message reordered(item: text::Item, who: text::Character, count: i32) = "{{{who}}}: {count} × {item}.\n世界";
        "#,
        ),
    ];
    let compilation = compile("main", &sources, &[CHARACTER, ITEM, REPORT]).unwrap();
    let program = Arc::new(compilation.program);
    let module = program.authored().unwrap();
    use MessagePart::{Argument, Text};
    let parts = [
        Text("{".into()),
        Argument(0),
        Text("}: ".into()),
        Argument(2),
        Text(" × ".into()),
        Argument(1),
        Text(".\n世界".into()),
    ];
    crate::observe!("imported message templates";
        module.texts.len() => 3;
        module.templates.len() => 2;
        module.templates[&0].parameters[0].ty => CHARACTER_TYPE;
        module.templates[&1].parameters[0].ty => ITEM_TYPE;
        module.templates[&0].parts => parts;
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
    formatted("messages", sources[1].1);
}

#[test]
fn template_placeholders_types_and_bounds_fail_before_activation() {
    reject_cases(
        include_str!("tests/diagnostics/templates.tsv"),
        &[CHARACTER, ITEM],
    );
    let invalid = Native {
        result: Some(Type::Message),
        ..REPORT
    };
    support::reject_abi(&[invalid], "cannot return a Message");
}

const VIEW: Type = Type::Collection {
    name: "view::Values",
    element: &Type::I32,
    count: "view::count",
    get: "view::get",
};
const VIEW_ALL: Native = Native::function("view::all", 5, &[], Some(VIEW));
const VIEW_COUNT: Native = Native::function("view::count", 0x306, &[VIEW], Some(Type::I32));
const VIEW_GET: Native = Native::function("view::get", 0x307, &[VIEW, Type::I32], Some(Type::I32));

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
                Ok(NativeResult::value(42))
            })
            .register_typed(VIEW_COUNT, |host, args, _| {
                host.check(args[0])?;
                host.counted += 1;
                let count = i32::try_from(host.values.len()).map_err(|_| "view too large")?;
                Ok(NativeResult::value(count))
            })
            .register_typed(VIEW_GET, |host, args, _| {
                host.check(args[0])?;
                host.indices.push(args[1]);
                let value = host
                    .values
                    .get(args[1] as usize)
                    .ok_or("view index out of range")?;
                Ok(NativeResult::value(*value))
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
        let mut waits = 0;
        let result = drive(&mut vm, &mut host, 500, |host| {
            waits += 1;
            match failure {
                Some("stale view") => host.valid = false,
                Some(_) => host.values.clear(),
                None => {}
            }
        });
        if let Some(message) = failure {
            assert_eq!(waits, 1);
            assert!(result.unwrap_err().to_string().contains(message));
        } else {
            result.unwrap();
            assert!(waits > 0);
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
    let bad_view = |element, get| Native {
        result: Some(Type::Collection {
            name: "view::Bad",
            element,
            count: "view::count",
            get,
        }),
        ..VIEW_ALL
    };
    let suspended = VIEW_GET.suspending();
    let boolean_count = Native {
        result: Some(Type::Bool),
        ..VIEW_COUNT
    };
    let missing_index = Native {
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
        support::reject_abi(&declarations, "collection");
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
                let sources = [
                    (
                        "main",
                        format!("script {root}; use {import}; pub task run() {{}}"),
                    ),
                    ("helpers", format!("script {imported}; pub fn value() {{}}")),
                ];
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
                    assert_eq!(error.location.file.as_ref(), "main");
                }
            }
        }
    }
    let sources = [
        (
            "main",
            "script model; use shared; pub fn main() { shared::record(); }",
        ),
        (
            "shared",
            "script library; use game; pub fn record() { game::record(4); }",
        ),
    ];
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
        let sources = [("screen", format!("script menu; {entry}"))];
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
    let sources = [("shared", shared), ("control", control), ("paint", paint)];
    let control = Arc::new(compile("control", &sources, &[WAIT]).unwrap().program);
    let paint = Target::Painter(&[RECORD])
        .compile("paint", &sources)
        .unwrap();
    let paint = Arc::new(paint.program);
    let redraw = |host: &mut TestHost| run(&paint, host, 1000);
    let mut vm = start(&control);
    let mut host = TestHost::default();
    let mut memory = Memory::default();
    redraw(&mut host).unwrap();
    crate::observe!("first menu draw";
        host.menu.is_empty();
        vm.run(&mut host, &mut memory, 1000).unwrap().event =>
            RunEvent::Suspended { opcode: WAIT.opcode };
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
    let run = |index: i32, host: &mut TestHost| run_with(&program, host, 1000, &[index.into()]);
    for index in [-1, 2] {
        assert_eq!(run(index, &mut host), Err(Fault::Bounds));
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
        [
            ("shared", shared),
            ("screen", format!("script menu; {entry}")),
            ("field", format!("script field; {entry}")),
        ]
    };
    for keyword in ["instance", "visit", "session", "encounter"] {
        let decl = format!("struct Row {{ n: i32 }} {keyword} rows: [Row; 1] = [Row {{ n: 1 }}];");
        let scripts = sources(&decl, "rows[0].n += 1;");
        compile("screen", &scripts, &[]).unwrap();
        let err = Target::Painter(&[])
            .compile("screen", &scripts)
            .unwrap_err();
        assert_eq!(err.location.file.as_ref(), "shared");
        assert!(err.message.contains("read-only"), "{err}");
        let err = compile("field", &scripts, &[]).unwrap_err();
        assert_eq!(err.location.file.as_ref(), "shared");
        assert!(err.message.contains("menu"), "{err}");
    }
    let read = sources("", "let n = saved;");
    compile("screen", &read, &[]).unwrap();
    let err = Target::Painter(&[]).compile("screen", &read).unwrap_err();
    assert!(err.message.contains("persistent script state"), "{err}");

    for (body, expected) in [
        ("saved += 1;", "only read persistent state"),
        ("let child = spawn work(); await child;", "cannot spawn"),
    ] {
        let scripts = sources("task work() {}", body);
        compile("field", &scripts, &[]).unwrap();
        let error = compile("screen", &scripts, &[]).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
        assert_eq!(error.location.file.as_ref(), "shared");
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
        let sources = [("screen", source)];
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
        let result = run_with(&program, &mut TestHost::default(), 1000, &[tag.into()]);
        assert_eq!(result.unwrap(), [expected]);
    }
    for tag in [0, 1, 10, 13, 91] {
        assert!(Vm::with_values(program.clone(), program.entry(), &[tag.into()]).is_err());
    }
    let formatted = formatted("main", source);
    build(&formatted);

    // Both paths share the tag sequence, even though a scenario cannot name B.
    let sources = [
        (
            "std::story",
            "script library; pub enum StoryFlag { A = 5, B(i32) = 20, C }",
        ),
        (
            "field",
            "script field; use std::story::StoryFlag; pub fn run() -> StoryFlag { return StoryFlag::C; }",
        ),
        (
            "scene",
            "script scenario; use std::story; events { entry start; }
          task start() { native::set_event_bit(story::StoryFlag::C); end; }",
        ),
    ];
    for root in ["field", "scene"] {
        let program = compile(root, &sources, &[]).unwrap().program;
        assert!(matches!(
            program.instruction(program.entry()),
            Some((crate::Op::Push(21), _))
        ));
    }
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
    let counter = r#"
        script library;
        enum Stop { First = 54, Second = 55 }
        state stop: Stop = Stop::First;
        state entries: i32 = 0;
        pub fn enter() -> i32 {
            entries += 1;
            if stop == Stop::First { stop = Stop::Second; }
            return entries + i32(stop);
        }
    "#;
    let entry = "script field; use counter; pub fn main() -> i32 { return counter::enter(); }";
    let mut sources = BTreeMap::from([("counter".to_owned(), counter.to_owned())]);
    let mut host = TestHost::default();
    for (module, expected) in [("field", 56), ("world", 57), ("field", 58)] {
        sources.insert(module.into(), entry.into());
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
    let sources = [
        ("private", "script library; state count: i32 = 0;"),
        (
            "main",
            "script field; use private; pub fn main() { private::count = 3; }",
        ),
    ];
    let error = compile("main", &sources, &[]).unwrap_err();
    assert!(error.message.contains("private"), "{error}");
}
