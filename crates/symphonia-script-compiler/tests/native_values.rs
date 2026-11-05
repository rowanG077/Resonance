mod support;
use std::sync::Arc;
use support::{compile_main, native, run, start};
use symphonia_script::vm::{AuthoredBindings, Fault, Host, Memory, NativeResult};
use symphonia_script::{
    Op,
    authored::{NativeDeclaration, NativeField, NativeVariant, Type},
};

const fn field(name: &'static str, ty: Type) -> NativeField {
    NativeField { name, ty }
}

const fn variant(name: &'static str, tag: i32, payload: &'static [Type]) -> NativeVariant {
    NativeVariant { name, tag, payload }
}

const ROW: Type = Type::Record {
    name: "data::Row",
    fields: &[
        field("age", Type::Ticks),
        field("enabled", Type::Bool),
        field("scale", Type::F32),
    ],
};
const ROWS: Type = Type::Array {
    element: &ROW,
    len: 2,
};
const SETTINGS: Type = Type::Record {
    name: "data::Settings",
    fields: &[field("rows", ROWS), field("count", Type::I32)],
};
const GET: NativeDeclaration = native("data::settings", 1, &[], Some(SETTINGS));
const TABLE: NativeDeclaration = native("data::table", 2, &[], Some(ROWS));
const PUT: NativeDeclaration = native("data::put", 3, &[Type::I32, SETTINGS, Type::I32], None);

const CHOICE: Type = Type::Enum {
    name: "data::Choice",
    variants: &[
        variant("Empty", -1, &[]),
        variant("Count", 7, &[Type::I32]),
        variant("Enabled", 9, &[Type::Bool]),
    ],
};
const GET_CHOICE: NativeDeclaration = native("data::choice", 4, &[], Some(CHOICE));
const PUT_CHOICE: NativeDeclaration = native("data::put_choice", 5, &[CHOICE], None);

#[test]
fn reference_uses_script_types_and_expands_nested_declarations_once() {
    let reference =
        symphonia_script_compiler::native_reference(&[TABLE, GET_CHOICE, PUT, GET, PUT_CHOICE]);
    assert!(reference.starts_with(
        "data::choice() -> data::Choice\n\
         data::put(i32, data::Settings, i32)\n\
         data::put_choice(data::Choice)\n\
         data::settings() -> data::Settings\n\
         data::table() -> [data::Row; 2]\n"
    ));
    assert_eq!(reference.matches("enum data::Choice {").count(), 1);
    assert!(reference.contains("Count(i32) = 7,"));
    assert_eq!(reference.matches("struct data::Row {").count(), 1);
    assert!(reference.contains("age: Ticks,\n    enabled: bool,\n    scale: f32,"));
    assert!(reference.contains("rows: [data::Row; 2],"));
}

fn rows() -> Vec<i32> {
    vec![4, 1, 1.5f32.to_bits() as i32, 9, 0, 2.5f32.to_bits() as i32]
}
fn settings() -> Vec<i32> {
    let mut values = rows();
    values.push(2);
    values
}
#[derive(Default)]
struct Data {
    response: Option<NativeResult>,
    written: Vec<i32>,
}
fn write(host: &mut Data, args: &[i32], _: &mut Memory) -> Result<NativeResult, String> {
    host.written = args.to_vec();
    Ok(NativeResult::Continue(None))
}

impl Host for Data {
    const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::<Self>::new()
        .register_typed(GET_CHOICE, |host, _, _| Ok(host.response.take().unwrap()))
        .register_typed(PUT_CHOICE, write)
        .register_typed(GET, |host, _, _| {
            Ok(host
                .response
                .take()
                .unwrap_or_else(|| NativeResult::Values(settings())))
        })
        .register_typed(TABLE, |_, _, _| Ok(NativeResult::Values(rows())))
        .register_typed(PUT, write);
}
fn program(source: &str) -> Arc<symphonia_script::Program> {
    Arc::new(support::compile_for::<Data>(source).program)
}

#[test]
fn native_records_and_arrays_use_existing_value_fields_indexing_and_flat_arguments() {
    let program = program(
        r#"
        script field;
        use data;
        use data::Row;
        pub fn main() -> i32 {
            let original = data::settings();
            let mut changed: data::Settings = original;
            changed.rows[0].age += 2ticks;
            changed.rows[1] = Row { age: 7ticks, enabled: true, scale: 3.0 };
            data::put(11, identity(changed), 13);
            let table = data::table();
            return i32(original.rows[0].age) + i32(table[1].age);
        }
        fn identity(value: data::Settings) -> data::Settings { return value; }
    "#,
    );
    let mut host = Data::default();
    assert_eq!(run(&program, &mut host, 1000).unwrap(), [13]);
    assert_eq!(
        host.written,
        [
            11,
            6,
            1,
            1.5f32.to_bits() as i32,
            7,
            1,
            3.0f32.to_bits() as i32,
            2,
            13
        ]
    );
}

#[test]
fn native_results_reject_wrong_shapes_domains_and_unexpected_suspension() {
    let program = program("script field; use data; pub fn main() { data::settings(); }");
    let malformed = |index: usize, value| {
        let mut words = settings();
        words[index] = value;
        NativeResult::Values(words)
    };
    for (response, expected) in [
        (NativeResult::Values(vec![0]), Fault::NativeResult),
        (NativeResult::Continue(Some(0)), Fault::NativeResult),
        (malformed(1, 2), Fault::Type(Type::Bool)),
        (malformed(3, -1), Fault::Type(Type::Ticks)),
        (
            malformed(5, f32::NAN.to_bits() as i32),
            Fault::Type(Type::F32),
        ),
        (NativeResult::Suspend, Fault::UnexpectedSuspend(GET.opcode)),
    ] {
        let mut vm = start(&program);
        let mut host = Data {
            response: Some(response),
            ..Data::default()
        };
        assert_eq!(
            vm.run(&mut host, &mut Memory::default(), 100)
                .unwrap_err()
                .fault,
            expected
        );
        assert_eq!(vm.value_depth(), 0);
    }
}

#[test]
fn flattened_native_inputs_are_checked_before_dispatch() {
    let base =
        program("script field; use data; pub fn main() { data::put(11, data::settings(), 13); }");
    let mut module = base.authored().unwrap().clone();
    let mut words = vec![11];
    words.extend(settings());
    words.push(13);
    words[2] = 2; // bad Boolean in the first array element
    module.code = words
        .into_iter()
        .flat_map(|word| [Op::Push(word), Op::ArgumentValues(1)])
        .collect();
    module
        .code
        .extend([Op::AuthoredNative(PUT.opcode), Op::ReturnValues(0)]);
    module.locations.clear();
    let program = Arc::new(symphonia_script::Program::from_authored(module).unwrap());
    let mut host = Data::default();
    assert_eq!(run(&program, &mut host, 100), Err(Fault::Type(Type::Bool)));
    assert!(host.written.is_empty());
}

#[test]
fn native_layouts_reject_duplicate_fields_oversize_and_suspendable_aggregate_results() {
    let returning = |ty| NativeDeclaration {
        result: Some(ty),
        ..GET
    };
    let record = |fields| {
        returning(Type::Record {
            name: "data::Bad",
            fields,
        })
    };
    let array = |len| {
        returning(Type::Array {
            element: &Type::I32,
            len,
        })
    };
    for (native, expected) in [
        (
            returning(Type::Enum {
                name: "data::Empty",
                variants: &[],
            }),
            "is empty",
        ),
        (
            returning(Type::Enum {
                name: "data::Duplicate",
                variants: const { &[variant("First", 4, &[]), variant("Second", 4, &[])] },
            }),
            "duplicate variant",
        ),
        (
            NativeDeclaration {
                suspends: true,
                ..GET
            },
            "cannot suspend",
        ),
        (array(1025), "1..=1024"),
        (array(0), "1..=1024"),
        (
            record(const { &[field("same", Type::I32), field("same", Type::Bool)] }),
            "duplicate field",
        ),
        (
            record(const { &[field("text", Type::Message)] }),
            "cannot return a Message",
        ),
    ] {
        let error = compile_main("script field; fn main() {}", &[native]).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
    }
}

#[test]
fn native_enums_round_trip_payloads_and_reject_invalid_tags_domains_and_padding() {
    let program = program(
        r#"
        script field;
        use data;
        use data::Choice;
        pub fn main() -> i32 {
            let choice = data::choice();
            data::put_choice(choice);
            match choice {
                Choice::Empty => { return -1; },
                Choice::Count(count) => { return count; },
                Choice::Enabled(enabled) => {
                    data::put_choice(Choice::Count(42));
                    if enabled { return 1; }
                    return 0;
                },
            }
        }
    "#,
    );
    let round_trip = |words| {
        let mut host = Data {
            response: Some(NativeResult::Values(words)),
            ..Data::default()
        };
        let result = run(&program, &mut host, 1000);
        (result, host.written)
    };
    for (words, expected, written) in [
        ([-1, 0], -1, [-1, 0]),
        ([7, 20], 20, [7, 20]),
        ([9, 1], 1, [7, 42]),
    ] {
        let (output, actual) = round_trip(words.to_vec());
        assert_eq!(output.unwrap(), [expected], "{words:?}");
        assert_eq!(actual, written, "{words:?}");
    }
    for words in [vec![0, 0], vec![-1, 1], vec![9, 2], vec![7], vec![7, 1, 2]] {
        let (output, actual) = round_trip(words.clone());
        assert!(output.is_err(), "{words:?}");
        assert!(actual.is_empty(), "{words:?}");
    }
}
