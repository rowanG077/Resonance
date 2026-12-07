use crate::{OVERLAY, bytes};
use symphonia_script::{
    NativeCall::{self, *},
    Op, Program,
    scenario::{self, calls},
};
#[test]
fn execution_rejects_unverified_control_flow_and_headers() {
    for words in [
        vec![4, 0, 0, 1, 0x20ff],         // truncated registry
        vec![4, 0, 0, 0, 0x2001, 1],      // jump into its own operand
        vec![4, 0, 0, 0, 0x3030, 0x20ff], // unknown calculator
        vec![4, 0, 0, 0, 0x0200, 1],      // truncated literal
        vec![4, 0, 99, 0, 0x20ff],        // auxiliary outside input
    ] {
        let data = bytes(&words);
        assert!(Program::decode(&data).is_err(), "{words:x?}");
        assert!(
            calls::arguments(&data, ConfigureSession,).is_err(),
            "argument discovery accepted invalid control flow: {words:x?}"
        );
    }
}

#[test]
fn registry_overlay_is_valid_executable_code() {
    let data = bytes(OVERLAY);
    let program = Program::decode(&data).unwrap();
    assert_eq!(program.entry(), 4);
    assert_eq!(program.event(1, 0x20ff0000), Some(4));
}

#[test]
fn duplicate_registry_keys_keep_the_first_entry() {
    let data = bytes(&[
        16, 0, 0, 2, 0, 2, 0, 3000, 0, 1, 0, 2, 0, 3000, 0, 2, 0x20ff, 0x20ff, 0x20ff,
    ]);
    assert_eq!(Program::decode(&data).unwrap().event(2, 3000), Some(1));
    let mut invalid = data;
    invalid[30..32].copy_from_slice(&100u16.to_be_bytes());
    assert!(
        Program::decode(&invalid).is_err(),
        "unreachable duplicates must still have valid targets"
    );
}

#[test]
fn native_argument_discovery_returns_the_same_validated_code_and_observes_edits() {
    let original = bytes(&[
        4, 0, 0, 0, 0x0200, 18, 0, 0x3000, 0x4000, 0x0200, 3, 0, 0x3000, 0x4000, 0x206d, 0x20ff,
    ]);
    let (mut program, analysis) = Program::decode_with_analysis(&original).unwrap();
    let observed = |program: &Program, analysis: &scenario::Analysis| {
        calls::analyzed_arguments(program, analysis, ConfigureSession).unwrap()
    };
    let original_call = Op::Native(ConfigureSession as u8);
    assert_eq!(observed(&program, &analysis)[&10], [Some(18), Some(3)]);
    assert_eq!(program.instruction(0).unwrap().0, Op::Push(18));
    assert_eq!(program.instruction(10).unwrap().0, original_call);
    let mut edited = original;
    edited[11] = 19;
    let edited_program = Program::decode(&edited).unwrap();
    let edited_analysis = scenario::analyze(&edited).unwrap();
    assert_eq!(
        observed(&edited_program, &edited_analysis)[&10],
        [Some(19), Some(3)]
    );
    assert_eq!(program.instruction(0).unwrap().0, Op::Push(18));
    program.specialize_native(ConfigureSession as u8, 0xff, &[Op::End]);
    assert_eq!(program.instruction(10).unwrap().0, Op::Native(0xff));
    assert_eq!(
        analysis.instructions[&10].operation().unwrap(),
        original_call
    );
    for (call, count) in [
        (NativeCall::GetSkitTicks, 0),
        (NativeCall::CreateConfirmedAreaTrigger, 17),
        (NativeCall::CreateEffectEmitter, 18),
        (NativeCall::CreateEnemySource, 21),
    ] {
        let mut words = vec![4, 0, 0, 0];
        for argument in 0..count {
            words.extend([0x0200, argument, 0, 0x3000, 0x4000]);
        }
        words.extend([0x2000 | call as u16, 0x20ff]);
        let observed = calls::arguments(&bytes(&words), call).unwrap();
        let expected: Vec<_> = (0..i32::from(count)).map(Some).collect();
        assert_eq!(observed[&(u32::from(count) * 5)], expected, "{call:?}");
    }
}

fn string_program(auxiliary: &[u8]) -> Program {
    let mut data = bytes(&[4, 0, 5, 0, 0x20ff]);
    data.extend_from_slice(auxiliary);
    Program::decode_utf8(&data).unwrap()
}

#[test]
fn normalized_identifiers_are_utf8_without_encoding_guesses() {
    let mut auxiliary = vec![0, 0, 0, 4];
    auxiliary.extend("羽 café".as_bytes());
    auxiliary.push(0);
    let program = string_program(&auxiliary);
    assert_eq!(program.string(0).as_deref(), Some("羽 café"));
    assert!(program.string(1).is_none());
    let short = string_program(&[0, 2, b'A', 0]);
    assert_eq!(short.string(0).as_deref(), Some("A"));
    let legacy = string_program(&[0, 0, 0, 4, 0x82, 0xa0, 0]);
    assert!(
        legacy.string(0).is_none(),
        "runtime must not guess a legacy encoding"
    );
}
