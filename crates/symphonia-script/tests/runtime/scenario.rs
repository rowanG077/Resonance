use crate::{OVERLAY, bytes};
use symphonia_script::scenario;

#[track_caller]
fn round_trip(bytes: &[u8]) -> (String, scenario::Analysis) {
    let (rendered, analysis) = scenario::disassemble(bytes).unwrap();
    assert_eq!(scenario::assemble(&rendered).unwrap(), bytes);
    (rendered, analysis)
}

#[test]
fn canonical_encodings_round_trip() {
    let source = r".scenario
.code_base 4
.word 4
.word 0
.word 0
.word 0
entry:
    push.s8 -1
    push.s16 -2
    push.s32 -3
    push.u16 0xFFFE
    load.s8 0x0010
    load.s16 0x0020
    load.s32 0x0030
    arg
    calc 0x01
    proc 0x0A
    end
.byte 0xAB
";
    let data = scenario::assemble(source).unwrap();
    let (_, analysis) = round_trip(&data);
    assert!(!analysis.has_errors());
    assert!(
        data.windows(6)
            .any(|bytes| bytes == [0x02, 0x00, 0xff, 0xfd, 0xff, 0xff])
    );
}

#[test]
fn control_flow_uses_absolute_word_pc_labels() {
    let source = ".scenario\n.code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\nstart:\nbranch_false done\npush.s8 1\ndone:\nend\n";
    let data = scenario::assemble(source).unwrap();
    let (rendered, analysis) = round_trip(&data);
    assert!(rendered.contains("branch_false L_0003"));
    assert!(rendered.contains("L_0003:"));
    assert_eq!(analysis.instruction(0).unwrap().operand, 3);
}

#[test]
fn registry_is_an_overlay() {
    let data = bytes(OVERLAY);
    let (rendered, analysis) = round_trip(&data);
    assert!(analysis.records[0].active());
    assert_eq!(analysis.instruction(6).unwrap().encoding.mnemonic(), "end");
    assert!(rendered.contains("registry[0]: kind=1"));
}

#[test]
fn noncanonical_encoding_stays_raw() {
    let data = bytes(&[4, 0, 0, 0, 0x2101, 0x20ff]);
    let (rendered, analysis) = round_trip(&data);
    assert!(rendered.contains(".word 0x2101"));
    assert!(
        analysis
            .diagnostics
            .iter()
            .any(|item| item.code == "noncanonical-procedure")
    );
}

#[test]
fn odd_trailing_byte_is_preserved() {
    let mut data = bytes(&[4, 0, 0, 0, 0x20ff]);
    data.push(0x7f);
    let (rendered, _) = round_trip(&data);
    assert!(rendered.contains(".byte 0x7F"));
}

#[test]
fn unresolved_label_is_rejected() {
    let source = ".code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\njump missing\n";
    assert!(
        scenario::assemble(source)
            .unwrap_err()
            .to_string()
            .contains("invalid integer")
    );
}

#[test]
fn retained_loads_keep_their_width_and_stop_at_auxiliary_or_truncated_bytes() {
    let mut bytes = scenario::assemble(
        ".code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\nend\nload.s8 336\nload.s16 308\nload.s32 316\nend\n",
    ).unwrap();
    let runtime = symphonia_script::Program::decode(&bytes).unwrap();
    for (pc, width, address) in [
        (1, "load.s8", 336),
        (3, "load.s16", 308),
        (5, "load.s32", 316),
    ] {
        assert!(runtime.instruction(pc).is_none());
        let (load, diagnostics) = scenario::decode_at(&bytes, pc).unwrap();
        assert!(diagnostics.is_empty());
        assert!(!load.encoding.is_raw());
        assert_eq!((load.encoding.mnemonic(), load.operand), (width, address));
    }
    let truncated = bytes[..11].to_vec();
    bytes[4..6].copy_from_slice(&5_u16.to_be_bytes());
    for image in [&truncated, &bytes] {
        let (instruction, diagnostics) = scenario::decode_at(image, 1).unwrap();
        assert!(instruction.encoding.is_raw());
        assert!(
            diagnostics
                .iter()
                .any(|error| error.code == "truncated-word")
        );
    }
}

#[test]
fn audit_arguments_can_include_retained_calls_without_making_them_executable() {
    use symphonia_script::{NativeCall, Program, scenario::calls};
    // 0x2068 inside the wide literal and in auxiliary data resembles the real setter.
    let bytes = scenario::assemble(
        ".code_base 4\n.word 4\n.word 0\n.word 15\n.word 0\nend\npush.s32 0x2068\ncalc 0\npush.s16 155\ncalc 0\narg\nproc 104\nend\n.word 0x2068\n",
    ).unwrap();
    let call = NativeCall::SetEventBit;
    let (runtime, mut audit) = Program::decode_with_analysis(&bytes).unwrap();
    assert!(calls::arguments(&bytes, call).unwrap().is_empty());
    let mut pc = 1;
    audit.roots.extend([pc, pc + 1]); // The second entry points inside the wide literal.
    let retained = audit.recover_retained();
    while audit.header.code_base() + pc as usize * 2 < audit.code_end() {
        let (instruction, diagnostics) = scenario::decode_at(&bytes, pc).unwrap();
        assert!(diagnostics.is_empty());
        let next = instruction.end_pc();
        assert!(retained.contains(&pc));
        assert_eq!(audit.instruction(pc), Some(&instruction));
        pc = next;
    }
    let setters = calls::decoded_arguments(&audit, call).unwrap();
    assert_eq!(
        setters.into_iter().collect::<Vec<_>>(),
        [(9, vec![Some(155)])]
    );
    assert!(runtime.instruction(9).is_none());
}
