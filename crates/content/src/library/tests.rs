use super::*;
use crate::{diagnostics::Diagnostics, prepared::Files};
use serde_json::{Value, json};

mod fixture;
#[cfg(feature = "media-export")]
pub(super) use fixture::Destination;
pub(crate) use fixture::Fixture;
use fixture::expect_failure;
pub(super) use fixture::{prepare, read_all};
mod metadata;
mod music;
mod skits;
mod textures;
mod victories;

#[test]
fn scenes_share_startup_inputs_but_cannot_retain_other_scenes() -> Result<()> {
    let fixture = Fixture::new();
    fixture.write("base/common.bin", b"common");
    fixture.write("base/field-a.bin", b"field a");
    let library = fixture.open(&[])?;
    let mut snapshot = library.snapshot();
    let common_bytes = snapshot.read("common.bin", 64)?;
    let common = prepare(snapshot, false)?;

    let mut snapshot = library.snapshot_with(&common)?;
    assert!(Arc::ptr_eq(
        &common_bytes,
        &snapshot.read("common.bin", 64)?
    ));
    let field_weak = Arc::downgrade(&snapshot.read("field-a.bin", 64)?);
    let first = prepare(snapshot, false)?;
    assert!(
        library.snapshot_with(&first).is_err(),
        "scene inheritance would defeat eviction"
    );
    let second = prepare(library.snapshot_with(&common)?, false)?;
    assert!(!second.contains_key("field-a.bin"));
    drop(first);
    assert!(
        field_weak.upgrade().is_none(),
        "another scene pinned evicted bytes"
    );
    assert!(Arc::ptr_eq(&common_bytes, &second.read("common.bin")?));

    // Inherited bytes keep their limits and namespace; a fresh snapshot sees edits.
    fixture.write("base/common.bin", b"edited");
    let mut scene = library.snapshot_with(&common)?;
    assert_eq!(&*scene.read("common.bin", 64)?, b"common");
    assert!(scene.read("common.bin", 2).is_err());
    assert_eq!(&*library.snapshot().read("common.bin", 64)?, b"edited");
    assert!(
        fixture.open(&[])?.snapshot_with(&common).is_err(),
        "reopened roots must not inherit a previous metadata generation"
    );
    assert!(library.clone().snapshot_with(&common).is_ok());
    fixture.write("mod/common.bin", b"mod");
    assert!(fixture.open(&["mod"])?.snapshot_with(&common).is_err());
    Ok(())
}

#[test]
fn inherited_files_keep_ordered_unique_keys_and_local_editing() -> Result<()> {
    let fixture = Fixture::new();
    fixture.write("base/a.bin", b"a");
    fixture.write("base/z.bin", b"z");
    fixture.write("base/m.bin", b"m");
    let library = fixture.open(&[])?;
    let mut snapshot = library.snapshot();
    snapshot.read("a.bin", 64)?;
    snapshot.read("z.bin", 64)?;
    let common = prepare(snapshot, false)?;
    let mut snapshot = library.snapshot_with(&common)?;
    snapshot.read("m.bin", 64)?;
    let original = prepare(snapshot, false)?;
    let mut edited = original.clone();
    edited.insert("a.bin".into(), Arc::from(b"edited".as_slice()));
    assert_eq!(
        edited.keys().map(String::as_str).collect::<Vec<_>>(),
        ["a.bin", "m.bin", "z.bin"]
    );
    assert_eq!(edited.len(), 3);
    edited.remove("z.bin");
    assert!(!edited.contains_key("z.bin"));
    assert!(original.contains_key("z.bin") && common.contains_key("z.bin"));
    assert_eq!(&*edited.read("a.bin")?, b"edited");
    assert_eq!(&*original.read("a.bin")?, b"a");
    let descriptor = library.snapshot().read(DESCRIPTOR, 4096)?;
    edited.insert(DESCRIPTOR.into(), Arc::from(b"{}".as_slice()));
    edited.insert("notes.jsonc".into(), Arc::from(b"{}".as_slice()));
    edited.insert(DESCRIPTOR.into(), descriptor);
    assert!(edited.library().is_none() && original.library().is_some());
    edited.remove("notes.jsonc");
    assert!(
        edited
            .library()
            .is_some_and(|owner| owner.same_namespace(&library))
    );
    edited.clear();
    assert!(edited.is_empty() && edited.keys().next().is_none());
    assert!(!original.is_empty());
    Ok(())
}

#[test]
fn enemy_document_edits_keep_gameplay_required_and_artwork_optional() -> Result<()> {
    use crate::{battle_enemy::document as enemies, diagnostics::Diagnostics};
    let fixture = Fixture::new();
    let key = enemies::Key::new("battle/enemies/test")?;
    let path = key.entry_path();
    let mesh = resonance_formats::gltf::pack_glb(
        &json!({
        "asset":{"version":"2.0"},"nodes":[{"name":"root","extras":{"resonance_bone":0}}]}),
        &[],
    )?;
    fixture.write("base/body.glb", &mesh);
    let mut original = fixture.enemy("test")?;
    original["artwork"] = json!({"model":"models/previews/test","attachment_nodes":{"0":"root"}});
    fixture.publish("base", &path, original.clone());
    assert!(original.get("version").is_none() && original["rules"].get("version").is_none());
    assert!(original.get("effects").is_none());
    let mut retained = fixture.open(&[])?.snapshot();
    let read = |snapshot: &mut Snapshot, diagnostics: &Diagnostics| {
        enemies::capture(snapshot, &key, diagnostics, &|| false)
    };
    let strict = Diagnostics::new(true);
    let base = read(&mut retained, &strict)?;
    assert_eq!(base.definition.guard_recovery_bonus, 0);
    assert_eq!(base.artwork.unwrap().source.body.attachments[&0], 0);
    let mut edited = original.clone();
    edited["rules"]["guard_recovery_bonus"] = 7.into();
    fixture.publish("mod", &path, edited.clone());
    let modified = fixture.open(&["mod"])?;
    let modified_bonus = || -> Result<_> {
        Ok(read(&mut modified.snapshot(), &strict)?
            .definition
            .guard_recovery_bonus)
    };
    assert_eq!(modified_bonus()?, 7);
    edited["artwork"]["attachment_nodes"]["0"] = "missing".into();
    fixture.publish("mod", &path, edited.clone());
    // An explicitly selected malformed body is fatal in both diagnostic modes.
    for diagnostics in [Diagnostics::default(), Diagnostics::new(true)] {
        assert!(read(&mut fixture.open(&["mod"])?.snapshot(), &diagnostics).is_err());
    }
    assert_eq!(modified_bonus()?, 7);
    let old = read(&mut retained, &strict)?;
    assert_eq!(old.definition.guard_recovery_bonus, 0);
    assert!(old.artwork.is_some());
    edited["artwork"] = json!({"model":42});
    fixture.publish("mod", &path, edited.clone());
    assert!(fixture.open(&["mod"]).is_err());
    edited.as_object_mut().unwrap().remove("artwork");
    fixture.publish("mod", &path, edited.clone());
    let quiet = Diagnostics::default();
    assert!(
        read(&mut fixture.open(&["mod"])?.snapshot(), &quiet)?
            .artwork
            .is_none()
    );
    assert!(!quiet.has_errors());
    edited["rules"] = json!({});
    fixture.publish("mod", &path, edited);
    assert!(fixture.open(&["mod"]).is_err());
    edited = original;
    edited["rules"]["actions"]["rows"][0]["execution"] = "battle/artes/missing".into();
    fixture.publish("mod", &path, edited);
    fixture.rejects(&["mod"], &["battle/artes/missing"]);
    fixture.write(&format!("mod/{path}"), b"invalid JSON");
    assert!(fixture.open(&["mod"]).is_err());
    Ok(())
}

#[test]
fn game_identity_is_semantic_and_source_metadata_is_rejected() -> Result<()> {
    let fixture = Fixture::new();
    let library = fixture.open(&[])?;
    assert_eq!(library.descriptor().game, GAME);
    for invalid in [
        json!({"version": VERSION - 1, "game": GAME}),
        json!({"version": VERSION, "game": "GQSEAF"}),
        json!({"version": VERSION, "game": GAME, "revision": 0}),
        json!({"version": VERSION, "game": GAME, "platform": "steam"}),
    ] {
        fixture.publish("base", DESCRIPTOR, invalid.clone());
        assert!(fixture.open(&[]).is_err(), "accepted {invalid}");
    }
    Ok(())
}

#[test]
fn directory_selection_preserves_order_and_allows_equal_folder_names() -> Result<()> {
    let fixture = Fixture::new();
    for name in ["first", "second", "translated", "corrected"] {
        fixture.field("base", name);
    }
    for (layer, first) in [
        ("base", "first"),
        ("one/translation", "translated"),
        ("two/translation", "corrected"),
    ] {
        fixture.field_bindings(layer, &[(1, first), (2, "second")]);
    }
    let mods = fixture.packages(["one/translation", "two/translation"])?;
    let base = fixture.path("base");
    assert!(
        Library::open_paths(&base, &mods).is_err(),
        "duplicate package name"
    );
    let corrected = Manifest::new("correction", "Correction", "Correct the translation.");
    fs::write(mods[1].join(MANIFEST), serde_json::to_vec(&corrected)?)?;
    for (order, expected) in [([0, 1], "corrected"), ([1, 0], "translated")] {
        let paths = order.map(|i| mods[i].clone());
        let mut selected = Library::open_paths(&base, &paths)?.snapshot();
        assert_eq!(selected.field(1)?, format!("fields/{expected}/field.jsonc"));
        assert_eq!(selected.field(2)?, "fields/second/field.jsonc");
    }
    assert!(Library::open_paths(&base, &[mods[0].clone(), mods[0].clone()]).is_err());
    Ok(())
}

#[test]
fn battle_pool_selection_and_worker_keep_one_effective_formation_table() -> Result<()> {
    use crate::battle_rules;
    let fixture = Fixture::new();
    for name in ["wolf", "boar", "bear"] {
        fixture.enemy(name)?;
    }
    for (name, enemy) in [("wolves", "wolf"), ("boars", "boar")] {
        fixture.publish(
            "base",
            &format!("battle/formations/{name}/formation.jsonc"),
            json!({
            "actors":[{"enemy":format!("battle/enemies/{enemy}")}]}),
        );
    }
    let pool = battle_rules::PoolKey::new("battle/encounter-pools/forest")?;
    let boars = battle_rules::FormationKey::new("battle/formations/boars")?;
    let wolves = battle_rules::FormationKey::new("battle/formations/wolves")?;
    let choose = |layer, formation: &battle_rules::FormationKey| {
        fixture.publish(
            layer,
            &pool.entry_path(),
            json!({"choices":[{"formation":formation,"weight":1}]}),
        );
    };
    choose("base", &wolves);
    choose("mod", &boars);
    let library = fixture.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    let selected = snapshot.resource(&pool)?.select(0)?;
    assert_eq!(selected, boars);
    fixture.publish(
        "mod",
        &boars.entry_path(),
        json!({"actors":[{"enemy":"battle/enemies/bear"}]}),
    );
    choose("mod", &wolves);
    assert_eq!(snapshot.resource(&pool)?.select(0)?, selected);
    assert_eq!(
        snapshot.resource(&selected)?.actors[0].enemy.as_str(),
        "battle/enemies/boar"
    );
    let held = prepare(snapshot, true)?;
    assert!(held.contains_key(&pool.entry_path()));
    assert!(held.contains_key(&selected.entry_path()));
    assert!(!held.contains_key(&wolves.entry_path()));
    // Metadata is frozen for the whole Library; reopening admits the next generation.
    assert_eq!(library.snapshot().resource(&pool)?.select(0)?, selected);
    let mut current = fixture.open(&["mod"])?.snapshot();
    assert_eq!(current.resource(&pool)?.select(0)?, wolves);
    assert_eq!(
        current.resource(&boars)?.actors[0].enemy.as_str(),
        "battle/enemies/bear"
    );
    Ok(())
}

#[test]
fn optional_roots_and_layer_selection_remain_pinned_until_restart() -> Result<()> {
    let fixture = Fixture::new();
    let path = "world/optional.bin";
    let library = fixture.open(&[])?;
    let mut absent = library.snapshot();
    assert!(absent.read_optional(path, 1024)?.is_none());
    fixture.write("base/world/optional.bin", b"base root");
    assert!(absent.read_optional(path, 1024)?.is_none());
    assert!(absent.read(path, 1024).is_err());
    assert!(library.snapshot().read_optional(path, 1024)?.is_none());
    let mut reopened = fixture.open(&[])?.snapshot();
    assert!(reopened.read_optional(path, 1024)?.is_some());
    fixture.write("mod/world/optional.bin", b"mod root");
    let modified = fixture.open(&["mod"])?;
    let mut snapshot = modified.snapshot();
    assert_eq!(&*snapshot.read_optional(path, 1024)?.unwrap(), b"mod root");
    fs::remove_file(fixture.path("mod/world/optional.bin"))?;
    assert_eq!(&*snapshot.read(path, 1024)?, b"mod root");
    assert!(modified.snapshot().read_optional(path, 1024).is_err());
    assert_eq!(
        &*fixture.open(&["mod"])?.snapshot().read(path, 1024)?,
        b"base root"
    );
    assert!(snapshot.read_optional(path, 1).is_err());
    assert_eq!(snapshot.overrides().len(), 1);
    assert!(
        snapshot.read_optional("world", 1024).is_err(),
        "a directory is not an absent document"
    );
    Ok(())
}

#[test]
fn localized_scripts_share_code_and_resolve_messages_before_mod_patches() -> Result<()> {
    let fixture = Fixture::new();
    let script = "fields/village/scenario.sym";
    let common = "script scenario;\nauxiliary:\n// localized messages\n";
    fixture.write(&format!("base/{script}"), common.trim_end());
    fixture.write("base/ui/sign.bin", b"base");
    fixture.write("base/localization/english/ui/sign.bin", b"Shop");
    let messages = |text: &str| format!("messages32 {{\n    line_0000 = u\"{text}\\0\";\n}}\n");
    let english = "localization/english/fields/village/scenario.messages";
    let french = "localization/french/fields/village/scenario.messages";
    fixture.write(&format!("base/{english}"), messages("Hello"));
    fixture.write(&format!("base/{french}"), messages("Bonjour"));
    fixture.write(&format!("mod/{french}"), messages("Salut"));
    let joined = |text: &str| format!("{common}{}", messages(text));
    // The patch and the joined script each have a 128-byte read budget.
    let patch = diffy::DiffOptions::new()
        .set_context_len(0)
        .create_patch(&joined("Salut"), &joined("Coucou"))
        .to_string();
    fixture.write(&format!("mod/{script}.patch"), patch);
    let base = fixture.path("base");
    let mods = fixture.packages(["mod"])?;
    let other = fixture.packages(["other"])?;
    let fallback = Library::open_with_languages(&base, &[], "german", "english")?;
    assert_eq!(fallback.language(), "english");
    #[cfg(feature = "media-export")]
    {
        let mut exported = String::new();
        editable::Asset::open(&base, &[], script)?
            .reader()?
            .read_to_string(&mut exported)?;
        assert_eq!(exported, common.trim_end());
    }
    assert_eq!(&*fallback.snapshot().read("ui/sign.bin", 64)?, b"Shop");
    assert_eq!(
        fallback.languages(),
        &[Language::English.into(), Language::French.into()]
    );
    let expected = joined("Hello");
    let mut snapshot = fallback.snapshot();
    assert!(snapshot.read(script, expected.len() - 1).is_err());
    assert_eq!(
        &*snapshot.read(script, expected.len())?,
        expected.as_bytes()
    );
    let selected = Library::open_paths_with_languages(&base, &mods, "french", "english")?;
    #[cfg(feature = "media-export")]
    assert!(selected.script_source(script).is_err());
    let capture = selected.snapshot().concurrent();
    assert_eq!(
        &*capture.view().read(script, 128)?,
        joined("Coucou").as_bytes()
    );
    let mut snapshot = capture.finish()?;
    assert!(!snapshot.contains_key(french));
    assert_eq!(
        snapshot
            .overrides()
            .iter()
            .map(|edit| edit.path.as_str())
            .collect::<Vec<_>>(),
        [french, script]
    );
    fixture.write(
        "other/localization/german/language.jsonc",
        br#"{"label":"Deutsch"}"#,
    );
    fixture.write(&format!("other/{english}"), messages("Hi"));
    let fallback = Library::open_paths_with_languages(&base, &other, "german", "english")?
        .snapshot()
        .concurrent();
    // A direct stream and another worker's fallback join share one table.
    let mut table = String::new();
    fallback
        .view()
        .open_stream(english)?
        .read_to_string(&mut table)?;
    fixture.write(&format!("other/{english}"), messages("Changed"));
    let mut fallback = fallback.view();
    assert!(
        fallback
            .read(script, common.len() + table.len() - 1)
            .is_err()
    );
    assert_eq!(
        &*fallback.read(script, 128)?,
        format!("{common}{table}").as_bytes()
    );
    assert_eq!(fallback.overrides()[0].path, english);
    assert!(!fallback.contains_key(english));
    fixture.write(
        &format!("mod/{french}"),
        format!("{}task unexpected() {{ end; }}\n", messages("Salut")),
    );
    // The completed capture still owns the validated table before the script
    // patch. A new preparation must reopen it even when inheriting other files.
    assert_eq!(&*snapshot.read(french, 128)?, messages("Salut").as_bytes());
    let seed = Arc::new(prepare(snapshot, false)?);
    let mut next = selected.snapshot_with(&seed)?;
    next.reuse(seed)?;
    assert!(next.read(french, 128).is_err());
    assert!(next.read(script, 128).is_err());
    #[cfg(feature = "media-export")]
    {
        // The script diff works in English, but fails with the base French table.
        fixture.diff("other", script, &joined("Changed"), &joined("Hey"));
        expect_failure(fixture.check_packages(&other, false), &["french", script]);
    }
    Ok(())
}

#[test]
fn namespace_discovery_includes_mod_modules_and_pins_each_preparation() -> Result<()> {
    let fixture = Fixture::new();
    fixture.write("base/.git/odd#name", b"repository state");
    fixture.write("base/scripts/.editor/draft.sym", b"unfinished");
    fixture.write("base/scripts/field/memory.sym", b"original");
    fixture.write("mod/scripts/field/memory.sym", b"edited");
    fixture.write("mod/scripts/field/custom.sym", b"new module");
    let library = fixture.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    let paths = snapshot.files_under("scripts")?;
    assert_eq!(
        paths,
        [
            "scripts/field/custom.sym".into(),
            "scripts/field/memory.sym".into()
        ]
        .into()
    );
    let sources = crate::preparation::scripts(&mut snapshot, &|| false)?;
    assert_eq!(sources["field::memory"], "edited");
    assert_eq!(sources["field::custom"], "new module");
    fixture.write("mod/scripts/later.sym", b"later");
    assert_eq!(snapshot.files_under("scripts")?, paths);
    assert_eq!(library.snapshot().files_under("scripts")?.len(), 2);
    assert_eq!(
        fixture
            .open(&["mod"])?
            .snapshot()
            .files_under("scripts")?
            .len(),
        3
    );
    assert!(crate::preparation::scripts(&mut library.snapshot(), &|| true).is_err());
    let input = Fixture::new();
    let key = crate::items::Key::new("items/gel")?;
    let price = |library: &Library| -> Result<_> {
        Ok(library.catalogue::<crate::items::Entry>()?.get(&key)?.price)
    };
    input.publish("base", "items/gel/item.jsonc", json!({"category":"gel"}));
    let shared = "script library; pub fn price() -> u32 { return 250; }";
    input.write("base/scripts/shared.sym", shared.as_bytes());
    input.write("patch/items/gel/item.patch.sym", b"script assets; use assets::Item; use scripts::shared; pub fn patch(original: Item) -> Item { let mut item = original; item.price = scripts::shared::price(); return item; }");
    for (base, patch) in input.layered_sources("patch")? {
        let origin = patch.origin();
        let directory = matches!(base.origin(), SourceOrigin::Directory(_));
        let library = Library::from_sources(base, &[("patch".into(), patch)])?;
        let edited = "script library; pub fn price() -> u32 { return 999; }";
        input.write("base/scripts/shared.sym", edited.as_bytes());
        // The metadata patch already ran. A scene reads the selected live source.
        let expected = if directory { edited } else { shared };
        assert_eq!(price(&library)?, 250);
        let mut snapshot = library.snapshot();
        assert_eq!(
            &*snapshot.read("scripts/shared.sym", 4096)?,
            expected.as_bytes()
        );
        assert_eq!(
            crate::preparation::scripts(&mut snapshot, &|| false)?["shared"],
            expected
        );
        assert_eq!(
            library
                .provenance(&key.entry_path(), "$[\"price\"]")
                .unwrap()
                .origin,
            origin
        );
    }
    assert_eq!(price(&input.open(&["patch"])?)?, 999);
    let later = b"script library; pub fn price() -> u32 { return 750; }";
    input.write("later/scripts/shared.sym", later);
    let library = input.open(&["patch", "later"])?;
    assert_eq!(price(&library)?, 999);
    assert_eq!(
        &*library.snapshot().read("scripts/shared.sym", 4096)?,
        later
    );
    Ok(())
}

#[test]
fn namespace_discovery_rejects_case_ambiguous_names_and_non_directories() -> Result<()> {
    let fixture = Fixture::new();
    fixture.write("base/scripts/field/start.sym", b"base");
    fixture.write("mod/scripts/Field/start.sym", b"mod");
    for (base, modification) in fixture.layered_sources("mod")? {
        let opened = Library::from_sources(base, &[("mod".into(), modification)]);
        expect_failure(opened, &["case-conflicting content paths"]);
    }
    fixture.write("invalid/scripts", b"not a directory");
    for (base, modification) in fixture.layered_sources("invalid")? {
        assert!(Library::from_sources(base, &[("invalid".into(), modification)]).is_err());
    }
    for path in ["../escape", "absolute/../escape", "invalid\\path"] {
        assert!(
            Source::memory(
                "invalid",
                BTreeMap::from([(path.into(), Arc::from(b"invalid".as_slice()))])
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn captured_resources_reach_runtime_and_new_reads_use_current_bytes() -> Result<()> {
    let fixture = Fixture::new();
    let dialogue = "fields/iselia/dialogue.txt";
    let wall = "fields/iselia/wall.png";
    fixture.write(&format!("base/{dialogue}"), br#"["original"]"#);
    fixture.write(&format!("base/{wall}"), b"unchanged image");
    let library = fixture.open(&[])?;
    let read = || -> Result<_> {
        let mut snapshot = library.snapshot();
        snapshot.read(dialogue, 4096)?;
        snapshot.read(wall, 4096)?;
        Ok(snapshot)
    };
    let first = read()?;
    fixture.write(&format!("base/{dialogue}"), br#"["edited"]"#);
    assert_eq!(&*prepare(first, true)?.read(dialogue)?, br#"["original"]"#);
    assert_eq!(&*prepare(read()?, true)?.read(dialogue)?, br#"["edited"]"#);
    assert!(Files::from_snapshot(library.snapshot(), || true, Diagnostics::new(true)).is_err());
    Ok(())
}

#[test]
fn mappings_reject_duplicate_or_ambiguous_ids_and_paths() {
    type Bindings = crate::resources::NativeBindings<crate::field::document::Definition>;
    for invalid in [
        r#"{"1":"fields/iselia","1":"fields/triet"}"#,
        r#"{"01":"fields/iselia"}"#,
        r#"{"+1":"fields/iselia"}"#,
        r#"{"-1":"fields/iselia"}"#,
        r#"{"4294967296":"fields/iselia"}"#,
        r#"{"1":null}"#,
        r#"{"1":"../iselia"}"#,
        r#"{"1":"/fields/iselia"}"#,
        r#"{"1":"fields/iselia//room"}"#,
        r#"{"1":"fields/iselia/./room"}"#,
        r#"{"1":"fields/iselia/"}"#,
        r#"{"1":"fields/iselia\nroom"}"#,
    ] {
        assert!(
            serde_json::from_str::<Bindings>(invalid).is_err(),
            "{invalid}"
        );
    }
    let bindings: Bindings =
        serde_json::from_str(r#"{"12":"fields/iselia","0":"fields/triet"}"#).unwrap();
    assert_eq!(bindings.target(12).unwrap().as_str(), "fields/iselia");
    assert!(bindings.target(99).is_err());
    assert_eq!(
        serde_json::to_string(&bindings).unwrap(),
        r#"{"0":"fields/triet","12":"fields/iselia"}"#
    );
}

#[test]
fn mod_mapping_owners_rebind_single_ids_and_references_inherit_base_files() -> Result<()> {
    let fixture = Fixture::new();
    for name in ["iselia-1", "triet", "alternate"] {
        fixture.field("base", name);
    }
    fixture.field("world", "new-room");
    fixture.field_bindings("base", &[(1, "iselia-1"), (2, "triet")]);
    let path = "fields/iselia-1/dialogue.txt";
    fixture.write(&format!("base/{path}"), b"original dialogue");
    fixture.write(&format!("dialogue/{path}"), b"replacement dialogue");
    fixture.patch(
        "world",
        "bindings/fields.patch.sym",
        "FieldBindings",
        r#"
        let mut result = original;
        result[2] = "fields/alternate";
        result[3] = "fields/new-room";
        return result;
    "#,
    );
    let mut snapshot = fixture.open(&["dialogue", "world"])?.snapshot();
    assert_eq!(snapshot.field(1)?, "fields/iselia-1/field.jsonc");
    assert_eq!(snapshot.field(2)?, "fields/alternate/field.jsonc");
    assert_eq!(snapshot.field(3)?, "fields/new-room/field.jsonc");
    assert_eq!(&*snapshot.read(path, 4096)?, b"replacement dialogue");
    let bindings = snapshot
        .document::<crate::resources::NativeBindings<crate::field::document::Definition>>(FIELDS)?;
    assert_eq!(bindings.iter().count(), 3);
    for (name, layer) in [(FIELDS, "world"), (path, "dialogue")] {
        assert!(
            snapshot
                .overrides()
                .iter()
                .any(|row| row.path == name && row.replacement == layer),
            "{name} from {layer}"
        );
    }
    let mut base = fixture.open(&[])?.snapshot();
    assert_eq!(&*base.read(path, 4096)?, b"original dialogue");
    assert_eq!(base.field(2)?, "fields/triet/field.jsonc");
    assert!(base.field(3).is_err());
    Ok(())
}

#[test]
fn later_mod_wins_and_order_is_reported_for_each_conflict() -> Result<()> {
    let fixture = Fixture::new();
    for name in ["one", "two", "three"] {
        fixture.field("base", name);
    }
    for (layer, target) in [("base", "one"), ("first", "two"), ("last", "three")] {
        fixture.field_bindings(layer, &[(1, target)]);
        fixture.write(&format!("{layer}/data/rules.bin"), target.as_bytes());
    }
    let library = fixture.open(&["first", "last"])?;
    let mut snapshot = library.snapshot();
    assert_eq!(snapshot.field(1)?, "fields/three/field.jsonc");
    snapshot
        .document::<crate::resources::NativeBindings<crate::field::document::Definition>>(FIELDS)?;
    assert_eq!(&*snapshot.read("data/rules.bin", 4096)?, b"three");
    assert_eq!(snapshot.overrides().len(), 4);
    assert_eq!(
        snapshot
            .overrides()
            .iter()
            .filter(|row| row.previous == "first" && row.replacement == "last")
            .count(),
        2
    );
    snapshot.read("data/rules.bin", 4096)?;
    snapshot.field(1)?;
    snapshot
        .document::<crate::resources::NativeBindings<crate::field::document::Definition>>(FIELDS)?;
    assert_eq!(snapshot.overrides().len(), 4);
    // A dynamic field request adds its selected files to an already running scene.
    let mut startup = library.snapshot();
    startup.open_stream("data/rules.bin")?;
    let startup = prepare(startup, false)?;
    for stream_first in [false, true] {
        let mut inherited = library.snapshot_with(&startup)?;
        if stream_first {
            inherited.open_stream("data/rules.bin")?;
        }
        assert_eq!(&*inherited.read("data/rules.bin", 64)?, b"three");
        assert_eq!(inherited.overrides(), startup.overrides());
    }
    let mut scene = prepare(library.snapshot(), false)?;
    let captured = prepare(snapshot, false)?;
    for _ in 0..2 {
        scene.extend(&captured)?;
        assert_eq!(scene.overrides(), captured.overrides());
    }
    let mut reversed = fixture.open(&["last", "first"])?.snapshot();
    assert_eq!(reversed.field(1)?, "fields/two/field.jsonc");
    assert_eq!(&*reversed.read("data/rules.bin", 4096)?, b"two");
    let incompatible = prepare(reversed, false)?;
    assert!(scene.extend(&incompatible).is_err());
    assert_eq!(&*scene.read("data/rules.bin")?, b"three");
    assert_eq!(scene.overrides(), captured.overrides());
    Ok(())
}

#[test]
fn snapshot_keeps_captured_bytes_and_a_new_snapshot_sees_edits() -> Result<()> {
    let fixture = Fixture::new();
    fixture.field("base", "iselia");
    fixture.field("base", "triet");
    fixture.field_bindings("base", &[(1, "iselia")]);
    fixture.write("base/scripts/start.sym", b"before");
    let library = fixture.open(&[])?;
    let mut first = library.snapshot();
    let original = first.read("scripts/start.sym", 64)?;
    assert_eq!(first.field(1)?, "fields/iselia/field.jsonc");
    fixture.write("base/scripts/start.sym", b"after");
    fixture.field_bindings("base", &[(1, "triet")]);
    assert!(Arc::ptr_eq(
        &original,
        &first.read("scripts/start.sym", 64)?
    ));
    assert_eq!(first.field(1)?, "fields/iselia/field.jsonc");
    assert!(first.read("scripts/start.sym", 2).is_err());
    let mut next = library.snapshot();
    assert_eq!(&*next.read("scripts/start.sym", 64)?, b"after");
    assert_eq!(next.field(1)?, "fields/iselia/field.jsonc");
    assert_eq!(
        fixture.open(&[])?.snapshot().field(1)?,
        "fields/triet/field.jsonc"
    );
    Ok(())
}

#[test]
fn bank_scopes_are_independent_and_missing_targets_name_the_mapping() -> Result<()> {
    let mut registry = crate::resources::Registry::default();
    crate::sound::register(&mut registry)?;
    let error = registry
        .bindings::<crate::sound::Definition>(
            "voice",
            "alternate_voice",
            "AlternateVoice",
            "bindings/alternate.jsonc",
            crate::resources::Selectors::Forward,
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "duplicate native selector domain voice");
    assert_eq!(
        registry.native_selector("voice").unwrap().1.path,
        crate::field_audio::document::SPEECH
    );

    let fixture = Fixture::new();
    let sounds = "bindings/sounds.jsonc";
    let voices = "bindings/voices.jsonc";
    let bell = "audio/sounds/church/bell";
    let bird = "audio/sounds/forest/bird";
    fixture.documents(
        "base",
        json!({
            (sounds): {"12":bell},
            (voices): {"12":bird},
            (format!("{bell}/sound.jsonc")): {"kind":"effect","file":"bell.flac"},
            (format!("{bird}/sound.jsonc")): {"kind":"voice","source":"bird.flac"}
        }),
    );
    let library = fixture.open(&[])?;
    for (domain, name) in [("sound", bell), ("voice", bird)] {
        assert_eq!(library.native_asset(domain, 12)?.key, name);
    }
    let missing = "audio/sounds/forest/missing";
    fixture.publish("mod", voices, json!({"12":missing}));
    fixture.rejects(&["mod"], &[voices, missing]);
    Ok(())
}

#[test]
fn malformed_override_does_not_fall_back_and_no_legacy_layout_is_guessed() -> Result<()> {
    let fixture = Fixture::new();
    fixture.field("base", "iselia");
    fixture.field_bindings("base", &[(1, "iselia")]);
    fixture.write("broken/bindings/fields.jsonc", b"malformed JSON");
    fixture.rejects(&["broken"], &[FIELDS]);
    fixture.publish("broken", FIELDS, json!({"1":"../outside"}));
    fixture.rejects(&["broken"], &["outside"]);
    fixture.write("whole/bindings/fields.jsonc", br#"{"1":"fields/iselia"}"#);
    fixture.write("whole/bindings/fields.patch.sym", b"script assets;");
    fixture.rejects(&["whole"], &["supplies both"]);
    fixture.publish("base", DESCRIPTOR, json!({"version":VERSION+1,"game":GAME}));
    assert!(fixture.open(&[]).is_err());
    fs::remove_file(fixture.path("base").join(DESCRIPTOR))?;
    assert!(fixture.open(&[]).is_err());
    Ok(())
}

#[test]
fn streams_use_mod_selection_and_metadata_cannot_be_overridden() -> Result<()> {
    let fixture = Fixture::new();
    let path = "movies/opening/video.m1v";
    fixture.write(&format!("base/{path}"), b"original");
    fixture.write(&format!("replacement/{path}"), b"replacement");
    for (base, replacement) in fixture.layered_sources("replacement")? {
        let origin = replacement.origin();
        let library = Library::from_sources(base, &[("replacement".into(), replacement)])?;
        let mut snapshot = library.snapshot();
        let mut stream = snapshot.open_stream(path)?;
        let mut prefix = [0; 2];
        stream.read_exact(&mut prefix)?;
        assert_eq!(&prefix, b"re");
        assert_eq!(read_all(snapshot.open_stream(path)?)?, b"replacement");
        assert_eq!(read_all(stream)?, b"placement");
        assert!(snapshot.read(path, 2).is_err());
        assert_eq!(&*snapshot.read(path, 64)?, b"replacement");
        assert!(snapshot.read(path, 2).is_err());
        assert_eq!(library.provenance(path, "$").unwrap().origin, origin);
        assert!(snapshot.read_optional("missing.bin", 64)?.is_none());
        assert!(snapshot.read("missing.bin", 64).is_err());
        assert!(snapshot.open_stream(DESCRIPTOR).is_err());
    }
    fixture.write(&format!("replacement/{DESCRIPTOR}"), b"{}");
    assert!(fixture.open(&["replacement"]).is_err());
    Ok(())
}

#[test]
fn equipment_mapping_preserves_item_keys_and_nonvisual_choices() -> Result<()> {
    use crate::{battle_model::document, items};
    let fixture = Fixture::new();
    fixture.publish(
        "base",
        "bindings/items.jsonc",
        json!({"777":"items/sword","778":"items/shield","367":"items/plain"}),
    );
    for name in ["sword", "shield"] {
        let model = format!("meshes/equipment/{name}");
        fixture.documents(
            "base",
            json!({
                (format!("{model}/equipment.jsonc")): {"parts":{}},
                (format!("items/{name}/item.jsonc")): {"category":name, "model":model}
            }),
        );
    }
    fixture.publish(
        "base",
        "items/plain/item.jsonc",
        json!({"category":"utility"}),
    );
    let library = fixture.open(&[])?;
    let mut snapshot = library.snapshot();
    let item = |snapshot: &mut Snapshot, id| -> Result<items::Entry> {
        let key = snapshot.library().native_key::<items::Entry>(id)?;
        snapshot.capture_resource(&key)
    };
    let diagnostics = Diagnostics::new(true);
    let sword = item(&mut snapshot, 777)?;
    let shield = item(&mut snapshot, 778)?;
    assert_ne!(sword.category.index(), shield.category.index());
    for selected in [&sword, &shield] {
        let model = selected.model.as_ref().unwrap();
        let weapon = document::capture_equipment(&mut snapshot, model, &diagnostics, &|| false)?;
        assert!(weapon.parts.is_empty());
    }
    assert!(item(&mut snapshot, 367)?.model.is_none());
    assert!(item(&mut snapshot, 0).is_err());
    fixture.publish(
        "redirect",
        "items/sword/item.jsonc",
        json!({"category":"sword"}),
    );
    assert!(
        item(&mut fixture.open(&["redirect"])?.snapshot(), 777)?
            .model
            .is_none()
    );
    assert!(item(&mut snapshot, 777)?.model.is_some());
    Ok(())
}

#[test]
fn automatic_mods_require_six_digits_and_sort_by_priority_then_name() -> Result<()> {
    let fixture = Fixture::new();
    let directory = fixture.path("mods");
    assert!(discover_mods(&directory)?.is_empty());
    fixture.write("base/data.txt", b"base");
    for (name, value) in [
        ("999999-last", b"last".as_slice()),
        ("000000-first", b"fixes"),
        ("000001-gamecube-augmentation", b"artwork"),
        ("000020-b", b"b"),
        ("000020-a", b"a"),
    ] {
        init_mod(&directory.join(name))?;
        fixture.write(&format!("mods/{name}/data.txt"), value);
    }
    fixture.write("mods/000010-pack.zip", b"uninstalled");
    assert!(Source::directory(&directory.join("000010-pack.zip")).is_err());
    fixture.write("mods/README.txt", b"instructions");
    fixture.write("mods/unfinished/data.txt", b"unpublished");
    fixture.write("mods/000020-b/screenshots/battle.png", b"screenshot");
    fixture.write("mods/.resonance-arte-building/data.txt", b"not published");
    let mods = discover_mods(&directory)?;
    assert_eq!(
        mods.iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "000000-first",
            "000001-gamecube-augmentation",
            "000020-a",
            "000020-b",
            "999999-last"
        ]
    );
    let library = Library::open_paths(&fixture.path("base"), &mods)?;
    assert_eq!(&*library.snapshot().read("data.txt", 64)?, b"last");
    for path in [MANIFEST, "README.md", "screenshots/battle.png"] {
        assert!(!library.contains_key(path));
    }
    let dev = fixture.path("last");
    init_mod(&dev)?;
    let selected = select_mods(&directory, std::slice::from_ref(&dev))?;
    assert_eq!(selected.len(), mods.len());
    assert_eq!(selected.last(), Some(&dev));
    let mut incompatible = Manifest::new("last", "Last", "Development copy.");
    incompatible.resonance = ">9999".parse()?;
    fs::write(dev.join(MANIFEST), serde_json::to_vec(&incompatible)?)?;
    let invalid = Library::open_paths(&fixture.path("base"), &selected);
    expect_failure(invalid, &["requires Resonance"]);
    for name in ["12345-short", "abcdef-invalid", "123456xname"] {
        let path = directory.join(name);
        fs::create_dir(&path)?;
        fs::write(path.join(MANIFEST), b"{}")?;
        assert!(discover_mods(&directory).is_err(), "accepted {name}");
        fs::remove_file(path.join(MANIFEST))?;
        fs::remove_dir(path)?;
    }
    Ok(())
}

#[test]
fn runtime_reuse_copies_requested_bytes_without_retaining_a_scene() -> Result<()> {
    let fixture = Fixture::new();
    fixture.write("base/shared.bin", b"shared");
    fixture.write("base/unique.bin", b"unique");
    let library = fixture.open(&[])?;
    let mut first = library.snapshot();
    let shared = first.read("shared.bin", 64)?;
    let unique = Arc::downgrade(&first.read("unique.bin", 64)?);
    let first = Arc::new(prepare(first, false)?);
    let owner = Arc::downgrade(&first);
    let mut second = library.snapshot();
    second.reuse(first.clone())?;
    assert!(Arc::ptr_eq(&shared, &second.read("shared.bin", 64)?));
    assert!(second.read("shared.bin", 1).is_err());
    let second = prepare(second, false)?;
    drop(first);
    assert!(
        owner.upgrade().is_none(),
        "destination retained the source scene owner"
    );
    assert!(
        unique.upgrade().is_none(),
        "unrequested source data survived eviction"
    );
    assert!(!second.contains_key("unique.bin"));
    fixture.write("base/shared.bin", b"edited");
    assert_eq!(&*library.snapshot().read("shared.bin", 64)?, b"edited");
    assert_eq!(&*second.read("shared.bin")?, b"shared");
    Ok(())
}

#[test]
fn scenario_diffs_compose_on_reentry_and_validate_the_resulting_assets() -> Result<()> {
    let fixture = Fixture::new();
    let script = "fields/trail/scenario.sym";
    let patch = format!("{script}.patch");
    let source = "script scenario;\nevents { entry entry; }\npub task entry() {\n    native::audio_command(1);\n    end;\n}\n";
    fixture.write(&format!("base/{script}"), source.as_bytes());
    for name in ["duel", "remix"] {
        fixture.publish(
            "songs",
            &format!("audio/music/{name}/music.jsonc"),
            json!({"file":format!("audio/music/{name}/music.flac")}),
        );
    }
    let edit = |layer, from: &str, to: &str| {
        let scenario =
            |selector| source.replace("audio_command(1)", &format!("audio_command({selector})"));
        fixture.diff(layer, script, &scenario(from), &scenario(to));
    };
    let duel = r#""audio/music/duel""#;
    let remix = r#""audio/music/remix""#;
    edit("songs", "1", duel);
    edit("override", duel, remix);
    let library = fixture.open(&["songs", "override"])?;
    let prepare = || crate::scenario::capture_program(&mut library.snapshot(), script, &|| false);
    let first = prepare()?;
    assert_eq!(first.assets()[0].kind, "music");
    assert_eq!(first.assets()[0].path, "audio/music/remix");
    assert!(crate::scenario::capture(&mut library.snapshot(), script, &|| false).is_err());
    edit("override", duel, "2");
    assert!(prepare()?.assets().is_empty());
    assert_eq!(first.assets()[0].path, "audio/music/remix");
    edit("override", duel, r#""fields/trail""#);
    expect_failure(prepare(), &["invalid music asset"]);
    edit("override", "1", remix);
    expect_failure(prepare(), &[&patch]);
    fixture.write(&format!("replacement/{script}"), source.as_bytes());
    let replaced = fixture.open(&["songs", "override", "replacement"])?;
    assert_eq!(&*replaced.snapshot().read(script, 4096)?, source.as_bytes());
    fixture.write(&format!("replacement/{patch}"), b"ambiguous");
    assert!(fixture.open(&["replacement"]).is_err());
    Ok(())
}
