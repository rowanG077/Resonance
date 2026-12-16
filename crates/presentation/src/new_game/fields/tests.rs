use super::*;
use crate::test_support::{
    await_preparation, encode_field_save, field_checkpoint, installed_assets,
};
use resonance_content::{
    diagnostics::Diagnostics,
    library::{Library, Mod},
};
use std::fs;

// The Iselia fixture has a plain, unvoiced line at slot 16.
fn patch_iselia_line(root: &Path, script: &str, from: &str, to: &str) -> Result<()> {
    let patch = root.join(format!("{script}.patch"));
    fs::create_dir_all(patch.parent().unwrap())?;
    fs::write(
        patch,
        format!(
            r#"--- a/{script}
+++ b/{script}
@@ -1 +1 @@
-    line_0016 = j"{from}\0";
+    line_0016 = j"{to}\0";
"#
        ),
    )?;
    Ok(())
}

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
        serde_json::to_value(party)?,
        serde_json::to_value(&session.restored_checkpoint.as_ref().unwrap().progress.party)?
    );
    Ok(())
}

#[test]
#[ignore = "requires current named content at RESONANCE_TEST_ASSETS; uses small mod overlays over the installed library"]
fn original_named_field_prepares_and_restores_without_inventory() -> Result<()> {
    let root = installed_assets()?;
    let work = tempfile::tempdir()?;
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
    let baseline_skits =
        resonance_content::skit::document::capture(&mut base.snapshot(), &|| false)?;
    assert_eq!(first.skits.preview_order, baseline_skits.preview_order);
    assert_eq!(
        first.skits.definitions.len(),
        baseline_skits.definitions.len()
    );
    assert!(first.skits.voices.is_empty());
    let mut selected_voices = 0;
    for (key, original) in baseline_skits.definitions.iter() {
        let prepared = first.skits.definitions.get(key)?;
        assert_eq!(
            prepared.allow_skip, original.allow_skip,
            "skit {key} skip policy"
        );
        assert_eq!(prepared.title, original.title, "skit {key} title");
        assert_eq!(prepared.script, original.script, "skit {key} script");
        // Exercise every selected boundary without making common preparation
        // retain all conversations, waveforms and images at once.
        let mut selected = base.snapshot_with(&first.files)?;
        let (captured, _) =
            resonance_content::skit::document::capture_scenario(&mut selected, key, &|| false)?;
        let files = Files::from_snapshot(selected, || false, Diagnostics::new(true))?;
        assert_eq!(captured.selected.as_ref(), Some(key));
        assert!(!files.read(&prepared.script)?.is_empty(), "skit {key}");
        selected_voices += captured.voices.len();
        for (voice, media) in &captured.voices {
            assert!(
                media.frames > 0 && media.sample_rate > 0,
                "skit {key} media {voice}"
            );
            if let Some(wave) = &media.voice {
                assert_eq!(
                    (wave.frames, wave.sample_rate),
                    (media.frames, media.sample_rate)
                );
            }
        }
    }
    assert!(
        selected_voices > 0,
        "skit fixture must exercise voice clocks"
    );

    // A one-file mod inherits the field, shared roots, scripts and artwork.
    let mod_root = work.path().join("dialogue");
    patch_iselia_line(
        &mod_root,
        &first.assets.script,
        "It's locked.",
        "Edited village dialogue.",
    )?;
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
    assert_eq!(
        field.events.program().string(16).as_deref(),
        Some("Edited village dialogue.")
    );
    assert_ne!(
        first.files.read(&first.assets.script)?,
        second.files.read(&second.assets.script)?
    );
    assert!(
        library
            .provenance(&first.assets.script, "$")
            .is_some_and(|writer| writer.layer == "dialogue")
    );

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
    let unnamed = gameplay.join("items/unnamed/item.jsonc");
    fs::create_dir_all(unnamed.parent().unwrap())?;
    fs::write(unnamed, r#"{"category":"gel"}"#)?;
    let edited = Library::open_paths(&root, std::slice::from_ref(&gameplay))?;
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
        selected_voices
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
    let work = tempfile::tempdir()?;
    let mods = [work.path().join("first"), work.path().join("second")];
    let script = &definition.script;
    patch_iselia_line(&mods[0], script, "It's locked.", "First translation")?;
    let write = |text| patch_iselia_line(&mods[1], script, "First translation", text);
    write("Selected translation")?;
    let library = Library::open_paths(&root, &mods)?;
    let first = FieldPackage::capture(
        &library,
        &key,
        &mut Default::default(),
        || false,
        Diagnostics::new(true),
    )?;
    let checkpoint = field_checkpoint(&first.files)?;
    let (active, _) =
        first.restore(&checkpoint, first.files.catalogue()?.select([key.clone()])?)?;
    assert_eq!(
        active.events.program().string(16).as_deref(),
        Some("Selected translation")
    );
    let saved = encode_field_save("Mod fixture", "Iselia", checkpoint.clone())?;
    let resident = crate::loading::Resident::default();
    *resident.files.write().unwrap() = Some(first.files.clone());

    write("Newly edited translation")?;
    let task = crate::loading::FieldPending::field(root.clone(), key.clone(), &resident)?;
    let fresh = await_preparation(&task)?;
    let (revisited, _) = fresh.restore(&checkpoint, fresh.files.catalogue()?.select([key])?)?;
    assert_eq!(
        revisited.events.program().string(16).as_deref(),
        Some("Newly edited translation")
    );
    assert_eq!(
        active.events.program().string(16).as_deref(),
        Some("Selected translation")
    );

    *resident.files.write().unwrap() = Some(fresh.files.clone());
    write("Save restored")?;
    let task = crate::loading::Pending::start(root, Some(saved), None, &resident)?;
    let restored = await_preparation(&task)?;
    assert_eq!(
        restored.field().events.program().string(16).as_deref(),
        Some("Save restored")
    );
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
    let mut changed = load(&library)?;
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
    let edited =
        FieldPackage::capture(&library, &key, &mut cache, || false, Diagnostics::new(true))?;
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

#[test]
#[ignore = "requires current named content at RESONANCE_TEST_ASSETS"]
fn scenario_path_mods_enter_field_prepare_effect_and_battle_and_reload() -> Result<()> {
    use resonance_content::field::document;
    use resonance_game::battle::encounter::{Assets, PrepareOptions};
    let root = installed_assets()?;
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let mut mods = [
        "traveller",
        "moonlit-pass",
        "ossa-duel",
        "ghost-wolf",
        "martel-chamber",
    ]
    .map(|m| examples.join(m));
    let library = Library::open_paths(&root, &mods)?;
    let fields = library.catalogue::<document::Definition>()?;
    let trail = document::Key::new("fields/ossa-trail-0350")?;
    let pass = document::Key::new("fields/moonlit-pass")?;
    let mut cache = Cache::default();
    let prepare = |key, cache: &mut Cache| {
        FieldPackage::capture(&library, key, cache, || false, Diagnostics::new(true))
    };
    let start = prepare(&trail, &mut cache).context("capture trail")?;
    let source = start.files.read("fields/ossa-trail-0350/scenario.sym")?;
    // Run the patched battle call itself without replaying the preceding dialogue.
    let (_, battle) = std::str::from_utf8(&source)?
        .split_once("native::start_battle(")
        .context("Sheena battle")?;
    let (arguments, _) = battle.split_once(");").context("battle arguments")?;
    assert!(arguments.contains("ClumsyAssassinAndGuardianWind"));
    let mut files = (*start.files).clone();
    let test_script = "fields/ossa-trail-0350/test.sym";
    let script = format!(
        r#"script scenario;
        use std::battle;
        events {{ entry entry; }}
        pub task entry() {{
            result = native::change_item_count("items/momentum-ring", 1);
            native::learn_technique("characters/lloyd", "battle/artes/ghost-wolf");
            result = native::start_battle({arguments});
            end;
        }}"#
    );
    files.insert(test_script.into(), Arc::from(script.into_bytes()));
    let program = resonance_content::scenario::program(&files, test_script)?;
    let progress = field_checkpoint(&start.files)?.progress;
    let mut field = start
        .enter(FieldEntry {
            persistent: progress.into_state(&start.data)?,
            available_fields: fields.clone(),
            position: [-586., 366., -149.],
            ..Default::default()
        })
        .context("enter trail")?;
    let mut greeting_visible = false;
    for _ in 0..180 {
        if field.player_has_control() {
            break;
        }
        field.step(Default::default())?;
        let world = &field.events.world;
        if world.brightness() > 0.
            && let Some(actor) = world.actors.get(&world.controlled_actor)
            && actor.scripted_animation
            && actor.animation.as_ref().is_some_and(|animation| {
                animation.source == resonance_events::animation::AnimationSource::Resource
            })
        {
            greeting_visible = true;
        }
    }
    assert!(
        greeting_visible,
        "Lloyd's greeting must play after the fade starts"
    );
    assert!(field.player_has_control());
    let id = field.events.world.controlled_actor;
    let leader = &field.events.world.actors[&id];
    assert!(
        !leader.scripted_animation,
        "greeting must release locomotion"
    );
    let part = crate::field_view::ActorPart::new(id, leader, 0, 0, vec![]);
    let model = start
        .assets
        .actors
        .iter()
        .find(|m| m.resource == part.resource)
        .context("Traveller field model")?;
    let animation = leader.animation.as_ref().context("automatic animation")?;
    assert!(
        part.clip_index(animation, &model.parts[0].clips).is_some(),
        "the costume must supply Lloyd's automatic pose"
    );
    let party = field.events.world.party.as_ref().unwrap();
    let lloyd = resonance_content::characters::Key::new("characters/lloyd")?;
    assert_eq!(
        party.member(&lloyd).unwrap().costume.as_str(),
        "costumes/lloyd/traveller"
    );
    let mut world = resonance_events::GameWorld::default();
    world.party = Some(party.clone());
    let duel = resonance_events::EventRuntime::with_state(
        program,
        Arc::new(field.events.resources().clone()),
        world,
        Default::default(),
    )?;
    let party = duel.world.party.as_ref().unwrap();
    assert_eq!(
        party
            .items
            .get(&resonance_content::items::Key::new("items/momentum-ring")?),
        Some(&1)
    );
    assert!(party.member(&lloyd).unwrap().techniques.contains(
        &resonance_content::arte::document::Key::new("battle/artes/ghost-wolf")?
    ));
    let setup = &duel
        .world
        .battle_request
        .as_ref()
        .context("missing duel")?
        .setup;
    let mut snapshot = library.snapshot_with(&start.files)?;
    let catalogue =
        resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| false)?;
    let menus = start.data.rules.as_ref().unwrap();
    let assets = Assets::capture(
        &mut snapshot,
        menus,
        &start.data,
        party,
        setup.clone(),
        Diagnostics::new(true),
        &|| false,
    )?;
    let (_, prepared, selection) =
        assets.prepare_named(menus, PrepareOptions::default(), &catalogue)?;
    assert_eq!(prepared.music.as_str(), "audio/music/ossa-duel/quickstep");
    assert!(selection.music.contains(&prepared.music));
    assert!(field.events.trigger(1001, true)?);
    for _ in 0..120 {
        if field.events.world.field_transition.is_some() {
            break;
        }
        field.step(Default::default())?;
    }
    assert_eq!(
        field.events.world.field_transition.as_ref().unwrap().map,
        pass
    );
    let next = FieldPackage::capture_publishing(
        &library,
        &pass,
        &mut cache,
        || false,
        Diagnostics::new(true),
        &mut |_, _| Ok(()),
        FieldState {
            party: field.events.world.party.as_ref(),
            assets: &field.events.persistent_assets()?,
        },
    )
    .context("capture pass")?;
    let mut field = next.transition(&field).context("enter pass")?;
    let beacon = field
        .events
        .world
        .billboards
        .values()
        .next()
        .context("missing beacon")?;
    let sprite = &next.effects.sprites[&beacon.recipe];
    assert_eq!(sprite.texture, "effects/moonlit-pass/beacon/star.ktx2");
    resonance_asset_writer::texture::ktx2(&next.files.read(&sprite.texture)?)?;
    for _ in 0..120 {
        if field.player_has_control() {
            break;
        }
        field.step(Default::default())?;
    }
    let progress = field.events.save_progress()?;
    assert!(field.events.trigger(2000, false)?);
    field.events.step()?;
    let request = field
        .events
        .world
        .battle_request
        .as_ref()
        .context("missing sentry encounter")?;
    assert_eq!(
        request.setup.formation()?.as_str(),
        "battle/formations/moonlit-pass/sentry"
    );
    let mut snapshot = library.snapshot_with(&next.files)?;
    let catalogue =
        resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| false)?;
    let menus = next.data.rules.as_ref().unwrap();
    let assets = Assets::capture(
        &mut snapshot,
        menus,
        &next.data,
        &progress.party,
        request.setup.clone(),
        Diagnostics::new(true),
        &|| false,
    )?;
    let _ = assets.prepare_named(menus, PrepareOptions::default(), &catalogue)?;
    let saved = serde_json::to_vec(&progress)?;
    mods.reverse();
    let reopened = Library::open_paths(&root, &mods)?;
    let reloaded = FieldPackage::capture(
        &reopened,
        &pass,
        &mut Cache::default(),
        || false,
        Diagnostics::new(true),
    )?;
    let saved: resonance_events::SavedProgress = serde_json::from_slice(&saved)?;
    let restored = saved.into_state(&reloaded.data)?;
    assert_eq!(
        restored
            .party
            .unwrap()
            .member(&lloyd)
            .unwrap()
            .costume
            .as_str(),
        "costumes/lloyd/traveller"
    );
    Ok(())
}
