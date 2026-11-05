use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::vm::{AuthoredBindings, Host, Memory, NativeResult, RunEvent, TextStore, Vm};
use symphonia_script::{
    authored::{NativeDeclaration, Type},
    stdlib::TEXT,
};
use symphonia_script_compiler::{compile, native_reference};

fn program(source: &str, natives: &[NativeDeclaration]) -> Vm {
    let sources = BTreeMap::from([("script".into(), source.into())]);
    let program = Arc::new(compile("script", &sources, natives).unwrap().program);
    Vm::new(program.clone(), program.entry()).unwrap()
}

#[test]
fn shared_functions_run_without_host_bindings() {
    struct Empty;
    impl Host for Empty {}
    let mut vm = program(
        r#"script model;
        use std::text;
        use std::format;
        use std::math;
        struct Label { value: text::Text }
        struct Row { id: i32, labels: [text::Text; 0] }
        pub fn main() -> i32 {
            let row = Row { id: 7, labels: [] };
            if row != row { return -1; }
            let input: text::Text = text::trim(text::literal(" 界:x\nend "));
            let line = text::line(input, 0);
            let first = text::char_at(text::part(line, ":", 0), 0);
            let replaced = text::replace(input, "x", format::unsigned_decimal(-1));
            let a = Label { value: first };
            let b = Label { value: text::literal("界") };
            if first != b.value || first == line || a != b
                || text::length(format::padded(-1, 4)) != 4
                || text::length(format::ratio(5, 10)) != 4
                || math::clamp(7, 0, math::max(3, math::min(4, 5))) != 4
                || math::min_f32(3.0, -2.0) != -2.0
                || text::lines(input) != 2 || text::parts(line, ":") != 2
                || text::length(replaced) != 16 || !text::is_present(first)
                || math::sin(0.0) != 0.0 || math::cos(0.0) != 1.0 {
                return -1;
            }
            return text::codepoint(first, 0);
        }"#,
        &[],
    );
    vm.run(&mut Empty, &mut Memory::default(), 500).unwrap();
    assert_eq!(vm.result().unwrap(), ['界' as i32]);
    assert!(native_reference(&[]).contains("std::format::decimal(value: i32) -> std::text::Text"));
}

#[test]
fn resumed_vms_preserve_live_text_and_reclaim_temporaries() {
    const LABELS: Type = Type::Array {
        element: &TEXT,
        len: 2,
    };
    struct Tick(TextStore, String);
    impl Host for Tick {
        fn text_store(&mut self) -> Option<&mut TextStore> {
            Some(&mut self.0)
        }
        const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::<Self>::new()
            .function("label", &[], Some(TEXT), false, |host, _, _| {
                Ok(NativeResult::Continue(Some(host.0.insert("A")?)))
            })
            .function("labels", &[], Some(LABELS), false, |host, _, _| {
                Ok(NativeResult::Values(vec![
                    host.0.insert("B")?,
                    host.0.insert("A")?,
                ]))
            })
            .function("show", &[TEXT], None, true, |host, args, _| {
                host.1 = host.0.text(args[0])?.to_owned();
                Ok(NativeResult::Suspend)
            });
    }
    let mut vm = program(
        r#"script field;
        pub task main() {
            let fixed = label();
            let pair = labels();
            let other = std::text::literal("B");
            let numbers = [4, 5, 6, 7, 8, 9, 10, 11, 12, 13];
            for i in 0..200 {
                if fixed != pair[1] || other != pair[0] || numbers[0] != 4 { return; }
                await show(std::text::concat(fixed, std::format::decimal(i)));
            }
        }"#,
        &Tick::AUTHORED_NATIVES.declarations().collect::<Vec<_>>(),
    );
    let mut memory = Memory::default();
    let mut tiny = Tick(TextStore::with_limit(5), String::new());
    assert!(vm.clone().run(&mut tiny, &mut memory, 100).is_err());
    for i in 0..200 {
        let mut host = Tick(TextStore::with_limit(12), String::new());
        vm.run(&mut host, &mut memory, 100).unwrap();
        assert_eq!(host.1, format!("A{i}"));
        vm.complete(None, &mut memory).unwrap();
    }
    assert_eq!(
        vm.run(&mut tiny, &mut memory, 100).unwrap().event,
        RunEvent::Halted
    );
}

#[test]
fn text_handles_cannot_cross_vm_boundaries_inside_aggregates() {
    let source = r#"script field;
        struct Row { title: std::text::Text }
        pub task main(row: Row) {}"#;
    let sources = BTreeMap::from([("script".into(), source.into())]);
    let program = compile("script", &sources, &[]).unwrap().program;
    assert!(Vm::validate_arguments(&program, program.entry(), &[0]).is_err());
    let source = r#"script field;
        struct Row { title: std::text::Text }
        task main() { let child = spawn worker(); }
        task worker() -> Row { return Row { title: std::text::literal("local") }; }
    "#;
    let sources = BTreeMap::from([("script".into(), source.into())]);
    let error = compile("script", &sources, &[]).unwrap_err();
    assert!(error.message.contains("spawned task boundary"), "{error}");
}
