use crate::*;

#[test]
fn message_controls_name_substitutions_and_preserve_expression_widths_and_side_effects() {
    use symphonia_script::message::{self, Expression, Token};
    let text = "script scenario; use std::scenario; use std::items; use std::characters; use std::techniques;
        code_base = 4; data { word(4); pc(entry); offset(auxiliary); word(0); }
        task entry() { end; }
        auxiliary: data { relative32(line, auxiliary); }
        line: data {
            j\"X\\x1F\";
            message_control(scenario::MessageControl::CharacterName, u16(1));
            message_control(scenario::MessageControl::ItemName, s32(1));
            message_control(scenario::MessageControl::TitleName, s16(1));
            message_control(scenario::MessageControl::TechniqueName, 1);
            message_control(scenario::MessageControl::Number, 1);
            message_control(scenario::MessageControl::CharacterName, 999999);
            message_control(scenario::MessageControl::ItemName, (490 + 1));
            message_control(scenario::MessageControl::ItemName, 20000);
            message_control(scenario::MessageControl::Evaluate, (memory::i32[0x810] = native::get_item_count(1)));
            message_control(scenario::MessageControl::Delay, 100);
            message_control(scenario::MessageControl::Color, 3);
            message_control(scenario::MessageControl::Control7, 7);
            message_control(scenario::MessageControl::NumberInput, 2);
            message_control(scenario::MessageControl::Voice, -1);
            byte(0);
        }";
    let bytes = scenario::compile("controls", text, definitions()).unwrap();
    let (result, formatted) = formatted_rendering(
        &bytes,
        definitions(),
        Context::Unspecified,
        &[
            "u16(characters::CharacterId::Lloyd)",
            "s32(items::ItemId::AppleGel)",
            "s16(characters::TitleId::LloydSwordsman)",
            "techniques::TechniqueId::DemonFangLloyd",
            "scenario::MessageControl::Number, 1",
            "scenario::ActorSelector::Controlled",
            "encoded(items::ItemId::MemoryGem, 490 + 1)",
            "scenario::MessageControl::ItemName, 20000",
            "memory::i32[0x0810] = native::get_item_count(item_id: items::ItemId::AppleGel)",
            "scenario::MessageControl::Voice, scenario::VoiceControl::Stop",
        ],
        &[],
    );
    assert_eq!(result.message_controls, 14);
    assert_eq!(result.promoted_message_controls, 14);
    assert!(result.identities.is_empty());
    assert_eq!(result.message_identities.len(), 9);
    assert_eq!(
        result
            .message_identities
            .iter()
            .filter(|id| !id.symbolic)
            .count(),
        1
    );
    assert!(
        result
            .message_identities
            .iter()
            .any(|id| !id.byte_offset.is_multiple_of(2))
    );
    let edited = scenario::compile(
        "edited",
        &formatted.replace(
            "s32(items::ItemId::AppleGel)",
            "s32(items::ItemId::MemoryGem)",
        ),
        definitions(),
    )
    .unwrap();
    let auxiliary = binary::analyze(&bytes).unwrap().header.auxiliary_offset();
    let originals = message::parse(&bytes[auxiliary..]).unwrap();
    let mut expected = originals.clone();
    expected[0].tokens[2] = Token::Control {
        opcode: 4,
        expression: Expression::Constant(491),
    };
    assert_eq!(message::parse(&edited[auxiliary..]).unwrap(), expected);
    assert_eq!(edited[..auxiliary], bytes[..auxiliary]);
}

#[test]
fn message_control_errors_and_supplied_names_are_checked_without_losing_unknown_values() {
    let prefix = "script scenario; use std::scenario; use std::items; code_base = 4; data { word(4); pc(entry); offset(auxiliary); word(0); } task entry() { end; } auxiliary: data { relative32(line, auxiliary); } line: data { ";
    for (body, error) in [
        ("message_control(0, 1);", "unrecognized message control"),
        ("message_control(256, 1);", "must fit u8"),
        (
            "message_control(4, stack_depth());",
            "invalid message control expression",
        ),
        (
            r#"message_control(4, native::get_item_count("items/apple-gel"));"#,
            "message controls cannot reference named assets",
        ),
    ] {
        let result = scenario::compile(
            "invalid",
            &format!("{prefix}{body} byte(0); }}"),
            definitions(),
        )
        .unwrap_err()
        .to_string();
        assert!(result.contains(error), "{result}");
    }
    let text = format!("{prefix}message_control(4, u16(1)); byte(0); }}");
    let bytes = scenario::compile("controls", &text, definitions()).unwrap();
    let mut sources = ModuleEdits::default();
    let items = sources.edit("std::items");
    *items = items.replace("AppleGel = 1,", "ModdedGel = 1,");
    let custom = sources.definitions();
    assert_rendering_with(
        &bytes,
        &custom,
        Context::Unspecified,
        &["u16(items::ItemId::ModdedGel)"],
        &[],
    );

    sources.remove("std::items");
    let missing = sources.definitions();
    assert!(
        scenario::decompile(&bytes, &missing)
            .err()
            .unwrap()
            .to_string()
            .contains("missing std::items::ItemId definitions")
    );
}

#[test]
fn named_lines_resolve_forward_references_and_preserve_push_widths_and_padding() {
    let text = r#"script scenario;
        events { entry entry; auxiliary dialogue; }
        task entry() {
            native::configure_dialogue(0, 0, -1, 1, 0, 0, u16(speaker), s32(greeting));
            native::set_skit_subtitle(1, -1, greeting);
            native::set_character_name(1, speaker);
            native::set_character_name(1, 99);
            end;
        }
        dialogue: messages32 {
            speaker = j"Lloyd\0";
            greeting = j"Hello, \"World\"!\nあ\0";
        }
        data { j"\xFE\xFF\0"; zeros(63); }"#;
    let bytes = scenario::compile("lines", text, definitions()).unwrap();
    let numeric = text
        .replace("u16(speaker), s32(greeting)", "u16(0), s32(1)")
        .replace("-1, greeting", "-1, 1")
        .replace("1, speaker", "1, 0");
    assert_eq!(
        scenario::compile("numeric", &numeric, definitions()).unwrap(),
        bytes
    );
    assert_rendering(
        &bytes,
        Context::Unspecified,
        &[
            "primary_message: u16(line_0000)",
            "secondary_message: s32(line_0001)",
            "message: line_0001)",
            "message: line_0000)",
            "message: 99)",
            r#"line_0001 = j"Hello, \"World\"!\nあ\0";"#,
            r#"hex("FEFF");"#,
            "zeros(64);",
        ],
        &["sjis("],
    );
}

#[test]
fn auxiliary_text_edits_relocate_both_table_widths_aliases_and_odd_byte_targets() {
    use symphonia_script::message::{self, Token};
    for width in [2, 4] {
        let first = width * 3;
        let mut auxiliary = Vec::new();
        for offset in [first, first, first + 7] {
            if width == 4 {
                auxiliary.extend((offset as u32).to_be_bytes());
            } else {
                auxiliary.extend((offset as u16).to_be_bytes());
            }
        }
        auxiliary.extend(b"Hello!\0");
        auxiliary.extend([0x82, 0xa0]); // あ
        auxiliary.extend(b"\"\\\nNext\0");
        let mut bytes = vec![0, 4, 0, 0, 0, 5, 0, 0, 0x20, 0xff];
        bytes.extend(&auxiliary);
        let (_, formatted) = formatted_rendering(
            &bytes,
            definitions(),
            Context::Unspecified,
            &[
                &format!("messages{} {{", width * 8),
                r#"line_0000 = line_0001 = j"Hello!\0";"#,
                r#"line_0002 = j"あ\"\\\nNext\0";"#,
            ],
            &["sjis(", "relative", "hex("],
        );
        let edited = scenario::compile(
            "edited",
            &formatted.replace("Hello!", "A much longer greeting!"),
            definitions(),
        )
        .unwrap();
        let messages = message::parse(&edited[10..]).unwrap();
        assert_eq!(
            messages[0].tokens,
            [Token::Text {
                text: "A much longer greeting!".into()
            }]
        );
        assert_eq!(messages[0], messages[1]);
        assert_eq!(
            messages[2].tokens,
            [Token::Text {
                text: "あ\"\\\nNext".into()
            }]
        );
        let table = message::offset_table(&edited[10..]).unwrap().unwrap();
        assert_eq!(table.entry_bytes, width);
        assert_eq!(
            table.offsets,
            [first, first, first + "A much longer greeting!".len() + 1]
        );
        assert_eq!(edited[..10], bytes[..10]);
        assert_eq!(
            Program::decode(&edited).unwrap().string(2).unwrap(),
            "あ\"\\\nNext"
        );
    }
}

#[test]
fn auxiliary_text_preserves_controls_expressions_formatting_and_invalid_bytes() {
    use symphonia_script::message::{self, Expression, Token};
    let mut auxiliary = vec![0, 0, 0, 4];
    auxiliary.extend(b"Hello ");
    let control = [0x1f, 1, 0, 7, 0x30, 0, 0x20, 0xff];
    auxiliary.extend(control);
    auxiliary.extend(b" item!\x0cNext page\0");
    let mut bytes = vec![0, 4, 0, 0, 0, 5, 0, 0, 0x20, 0xff];
    bytes.extend(auxiliary);
    let result = assert_rendering(
        &bytes,
        Context::Unspecified,
        &[
            r#"line_0000 = j"Hello \x1F" + message_control("#,
            r#"+ j" item!\fNext page\0";"#,
        ],
        &["sjis(", "hex("],
    );
    let edited = scenario::compile(
        "edited",
        &result.source.replace("Hello ", "Greetings "),
        definitions(),
    )
    .unwrap();
    assert!(
        edited
            .windows(control.len())
            .any(|window| window == control)
    );
    assert_eq!(
        message::parse(&edited[10..]).unwrap()[0].tokens,
        [
            Token::Text {
                text: "Greetings ".into()
            },
            Token::Control {
                opcode: 1,
                expression: Expression::Constant(7)
            },
            Token::Text {
                text: " item!\u{c}Next page".into()
            },
        ]
    );
    // Keep invalid Shift-JIS raw. EEEF also stays raw because FA40 spells the same character.
    for (first_body, second_offset, expected) in [
        (&[0x81, 0][..], 10, r#"j"\x81\0""#),
        (&[0xee, 0xef, 0][..], 11, r#"j"\xEE\xEF\0""#),
    ] {
        let mut original = vec![0, 4, 0, 0, 0, 5, 0, 0, 0x20, 0xff];
        original.extend([0, 0, 0, 8, 0, 0, 0, second_offset]);
        original.extend(first_body);
        original.extend(b"Good\0");
        assert_rendering(
            &original,
            Context::Unspecified,
            &[r#"j"Good\0""#, expected],
            &[],
        );
    }
}

#[test]
fn auxiliary_data_diagnoses_unrepresentable_text_and_invalid_relative_references() {
    let prefix = "script scenario; code_base = 4; data { word(4); pc(entry); word(0); word(0); } task entry() { end; } ";
    for (suffix, expected) in [
        (r#"data { j"😀"; }"#, "cannot be represented in Shift-JIS"),
        (r#"data { j"\x0"; }"#, "expected two hex digits"),
        (
            r#"messages32 { first = j"A\0"; second = u"B\0"; }"#,
            "cannot mix UTF-8 and Shift-JIS",
        ),
        ("data { zeros(4194304); }", "invalid zero padding size"),
        (
            r#"messages32 { line = j"A\0"; line = j"B\0"; }"#,
            "duplicate message 'line'",
        ),
        (
            "data { relative32(missing, entry); }",
            "undefined label 'missing'",
        ),
        (
            "data { relative32(entry, missing); }",
            "undefined label 'missing'",
        ),
        (
            "data { relative32(entry, later); } later:",
            "precedes base 'later'",
        ),
    ] {
        let error = scenario::compile("invalid", &format!("{prefix}{suffix}"), definitions())
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{error}");
    }
    let payload = "A".repeat(65536);
    let text =
        format!("{prefix} base: data {{ relative16(target, base); j\"{payload}\"; }} target:");
    assert!(
        scenario::compile("overflow", &text, definitions())
            .unwrap_err()
            .to_string()
            .contains("relative byte offset exceeds u16")
    );
    assert!(
        scenario::compile(
            "wide",
            &text.replace("relative16", "relative32"),
            definitions()
        )
        .is_ok()
    );
}

#[test]
fn interpreter_depth_alias_is_a_readable_argument_without_changing_instructions() {
    let text = source(
        "native::configure_actor_attachment(2, 2,
        native::find_actor_body_part(2, 2), stack_depth(), 0, 0, 40);",
    );
    let bytes = scenario::compile("alias", &text, definitions()).unwrap();
    let result = assert_rendering(
        &bytes,
        Context::Field,
        &["stack_depth()", "scenario::BodyPartId::Spine1"],
        &[],
    );
    assert_eq!(result.intrinsic_instructions, 0);
}

#[test]
fn edits_relocate_branch_registry_default_and_auxiliary_offsets() {
    let text = "script scenario; use std::scenario;
        events {
            entry entry;
            auxiliary auxiliary;
            on scenario::EventKind::Spawned(123) => event;
        }
        task entry() { if (1) { result = 2; } call event; end; }
        task event() { result = 9; return; }
        auxiliary: data { hex(\"1234AB\"); }";
    let original = scenario::compile("test", text, definitions()).unwrap();
    let edited = scenario::compile(
        "test",
        &text.replace("result = 2;", "result = 200000; result = 4;"),
        definitions(),
    )
    .unwrap();
    let before = binary::analyze(&original).unwrap();
    let after = binary::analyze(&edited).unwrap();
    assert_eq!(before.header.code_base_words, 10);
    assert_eq!(before.header.registry_count, 1);
    assert_eq!(
        after.header.auxiliary_offset(),
        before.header.auxiliary_offset() + 8
    );
    assert_eq!(after.records[0].pc, before.records[0].pc + 4);
    assert_eq!(
        Program::decode(&edited).unwrap().event(2, 123),
        Some(after.records[0].pc)
    );
    assert_eq!(
        &edited[after.header.auxiliary_offset()..],
        &[0x12, 0x34, 0xab]
    );
    let extra = scenario::compile(
        "extra-event",
        &text.replace(
            "on scenario::EventKind::Spawned(123) => event;",
            "on scenario::EventKind::Spawned(123) => event; on 1(2000) => entry;",
        ),
        definitions(),
    )
    .unwrap();
    let extra_header = binary::parse_header(&extra).unwrap();
    assert_eq!(extra_header.code_base_words, 16);
    assert_eq!(extra_header.registry_count, 2);
    assert_eq!(&extra[32..], &original[20..]);
    for invalid in [
        "events {}",
        "events { entry entry; entry entry; }",
        "events { entry entry; auxiliary aux; auxiliary aux; }",
        "code_base = 4; events { entry entry; }",
        "data { word(0); } events { entry entry; }",
        "events { entry entry; on -1(2) => entry; }",
        "events { entry entry; on 1(4294967296) => entry; }",
        "events { entry missing; } task entry() { end; }",
    ] {
        assert!(
            scenario::compile(
                "invalid",
                &format!("script scenario; {invalid}"),
                definitions()
            )
            .is_err()
        );
    }
}

#[test]
fn literal_widths_overlay_headers_and_stack_edges_match() {
    let blobs = [
        // Sylvarant Base saves native arguments before pushing other operands.
        // Folding them into a nested call would change the instruction order.
        ".code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\npush.s8 104\ncalc 0\narg\npush.s8 35\ncalc 0\narg\npush.s8 -1\nproc 0x1c\ncalc 0x33\ncalc 0\nend\n",
        ".code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\npush.s32 1\npush.s16 2\ncalc 0x31\ncalc 0\nend\n.byte 171\n",
        ".code_base 0\n.word 0\n.word 4\n.word 0\n.word 1\npush.s8 0\nend\n.word 0\n.word 0\n.word 0\n.word 4\n",
        ".code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\npush.s8 1\njump target\ntarget:\ncalc 0\narg\npush.s8 2\ncalc 0\nend\n",
        ".code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\nproc 0\nend\n",
    ];
    for listing in blobs {
        let bytes = binary::assemble(listing).unwrap();
        assert_rendering(&bytes, Context::Unspecified, &[], &[]);
    }
}

#[test]
fn structured_loops_story_globals_dead_code_and_duplicate_registry_keys_match() {
    let text = source(
        "while (globals[story::GlobalId::Story] < story::StoryStage::IseliaExile) {
        if (native::test_event_bit(bit: story::StoryFlag::ManualMovementLearned)) {
            result = ++(globals[story::GlobalId::Story]);
        }
    }",
    );
    let bytes = scenario::compile("test", &text, definitions()).unwrap();
    assert_rendering(
        &bytes,
        Context::Unspecified,
        &[
            "while (",
            "if (",
            "globals[story::GlobalId::Story]",
            "story::StoryStage::IseliaExile",
        ],
        &[],
    );

    let bytes = binary::assemble(".code_base 16\n.word 16\n.word 0\n.word 0\n.word 2\n.word 0\n.word 2\n.word 0\n.word 500\n.word 0\n.word 1\n.word 0\n.word 2\n.word 0\n.word 500\n.word 0\n.word 2\nend\nend\nend\npush.s8 12\ncalc 0\nend\n").unwrap();
    assert_rendering(
        &bytes,
        Context::Unspecified,
        &[
            "events {",
            "on scenario::EventKind::Spawned(500) => spawned_500;",
            "on scenario::EventKind::Spawned(500) => spawned_500_r1;",
            "result = 12;",
        ],
        &["code_base ="],
    );
    assert_eq!(Program::decode(&bytes).unwrap().event(2, 500), Some(1));
}

#[test]
fn cli_decompiles_and_recompiles_editable_sym_atomically() -> Result<(), Box<dyn std::error::Error>>
{
    let work = tempfile::tempdir()?;
    let input = work.path().join("input.ssb");
    let target = work.path().join("output.ssb");
    let sym = work.path().join("source.sym");
    let bytes = scenario::compile("test", &source("result = 7;"), definitions())?;
    fs::write(&input, &bytes)?;
    for (operation, input, output) in [("decompile", &input, &sym), ("compile", &sym, &target)] {
        symphonia_script_tools::run(
            [
                "scenario".into(),
                operation.into(),
                input.display().to_string(),
                output.display().to_string(),
            ],
            &[],
            &mut Vec::new(),
        )?;
    }
    assert_eq!(fs::read(&target)?, bytes);
    fs::write(&sym, "script scenario; invalid")?;
    assert!(
        symphonia_script_tools::run(
            [
                "scenario".into(),
                "compile".into(),
                sym.display().to_string(),
                target.display().to_string()
            ],
            &[],
            &mut Vec::new()
        )
        .is_err()
    );
    assert_eq!(fs::read(&target)?, bytes);
    // The known library root wins over parent names and equivalent path spellings.
    let assets = work.path().join("fields");
    for (path, source) in resonance_script_content::definitions() {
        let path = assets.join("scripts").join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, source)?;
    }
    let input = assets.join("skits/example/scenario.ssb");
    fs::create_dir_all(input.parent().unwrap())?;
    fs::write(
        &input,
        scenario::compile(
            "skit",
            &source(
                "native::yield_command(1, 851968);
                 native::create_portrait(1, 852109, 0, 0, -1, -1, 0, 255, 255, 255, 255, 1, 852106);
                 result = native::set_actor_property(1, 63, 852106);",
            ),
            definitions(),
        )?,
    )?;
    fs::create_dir_all(work.path().join("alias"))?;
    symphonia_script_tools::run(
        [
            "scenario".into(),
            "decompile".into(),
            input.display().to_string(),
            sym.display().to_string(),
            "--assets".into(),
            work.path().join("alias/../fields").display().to_string(),
        ],
        &[],
        &mut Vec::new(),
    )?;
    let output = fs::read_to_string(&sym)?;
    assert!(output.contains("value: skits::PortraitId::LloydNeutral"));
    assert!(output.contains("resource_id: skits::PortraitId::PreseaSad"));
    assert!(output.contains("timeline: 852106"));
    assert!(output.contains("value: 852106"));
    Ok(())
}

#[test]
fn message_voice_controls_name_archives_and_sentinels_without_typing_stream_pointers() {
    let source = "script scenario; use std::scenario;
        code_base = 4; data { word(4); pc(entry); offset(auxiliary); word(0); }
        task entry() { end; }
        auxiliary: data { relative32(line, auxiliary); }
        line: data {
            message_control(9, s32(655400)); message_control(9,(655360 + 41));
            message_control(9,s16(-1)); message_control(9,u16(0));
            message_control(9,1245270); message_control(9,memory::i32[0x810]);
            message_control(9,voice_archive(0x80000000,66));
            message_control(5,655400); byte(0);
        }";
    let bytes = scenario::compile("message-voice", source, definitions()).unwrap();
    let result = assert_rendering(
        &bytes,
        Context::Unspecified,
        &[
            "voice_archive(resources::VoiceArchiveReference::EventScenes001Through009, 40)",
            "encoded(voice_archive(resources::VoiceArchiveReference::EventScenes001Through009, 41), 655360 + 41)",
            "s16(scenario::VoiceControl::Stop)",
            "u16(scenario::VoiceControl::None)",
            "scenario::MessageControl::Voice, 1245270",
            "scenario::MessageControl::Voice, memory::i32[0x0810]",
            "scenario::MessageControl::Voice, -2147483582",
            "scenario::MessageControl::Number, 655400",
        ],
        &[],
    );
    assert!(result.identities.is_empty());
    assert_eq!(result.message_identities.len(), 5);
    assert_eq!(
        result
            .message_identities
            .iter()
            .filter(|id| !id.symbolic)
            .count(),
        1
    );
    assert!(
        !result
            .message_identities
            .iter()
            .any(|id| id.value == -2147483582)
    );
}
