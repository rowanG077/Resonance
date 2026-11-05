use anyhow::{Result, ensure};
use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
use resonance_game::authored::{Entry, PreparedEvent, Resources};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::Program;
use symphonia_script::authored::AssetReference;
use symphonia_script::vm::NativeValue;

#[path = "common/menu_fixture.rs"]
pub mod label_source;

#[derive(Default)]
struct Available(Option<resonance_content::library::Library>);
impl Resources for Available {
    fn asset(&mut self, kind: &str, path: &str) -> Result<AssetReference> {
        match &self.0 {
            Some(library) => library.asset_reference(kind, path),
            None => anyhow::bail!("unprepared asset {path}"),
        }
    }
    fn message(&mut self, text: &str) -> Result<()> {
        ensure!(text.is_ascii(), "font does not contain required glyphs");
        Ok(())
    }
    fn substitution(&mut self, ty: symphonia_script::authored::Type) -> Result<()> {
        ensure!(
            ty == symphonia_script::authored::Type::I32,
            "label glyphs are unavailable"
        );
        self.message("0123456789-")
    }
}

fn prepare(
    module: &str,
    source: &str,
    task: &str,
    arguments: &[NativeValue],
    available: &mut Available,
) -> Result<PreparedEvent> {
    let sources = BTreeMap::<String, String>::from([(module.into(), source.into())]);
    PreparedEvent::prepare(
        &sources,
        Entry {
            module,
            task,
            arguments,
        },
        available,
    )
}

fn runtime() -> EventRuntime {
    let words = [4u16, 0, 0, 0, 0x20ff];
    let program = Program::decode(
        &words
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let mut world = GameWorld::default();
    world.input_enabled = true;
    EventRuntime::with_state(
        Arc::new(program),
        Arc::new(ResourceLibrary::default()),
        world,
        Default::default(),
    )
    .unwrap()
}

#[test]
fn prepare_edit_and_activate_use_immutable_programs_without_recooking() {
    let original = "script field; use game::story; use game::field; pub task run() { await field::wait_ticks(ticks(2)); story::set_flag(41, true); }";
    let mut sources = BTreeMap::from([("field::example".into(), original.into())]);
    let compile = |sources: &BTreeMap<String, String>| {
        let entry = Entry {
            module: "field::example",
            task: "run",
            arguments: &[],
        };
        PreparedEvent::prepare(sources, entry, &mut Available::default())
    };
    let prepared = compile(&sources).unwrap();
    let mut events = runtime();
    prepared.start(&mut events).unwrap();
    events.step().unwrap();
    sources.insert("field::example".into(), original.replace("41", "42"));
    let replacement = compile(&sources).unwrap();
    events.step().unwrap();
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&41));
    assert!(!events.world.event_flags.contains(&42));
    replacement.start(&mut events).unwrap();
    for _ in 0..3 {
        events.step().unwrap();
    }
    assert!(events.world.event_flags.contains(&42));
    assert!(events.player_has_control());
    sources.insert("field::example".into(), "broken edit".into());
    assert!(compile(&sources).is_err());
    assert!(events.player_has_control());
}

#[test]
fn field_entries_require_a_public_task_in_a_field_module() {
    let check =
        |source: &str, task| prepare("notice", source, task, &[], &mut Available::default());
    let field = "script field; pub task run() { await helper(); } task helper() {}";
    check(field, "run").unwrap();
    for (task, reason) in [("missing", "was not found"), ("helper", "public task")] {
        let error = check(field, task).err().unwrap();
        assert!(error.to_string().contains(reason), "{task}: {error}");
    }
    for kind in ["model", "library"] {
        let source = format!("script {kind}; pub task run() {{}}");
        let error = check(&source, "run").err().unwrap();
        assert_eq!(
            error.to_string(),
            "event entry must declare script field",
            "{kind}"
        );
    }
}

#[test]
fn external_entry_arguments_are_validated_before_activation() {
    for (ty, valid, invalid) in [
        ("bool", 1, 2),
        ("ticks", 0, -1),
        ("f32", 1.0f32.to_bits() as i32, f32::NAN.to_bits() as i32),
    ] {
        let source = format!("script field; pub task run(value: {ty}) {{}}");
        let check = |value| {
            let argument = NativeValue::Scalar(value);
            prepare(
                "entry",
                &source,
                "run",
                &[argument],
                &mut Available::default(),
            )
        };
        check(valid).unwrap();
        let error = check(invalid).err().unwrap();
        assert!(
            error
                .to_string()
                .contains("invalid arguments for event entry"),
            "{ty}: {error}"
        );
    }
}

#[test]
fn message_preparation_checks_literals_and_typed_label_banks() {
    let check = |source: &str, bank| prepare("message", source, "run", &[], &mut Available(bank));
    let count = "script field; use game::field; message count(value:i32) = \"Count: {value}\"; pub task run() { await field::notice(count(-2)); }";
    let found = "script field; use game::field; use game::text; use game::items; asset Item: items::Item = \"items/test-001\"; message found(value:text::Item) = \"Found: {value}\"; pub task run() { await field::notice(found(text::item(Item))); }";
    let cafe = "script field; use game::field; message count(value:i32) = \"Café {value}\"; pub task run() { await field::notice(count(2)); }";
    check(count, None).unwrap();
    let (_root, library) = label_source::library_with(|_| Ok(())).unwrap();
    let error = check(found, Some(library)).err().unwrap();
    assert_eq!(error.to_string(), "label glyphs are unavailable");
    assert!(check(cafe, None).is_err());
}

#[test]
fn field_bindings_reload_edits_and_define_restore_timing() {
    use resonance_content::{
        field::document,
        library::{Library, Snapshot},
        preparation,
    };
    use resonance_game::{authored::FieldEvent, field::EntryKind};
    use serde_json::json;
    use std::fs;
    let field = document::Key::new("fields/test").unwrap();
    let other_field = document::Key::new("fields/other").unwrap();
    let source = "script field; use game::story; use std::flags; pub task run(value:i32) { story::set_flag(flags::First + value, true); }";
    let standard = "script library; pub const First: i32 = 41; pub const Second: i32 = 42;";
    let (root, library) = label_source::library_with(|root| {
        let mut definition: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join(field.entry_path()))?)?;
        label_source::write(root, &other_field.entry_path(), &definition)?;
        definition["entry"] = json!({"module":"entry", "task":"run", "arguments":[0]});
        label_source::write(root, &field.entry_path(), &definition)?;
        fs::create_dir_all(root.join("scripts/std"))?;
        fs::write(root.join("scripts/entry.sym"), source)?;
        fs::write(root.join("scripts/std/flags.sym"), standard)?;
        Ok(())
    })
    .unwrap();
    let prepare = |snapshot: &mut Snapshot, key: &document::Key| -> Result<Option<FieldEvent>> {
        let definition = document::Definition::read(snapshot, key)?;
        let Some(binding) = definition.entry else {
            return Ok(None);
        };
        let sources = preparation::scripts(snapshot, &|| false)?;
        FieldEvent::prepare(&binding, &sources, &mut Available::default()).map(Some)
    };
    assert!(
        prepare(&mut library.snapshot(), &other_field)
            .unwrap()
            .is_none()
    );
    let mut captured = library.snapshot();
    let original = prepare(&mut captured, &field).unwrap().unwrap();
    assert!(original.for_entry(EntryKind::Restore).is_none());
    let original = original.for_entry(EntryKind::Arrival).unwrap();
    let mut events = runtime();
    original.start(&mut events).unwrap();
    fs::write(
        root.path().join("scripts/entry.sym"),
        source.replace("First", "Second"),
    )
    .unwrap();
    let mut definition: serde_json::Value =
        serde_json::from_slice(&fs::read(root.path().join(field.entry_path())).unwrap()).unwrap();
    definition["entry"]["on"] = json!("entry");
    label_source::write(root.path(), &field.entry_path(), &definition).unwrap();
    let frozen = prepare(&mut captured, &field).unwrap().unwrap();
    assert!(frozen.for_entry(EntryKind::Restore).is_none());
    let mut frozen_events = runtime();
    frozen
        .for_entry(EntryKind::Arrival)
        .unwrap()
        .start(&mut frozen_events)
        .unwrap();
    frozen_events.step().unwrap();
    assert!(frozen_events.world.event_flags.contains(&41));
    assert!(!frozen_events.world.event_flags.contains(&42));
    let reopen = || {
        prepare(
            &mut Library::open(root.path(), &[]).unwrap().snapshot(),
            &field,
        )
    };
    let restored = || {
        reopen()
            .unwrap()
            .unwrap()
            .for_entry(EntryKind::Restore)
            .unwrap()
    };
    let updated = restored();
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&41));
    assert!(!events.world.event_flags.contains(&42));
    updated.start(&mut events).unwrap();
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&42));

    // Unselected files cannot shadow the canonical scripts/std namespace.
    fs::create_dir(root.path().join("std")).unwrap();
    fs::write(root.path().join("std/flags.sym"), [0xff, 0xfe]).unwrap();
    let current = restored();
    let mut fresh = runtime();
    current.start(&mut fresh).unwrap();
    fresh.step().unwrap();
    assert!(fresh.world.event_flags.contains(&42));
    fs::remove_file(root.path().join("scripts/std/flags.sym")).unwrap();
    let error = reopen().err().unwrap();
    assert!(format!("{error:#}").contains("std::flags"));
    fs::write(root.path().join("scripts/std/flags.sym"), standard).unwrap();
    fs::write(root.path().join("scripts/entry.sym"), "invalid source").unwrap();
    assert!(reopen().is_err());
    fs::write(root.path().join("scripts/entry.sym"), source).unwrap();
    for (property, value) in [
        ("on", json!("silently_ignore_errors")),
        ("module", json!("::entry")),
        ("task", json!("run::other")),
    ] {
        let mut invalid = definition.clone();
        invalid["entry"][property] = value;
        label_source::write(root.path(), &field.entry_path(), &invalid).unwrap();
        assert!(Library::open(root.path(), &[]).is_err());
    }
    definition["entry"]["arguments"] =
        json!([{"family":"item", "key":"items/missing-entry-argument"}]);
    label_source::write(root.path(), &field.entry_path(), &definition).unwrap();
    let error = Library::open(root.path(), &[]).err().unwrap();
    assert!(format!("{error:#}").contains("missing-entry-argument"));
    definition["entry"]["arguments"] = json!([{"family":"item", "key":label_source::item(1)}]);
    label_source::write(root.path(), &field.entry_path(), &definition).unwrap();
    // A present asset is still the wrong parameter type for run(value:i32).
    assert!(reopen().is_err());
}
