use std::sync::Arc;
use symphonia_script::vm::*;
use symphonia_script::{Program, Width};

fn vm(words: &[u16]) -> Vm {
    let blob: Vec<_> = [4, 0, 0, 0]
        .iter()
        .chain(words)
        .flat_map(|w| u16::to_be_bytes(*w))
        .collect();
    let program = Arc::new(Program::decode(&blob).unwrap());
    Vm::new(program.clone(), program.entry()).unwrap()
}
#[derive(Default)]
struct TestHost {
    calls: Vec<(u8, Vec<i32>)>,
    suspend: bool,
}
impl Host for TestHost {
    const NATIVES: NativeBindings<Self> = NativeBindings::<Self>::new()
        .register(0x64, 2, false, |host, args, _| host.record(0x64, args))
        .register(0x66, 1, true, |host, args, _| host.record(0x66, args))
        .register(0xcc, 2, false, |host, args, _| host.record(0xcc, args));
}
impl TestHost {
    fn record(&mut self, opcode: u8, a: &[i32]) -> Result<NativeResult, String> {
        self.calls.push((opcode, a.to_vec()));
        Ok(if self.suspend || opcode == 0x64 {
            NativeResult::Suspend
        } else {
            NativeResult::Continue((opcode == 0x66).then_some(7))
        })
    }
}

// Each test chooses a host and keeps one memory image across related programs.
struct Session<H> {
    host: H,
    memory: Memory,
}
impl<H: Host> Session<H> {
    fn new(host: H) -> Self {
        Self {
            host,
            memory: Memory::default(),
        }
    }
    #[track_caller]
    fn run(&mut self, words: &[u16], budget: u32) -> Vm {
        let mut runner = vm(words);
        runner
            .run(&mut self.host, &mut self.memory, budget)
            .unwrap();
        runner
    }
    fn fault(&mut self, vm: &mut Vm, budget: u32) -> VmError {
        vm.run(&mut self.host, &mut self.memory, budget)
            .unwrap_err()
    }
    #[track_caller]
    fn expression(&mut self, words: &[u16], budget: u32, expected: i32) {
        assert_eq!(
            self.run(words, budget).expression(),
            Some(expected),
            "{words:x?}"
        );
    }
}
fn session() -> Session<TestHost> {
    Session::new(TestHost::default())
}

#[test]
fn composed_arithmetic_updates_the_actual_stack_slot() {
    // ((2+3)*4) == 20; previously the + result was lost when * popped.
    let mut vm = vm(&[2, 3, 0x3031, 4, 0x3033, 0x3000, 0x20ff]);
    let mut memory = Memory::default();
    let first = vm.run(&mut TestHost::default(), &mut memory, 16).unwrap();
    assert_eq!(first.event, RunEvent::Halted);
    assert_eq!(vm.expression(), Some(20));
    assert_eq!(vm.value_depth(), 0);
    let halted = vm.run(&mut TestHost::default(), &mut memory, 0).unwrap();
    assert_eq!(halted.steps, 0);
}

#[test]
fn native_query_keys_survive_exact_width_assignment_arguments_copy_and_alias_tests() {
    use symphonia_script::authored::AssetReference;
    struct Keys {
        observed: bool,
    }
    fn key() -> NativeValue {
        NativeValue::Asset(AssetReference {
            family: "items".into(),
            key: "items/mod/blade".into(),
        })
    }
    impl Host for Keys {
        const NATIVES: NativeBindings<Self> = NativeBindings::<Self>::new()
            .register_values(0x66, 1, true, |_, _, _| Ok(NativeResult::Resource(key())))
            .register_values(0xcc, 2, false, |host, args, _| {
                assert_eq!(args, &[key(), NativeValue::Scalar(4)]);
                host.observed = true;
                Ok(NativeResult::Continue(None))
            });
        fn native_asset_resolver(&self) -> Option<&dyn NativeAssetResolver> {
            Some(self)
        }
    }
    impl NativeAssetResolver for Keys {
        fn matches_native(&self, asset: &AssetReference, number: i32) -> Result<bool, String> {
            assert_eq!(&key(), &NativeValue::Asset(asset.clone()));
            Ok(matches!(number, 1 | 2))
        }
        fn project_native(&self, _: &AssetReference) -> Result<i32, String> {
            Err("aliases have no unique numeric projection".into())
        }
    }
    let mut env = Session::new(Keys { observed: false });
    for (width, load, offset) in [
        (Width::S8, 0x1000, 0x141),
        (Width::S16, 0x1100, 0x144),
        (Width::S32, 0x1200, 0x148),
    ] {
        env.run(
            &[
                load, offset, 3, 0x3000, 0x4000, 0x2066, 0x3010, 0x3000, 0x4000, 4, 0x3000, 0x4000,
                0x20cc, 0x20ff,
            ],
            50,
        );
        assert_eq!(env.memory.read_value(offset, width).unwrap(), key());
        for (number, expected) in [(2, 1), (1, 1), (3, 0)] {
            let comparison = [load, offset, number, 0x3020, 0x3000, 0x20ff];
            env.expression(&comparison, 20, expected);
        }
        env.expression(&[load, offset, 0x3008, 0x3000, 0x20ff], 20, 0);
        let mut arithmetic = vm(&[load, offset, 1, 0x3011, 0x3000, 0x20ff]);
        let error = env.fault(&mut arithmetic, 20);
        assert_eq!(
            error.fault,
            Fault::ResourceValue("aliases have no unique numeric projection".into())
        );
        assert_eq!(env.memory.read_value(offset, width).unwrap(), key());
    }
    assert!(env.host.observed);
    let memory = env.memory;
    let mut copied = Memory::default();
    copied.copy_from(&memory, 0x140..0x150).unwrap();
    assert_eq!(copied.asset_cells(0x140..0x150).unwrap().count(), 3);
    copied.copy_from(&Memory::default(), 0x149..0x149).unwrap();
    assert!(copied.copy_from(&Memory::default(), 0x140..0x149).is_err());
    assert_eq!(copied.read_value(0x141, Width::S8).unwrap(), key());
    assert_eq!(copied.read_value(0x148, Width::S32).unwrap(), key());
    assert!(copied.write(0x149, Width::S8, 1).is_err());
    copied.write(0x140, Width::S32, 9).unwrap();
    assert_eq!(copied.read(0x140, Width::S32).unwrap(), 9);
    assert_eq!(copied.asset_cells(0x140..0x150).unwrap().count(), 2);
}

#[test]
fn imported_division_and_remainder_keep_nontrapping_results_and_store_rules() {
    for (dividend, divisor, quotient, remainder) in [
        (7_i32, 0_i32, 0, 7),
        (-7, 0, -1, -7),
        (0, 0, 0, 0),
        (i32::MIN, -1, -1, i32::MAX),
        (7, 3, 2, 1),
        (-7, 3, -2, -1),
        (-7, -3, 2, -1),
    ] {
        for (op, expected) in [
            (0x14, quotient),
            (0x15, remainder),
            (0x34, quotient),
            (0x35, remainder),
        ] {
            let mut env = session();
            env.memory.write(0x100, Width::S32, dividend).unwrap();
            let code = [
                0x1200,
                0x100,
                0x0200,
                divisor as u16,
                (divisor >> 16) as u16,
                0x3000 | op,
                0x3000,
                0x20ff,
            ];
            let runner = env.run(&code, 32);
            assert_eq!(
                runner.expression(),
                Some(expected),
                "op={op:x}, {dividend}, {divisor}"
            );
            let stored = if op < 0x30 { expected } else { dividend };
            assert_eq!(env.memory.read(0x100, Width::S32).unwrap(), stored);
        }
    }
}

#[test]
fn unary_values_do_not_store_but_postfix_increments_do() {
    let mut env = session();
    env.memory.write(0x100, Width::S32, 7).unwrap();
    env.expression(&[0x1200, 0x100, 0x3005, 0x3000, 0x20ff], 16, -7);
    assert_eq!(env.memory.read(0x100, Width::S32).unwrap(), 7);
    env.expression(&[0x1200, 0x100, 0x3001, 2, 0x3033, 0x3000, 0x20ff], 16, 14);
    assert_eq!(env.memory.read(0x100, Width::S32).unwrap(), 8);
}

#[test]
fn nested_native_calls_preserve_outer_arguments() {
    let mut env = session();
    let words = [
        9, 0x3000, 0x4000, 3, 0x3000, 0x4000, 0x2066, 0x3000, 0x4000, 0x20cc, 0x20ff,
    ];
    let runner = env.run(&words, 32);
    assert_eq!(env.host.calls, [(0x66, vec![3]), (0xcc, vec![9, 7])]);
    assert_eq!(runner.argument_depth(), 0);
}
#[test]
fn deferred_result_is_supplied_once_and_each_resume_gets_a_fresh_budget() {
    let mut vm = vm(&[1, 0x3000, 0x4000, 0x2066, 0x3000, 0x2001, 0]);
    let mut env = session();
    env.host.suspend = true;
    vm.set_trace_limit(3);
    for _ in 0..100 {
        let event = vm.run(&mut env.host, &mut env.memory, 6).unwrap().event;
        assert_eq!(event, RunEvent::Suspended { opcode: 0x66 });
        assert_eq!(vm.value_depth(), 0);
        assert_eq!(env.fault(&mut vm, 6).fault, Fault::Suspended);
        let mut complete = |value| vm.complete(value, &mut env.memory).map_err(|e| e.fault);
        assert_eq!(complete(None), Err(Fault::NativeResult));
        complete(Some(42)).unwrap();
        assert_eq!(complete(Some(42)), Err(Fault::NotSuspended));
    }
    assert_eq!(vm.trace().len(), 3);
    assert_eq!(env.memory.read(0x20, Width::S32).unwrap(), 42);
}

#[test]
fn shared_memory_and_checked_indexing() {
    let mut env = session();
    env.run(&[0x1100, 0x100, 0x00ff, 0x3010, 0x3000, 0x20ff], 16);
    env.expression(&[0x1000, 0x101, 0x3000, 0x20ff], 16, -1);
    let mut bad = vm(&[0x1200, 0xfffc, 1, 0x300f, 0x20ff]);
    assert_eq!(env.fault(&mut bad, 16).fault, Fault::Index);
    assert!(env.memory.read(0xffff, Width::S32).is_err());
}

#[test]
fn runaway_and_unsupported_natives_fail_with_pc() {
    for (code, expected) in [
        ([0x2001, 0], Fault::Budget(10)),
        ([0x20f0, 0x20ff], Fault::Native(0xf0)),
    ] {
        assert_eq!(
            session().fault(&mut vm(&code), 10),
            VmError {
                pc: 0,
                fault: expected
            },
            "{code:x?}"
        );
    }
}

#[test]
fn branch_uses_popped_expression_and_call_returns() {
    let words = [
        0, 0x3000, 0x2004, 6, 99, 0x20ff, 0x2002, 9, 0x20ff, 7, 0x3000, 0x2003,
    ];
    let runner = session().run(&words, 16);
    assert_eq!(runner.pc(), 8);
    assert_eq!(runner.expression(), Some(7));
}

#[test]
fn wide_shifts_follow_powerpc_count_semantics() {
    let words = [1, 32, 0x3039, 0x3000, 0x20ff];
    session().expression(&words, 16, 0);
}

#[test]
fn malformed_execution_cannot_escape_stack_or_arithmetic_limits() {
    let terminated = |mut words: Vec<u16>| {
        words.push(0x20ff);
        words
    };
    for (code, expected) in [
        (terminated(vec![1; 65]), Fault::ValueOverflow),
        (
            terminated([1, 0x3000, 0x4000].repeat(65)),
            Fault::ArgumentOverflow,
        ),
        (vec![0x2002, 0, 0x20ff], Fault::CallOverflow),
        (vec![0x20cc, 0x20ff], Fault::ArgumentUnderflow(2)),
        (vec![0x3000, 0x20ff], Fault::ValueUnderflow),
    ] {
        let mut runner = vm(&code);
        assert_eq!(
            session().fault(&mut runner, 1024).fault,
            expected,
            "{code:x?}"
        );
        assert_eq!(
            session().fault(&mut runner, 1).fault,
            Fault::Failed,
            "{code:x?}"
        );
    }
}

#[test]
fn registered_handlers_borrow_state_and_enforce_their_own_abi() {
    struct Borrowed<'a>(&'a mut Vec<i32>);
    impl Host for Borrowed<'_> {
        const NATIVES: NativeBindings<Self> = NativeBindings::<Self>::new()
            .register(0x66, 1, true, |host, args, memory| {
                host.0.push(args[0]);
                memory
                    .write(0x100, Width::S32, args[0])
                    .map_err(|e| e.to_string())?;
                Ok(NativeResult::Continue(Some(args[0] * 2)))
            })
            .register(0xcc, 0, false, |_, _, _| {
                Ok(NativeResult::Continue(Some(1)))
            });
    }
    struct PureExpression;
    impl Host for PureExpression {}

    let code = [3, 0x3000, 0x4000, 0x2066, 0x3000, 0x20ff];
    let mut state = Vec::new();
    let mut memory = Memory::default();
    let mut runner = vm(&code);
    runner
        .run(&mut Borrowed(&mut state), &mut memory, 16)
        .unwrap();
    assert_eq!(state, [3]);
    assert_eq!(runner.expression(), Some(6));
    assert_eq!(memory.read(0x100, Width::S32).unwrap(), 3);
    assert_eq!(
        vm(&code)
            .run(&mut PureExpression, &mut memory, 16)
            .unwrap_err()
            .fault,
        Fault::Native(0x66)
    );
    assert_eq!(
        vm(&[0x20cc, 0x20ff])
            .run(&mut Borrowed(&mut state), &mut memory, 16)
            .unwrap_err()
            .fault,
        Fault::NativeResult
    );
}

#[test]
#[should_panic(expected = "duplicate native binding")]
fn duplicate_registration_cannot_replace_an_existing_handler() {
    TestHost::NATIVES.register(0x66, 0, false, |_, _, _| Ok(NativeResult::Continue(None)));
}

#[test]
fn legacy_native_branches_can_leave_the_stack_unchanged_before_a_terminal_expression() {
    struct NoResult;
    impl Host for NoResult {
        const NATIVES: NativeBindings<Self> =
            NativeBindings::new().register(0x66, 0, true, |_, _, _| Ok(NativeResult::NoStackValue));
    }
    let mut memory = Memory::default();
    memory.write(0x20, Width::S32, 77).unwrap();
    for (words, expected) in [
        (&[0x2066, 0x3000, 0x20ff][..], Some(-1)),
        (&[0x2066, 0x20ff], None),
        (&[9, 0x2066, 0x3000, 0x20ff], Some(9)),
    ] {
        let mut runner = vm(words);
        let event = runner.run(&mut NoResult, &mut memory, 20).unwrap().event;
        assert_eq!(event, RunEvent::Halted, "{words:x?}");
        assert_eq!(runner.expression(), expected, "{words:x?}");
        assert_eq!(runner.value_depth(), 0);
        assert_eq!(memory.read(0x20, Width::S32).unwrap(), 77);
    }
}
