use super::common;
use anyhow::{Context, Result};
use resonance_content::Required;
use resonance_content::field::document::EntryTask;
use resonance_content::library::Library;
use resonance_events::authored::PreparedEvent;
use resonance_events::{EventRuntime, GameWorld};
use resonance_game::authored::{Resources, prepare_program};
use std::collections::BTreeMap;
use std::sync::Arc;
use symphonia_script::authored::{AssetReference, Type};
use symphonia_script::vm::NativeValue;

use common::field_menu as label_source;

#[derive(Default)]
struct Available(Option<Library>);
impl Resources for Available {
    fn asset(&mut self, kind: &str, path: &str) -> Result<AssetReference> {
        match &self.0 {
            Some(library) => library.asset_reference(kind, path),
            None => anyhow::bail!("unprepared asset {path}"),
        }
    }
    fn message(&mut self, text: &str) -> Result<()> {
        text.is_ascii()
            .require("font does not contain required glyphs")
    }
    fn substitution(&mut self, ty: Type) -> Result<()> {
        (ty == Type::I32).require("label glyphs are unavailable")?;
        self.message("0123456789-")
    }
}

fn event(
    binding: &EntryTask,
    sources: &impl symphonia_script::compiler::SourceResolver,
    resources: &mut Available,
) -> Result<Arc<PreparedEvent>> {
    let program = prepare_program(
        resonance_content::script_module(&binding.task)?,
        sources,
        resources,
    )?;
    PreparedEvent::bind(binding, &program, |kind, path| resources.asset(kind, path))
}

fn prepare(
    module: &str,
    source: &str,
    task: &str,
    arguments: &[NativeValue],
    bank: Option<Library>,
) -> Result<Arc<PreparedEvent>> {
    let sources = BTreeMap::<String, String>::from([(module.into(), source.into())]);
    let entry = EntryTask {
        task: format!("{module}::{task}"),
        arguments: arguments.into(),
        on: Default::default(),
    };
    event(&entry, &sources, &mut Available(bank))
}

fn runtime() -> EventRuntime {
    let mut world = GameWorld::default();
    world.input_enabled = true;
    EventRuntime::with_state(
        common::empty_program(),
        Default::default(),
        world,
        Default::default(),
    )
    .unwrap()
}

fn step_original(events: &mut EventRuntime) -> Result<()> {
    events.step()?;
    assert!(events.world.event_flags.contains(&41));
    assert!(!events.world.event_flags.contains(&42));
    Ok(())
}

#[test]
fn prepare_edit_and_activate_use_immutable_programs_without_recooking() -> Result<()> {
    let original = "script field; use game::story; use game::field; pub task run() { await field::wait_ticks(ticks(2)); story::set_flag(41, true); }";
    let mut sources = BTreeMap::from([("field::example".into(), original.into())]);
    let compile = |sources: &BTreeMap<String, String>| {
        let entry = EntryTask {
            task: "field::example::run".into(),
            arguments: vec![],
            on: Default::default(),
        };
        event(&entry, sources, &mut Available::default())
    };
    let prepared = compile(&sources)?;
    let mut events = runtime();
    prepared.start(&mut events)?;
    events.step()?;
    sources.insert("field::example".into(), original.replace("41", "42"));
    let replacement = compile(&sources)?;
    events.step()?;
    step_original(&mut events)?;
    replacement.start(&mut events)?;
    for _ in 0..3 {
        events.step()?;
    }
    assert!(events.world.event_flags.contains(&42));
    assert!(events.player_has_control());
    sources.insert("field::example".into(), "broken edit".into());
    assert!(compile(&sources).is_err());
    assert!(events.player_has_control());
    Ok(())
}

#[test]
fn field_entries_require_a_public_task_in_a_field_module() {
    let check = |source: &str, task| prepare("notice", source, task, &[], None);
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
        let check = |value| prepare("entry", &source, "run", &[NativeValue::Scalar(value)], None);
        check(valid).unwrap();
        let error = check(invalid).err().unwrap().to_string();
        let reason = "invalid arguments for event entry";
        assert!(error.contains(reason), "{ty}: {error}");
    }
}

#[test]
fn message_preparation_checks_literals_and_typed_label_banks() {
    let check = |source: &str, bank| prepare("message", source, "run", &[], bank);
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
fn field_bindings_reload_edits_and_define_restore_timing() -> Result<()> {
    use resonance_content::{field::document, library::Snapshot, preparation};
    use resonance_game::field::EntryKind;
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
        definition["entry"] = json!({"task":"entry::run", "arguments":[0]});
        label_source::write(root, &field.entry_path(), &definition)?;
        fs::create_dir_all(root.join("scripts/std"))?;
        fs::write(root.join("scripts/entry.sym"), source)?;
        fs::write(root.join("scripts/std/flags.sym"), standard)?;
        Ok(())
    })?;
    let prepare =
        |snapshot: &mut Snapshot, key: &document::Key| -> Result<Option<Arc<PreparedEvent>>> {
            let definition = document::Definition::read(snapshot, key)?;
            let Some(binding) = definition.entry else {
                return Ok(None);
            };
            let sources = preparation::scripts(snapshot)?;
            event(&binding, &sources, &mut Available::default()).map(Some)
        };
    assert!(prepare(&mut library.snapshot(), &other_field)?.is_none());
    let mut captured = library.snapshot();
    let mut arrival = || -> Result<EventRuntime> {
        let binding = prepare(&mut captured, &field)?.context("missing captured entry")?;
        assert!(binding.for_entry(EntryKind::Restore).is_none());
        let mut events = runtime();
        let task = binding
            .for_entry(EntryKind::Arrival)
            .context("missing arrival")?;
        task.start(&mut events)?;
        Ok(events)
    };
    let mut events = arrival()?;
    let root = root.path();
    let entry = root.join("scripts/entry.sym");
    let flags = root.join("scripts/std/flags.sym");
    let write =
        |definition: &serde_json::Value| label_source::write(root, &field.entry_path(), definition);
    fs::write(&entry, source.replace("First", "Second"))?;
    let mut definition: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join(field.entry_path()))?)?;
    definition["entry"]["on"] = json!("entry");
    write(&definition)?;
    step_original(&mut arrival()?)?;

    let reopen = || prepare(&mut Library::open(root, &[])?.snapshot(), &field);
    let restored = || {
        reopen()?
            .context("missing reopened entry")?
            .for_entry(EntryKind::Restore)
            .context("missing restore")
    };
    let updated = restored()?;
    step_original(&mut events)?;
    updated.start(&mut events)?;
    events.step()?;
    assert!(events.world.event_flags.contains(&42));

    // Unselected files cannot shadow the canonical scripts/std namespace.
    fs::create_dir(root.join("std"))?;
    fs::write(root.join("std/flags.sym"), [0xff, 0xfe])?;
    let current = restored()?;
    let mut fresh = runtime();
    current.start(&mut fresh)?;
    fresh.step()?;
    assert!(fresh.world.event_flags.contains(&42));
    fs::remove_file(&flags)?;
    let error = reopen().err().unwrap();
    assert!(format!("{error:#}").contains("std::flags"));
    fs::write(&flags, standard)?;
    fs::write(&entry, "invalid source")?;
    assert!(reopen().is_err());
    fs::write(&entry, source)?;
    for (property, value) in [
        ("on", json!("silently_ignore_errors")),
        ("module", json!("entry")),
        ("task", json!("::entry::run")),
        ("task", json!("run")),
        ("task", json!("entry::")),
    ] {
        let mut invalid = definition.clone();
        invalid["entry"][property] = value;
        write(&invalid)?;
        assert!(Library::open(root, &[]).is_err());
    }
    definition["entry"]["arguments"] =
        json!([{"family":"item", "key":"items/missing-entry-argument"}]);
    write(&definition)?;
    let error = Library::open(root, &[]).err().unwrap();
    assert!(format!("{error:#}").contains("missing-entry-argument"));
    definition["entry"]["arguments"] = json!([{"family":"item", "key":label_source::item(1)}]);
    write(&definition)?;
    // A present asset is still the wrong parameter type for run(value:i32).
    assert!(reopen().is_err());
    Ok(())
}
