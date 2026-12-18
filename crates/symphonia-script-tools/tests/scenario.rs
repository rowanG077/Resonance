use std::fs;
use symphonia_script::{Op, Program, scenario};
use symphonia_script_tools::run;

#[test]
fn wrapping_a_calculated_call_preserves_quoted_resource_paths() {
    let text = r#"script scenario;
        events { entry entry; }
        task entry() {
            memory::i32[0x0810] = native::start_battle_simple("battle/formations/sentry, (second wave)", "battle/arenas/ossa-trail-1", native::random_mod(3));
            end;
        }"#;
    let formatted = symphonia_script_compiler::format("scenario", text).unwrap();
    assert!(formatted.contains("memory::i32[0x0810] = native::start_battle_simple(\n"));
    assert!(formatted.contains(r#""battle/formations/sentry, (second wave)","#));
    assert_eq!(
        symphonia_script_compiler::format("scenario", &formatted).unwrap(),
        formatted
    );
}

#[test]
fn scenario_editing_round_trips_raw_data_and_publishes_changed_instructions()
-> Result<(), Box<dyn std::error::Error>> {
    let work = tempfile::tempdir()?;
    let input = work.path().join("scenario.ssb");
    let source = work.path().join("scenario.ssasm");
    let target = work.path().join("mod/fields/iselia/scripts/scenario.ssb");
    let original = scenario::assemble(
        ".scenario\n.code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\npush.s8 7\nend\n.byte 0xAB\n",
    )?;
    fs::write(&input, &original)?;
    let command = |operation: &str,
                   input: &std::path::Path,
                   output: &std::path::Path|
     -> Result<(), symphonia_script_tools::Error> {
        run(
            [
                "scenario".into(),
                operation.into(),
                input.to_string_lossy().into_owned(),
                output.to_string_lossy().into_owned(),
            ],
            &[],
            &mut Vec::new(),
        )
    };
    command("disassemble", &input, &source)?;
    let listing = fs::read_to_string(&source)?;
    assert_eq!(scenario::assemble(&listing)?, original);
    assert!(listing.contains(".byte 0xAB"));
    command("assemble", &source, &target)?;
    assert_eq!(fs::read(&target)?, original);
    let edited = listing.replace("push.s8 0x07", "push.s8 0x09");
    assert_ne!(edited, listing);
    fs::write(&source, &edited)?;
    command("assemble", &source, &target)?;
    let changed = fs::read(&target)?;
    assert_eq!(
        Program::decode(&changed)?.instruction(0),
        Some((Op::Push(9), 1))
    );
    assert_eq!(changed.last(), Some(&0xAB));
    assert_eq!(
        fs::read(&input)?,
        original,
        "writing a mod must not edit the base"
    );
    fs::write(&source, ".scenario\ninvalid instruction\n")?;
    assert!(command("assemble", &source, &target).is_err());
    assert_eq!(
        fs::read(&target)?,
        changed,
        "failed assembly must leave the prior file intact"
    );
    assert!(command("assemble", &input, &target).is_err());
    Ok(())
}

#[test]
fn readable_calls_preserve_operand_effects_and_only_name_proven_values() {
    use symphonia_script_compiler::scenario::{Definitions, compile, decompile};

    let mut modules = resonance_script_content::modules();
    let battle = modules["std::battle"].clone();
    for (member, expected) in [
        (
            "ModResume = 123,",
            "defeat_policy: battle::BattleDefeatPolicy::ModResume",
        ),
        ("", "defeat_policy: 123"),
    ] {
        modules.insert(
            "std::battle".into(),
            battle.replace("ResumeEventEncoded123 = 123,", member),
        );
        let definitions = Definitions::from_sources(&modules).unwrap();
        for (barrier, outcome) in [
            ("", "memory::i32[0x0024] == battle::BattleOutcome::Victory"),
            (
                "result = (memory::i8[0x0025] = 0);",
                "memory::i32[0x0024] == 2",
            ),
            ("call clear;", "memory::i32[0x0024] == 2"),
        ] {
            let source = format!(
                r#"script scenario;
                code_base = 4;
                data {{ word(4); pc(entry); offset(extra); word(0); }}
                pub task entry() {{
                    native::play_sound_simple(sound_id: u16(189), pan_offset: (memory::i32[0x0810])++);
                    native::play_sound(385, pan_offset: s16(-2), volume: (80 + 10), binding_index: u16(1));
                    result = native::start_enemy_battle(200, 123);
                    result = native::start_battle_simple(4, 13, 1);
                    {barrier}
                    result = (memory::i32[0x0024] == 2);
                    end;
                }}
                task clear() {{ return; }}
                extra: data {{ hex("00112233AB"); }}"#
            );
            let bytes = compile("battle", &source, &definitions).unwrap();
            let result = decompile(&bytes, &definitions).unwrap();
            for token in [
                expected,
                outcome,
                "pan_offset: memory::i32[0x0810]++",
                "pan_offset: s16(-2)",
                "volume: 80 + 10",
                "binding_index: u16(1)",
            ] {
                assert!(
                    result.source.contains(token),
                    "missing {token} in {}",
                    result.source
                );
            }
            let formatted = symphonia_script_compiler::format("battle", &result.source).unwrap();
            assert_eq!(compile("battle", &formatted, &definitions).unwrap(), bytes);
        }
    }
}

#[test]
fn nested_scenario_parts_keep_their_files_and_link_as_one_program()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let parts = root.join("puzzles");
    fs::create_dir(&parts)?;
    let entry = root.join("scenario.sym");
    let gate = parts.join("gate.sym");
    let switch = parts.join("switch.sym");
    let header = "script scenario; events { entry start; }";
    let start = "task start(){call press;end;}";
    let press = "task press(){return;}";
    fs::write(&entry, format!(r#"{header} include "puzzles/gate.sym";"#))?;
    fs::write(&gate, format!(r#"{start} include "switch.sym";"#))?;
    fs::write(&switch, format!("// include \"unused.sym\";\n{press}"))?;
    run(
        ["fmt".into(), root.display().to_string()],
        &[],
        &mut Vec::new(),
    )?;
    assert!(fs::read_to_string(&entry)?.contains("include \"puzzles/gate.sym\";"));
    assert!(fs::read_to_string(&switch)?.contains("task press() {"));
    let compile = || {
        let sources = symphonia_script_tools::SourceTree::load(root).unwrap();
        symphonia_script_compiler::compile("scenario", &sources, &[])
    };
    let single = symphonia_script_compiler::scenario::compile(
        "original",
        &format!("{header} {start} {press}"),
        &Default::default(),
    )?;
    assert_eq!(
        compile()?.scenario_bytes.as_deref(),
        Some(single.as_slice())
    );
    fs::write(&switch, "task press() {\n call missing;\n return;\n}")?;
    let error = compile().unwrap_err();
    assert_eq!(error.location.file, "puzzles/switch.sym");
    assert_eq!(error.location.line, 2);
    fs::write(&switch, r#"include "gate.sym";"#)?;
    assert!(compile().unwrap_err().message.contains("already includes"));
    Ok(())
}
