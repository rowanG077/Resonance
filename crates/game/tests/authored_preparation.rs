use anyhow::{Result, ensure};
use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
use resonance_game::authored::{Entry, PreparedEvent, Resources};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::Program;
use symphonia_script_compiler::AssetReference;
use symphonia_script_vm::NativeValue;

#[path = "common/menu_fixture.rs"]
pub mod label_source;

struct Available;
impl Resources for Available {
    fn asset(&mut self, reference: &AssetReference) -> Result<()> {
        anyhow::bail!("unprepared asset {}", reference.path)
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
    let entry = || Entry {
        module: "field::example",
        task: "run",
        arguments: &[],
    };
    let prepared = PreparedEvent::prepare(&sources, entry(), &mut Available).unwrap();
    let mut events = runtime();
    prepared.start(&mut events).unwrap();
    events.step().unwrap();
    sources.insert("field::example".into(), original.replace("41", "42"));
    let replacement = PreparedEvent::prepare(&sources, entry(), &mut Available).unwrap();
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
    assert!(PreparedEvent::prepare(&sources, entry(), &mut Available).is_err());
    assert!(events.player_has_control());
}

#[test]
fn invalid_entry_or_missing_message_glyph_blocks_preparation() {
    let sources = BTreeMap::from([(
        "notice".into(),
        "script field; use game::field; pub task run() { await field::notice(\"Café\"); }".into(),
    )]);
    let entry = |task, arguments| Entry {
        module: "notice",
        task,
        arguments,
    };
    for bad in [
        entry("missing", &[]),
        entry("run", &[NativeValue::Scalar(1)]),
        entry("run", &[]),
    ] {
        assert!(PreparedEvent::prepare(&sources, bad, &mut Available).is_err());
    }
    for kind in ["model", "library"] {
        let sources = BTreeMap::from([(
            "notice".into(),
            format!("script {kind}; pub task run() {{}}"),
        )]);
        let error = PreparedEvent::prepare(&sources, entry("run", &[]), &mut Available)
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "event entry must declare script field");
    }
}

#[test]
fn external_entry_arguments_are_validated_before_activation() {
    for (ty, valid, invalid) in [
        ("bool", 1, 2),
        ("ticks", 0, -1),
        ("f32", 1.0f32.to_bits() as i32, f32::NAN.to_bits() as i32),
    ] {
        let sources = BTreeMap::from([(
            "entry".into(),
            format!("script field; pub task run(value: {ty}) {{}}"),
        )]);
        let entry = |arguments| Entry {
            module: "entry",
            task: "run",
            arguments,
        };
        let valid = [NativeValue::Scalar(valid)];
        let invalid = [NativeValue::Scalar(invalid)];
        PreparedEvent::prepare(&sources, entry(&valid), &mut Available).unwrap();
        let error = PreparedEvent::prepare(&sources, entry(&invalid), &mut Available)
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .contains("invalid arguments for event entry")
        );
    }
}

#[test]
fn message_preparation_checks_literals_and_typed_label_banks() {
    struct Labels(resonance_content::library::Library);
    impl Resources for Labels {
        fn asset(&mut self, reference: &AssetReference) -> Result<()> {
            self.0.asset_reference(&reference.kind, &reference.path)?;
            Ok(())
        }
        fn message(&mut self, text: &str) -> Result<()> {
            Available.message(text)
        }
        fn substitution(&mut self, ty: symphonia_script::authored::Type) -> Result<()> {
            Available.substitution(ty)
        }
    }
    let mut sources = BTreeMap::from([("message".into(), "script field; use game::field; message count(value:i32) = \"Count: {value}\"; pub task run() { await field::notice(count(-2)); }".into())]);
    let entry = || Entry {
        module: "message",
        task: "run",
        arguments: &[],
    };
    PreparedEvent::prepare(&sources, entry(), &mut Available).unwrap();
    sources.insert("message".into(), "script field; use game::field; use game::text; use game::items; asset Item: items::Item = \"items/test-001\"; message found(value:text::Item) = \"Found: {value}\"; pub task run() { await field::notice(found(text::item(Item))); }".into());
    let (_root, library) = label_source::library_with(|_| Ok(())).unwrap();
    let error = PreparedEvent::prepare(&sources, entry(), &mut Labels(library))
        .err()
        .unwrap();
    assert_eq!(error.to_string(), "label glyphs are unavailable");
    sources.insert("message".into(), "script field; use game::field; message count(value:i32) = \"Café {value}\"; pub task run() { await field::notice(count(2)); }".into());
    assert!(PreparedEvent::prepare(&sources, entry(), &mut Available).is_err());
}

#[test]
fn field_interactions_require_an_actor_handle_and_scenario_callback() -> Result<()> {
    use resonance_content::field::document::Definition;
    use resonance_game::{authored::FieldServices, field::PreparedProgram};
    let mut field: Definition = serde_json::from_value(serde_json::json!({
        "script": "scenario.sym", "scene": "scene.jsonc", "actors": "actors.jsonc",
        "interactions": [{"actors": [42], "task": "service::interact"}]
    }))?;
    field.validate()?;
    let sources = BTreeMap::from([
        ("field::treasure".into(), "script field; pub task open(x: i32) {}".into()),
        ("field::memory".into(), "script field; pub task tutorial() {} pub task unlock(x: i32) {}".into()),
        ("field::station".into(), "script field; use game::actors; pub task interact(x: actors::Actor) {}".into()),
        ("service".into(), "script field; use game::actors; pub task interact(x: actors::Actor) { await actors::interact(x); } pub task wrong(x: i32) {}".into()),
    ]);
    FieldServices::prepare(&sources, &mut Available, &field.interactions)?;
    let scenario = Program::decode(&[0, 4, 0, 0, 0, 0, 0, 0, 0x20, 0xff])?;
    assert!(PreparedProgram::for_field(scenario, &field).is_err());
    field.interactions[0].task = "service::wrong".into();
    assert!(FieldServices::prepare(&sources, &mut Available, &field.interactions).is_err());
    field.interactions[0].actors.push(42);
    assert!(field.validate().is_err());
    Ok(())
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
        FieldEvent::prepare(&binding, &sources, &mut Available).map(Some)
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
    let updated = prepare(
        &mut Library::open(root.path(), &[]).unwrap().snapshot(),
        &field,
    )
    .unwrap()
    .unwrap()
    .for_entry(EntryKind::Restore)
    .unwrap();
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&41));
    assert!(!events.world.event_flags.contains(&42));
    updated.start(&mut events).unwrap();
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&42));

    // Unselected files cannot shadow the canonical scripts/std namespace.
    fs::create_dir(root.path().join("std")).unwrap();
    fs::write(root.path().join("std/flags.sym"), [0xff, 0xfe]).unwrap();
    let current = prepare(
        &mut Library::open(root.path(), &[]).unwrap().snapshot(),
        &field,
    )
    .unwrap()
    .unwrap()
    .for_entry(EntryKind::Restore)
    .unwrap();
    let mut fresh = runtime();
    current.start(&mut fresh).unwrap();
    fresh.step().unwrap();
    assert!(fresh.world.event_flags.contains(&42));
    fs::remove_file(root.path().join("scripts/std/flags.sym")).unwrap();
    let error = prepare(
        &mut Library::open(root.path(), &[]).unwrap().snapshot(),
        &field,
    )
    .err()
    .unwrap();
    assert!(format!("{error:#}").contains("std::flags"));
    fs::write(root.path().join("scripts/std/flags.sym"), standard).unwrap();
    fs::write(root.path().join("scripts/entry.sym"), "invalid source").unwrap();
    assert!(
        prepare(
            &mut Library::open(root.path(), &[]).unwrap().snapshot(),
            &field
        )
        .is_err()
    );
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
    assert!(
        prepare(
            &mut Library::open(root.path(), &[]).unwrap().snapshot(),
            &field
        )
        .is_err()
    );
}
