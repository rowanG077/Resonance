use std::{fs, path::Path, process::Command};

fn run(arguments: &[&str]) -> std::process::Output {
    let result = Command::new(env!("CARGO_BIN_EXE_resonance-script"))
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    result
}

#[test]
fn checker_uses_generated_standard_definitions_and_cooked_overrides() {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    let scripts = scripts.to_str().unwrap();
    run(&["check", "--host", "world", scripts, "world::rules"]);
    run(&[
        "check",
        scripts,
        "field::memory",
        "field::treasure",
        "preview::sword_dancer",
    ]);

    // --assets must select editable cooked definitions, rather than Rust defaults.
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("project");
    let assets = root.path().join("assets");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(assets.join("scripts/std")).unwrap();
    fs::write(
        project.join("custom.sym"),
        "script library; use std::items::ModOnly; pub fn id() -> i32 { return ModOnly; }",
    )
    .unwrap();
    fs::write(
        assets.join("scripts/std/items.sym"),
        "script library; pub const ModOnly: i32 = 60000;",
    )
    .unwrap();
    run(&[
        "check",
        "--assets",
        assets.to_str().unwrap(),
        project.to_str().unwrap(),
        "custom",
    ]);
    fs::remove_file(assets.join("scripts/std/items.sym")).unwrap();
    fs::write(project.join("custom.sym"), "script library; use std::items::ItemId; pub fn id() -> i32 { return i32(ItemId::MemoryGem); }").unwrap();
    let missing = Command::new(env!("CARGO_BIN_EXE_resonance-script"))
        .args([
            "check",
            "--assets",
            assets.to_str().unwrap(),
            project.to_str().unwrap(),
            "custom",
        ])
        .output()
        .unwrap();
    assert!(
        !missing.status.success(),
        "missing cooked std must not use embedded defaults"
    );
}

#[test]
fn menu_examples_and_painters_check_only_with_their_own_hosts() {
    use resonance_content::{menu_screen::Screen, resources::Resource};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../website/modding/src/examples/notes");
    let screen: Screen =
        serde_json::from_slice(&fs::read(root.join("menus/guide/notes/screen.jsonc")).unwrap())
            .unwrap();
    screen.validate().unwrap();
    let example = root.join("scripts");
    let example = example.to_str().unwrap();
    let module = screen.module.as_str();
    run(&["fmt", "--check", example]);
    run(&["check", example, module, "guide::caller"]);

    let scripts = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts");
    let painter = "menu::paint::main";
    run(&["check", scripts, "menu::main", painter]);
    run(&["check", "--host", "paint", scripts, painter, "menu::skin"]);
    let lib = tempfile::tempdir().unwrap();
    fs::write(
        lib.path().join("edit.sym"),
        "script library; instance row: i32 = 0; pub fn reset() { row = 1; }",
    )
    .unwrap();
    let lib = lib.path().to_str().unwrap();
    run(&["check", "--host", "menu", lib, "edit"]);
    for (host, path, module, reason) in [
        ("paint", lib, "edit", "read-only"),
        ("field", lib, "edit", "requires a menu host"),
        ("field", example, module, "incompatible"),
        ("menu", scripts, painter, "import 'game::"),
        ("paint", scripts, "menu::main", "import 'game::"),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_resonance-script"))
            .args(["check", "--host", host, path, module])
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && error.contains(reason),
            "{host}: {error}"
        );
    }
}

#[test]
fn menu_and_paint_apis_name_parameters_and_distinguish_host_functions() {
    let api = |host| String::from_utf8(run(&["api", host]).stdout).unwrap();
    let menu = api("menu");
    let paint = api("paint");
    assert!(menu.contains("await game::ui::next_tick()"));
    assert!(!paint.contains("game::ui::next_tick"));
    assert!(paint.contains("game::view::label(key: game::paint::Caption) -> std::text::Text"));
    for api in [menu, paint] {
        assert!(api.contains("std::format::decimal(value: i32) -> std::text::Text"));
        assert!(api.contains("game::paint::measure(label: std::text::Text, width: f32) -> f32"));
        assert!(api.contains(
            "game::equip::item(position: i32, slot: i32, by_parameter: bool, row: i32) -> game::equip::Candidate"
        ));
    }
}

#[test]
fn node_command_reads_the_edited_model_and_emits_a_compilable_reference() {
    let root = tempfile::tempdir().unwrap();
    let model = root.path().join("body.glb");
    let bytes = resonance_asset_writer::gltf::pack_glb(
        &serde_json::json!({
            "asset":{"version":"2.0"},
            "nodes":[
                {"name":"edited-head","extras":{"resonance_bone":0}},
                {"name":"hand","extras":{"resonance_bone":1}},
                {"name":"hand","extras":{"resonance_bone":2}}
            ]
        }),
        &[],
    )
    .unwrap();
    fs::write(&model, bytes).unwrap();
    let generated = run(&["nodes", model.to_str().unwrap()]);
    let text = String::from_utf8(generated.stdout).unwrap();
    assert!(text.contains("EditedHead: string = \"edited-head\""));
    assert!(text.contains("Hand0: string = \"hand#0\""));
    assert!(text.contains("Hand1: string = \"hand#1\""));
    fs::write(root.path().join("nodes.sym"), text).unwrap();
    run(&["check", root.path().to_str().unwrap(), "nodes"]);
}
