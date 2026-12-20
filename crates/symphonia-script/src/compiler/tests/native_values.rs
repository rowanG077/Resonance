use super::support;
use crate::authored::{NativeDeclaration as Native, NativeField, NativeVariant, Type};
use crate::vm::{AuthoredBindings, Fault, Host, Memory, NativeResult};
use std::sync::Arc;
use support::{run, start};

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
const GET: Native = Native::function("data::settings", 1, &[], Some(SETTINGS));
const TABLE: Native = Native::function("data::table", 2, &[], Some(ROWS));
const PUT: Native = Native::function("data::put", 3, &[Type::I32, SETTINGS, Type::I32], None);

const CHOICE: Type = Type::Enum {
    name: "data::Choice",
    variants: &[
        variant("Empty", -1, &[]),
        variant("Count", 7, &[Type::I32]),
        variant("Enabled", 9, &[Type::Bool]),
    ],
};
const GET_CHOICE: Native = Native::function("data::choice", 4, &[], Some(CHOICE));
const PUT_CHOICE: Native = Native::function("data::put_choice", 5, &[CHOICE], None);

#[test]
fn reference_uses_script_types_and_expands_nested_declarations_once() {
    let reference = crate::compiler::native_reference(&[TABLE, GET_CHOICE, PUT, GET, PUT_CHOICE]);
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

fn word(n: f32) -> i32 {
    n.to_bits() as i32
}
fn rows() -> Vec<i32> {
    vec![4, 1, word(1.5), 9, 0, word(2.5)]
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
impl Data {
    fn returning(value: NativeResult) -> Self {
        Self {
            response: Some(value),
            ..Self::default()
        }
    }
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
                .unwrap_or_else(|| NativeResult::words(settings())))
        })
        .register_typed(TABLE, |_, _, _| Ok(NativeResult::words(rows())))
        .register_typed(PUT, write);
}
fn program(source: &str) -> Arc<crate::Program> {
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
    assert_eq!(host.written, [11, 6, 1, word(1.5), 7, 1, word(3.0), 2, 13]);
}

#[test]
fn native_results_reject_wrong_shapes_domains_and_unexpected_suspension() {
    let program = program("script field; use data; pub fn main() { data::settings(); }");
    let malformed = |index: usize, value| {
        let mut words = settings();
        words[index] = value;
        NativeResult::words(words)
    };
    for (response, expected) in [
        (NativeResult::words(vec![0]), Fault::NativeResult),
        (NativeResult::value(0), Fault::NativeResult),
        (NativeResult::NoStackValue, Fault::NativeResult),
        (malformed(1, 2), Fault::Type(Type::Bool)),
        (malformed(3, -1), Fault::Type(Type::Ticks)),
        (malformed(5, word(f32::NAN)), Fault::Type(Type::F32)),
        (NativeResult::Suspend, Fault::UnexpectedSuspend(GET.opcode)),
    ] {
        let mut vm = start(&program);
        let mut host = Data::returning(response);
        let fault = vm
            .run(&mut host, &mut Memory::default(), 100)
            .unwrap_err()
            .fault;
        crate::observe!("invalid native result";
            fault => expected;
            vm.value_depth() => 0;
        );
    }
}

#[test]
fn flattened_native_inputs_are_checked_before_dispatch() {
    let base =
        program("script field; use data; pub fn main() { data::put(11, data::settings(), 13); }");
    let mut words = vec![11];
    words.extend(settings());
    words.push(13);
    words[2] = 2; // bad Boolean in the first array element
    let program = support::bad_arguments(&base, PUT, &words);
    let mut host = Data::default();
    assert_eq!(run(&program, &mut host, 100), Err(Fault::Type(Type::Bool)));
    assert!(host.written.is_empty());
}

#[test]
fn native_layouts_reject_duplicate_fields_oversize_and_suspendable_aggregate_results() {
    let returning = |ty| Native {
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
    let enumeration = |name, variants| returning(Type::Enum { name, variants });
    const REPEATED: &[NativeVariant] = &[variant("First", 4, &[]), variant("Second", 4, &[])];
    const DUPLICATE: &[NativeField] = &[field("same", Type::I32), field("same", Type::Bool)];
    const TEXT: &[NativeField] = &[field("text", Type::Message)];
    const EMPTY: Type = Type::Record {
        name: "Empty",
        fields: &[],
    };
    for parameters in [
        &[EMPTY],
        &[Type::Array {
            element: &EMPTY,
            len: 1,
        }],
        &[Type::Array {
            element: &Type::Bool,
            len: 0,
        }],
    ] {
        support::reject_abi(&[Native { parameters, ..PUT }], "1..=1024");
    }
    for (native, expected) in [
        (enumeration("data::Empty", &[]), "is empty"),
        (
            enumeration("data::Duplicate", REPEATED),
            "duplicate variant",
        ),
        (GET.suspending(), "cannot suspend"),
        (array(1025), "1..=1024"),
        (array(0), "1..=1024"),
        (record(DUPLICATE), "duplicate field"),
        (record(TEXT), "cannot return a Message"),
    ] {
        support::reject_abi(&[native], expected);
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
        let mut host = Data::returning(NativeResult::words(words));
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
