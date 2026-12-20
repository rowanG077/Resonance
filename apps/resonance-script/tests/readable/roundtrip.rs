use crate::support;
use std::fs;
use support::scenario_command;
use symphonia_script::{Op, Program, scenario};

#[test]
fn wrapping_a_calculated_call_preserves_quoted_resource_paths() {
    let text = r#"script scenario;
        events { entry entry; }
        task entry() {
            memory::i32[0x0810] = native::start_battle_simple("battle/formations/sentry, (second wave)", "battle/arenas/ossa-trail-1", native::random_mod(3));
            end;
        }"#;
    let formatted = symphonia_script::compiler::format("scenario", text).unwrap();
    assert!(formatted.contains("memory::i32[0x0810] = native::start_battle_simple(\n"));
    assert!(formatted.contains(r#""battle/formations/sentry, (second wave)","#));
    assert_eq!(
        symphonia_script::compiler::format("scenario", &formatted).unwrap(),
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
    scenario_command("disassemble", &input, &source, None)?;
    let listing = fs::read_to_string(&source)?;
    assert_eq!(scenario::assemble(&listing)?, original);
    assert!(listing.contains(".byte 0xAB"));
    scenario_command("assemble", &source, &target, None)?;
    assert_eq!(fs::read(&target)?, original);
    let edited = listing.replace("push.s8 0x07", "push.s8 0x09");
    assert_ne!(edited, listing);
    fs::write(&source, &edited)?;
    scenario_command("assemble", &source, &target, None)?;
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
    assert!(scenario_command("assemble", &source, &target, None).is_err());
    assert_eq!(
        fs::read(&target)?,
        changed,
        "failed assembly must leave the prior file intact"
    );
    assert!(scenario_command("assemble", &input, &target, None).is_err());
    Ok(())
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
    support::run(["fmt", root.to_str().unwrap()])?;
    assert!(fs::read_to_string(&entry)?.contains("include \"puzzles/gate.sym\";"));
    assert!(fs::read_to_string(&switch)?.contains("task press() {"));
    let compile = || {
        let sources = resonance_script::SourceTree::load(root).unwrap();
        symphonia_script::compiler::compile("scenario", &sources, &[])
    };
    let single = symphonia_script::compiler::scenario::compile(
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
    assert_eq!(error.location.file.as_ref(), "puzzles/switch.sym");
    assert_eq!(error.location.line, 2);
    fs::write(&switch, r#"include "gate.sym";"#)?;
    assert!(compile().unwrap_err().message.contains("already includes"));
    Ok(())
}
