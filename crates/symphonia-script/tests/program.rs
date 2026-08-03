use symphonia_script::Program;
fn bytes(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_be_bytes()).collect()
}
#[test]
fn execution_rejects_unverified_control_flow_and_headers() {
    for words in [
        vec![4, 0, 0, 1, 0x20ff],         // truncated registry
        vec![4, 0, 0, 0, 0x2001, 1],      // jump into its own operand
        vec![4, 0, 0, 0, 0x3030, 0x20ff], // unknown calculator
        vec![4, 0, 0, 0, 0x0200, 1],      // truncated literal
        vec![4, 0, 99, 0, 0x20ff],        // auxiliary outside input
    ] {
        assert!(Program::decode(&bytes(&words)).is_err(), "{words:x?}");
        assert!(
            symphonia_script::scenario::calls::arguments(
                &bytes(&words),
                symphonia_script::NativeCall::ConfigureSession,
            )
            .is_err(),
            "argument discovery accepted invalid control flow: {words:x?}"
        );
    }
}

#[test]
fn registry_overlay_is_valid_executable_code() {
    let data = bytes(&[0, 4, 0, 1, 0, 1, 0x20ff, 0, 0, 4]);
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
    use symphonia_script::{
        NativeCall, Op,
        scenario::{self, calls},
    };
    let original = bytes(&[
        4, 0, 0, 0, 0x0200, 18, 0, 0x3000, 0x4000, 0x0200, 3, 0, 0x3000, 0x4000, 0x206d, 0x20ff,
    ]);
    let (mut program, analysis) = Program::decode_with_analysis(&original).unwrap();
    let arguments =
        calls::analyzed_arguments(&program, &analysis, NativeCall::ConfigureSession).unwrap();
    assert_eq!(arguments[&10], [Some(18), Some(3)]);
    assert_eq!(program.instruction(0).unwrap().0, Op::Push(18));
    assert_eq!(
        program.instruction(10).unwrap().0,
        Op::Native(NativeCall::ConfigureSession as u8)
    );
    let mut edited = original;
    edited[11] = 19;
    let edited_program = Program::decode(&edited).unwrap();
    let edited_analysis = scenario::analyze(&edited).unwrap();
    let changed = calls::analyzed_arguments(
        &edited_program,
        &edited_analysis,
        NativeCall::ConfigureSession,
    )
    .unwrap();
    assert_eq!(changed[&10], [Some(19), Some(3)]);
    assert_eq!(program.instruction(0).unwrap().0, Op::Push(18));
    program.specialize_native(NativeCall::ConfigureSession as u8, 0xff, &[Op::End]);
    assert_eq!(program.instruction(10).unwrap().0, Op::Native(0xff));
    assert_eq!(
        analysis.instructions[&10].operation().unwrap(),
        Op::Native(NativeCall::ConfigureSession as u8)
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

#[test]
fn skit_portrait_contexts_include_pure_children_but_reject_overlapping_or_unknown_writes() {
    use symphonia_script::{
        NativeCall,
        scenario::{self, calls},
    };
    fn fixture(address: u16, unknown: bool) -> Vec<u8> {
        let argument = |value| format!("push.s32 {value}\ncalc 0\narg\n");
        let mut main = "load.s32 0x100\npush.s8 2\ncalc 0x0f\n".to_owned();
        main += &argument(0xd0000);
        main += "proc 0x58\ncalc 0x10\ncalc 0\n";
        main += &argument(7);
        main += "proc 0x39\ncalc 0\n";
        main += &argument(0);
        main += &argument(1);
        main += "proc 0x64\n";
        for index in 0..13 {
            if index == 1 {
                main += "load.s32 0x100\npush.s8 2\ncalc 0x0f\ncalc 0\narg\n";
            } else {
                main += &argument(0);
            }
        }
        main += "proc 0x57\nend\n";
        let header = ".scenario\n.code_base 10\n.word 10\n.word 0\n.word 0\n.word 1\n.word 0\n.word 2\n.word 0\n.word 7\n.word 0\n.word 0\n";
        let prefix = scenario::assemble(&(header.to_owned() + &main)).unwrap();
        let child = (prefix.len() - 20) / 2;
        let mut background = format!("load.s8 {address}\npush.s8 0\ncalc 0x10\ncalc 0\n");
        for _ in 0..3 {
            background += &argument(0);
        }
        background += "proc 0xf4\n"; // The actual selected message is pure text.
        if unknown {
            for _ in 0..2 {
                background += &argument(0);
            }
            background += &format!("proc {}\ncalc 0\n", NativeCall::ConfigureSession as u8);
        }
        background += "end\n";
        let mut bytes = scenario::assemble(&(header.to_owned() + &main + &background)).unwrap();
        let auxiliary = u16::try_from(bytes.len() / 2).unwrap();
        bytes[4..6].copy_from_slice(&auxiliary.to_be_bytes());
        bytes[16..20].copy_from_slice(&(child as u32).to_be_bytes());
        bytes.extend_from_slice(&[0, 0, 0, 4, b'X', 0]);
        bytes
    }
    let source = fixture(0x23, false);
    let conservative = calls::arguments(&source, NativeCall::CreatePortrait).unwrap();
    assert_eq!(conservative.values().next().unwrap()[1], None);
    let proven = calls::skit_arguments(&source, NativeCall::CreatePortrait).unwrap();
    assert_eq!(proven.values().next().unwrap()[1], Some(0xd0000));
    for source in [fixture(0x109, false), fixture(0x23, true)] {
        let unknown = calls::skit_arguments(&source, NativeCall::CreatePortrait).unwrap();
        assert_eq!(unknown.values().next().unwrap()[1], None);
    }
    // The helper sees only facts identical on both branches, including loops.
    let argument = |value| format!("push.s32 {value}\ncalc 0\narg\n");
    let store = |value| {
        format!(
            "load.s32 0x108\n{}proc 0x58\ncalc 0x10\ncalc 0\n",
            argument(value)
        )
    };
    for (other, clobber) in [(0xd0000, false), (0xd0001, false), (0xd0000, true)] {
        let mut source = ".scenario\n.code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\nload.s32 0x80\ncalc 0\nbranch_false alternate\n".to_owned();
        source += &store(0xd0000);
        source += "jump joined\nalternate:\n";
        source += &store(other);
        source +=
            "joined:\nload.s32 0x84\ncalc 0\nbranch_false joined\ncall render\nend\nrender:\n";
        if clobber {
            source += &argument(0);
            source += &argument(0);
            source += &format!("proc {}\ncalc 0\n", NativeCall::ConfigureSession as u8);
        }
        for index in 0..13 {
            source += if index == 1 {
                "load.s32 0x108\ncalc 0\narg\n".to_owned()
            } else {
                argument(0)
            }
            .as_str();
        }
        source += "proc 0x57\nret\n";
        let mut bytes = scenario::assemble(&source).unwrap();
        let auxiliary = u16::try_from(bytes.len() / 2).unwrap();
        bytes[4..6].copy_from_slice(&auxiliary.to_be_bytes());
        bytes.extend_from_slice(&[0, 0, 0, 4, b'X', 0]);
        let contexts = calls::skit_arguments(&bytes, NativeCall::CreatePortrait).unwrap();
        assert_eq!(
            contexts.values().next().unwrap()[1],
            (other == 0xd0000 && !clobber).then_some(0xd0000)
        );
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
