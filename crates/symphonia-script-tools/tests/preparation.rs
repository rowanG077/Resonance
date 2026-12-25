use std::{collections::BTreeMap, fs};
use symphonia_script::authored::{NativeDeclaration, Type};
use symphonia_script_compiler::{SourceResolver, compile};
use symphonia_script_tools::{SourceTree, run};

const API: &[NativeDeclaration] = &[NativeDeclaration {
    name: "game::wait",
    opcode: 1,
    parameters: &[Type::Ticks],
    result: None,
    suspends: true,
}];

fn args(command: &[&str], directory: &tempfile::TempDir) -> Vec<String> {
    command
        .iter()
        .map(|arg| arg.to_string())
        .chain([directory.path().to_str().unwrap().into()])
        .collect()
}

#[test]
fn source_snapshot_and_cli_preserve_comments_and_report_bad_formatting() {
    let directory = tempfile::tempdir().unwrap();
    fs::create_dir(directory.path().join("field")).unwrap();
    let path = directory.path().join("field/start.sym");
    let original =
        "// Comment café\nscript field;\npub fn start(){/* keep 日本語 */let value = 1;}";
    fs::write(&path, original).unwrap();
    let tree = SourceTree::load(directory.path()).unwrap();
    assert_eq!(tree.modules().collect::<Vec<_>>(), ["field::start"]);
    fs::write(&path, "broken").unwrap();
    assert_eq!(tree.source("field::start"), Some(original));
    fs::write(&path, original).unwrap();
    let mut output = Vec::new();
    assert!(run(args(&["fmt", "--check"], &directory), &[], &mut output).is_err());
    run(args(&["fmt"], &directory), &[], &mut output).unwrap();
    let formatted = fs::read_to_string(&path).unwrap();
    assert!(formatted.contains("// Comment café"));
    assert!(formatted.contains("/* keep 日本語 */"));
    run(args(&["fmt", "--check"], &directory), &[], &mut output).unwrap();
    let mut check = args(&["check"], &directory);
    check.push("field::start".into());
    run(check, &[], &mut output).unwrap();
    output.clear();
    run(["api".into()], API, &mut output).unwrap();
    assert!(
        String::from_utf8(output)
            .unwrap()
            .contains("await game::wait")
    );
}

#[test]
fn checking_a_localized_import_keeps_the_translation_out_of_the_formatted_script()
-> Result<(), Box<dyn std::error::Error>> {
    let project = tempfile::tempdir()?;
    let locale = tempfile::tempdir()?;
    let shared = project.path().join("lines.sym");
    let table = locale.path().join("lines.messages");
    fs::write(&shared, "script library;\r\n// localized messages\r\n")?;
    fs::write(
        project.path().join("unrelated.sym"),
        "script library;\n// localized messages\n",
    )?;
    fs::write(
        project.path().join("entry.sym"),
        "script field; use lines::visits; pub fn line() -> Message { return visits(2); }",
    )?;
    let text = r#"pub message visits(n: i32) = "Bezoek {n}.";"#;
    let command = |verb| {
        let mut args = args(
            &[verb, "--messages-root", locale.path().to_str().unwrap()],
            &project,
        );
        args.push("entry".into());
        args
    };
    let check = command("check");
    let missing = run(check.clone(), &[], &mut Vec::new()).unwrap_err();
    assert!(missing.to_string().contains("lines.messages"));
    fs::write(&shared, "script library;\n// localized messages")?;
    fs::write(&table, text)?;
    run(check.clone(), &[], &mut Vec::new())?;
    let mut fmt = command("fmt");
    fmt.push("lines".into());
    run(fmt, &[], &mut Vec::new())?;
    assert_eq!(fs::read_to_string(&table)?, text);
    assert_eq!(
        fs::read_to_string(&shared)?.lines().collect::<Vec<_>>(),
        ["script library;", "// localized messages"]
    );
    run(check.clone(), &[], &mut Vec::new())?;
    fs::write(&table, format!("{text}\npub task extra() {{}}"))?;
    assert!(run(check, &[], &mut Vec::new()).is_err());
    Ok(())
}

#[test]
fn filesystem_resolver_rejects_non_identifier_paths() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("not-an-id.sym"),
        "script field; pub fn main() {}",
    )
    .unwrap();
    assert!(SourceTree::load(directory.path()).is_err());
}

#[test]
fn standard_sources_reserve_the_namespace_without_implicit_fallback() {
    use symphonia_script_tools::StandardSources;
    let project = BTreeMap::from([
        (
            "main".into(),
            "script field; use std::flags; pub fn main() {}".into(),
        ),
        ("std::flags".into(), "invalid project override".into()),
        ("std::missing".into(), "must not fall back".into()),
        ("standard".into(), "ordinary project module".into()),
    ]);
    let standard = BTreeMap::from([
        (
            "std::flags".into(),
            "script library; pub const Known: i32 = 41;".into(),
        ),
        ("std".into(), "standard root".into()),
        ("extra".into(), "must not expose".into()),
    ]);
    let sources = StandardSources {
        project: &project,
        standard: &standard,
    };
    assert_eq!(sources.source("std::flags"), standard.source("std::flags"));
    assert_eq!(sources.source("std"), Some("standard root"));
    assert_eq!(sources.source("standard"), Some("ordinary project module"));
    assert_eq!(sources.source("std::missing"), None);
    assert_eq!(sources.source("extra"), None);
    compile("main", &sources, &[]).unwrap();
}

#[test]
fn editable_project_discovery_skips_standard_library_bytes() {
    let directory = tempfile::tempdir().unwrap();
    fs::create_dir(directory.path().join("std")).unwrap();
    fs::write(directory.path().join("std/flags.sym"), [0xff]).unwrap();
    fs::write(directory.path().join("std.sym"), [0xff]).unwrap();
    fs::write(directory.path().join("standard.sym"), "script library;").unwrap();
    let project = SourceTree::load_project(directory.path()).unwrap();
    assert_eq!(project.modules().collect::<Vec<_>>(), ["standard"]);
    assert!(SourceTree::load(directory.path()).is_err());
    fs::write(directory.path().join("std/flags.sym"), "script library;").unwrap();
    fs::write(directory.path().join("std.sym"), "script library;").unwrap();
    let authored = SourceTree::load(directory.path()).unwrap();
    assert_eq!(
        authored.modules().collect::<Vec<_>>(),
        ["standard", "std", "std::flags"]
    );
}

#[test]
fn cli_checks_declaration_only_library_catalogues_and_rejects_bad_values() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("catalogue.sym");
    let mut args = args(&["check"], &directory);
    args.push("catalogue".into());
    let mut output = Vec::new();
    fs::write(&path, "script library; pub const Tail: i32 = 147;").unwrap();
    run(args.clone(), &[], &mut output).unwrap();
    assert_eq!(output, b"checked 1 module(s)\n");
    fs::write(&path, "script library; pub const Tail: i32 = \"bad\";").unwrap();
    assert!(
        run(args, &[], &mut output)
            .unwrap_err()
            .to_string()
            .contains("expected")
    );
}
