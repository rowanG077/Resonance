use crate::support;
use std::{fs, path::Path};

const SCRIPTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts");

fn run(arguments: &[&str]) -> String {
    support::run(arguments).unwrap()
}

#[test]
fn checker_uses_generated_standard_definitions_and_cooked_overrides() {
    run(&["check", "--host", "world", SCRIPTS, "world::rules"]);
    run(&[
        "check",
        SCRIPTS,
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
    let check = [
        "check",
        "--assets",
        assets.to_str().unwrap(),
        project.to_str().unwrap(),
        "custom",
    ];
    run(&check);
    fs::remove_file(assets.join("scripts/std/items.sym")).unwrap();
    fs::write(project.join("custom.sym"), "script library; use std::items::ItemId; pub fn id() -> i32 { return i32(ItemId::MemoryGem); }").unwrap();
    assert!(
        support::run(check).is_err(),
        "missing cooked std must not use embedded defaults"
    );

    // Validate exports of the world root even when the slot counts still match.
    fs::create_dir(project.join("world")).unwrap();
    let hooks = "script field; use game::world; use std::world::MountId;
        pub fn refresh() {}
        pub fn on_enter(world: i32) {}
        pub fn terrain_variants(world: i32) {}
        pub fn records_visit(location: world::Location) -> bool { return true; }
        pub fn music(mount: i32, bank: i32) -> i32 { return 2; }";
    let rules = project.join("world/rules.sym");
    let project = project.to_str().unwrap();
    fs::write(&rules, hooks).unwrap();
    run(&["check", project, "world::rules"]);
    for (old, new, hook) in [
        ("pub fn refresh", "fn refresh", "refresh"),
        ("on_enter", "other", "on_enter"),
        ("world::Location", "i32", "records_visit"),
        ("bank: i32", "bank: MountId", "music"),
        ("-> i32 { return 2;", "-> bool { return true;", "music"),
    ] {
        fs::write(&rules, hooks.replace(old, new)).unwrap();
        let error = support::run(["check", "--host", "world", project, "world::rules"])
            .unwrap_err()
            .to_string();
        assert!(error.contains(&format!("world::rules::{hook}")), "{error}");
    }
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

    let painter = "menu::paint::main";
    run(&["check", SCRIPTS, "menu::main", painter]);
    run(&["check", "--host", "paint", SCRIPTS, painter, "menu::skin"]);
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
        ("menu", SCRIPTS, painter, "import 'game::"),
        ("paint", SCRIPTS, "menu::main", "import 'game::"),
    ] {
        let error = support::run(["check", "--host", host, path, module])
            .unwrap_err()
            .to_string();
        assert!(error.contains(reason), "{host}: {error}");
    }
}

#[test]
fn menu_and_paint_apis_name_parameters_and_distinguish_host_functions() {
    let api = |host| run(&["api", host]);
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
    let bytes = resonance_formats::gltf::pack_glb(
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
    let text = run(&["nodes", model.to_str().unwrap()]);
    assert!(text.contains("EditedHead: string = \"edited-head\""));
    assert!(text.contains("Hand0: string = \"hand#0\""));
    assert!(text.contains("Hand1: string = \"hand#1\""));
    fs::write(root.path().join("nodes.sym"), text).unwrap();
    run(&["check", root.path().to_str().unwrap(), "nodes"]);
}
