use super::*;
use crate::test_support::{
    await_preparation, encode_field_save, field_checkpoint, installed_assets,
};
use resonance_content::{
    diagnostics::Diagnostics,
    library::{Library, Mod},
};
use std::fs;

#[test]
#[ignore = "requires current named content at RESONANCE_TEST_ASSETS; no output devices"]
fn edited_save_amounts_survive_field_setup_and_progress_restoration() -> Result<()> {
    let root = installed_assets()?;
    let key = Library::open(&root, &[])?.native_key(332)?;
    let package = Arc::new(FieldPackage::prepare(
        &root,
        &key,
        &mut Cache::default(),
        || false,
    )?);
    let mut checkpoint = field_checkpoint(&package.files)?;
    let party = &mut checkpoint.progress.party;
    party.gald = u32::MAX;
    party.members[0].hp = u16::MAX;
    party.members[0].tp = u16::MAX;
    party.members[0].overlimit = u8::MAX;
    let session = super::super::Session::load_prepared(package, Some(checkpoint), None)?;
    let live = session.field().checkpoint()?;
    let party = &live.progress.party;
    assert_eq!(party.gald, 99_999_999);
    assert_eq!(
        [party.members[0].hp, party.members[0].tp],
        party.members[0].maximum_vitals()
    );
    assert_eq!(party.members[0].overlimit, 100);
    assert_eq!(
        serde_json::to_value(&party)?,
        serde_json::to_value(&session.restored_checkpoint.as_ref().unwrap().progress.party)?
    );
    Ok(())
}

#[test]
#[ignore = "requires current named content at RESONANCE_TEST_ASSETS; uses small mod overlays over the installed library"]
fn original_named_field_prepares_and_restores_without_inventory() -> Result<()> {
    let source = installed_assets()?;
    let work = tempfile::tempdir()?;
    let root = source.clone();
    let base = Library::open(&root, &[])?;
    let key = base.native_key(332)?;
    assert!(base.catalogue()?.resolve(&key).is_ok());

    let mut cache = Cache::default();
    let first = FieldPackage::capture(&base, &key, &mut cache, || false, Diagnostics::new(true))?;
    assert!(
        first
            .files
            .keys()
            .all(|path| !path.starts_with("assets/") && !path.ends_with(".preload.json"))
    );
    assert!(!root.join("shared.preload.json").exists());
    assert!(!root.join("game/skits.json").exists());
    let checkpoint = field_checkpoint(&first.files)?;
    let session = super::super::Session::load_prepared(
        Arc::new(first.clone()),
        Some(checkpoint.clone()),
        None,
    )?;
    assert_eq!(session.field_key(), Some(&key));
    let saved = encode_field_save("Named field", "Iselia", checkpoint.clone())?;
    let resident = crate::loading::Resident::default();
    *resident.files.write().unwrap() = Some(first.files.clone());
    let pending =
        crate::loading::Pending::start(root.clone(), Some(saved.clone()), None, &resident)?;
    let loaded = await_preparation(&pending)?;
    assert_eq!(loaded.field_key(), Some(&key));
    let (field, restored) =
        first.restore(&checkpoint, first.files.catalogue()?.select([key.clone()])?)?;
    assert!(field.player_has_control());
    assert_eq!(
        serde_json::to_value(restored.as_ref().context("missing restored checkpoint")?)?,
        serde_json::to_value(&field.checkpoint()?)?
    );
    let original_library = Library::open(&source, &[])?;
    let mut original_seed = original_library.snapshot();
    let baseline_skits = resonance_content::skit::document::capture(&mut original_seed, &|| false)?;
    let seed_script = &baseline_skits
        .definitions
        .iter()
        .next()
        .context("fixture has no skits")?
        .1
        .script;
    let mut prepared_seed = base.snapshot();
    for snapshot in [&mut prepared_seed, &mut original_seed] {
        resonance_content::scenario::capture_program(snapshot, seed_script, &|| false)?;
    }
    let prepared_seed = Files::from_snapshot(prepared_seed, || false, Diagnostics::new(true))?;
    let original_seed = Files::from_snapshot(original_seed, || false, Diagnostics::new(true))?;
    assert_eq!(first.skits.preview_order, baseline_skits.preview_order);
    assert_eq!(
        first.skits.definitions.len(),
        baseline_skits.definitions.len()
    );
    assert!(first.skits.voices.is_empty());
    let mut compared_voices = 0;
    for (key, original) in baseline_skits.definitions.iter() {
        let prepared = first.skits.definitions.get(key)?;
        assert_eq!(
            prepared.allow_skip, original.allow_skip,
            "skit {key} skip policy"
        );
        assert_eq!(prepared.title, original.title, "skit {key} title");
        assert_eq!(prepared.script, original.script, "skit {key} script");
        assert_eq!(
            prepared.messages, original.messages,
            "skit {key} dialogue presence"
        );
        // Exercise every selected boundary without making common preparation
        // retain all conversations, waveforms and images at once.
        let mut selected = base.snapshot_with(&prepared_seed)?;
        let mut source_files = original_library.snapshot_with(&original_seed)?;
        let program =
            resonance_content::scenario::capture_program(&mut selected, &prepared.script, &|| {
                false
            })?;
        let captured = resonance_content::skit::document::capture_selected(
            &mut selected,
            key,
            &program,
            &|| false,
        )?;
        let original_program = resonance_content::scenario::capture_program(
            &mut source_files,
            &original.script,
            &|| false,
        )?;
        let original = resonance_content::skit::document::capture_selected(
            &mut source_files,
            key,
            &original_program,
            &|| false,
        )?;
        let selected = resonance_content::prepared::Files::from_snapshot(
            selected,
            || false,
            Diagnostics::new(true),
        )?;
        for path in std::iter::once(&prepared.script).chain(&prepared.messages) {
            assert_eq!(
                selected.read(path)?,
                source_files.read(path, resonance_content::preparation::ASSET_LIMIT)?,
                "skit {key} {path}"
            );
        }
        compared_voices += captured.voices.len();
        assert_eq!(captured.voices.len(), original.voices.len(), "skit {key}");
        for (voice, original) in &original.voices {
            let prepared = &captured.voices[voice];
            assert_eq!(
                (prepared.frames, prepared.sample_rate),
                (original.frames, original.sample_rate),
                "skit {key} media {voice}"
            );
            assert_eq!(prepared.voice.is_some(), original.voice.is_some());
        }
    }
    assert!(
        compared_voices > 0,
        "skit fixture must exercise voice clocks"
    );

    // A one-file mod inherits the field, shared roots, scripts and artwork.
    let mod_root = work.path().join("dialogue");
    let messages_path = first
        .assets
        .messages
        .as_deref()
        .context("fixture has no dialogue")?;
    let mut messages: Vec<symphonia_script::message::Message> = first.messages.to_vec();
    let index = messages
        .iter()
        .position(|message| {
            message.tokens.iter().any(|token| {
                matches!(token,
                    symphonia_script::message::Token::Text { text } if text.contains(' ')
                )
            })
        })
        .context("field has no dialogue text")?;
    messages[index].tokens = vec![symphonia_script::message::Token::Text {
        text: "Edited village dialogue.".into(),
    }];
    // The mod owns this dialogue document and inherits the rest of the field.
    let owner = mod_root.join(messages_path);
    fs::create_dir_all(owner.parent().unwrap())?;
    fs::write(owner, serde_json::to_vec_pretty(&messages)?)?;
    let library = Library::open(
        &root,
        &[Mod {
            name: "dialogue".into(),
            root: mod_root,
        }],
    )?;
    let second =
        FieldPackage::capture(&library, &key, &mut cache, || false, Diagnostics::new(true))?;
    let (field, _) = second.restore(
        &checkpoint,
        second.files.catalogue()?.select([key.clone()])?,
    )?;
    assert_eq!(field.events.resources().messages[index], messages[index]);
    assert_ne!(first.messages, second.messages);
    assert_eq!(
        first.files.read(&first.assets.script)?,
        second.files.read(&second.assets.script)?
    );
    assert!(!second.files.overrides().is_empty());

    // An unrelated, missing field must not block loading this save. Only the
    // saved location's dependencies are prepared.
    let gameplay = work.path().join("gameplay");
    let unrelated = gameplay.join("fields/unrelated/field.jsonc");
    fs::create_dir_all(unrelated.parent().unwrap())?;
    let mut declaration = base
        .catalogue::<resonance_content::field::document::Definition>()?
        .get(&key)?
        .clone();
    declaration.script = "fields/unrelated/scenario.sym".into();
    fs::write(unrelated, serde_json::to_vec_pretty(&declaration)?)?;
    let edited = Library::open_paths(&root, &[gameplay.clone()])?;
    let reader = Files::from_snapshot(edited.snapshot(), || false, Diagnostics::new(true))?;
    *resident.files.write().unwrap() = Some(Arc::new(reader));
    let pending = crate::loading::Pending::start(root.clone(), Some(saved), None, &resident)?;
    assert_eq!(await_preparation(&pending)?.field_key(), Some(&key));

    // A previously compiled service must not hide an invalid current edit.
    let service = gameplay.join("scripts/field/memory.sym");
    fs::create_dir_all(service.parent().unwrap())?;
    fs::write(&service, "this is not a valid script")?;
    let restarted = Library::open_paths(&root, &[gameplay])?;
    let error = match FieldPackage::capture(
        &restarted,
        &key,
        &mut cache,
        || false,
        Diagnostics::new(true),
    ) {
        Ok(_) => anyhow::bail!("invalid edited service reused a previous compilation"),
        Err(error) => format!("{error:#}"),
    };
    assert!(
        error.contains("memory") || error.contains("script"),
        "{error}"
    );
    assert!(
        FieldPackage::capture(&library, &key, &mut cache, || true, Diagnostics::new(false))
            .is_err()
    );
    println!(
        "Named field 332 restored with {} captured files, {} skits and {} media clocks; a one-file dialogue mod and invalid service edit were observed",
        first.files.len(),
        first.skits.definitions.len(),
        compared_voices
    );
    Ok(())
}

#[test]
#[ignore = "requires complete RESONANCE_TEST_ASSETS; follows ordered mod layers through real field preparation and save admission"]
fn named_mod_layers_survive_worker_preparation_and_restore() -> Result<()> {
    let root = installed_assets()?;
    let base = Library::open(&root, &[])?;
    let key = base.native_key(332)?;
    let mut snapshot = base.snapshot();
    let definition = resonance_content::field::document::Definition::read(&mut snapshot, &key)?;
    let original: Vec<symphonia_script::message::Message> = snapshot.json(
        definition
            .messages
            .as_deref()
            .context("fixture has no dialogue")?,
        16 * 1024 * 1024,
    )?;
    let work = tempfile::tempdir()?;
    let mods = [work.path().join("first"), work.path().join("second")];
    let write_message = |root: &Path, text: &str| -> Result<_> {
        let mut messages = original.clone();
        messages[0].tokens = vec![symphonia_script::message::Token::Text { text: text.into() }];
        let path = root.join(definition.messages.as_deref().unwrap());
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, serde_json::to_vec(&messages)?)?;
        Ok(messages)
    };
    write_message(&mods[0], "First translation")?;
    let selected = write_message(&mods[1], "Selected translation")?;
    let library = Library::open_paths(&root, &mods)?;
    let first = FieldPackage::capture(
        &library,
        &key,
        &mut Default::default(),
        || false,
        Diagnostics::new(true),
    )?;
    assert_eq!(first.messages.to_vec(), selected);
    let saved = encode_field_save("Mod fixture", "Iselia", field_checkpoint(&first.files)?)?;
    let resident = crate::loading::Resident::default();
    *resident.files.write().unwrap() = Some(first.files.clone());
    // Documents are assembled when the library opens: an edit made while the
    // application runs is not seen by a later preparation.
    let current = write_message(&mods[1], "Newly edited translation")?;
    let task = crate::loading::FieldPending::field(root.clone(), key.clone(), &resident)?;
    assert_eq!(await_preparation(&task)?.messages.to_vec(), selected);

    // Restart is the supported reload boundary. A new reader keeps the same
    // ordered mod layers but starts a fresh gameplay view and runtime caches.
    let restarted = Library::open_paths(&root, &mods)?;
    let reader = Files::from_snapshot(restarted.snapshot(), || false, Diagnostics::new(true))?;
    let resident = crate::loading::Resident::default();
    *resident.files.write().unwrap() = Some(Arc::new(reader));
    let task = crate::loading::FieldPending::field(root.clone(), key.clone(), &resident)?;
    let fresh = await_preparation(&task)?;
    *resident.files.write().unwrap() = Some(fresh.files.clone());
    assert_eq!(fresh.messages.to_vec(), current);
    assert_eq!(first.messages.to_vec(), selected);
    // No departed field is retained: a revisit or save restore prepares a new
    // package. It reuses bytes captured by the field it leaves, so edits are
    // only guaranteed to be picked up after restarting, as above.
    write_message(&mods[1], "Edit for the next application restart")?;
    let task = crate::loading::FieldPending::field(root.clone(), key.clone(), &resident)?;
    let revisited = await_preparation(&task)?;
    assert!(!Arc::ptr_eq(&fresh, &revisited));
    assert_eq!(revisited.messages.to_vec(), current);
    let task = crate::loading::Pending::start(root, Some(saved), None, &resident)?;
    let restored = await_preparation(&task)?;
    assert_eq!(restored.field().events.resources().messages[0], current[0]);
    Ok(())
}

#[test]
#[ignore = "requires a complete RESONANCE_TEST_ASSETS fixture; validates field-local entry tasks through field preparation and real save admission"]
fn named_field_save_loads_after_authored_gameplay_edits() -> Result<()> {
    let root = installed_assets()?;
    let base = Library::open(&root, &[])?;
    let key = base.native_key(332)?;
    let work = tempfile::tempdir()?;
    let layer = work.path().join("entry");
    let path = layer.join(key.entry_path());
    fs::create_dir_all(path.parent().unwrap())?;
    let mut declaration = base
        .catalogue::<resonance_content::field::document::Definition>()?
        .get(&key)?
        .clone();
    declaration.entry = Some(resonance_content::field::document::EntryTask {
        module: "entry".into(),
        task: "run".into(),
        arguments: Vec::new(),
        on: resonance_content::field::document::EntryWhen::Entry,
    });
    fs::write(&path, serde_json::to_vec(&declaration)?)?;
    let script = layer.join("scripts/entry.sym");
    fs::create_dir_all(script.parent().unwrap())?;
    let source = "script field; use game::story; pub task run() { story::set_flag(41, true); }";
    fs::write(&script, source)?;
    let open = |layer: &Path| Library::open_paths(&root, &[layer.to_owned()]);
    let library = open(&layer)?;
    let mut cache = Cache::default();
    let package =
        FieldPackage::capture(&library, &key, &mut cache, || false, Diagnostics::new(true))?;
    let saved = encode_field_save(
        "Field entry fixture",
        "Iselia",
        field_checkpoint(&package.files)?,
    )?;
    let load = |library: &Library| -> Result<super::super::Session> {
        let resident = crate::loading::Resident::default();
        *resident.files.write().unwrap() = Some(Arc::new(Files::from_snapshot(
            library.snapshot(),
            || false,
            Diagnostics::new(true),
        )?));
        let task =
            crate::loading::Pending::start(root.clone(), Some(saved.clone()), None, &resident)?;
        await_preparation(&task)
    };
    let mut initial = load(&library)?;
    assert_eq!(initial.field_key(), Some(&key));
    for _ in 0..8 {
        initial.field_mut().step(Default::default())?;
    }
    assert!(initial.field().events.world.event_flags.contains(&41));
    assert!(!initial.field().events.world.event_flags.contains(&42));
    fs::write(&script, source.replace("41", "42"))?;
    let restarted = open(&layer)?;
    let mut changed = load(&restarted)?;
    for _ in 0..8 {
        changed.field_mut().step(Default::default())?;
    }
    assert!(changed.field().events.world.event_flags.contains(&42));
    assert!(!changed.field().events.world.event_flags.contains(&41));
    assert_eq!(load(&base)?.field_key(), Some(&key));
    // The same save runs the newly captured task while old preparations retain theirs.
    let checkpoint = field_checkpoint(&package.files)?;
    let (mut retained, _) = package.restore(&checkpoint, package.files.catalogue()?.clone())?;
    for _ in 0..8 {
        retained.step(Default::default())?;
    }
    assert!(retained.events.world.event_flags.contains(&41));
    assert!(!retained.events.world.event_flags.contains(&42));
    let edited = FieldPackage::capture(
        &restarted,
        &key,
        &mut cache,
        || false,
        Diagnostics::new(true),
    )?;
    let checkpoint = field_checkpoint(&edited.files)?;
    let (mut field, _) = edited.restore(&checkpoint, edited.files.catalogue()?.clone())?;
    for _ in 0..8 {
        field.step(Default::default())?;
    }
    assert!(field.events.world.event_flags.contains(&42));
    assert!(!field.events.world.event_flags.contains(&41));
    fs::write(&script, format!("// Modder's notes\n{source}"))?;
    let relocated = work.path().join("relocated");
    fs::rename(&layer, &relocated)?;
    assert_eq!(load(&open(&relocated)?)?.field_key(), Some(&key));
    Ok(())
}
