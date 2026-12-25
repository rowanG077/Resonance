use super::*;
use crate::{diagnostics::Diagnostics, prepared::Files};
use serde_json::{Value, json};

mod fixture;
#[cfg(feature = "media-export")]
pub(super) use fixture::Destination;
pub(crate) use fixture::{Fixture, expect_failure, installed_root, observe_error, prepare};
type FieldBindings = crate::resources::NativeBindings<crate::field::document::Definition>;
impl Library {
    fn capture_paths(&self, paths: &[&str]) -> Result<Snapshot<'static>> {
        let mut snapshot = self.snapshot();
        for path in paths {
            snapshot.read(path, 4096)?;
        }
        Ok(snapshot)
    }
}
pub(super) use fixture::read_all;
mod metadata;
mod music;
mod skits;
mod textures;
mod victories;

crate::scenarios! {
    scenes_share_startup_inputs_but_cannot_retain_other_scenes(f = Fixture::new()) {
        {
            f.write("base/common.bin", b"common");
            f.write("base/field-a.bin", b"field a");
            let library = f.open(&[])?;
            let mut snapshot = library.snapshot();
            let bytes = snapshot.read("common.bin", 64)?;
            let common = prepare(snapshot, false)?;
            let mut snapshot = library.snapshot().with_common(&common)?;
            snapshot.verify_shared("common.bin", 64, &bytes)?;
            let field = Arc::downgrade(&snapshot.read("field-a.bin", 64)?);
            let first = prepare(snapshot, false)?;
        } => [library.snapshot().with_common(&first).is_err()];
        {
            let second = prepare(library.snapshot().with_common(&common)?, false)?;
        } => [!second.contains_key("field-a.bin")];
        { drop(first); } => [
            field.upgrade().is_none(),
            Arc::ptr_eq(&bytes, &second.read("common.bin")?)
        ];
        {
            // Inherited bytes keep their limits and namespace. Fresh reads see edits.
            f.write("base/common.bin", b"edited");
            let mut scene = library.snapshot().with_common(&common)?;
            scene.verify("common.bin", 64, b"common")?;
        } => [scene.read("common.bin", 2).is_err()];
        {
            library.snapshot().verify("common.bin", 64, b"edited")?;
        } => [
            f.open(&[])?.snapshot().with_common(&common).is_err(),
            library.clone().snapshot().with_common(&common).is_ok()
        ];
        { f.write("mod/common.bin", b"mod"); } => [
            f.open(&["mod"])?.snapshot().with_common(&common).is_err(),
        ];
    }

    inherited_files_keep_ordered_unique_keys_and_local_editing(f = Fixture::new()) {
        {
            for name in ["a", "z", "m"] {
                f.write(&format!("base/{name}.bin"), name);
            }
            let library = f.open(&[])?;
            let common = prepare(library.capture_paths(&["a.bin", "z.bin"])?, false)?;
            let mut snapshot = library.snapshot().with_common(&common)?;
            snapshot.read("m.bin", 64)?;
            let original = prepare(snapshot, false)?;
            let mut edited = original.clone();
            edited.insert("a.bin".into(), Arc::from(b"edited".as_slice()));
        } => [
            edited.keys().collect::<Vec<_>>() => ["a.bin", "m.bin", "z.bin"],
            edited.len() => 3
        ];
        { edited.remove("z.bin"); } => [
            !edited.contains_key("z.bin"),
            original.contains_key("z.bin") && common.contains_key("z.bin"),
            &*edited.read("a.bin")? => b"edited",
            &*original.read("a.bin")? => b"a"
        ];
        {
            let descriptor = library.snapshot().read(DESCRIPTOR, 4096)?;
            for name in [DESCRIPTOR, "notes.jsonc"] {
                edited.insert(name.into(), Arc::from(b"{}".as_slice()));
            }
            edited.insert(DESCRIPTOR.into(), descriptor);
        } => [edited.library().is_none() && original.library().is_some()];
        { edited.remove("notes.jsonc"); } => [
            edited.library().is_some_and(|owner| owner.same_namespace(&library))
        ];
        { edited.clear(); } => [
            edited.is_empty() && edited.keys().next().is_none(),
            !original.is_empty()
        ];
    }
}

crate::scenarios! {
    setup { let fixture = Fixture::new(); }

    enemy_document_edits_keep_gameplay_required_and_artwork_optional {
        use crate::{battle_enemy::document as enemies, diagnostics::Diagnostics};
        let key = enemies::Key::new("battle/enemies/test")?;
        let path = key.entry_path();
        fixture.write("base/body.glb",crate::check::mesh(&["root"])?);
        let mut original = fixture.enemy("test")?;
        original["artwork"] = json!({"model":"models/previews/test","attachment_nodes":{"0":"root"}});
        fixture.base(&path, &original);
        crate::observe!("enemy document";
            original.get("version").is_none();
            original["rules"].get("version").is_none();
            original.get("effects").is_none();
        );
        let mut retained = fixture.open(&[])?.prepare(Diagnostics::new(true), &|| false);
        let read = |snapshot: &mut Snapshot| {
            enemies::capture(snapshot, &key, &mut Default::default())
        };
        let base = read(&mut retained)?;
        assert_eq!(base.definition.guard_recovery_bonus, 0);
        assert_eq!(base.artwork.unwrap().body.attachments[&0], 0);
        let mut edited = original.clone();
        let publish = |value: &Value| fixture.publish("mod", &path, value);
        edited["rules"]["guard_recovery_bonus"] = 7.into();
        publish(&edited);
        let modified = fixture.open(&["mod"])?;
        let modified_bonus = || {
            read(&mut modified.prepare(Diagnostics::new(true), &|| false))
                .map(|row| row.definition.guard_recovery_bonus)
        };
        assert_eq!(modified_bonus()?, 7);
        edited["artwork"]["attachment_nodes"]["0"] = "missing".into();
        publish(&edited);
        // An explicitly selected malformed body is fatal in both diagnostic modes.
        for diagnostics in [Diagnostics::default(), Diagnostics::new(true)] {
            assert!(read(&mut fixture.open(&["mod"])?.prepare(diagnostics, &|| false)).is_err());
        }
        assert_eq!(modified_bonus()?, 7);
        let old = read(&mut retained)?;
        assert_eq!(old.definition.guard_recovery_bonus, 0);
        assert!(old.artwork.is_some());
        edited["artwork"] = json!({"model":42});
        publish(&edited);
        assert!(fixture.open(&["mod"]).is_err());
        edited.as_object_mut().unwrap().remove("artwork");
        publish(&edited);
        let quiet = Diagnostics::default();
        crate::observe!("optional enemy artwork";
            read(&mut fixture.open(&["mod"])?.prepare(quiet.clone(), &|| false))?.artwork.is_none();
            !quiet.has_errors();
        );
        edited["rules"] = json!({});
        publish(&edited);
        assert!(fixture.open(&["mod"]).is_err());
        edited = original;
        edited["rules"]["actions"]["rows"][0]["execution"] = "battle/artes/missing".into();
        publish(&edited);
        fixture.rejects(&["mod"], &["battle/artes/missing"]);
        fixture.put("mod", &path, b"invalid JSON");
    } => [fixture.open(&["mod"]).is_err()];

    game_identity_is_semantic_and_source_metadata_is_rejected {
        let library = fixture.open(&[])?;
        assert_eq!(library.descriptor().game, GAME);
        for invalid in [
            json!({"version": VERSION - 1, "game": GAME}),
            json!({"version": VERSION, "game": "GQSEAF"}),
            json!({"version": VERSION, "game": GAME, "revision": 0}),
            json!({"version": VERSION, "game": GAME, "platform": "steam"}),
        ] {
            fixture.base(DESCRIPTOR, invalid.clone());
            assert!(fixture.open(&[]).is_err(), "accepted {invalid}");
        }
    }

    directory_selection_preserves_order_and_allows_equal_folder_names {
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
        assert!(
            fixture.open_packages(&mods).is_err(),
            "duplicate package name"
        );
        let corrected = Manifest::new("correction", "Correction", "Correct the translation.");
        fixture.publish("two/translation", MANIFEST, corrected);
        for (order, expected) in [([0, 1], "corrected"), ([1, 0], "translated")] {
            let paths = order.map(|i| mods[i].clone());
            let mut selected = fixture.open_packages(&paths)?.snapshot();
            crate::observe!(expected;
                selected.field(1)? => format!("fields/{expected}/field.jsonc");
                selected.field(2)? => "fields/second/field.jsonc";
            );
        }
        let repeated = [mods[0].clone(), mods[0].clone()];
    } => [fixture.open_packages(&repeated).is_err()];

    battle_pool_selection_and_worker_keep_one_effective_formation_table {
        use crate::battle_rules;
        for name in ["wolf", "boar", "bear"] {
            fixture.enemy(name)?;
        }
        for (name, enemy) in [("wolves", "wolf"), ("boars", "boar")] {
            fixture.base(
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
        crate::observe!("captured encounter pool";
            snapshot.resource(&pool)?.select(0)? => selected;
            snapshot.resource(&selected)?.actors[0].enemy.as_str() => "battle/enemies/boar";
        );
        let held = prepare(snapshot, true)?;
        assert!(held.contains_key(&pool.entry_path()));
        assert!(held.contains_key(&selected.entry_path()));
        assert!(!held.contains_key(&wolves.entry_path()));
        // Metadata is frozen for the whole Library; reopening admits the next generation.
        assert_eq!(library.snapshot().resource(&pool)?.select(0)?, selected);
        let mut current = fixture.snapshot(&["mod"])?;
        crate::observe!("reopened encounter pool";
            current.resource(&pool)?.select(0)? => wolves;
            current.resource(&boars)?.actors[0].enemy.as_str() => "battle/enemies/bear";
        );
    }

    optional_roots_and_layer_selection_remain_pinned_until_restart {
        let path = "world/optional.bin";
        let library = fixture.open(&[])?;
        let mut absent = library.snapshot();
        assert!(absent.read_optional(path, 1024)?.is_none());
        fixture.write("base/world/optional.bin", b"base root");
        assert!(absent.read_optional(path, 1024)?.is_none());
        assert!(absent.read(path, 1024).is_err());
        assert!(library.snapshot().read_optional(path, 1024)?.is_none());
        let mut reopened = fixture.snapshot(&[])?;
        assert!(reopened.read_optional(path, 1024)?.is_some());
        fixture.write("mod/world/optional.bin", b"mod root");
        let modified = fixture.open(&["mod"])?;
        let mut snapshot = modified.snapshot();
        assert_eq!(&*snapshot.read_optional(path, 1024)?.unwrap(), b"mod root");
        fs::remove_file(fixture.path("mod/world/optional.bin"))?;
        snapshot.verify(path, 1024, b"mod root")?;
        crate::observe!("published overrides after replacement";
            modified.snapshot().read_optional(path, 1024).is_err();
            &*fixture.snapshot(&["mod"])?.read(path, 1024)? => b"base root";
            snapshot.read_optional(path, 1).is_err();
            snapshot.overrides().len() => 1;
        );
        assert!(
            snapshot.read_optional("world", 1024).is_err(),
            "a directory is not an absent document"
        );
    }

    localized_scripts_share_code_and_resolve_messages_before_mod_patches {
        let script = "fields/village/scenario.sym";
        let common = "script scenario;\nauxiliary:\n// localized messages\n";
        let messages = |text: &str| format!("messages32 {{\n    line_0000 = u\"{text}\\0\";\n}}\n");
        let english = "localization/english/fields/village/scenario.messages";
        let french = "localization/french/fields/village/scenario.messages";
        fixture.put("base", script, common.trim_end());
        fixture.put("base", "ui/sign.bin", b"base");
        fixture.put("base", "localization/english/ui/sign.bin", b"Shop");
        fixture.put("base", english, messages("Hello"));
        fixture.put("base", french, messages("Bonjour"));
        fixture.put("mod", french, messages("Salut"));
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
            let stream = editable::Asset::open(&base, &[], script)?.reader()?;
            assert_eq!(String::from_utf8(read_all(stream)?)?, common.trim_end());
        }
        fallback.snapshot().verify("ui/sign.bin", 64, b"Shop")?;
        assert_eq!(
            fallback.languages(),
            &[Language::English.into(), Language::French.into()]
        );
        let expected = joined("Hello");
        let mut snapshot = fallback.snapshot();
        assert!(snapshot.read(script, expected.len() - 1).is_err());
        snapshot.verify(script, expected.len(), &expected)?;
        let selected = fixture.localized(&mods, "french", "english")?;
        #[cfg(feature = "media-export")]
        assert!(selected.script_source(script).is_err());
        let capture = selected.snapshot().concurrent();
        capture.view().verify(script, 128, joined("Coucou"))?;
        let mut snapshot = capture.finish()?;
        assert!(!snapshot.contains_key(french));
        let changes = snapshot.overrides();
        assert!(
            changes
                .iter()
                .map(|edit| edit.path.as_str())
                .eq([french, script])
        );
        crate::check::install! { fixture, "other";
            "localization/german/language.jsonc" => bytes(br#"{"label":"Deutsch"}"#);
            english => bytes(messages("Hi"));
        }
        let fallback = fixture
            .localized(&other, "german", "english")?
            .snapshot()
            .concurrent();
        // A direct stream and another worker's fallback join share one table.
        let table = String::from_utf8(read_all(fallback.view().open_stream(english)?)?)?;
        fixture.put("other", english, messages("Changed"));
        let mut fallback = fallback.view();
        let limit = common.len() + table.len();
        assert!(fallback.read(script, limit - 1).is_err());
        fallback.verify(script, 128, format!("{common}{table}"))?;
        assert_eq!(fallback.overrides()[0].path, english);
        assert!(!fallback.contains_key(english));
        fixture.put(
            "mod",
            french,
            format!("{}task unexpected() {{ end; }}\n", messages("Salut")),
        );
        // The completed capture still owns the validated table before the script
        // patch. A new preparation must reopen it even when inheriting other files.
        snapshot.verify(french, 128, messages("Salut"))?;
        let seed = Arc::new(prepare(snapshot, false)?);
        let mut next = selected.snapshot().with_common(&seed)?;
        next.reuse(seed)?;
        assert!(next.read(french, 128).is_err());
        assert!(next.read(script, 128).is_err());
        #[cfg(feature = "media-export")]
        {
            // The script diff works in English, but fails with the base French table.
            fixture.diff("other", script, &joined("Changed"), &joined("Hey"));
            expect_failure(fixture.check_packages(&other, false), &["french", script]);
        }
    }

    namespace_discovery_includes_mod_modules_and_pins_each_preparation {
        fixture.put("base", ".git/odd#name", b"repository state");
        fixture.put("base", "scripts/.editor/draft.sym", b"unfinished");
        fixture.put("base", "scripts/field/memory.sym", b"original");
        fixture.put("mod", "scripts/field/memory.sym", b"edited");
        fixture.put("mod", "scripts/field/custom.sym", b"new module");
        let library = fixture.open(&["mod"])?;
        let mut snapshot = library.snapshot();
        let paths = || library.files_under("scripts").map(Iterator::collect::<Vec<_>>);
        let expected = ["scripts/field/custom.sym", "scripts/field/memory.sym"];
        assert_eq!(paths()?, expected);
        use symphonia_script::compiler::SourceResolver;
        let sources = crate::preparation::scripts(&mut snapshot)?;
        assert_eq!(sources.source("field::memory").unwrap(), "edited");
        assert_eq!(sources.source("field::custom").unwrap(), "new module");
        fixture.write("mod/scripts/later.sym", b"later");
        assert_eq!(paths()?, expected);
        assert_eq!(fixture.open(&["mod"])?.files_under("scripts")?.count(), 3);
        assert!(crate::preparation::scripts(&mut library.prepare(Default::default(), &|| true)).is_err());
        let input = Fixture::new();
        let key = crate::items::Key::new("items/gel")?;
        let price = |library: &Library| -> Result<_> { Ok(library.entry(&key)?.price) };
        input.base("items/gel/item.jsonc", json!({"category":"gel"}));
        let module = |price| format!("script library; pub fn price() -> u32 {{ return {price}; }}");
        let shared = module(250);
        let path = "scripts/shared.sym";
        input.put("base", path, &shared);
        input.write("patch/items/gel/item.patch.sym", b"script assets; use assets::Item; use scripts::shared; pub fn patch(original: Item) -> Item { let mut item = original; item.price = scripts::shared::price(); return item; }");
        for (base, patch) in input.layered_sources("patch")? {
            let origin = patch.origin();
            let directory = matches!(base.origin(), SourceOrigin::Directory(_));
            let library = Library::from_sources(base, &[("patch".into(), patch)])?;
            let edited = module(999);
            input.put("base", path, &edited);
            // The metadata patch already ran. A scene reads the selected live source.
            let expected = if directory { &edited } else { &shared };
            assert_eq!(price(&library)?, 250);
            let mut snapshot = library.snapshot();
            snapshot.verify(path, 4096, expected)?;
            crate::observe!("retained script and patch provenance";
                crate::preparation::scripts(&mut snapshot)?.source("shared") => Some(expected.as_str());
                library.provenance(&key.entry_path(), "$[\"price\"]").unwrap().origin => origin;
            );
        }
        assert_eq!(price(&input.open(&["patch"])?)?, 999);
        let later = module(750);
        input.put("later", path, &later);
        let library = input.open(&["patch", "later"])?;
        assert_eq!(price(&library)?, 999);
        library.snapshot().verify(path, 4096, later)?;
    }

    namespace_discovery_rejects_case_ambiguous_names_and_non_directories {
        fixture.write("base/scripts/field/start.sym", b"base");
        fixture.write("mod/scripts/Field/start.sym", b"mod");
        fixture.write("invalid/scripts", b"not a directory");
        for (layer, reasons) in [
            ("mod", &["case-conflicting content paths"][..]),
            ("invalid", &[]),
        ] {
            for (base, modification) in fixture.layered_sources(layer)? {
                expect_failure(
                    Library::from_sources(base, &[(layer.into(), modification)]),
                    reasons,
                );
            }
        }
        for path in ["../escape", "absolute/../escape", "invalid\\path"] {
            let files = BTreeMap::from([(path.into(), Arc::from(b"invalid".as_slice()))]);
            assert!(Source::memory("invalid", files).is_err(), "{path}");
        }
    }

    captured_resources_reach_runtime_and_new_reads_use_current_bytes {
        let dialogue = "fields/iselia/dialogue.txt";
        let wall = "fields/iselia/wall.png";
        fixture.put("base", dialogue, br#"["original"]"#);
        fixture.put("base", wall, b"unchanged image");
        let library = fixture.open(&[])?;
        let read = || library.capture_paths(&[dialogue, wall]);
        let first = read()?;
        let stopped = first.scoped(Diagnostics::default(), &|| true)?.concurrent();
        let mut view = stopped.view();
        let cached = view.read(wall, 4096).context("optional texture");
        assert!(view.diagnostics().attempt("wall", cached).is_err());
        assert!(!view.diagnostics().has_errors());
        drop(view);
        let first = stopped.finish()?.scoped(Diagnostics::new(true), &|| false)?;
        fixture.put("base", dialogue, br#"["edited"]"#);
    } => [
        &*prepare(first, true)?.read(dialogue)? => br#"["original"]"#,
        &*prepare(read()?, true)?.read(dialogue)? => br#"["edited"]"#,
        Files::from_snapshot(library.prepare(Diagnostics::new(true), &|| true)).is_err(),
    ];
}

#[test]
fn mappings_reject_duplicate_or_ambiguous_ids_and_paths() {
    type Bindings = FieldBindings;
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
    crate::observe!("native binding spelling";
        bindings.target(12).unwrap().as_str() => "fields/iselia";
        bindings.target(99).is_err();
        serde_json::to_string(&bindings).unwrap() => r#"{"0":"fields/triet","12":"fields/iselia"}"#;
    );
}

crate::scenarios! {
    setup { let fixture = Fixture::new(); }

    mod_mapping_owners_rebind_single_ids_and_references_inherit_base_files {
        fixture.fields(&[(1, "iselia-1"), (2, "triet")]);
        fixture.field("base", "alternate");
        fixture.field("world", "new-room");
        let path = "fields/iselia-1/dialogue.txt";
        fixture.put("base", path, b"original dialogue");
        fixture.put("dialogue", path, b"replacement dialogue");
        fixture.change(
            "world",
            "bindings/fields.patch.sym",
            "FieldBindings",
            r#"value[2] = "fields/alternate";
        value[3] = "fields/new-room";"#,
        );
        let mut snapshot = fixture.snapshot(&["dialogue", "world"])?;
        for (id, name) in [(1, "iselia-1"), (2, "alternate"), (3, "new-room")] {
            assert_eq!(snapshot.field(id)?, format!("fields/{name}/field.jsonc"));
        }
        snapshot.verify(path, 4096, b"replacement dialogue")?;
        let bindings = snapshot.document::<FieldBindings>(FIELDS)?;
        assert_eq!(bindings.iter().count(), 3);
        let overrides = snapshot.overrides();
        for (name, layer) in [(FIELDS, "world"), (path, "dialogue")] {
            let found = overrides
                .iter()
                .any(|r| r.path == name && r.replacement == layer);
            assert!(found, "{name} from {layer}");
        }
        let mut base = fixture.snapshot(&[])?;
        base.verify(path, 4096, b"original dialogue")?;
    } => [
        base.field(2)? => "fields/triet/field.jsonc",
        base.field(3).is_err(),
    ];

    later_mod_wins_and_order_is_reported_for_each_conflict {
        const RULES: &str = "data/rules.bin";
        for (layer, target) in [("base", "one"), ("first", "two"), ("last", "three")] {
            fixture.field("base", target);
            fixture.field_bindings(layer, &[(1, target)]);
            fixture.put(layer, RULES, target);
        }
        let library = fixture.open(&["first", "last"])?;
        let mut snapshot = library.snapshot();
        for pass in 0..2 {
            assert_eq!(snapshot.field(1)?, "fields/three/field.jsonc");
            snapshot.document::<FieldBindings>(FIELDS)?;
            snapshot.verify(RULES, 4096, "three")?;
            let chain = snapshot.overrides();
            crate::observe!(format_args!("override chain read {pass}");
                chain.len() => 4;
                chain.iter().filter(|row| row.previous == "first" && row.replacement == "last").count() => 2;
            );
        }
        // A dynamic field request adds its selected files to an already running scene.
        let mut startup = library.snapshot();
        startup.open_stream(RULES)?;
        let startup = prepare(startup, false)?;
        for stream_first in [false, true] {
            let mut inherited = library.snapshot().with_common(&startup)?;
            if stream_first {
                inherited.open_stream(RULES)?;
            }
            inherited.verify(RULES, 64, b"three")?;
            assert_eq!(inherited.overrides(), startup.overrides());
        }
        let mut scene = prepare(library.snapshot(), false)?;
        let captured = prepare(snapshot, false)?;
        for _ in 0..2 {
            scene.extend(&captured)?;
            assert_eq!(scene.overrides(), captured.overrides());
        }
        let mut reversed = fixture.snapshot(&["last", "first"])?;
        assert_eq!(reversed.field(1)?, "fields/two/field.jsonc");
        reversed.verify(RULES, 4096, b"two")?;
        let incompatible = prepare(reversed, false)?;
    } => [
        scene.extend(&incompatible).is_err(),
        &*scene.read(RULES)? => b"three",
        scene.overrides() => captured.overrides(),
    ];

    snapshot_keeps_captured_bytes_and_a_new_snapshot_sees_edits {
        fixture.fields(&[(1, "iselia")]);
        fixture.field("base", "triet");
        fixture.write("base/scripts/start.sym", b"before");
        let library = fixture.open(&[])?;
        let mut first = library.snapshot();
        let original = first.read("scripts/start.sym", 64)?;
        assert_eq!(first.field(1)?, "fields/iselia/field.jsonc");
        fixture.write("base/scripts/start.sym", b"after");
        fixture.field_bindings("base", &[(1, "triet")]);
        first.verify_shared("scripts/start.sym", 64, &original)?;
        assert_eq!(first.field(1)?, "fields/iselia/field.jsonc");
        assert!(first.read("scripts/start.sym", 2).is_err());
        let mut next = library.snapshot();
        next.verify("scripts/start.sym", 64, b"after")?;
    } => [
        next.field(1)? => "fields/iselia/field.jsonc",
        fixture.snapshot(&[])?.field(1)? => "fields/triet/field.jsonc",
    ];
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
    crate::observe!("rejected duplicate selector domain";
        error.to_string() => "duplicate native selector domain voice";
        registry.native_domains["voice"].path => crate::field_audio::document::SPEECH;
    );

    let fixture = Fixture::new();
    let sounds = "bindings/sounds.jsonc";
    let voices = "bindings/voices.jsonc";
    let bell = "audio/sounds/church/bell";
    let bird = "audio/sounds/forest/bird";
    crate::check::install! { fixture, "base";
        sounds => json {"12":bell};
        voices => json {"12":bird};
        format!("{bell}/sound.jsonc") => json {"kind":"effect","file":"bell.flac"};
        format!("{bird}/sound.jsonc") => json {"kind":"voice","source":"bird.flac"};
    }
    let library = fixture.open(&[])?;
    for (domain, name) in [("sound", bell), ("voice", bird)] {
        let sound = library.native_binding::<crate::sound::Definition>(domain, 12)?;
        assert_eq!(sound.unwrap().as_str(), name);
    }
    fixture.base(
        "localization/japanese/bindings/voices.patch.jsonc",
        json!({"13":bird}),
    );
    let dub = fixture.localized(&[], "english", "japanese")?;
    assert_eq!(
        dub.native_binding::<crate::sound::Definition>("voice", 13)?
            .unwrap()
            .as_str(),
        bird
    );
    assert!(
        fixture
            .localized(&[], "japanese", "english")?
            .native_binding::<crate::sound::Definition>("voice", 13)?
            .is_none()
    );
    let missing = "audio/sounds/forest/missing";
    fixture.publish("mod", voices, json!({"12":missing}));
    fixture.rejects(&["mod"], &[voices, missing]);
    Ok(())
}

crate::scenarios! {
    setup { let fixture = Fixture::new(); }

    malformed_override_does_not_fall_back_and_no_legacy_layout_is_guessed {
        fixture.fields(&[(1, "iselia")]);
        fixture.write("broken/bindings/fields.jsonc", b"malformed JSON");
        fixture.rejects(&["broken"], &[FIELDS]);
        fixture.publish("broken", FIELDS, json!({"1":"../outside"}));
        fixture.rejects(&["broken"], &["outside"]);
        fixture.write("whole/bindings/fields.jsonc", br#"{"1":"fields/iselia"}"#);
        fixture.write("whole/bindings/fields.patch.sym", b"script assets;");
        fixture.rejects(&["whole"], &["supplies both"]);
        fixture.base(DESCRIPTOR, json!({"version":VERSION+1,"game":GAME}));
        assert!(fixture.open(&[]).is_err());
        fs::remove_file(fixture.path("base").join(DESCRIPTOR))?;
    } => [fixture.open(&[]).is_err()];

    streams_use_mod_selection_and_metadata_cannot_be_overridden {
        let path = "movies/opening/video.m1v";
        fixture.put("base", path, b"original");
        fixture.put("replacement", path, b"replacement");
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
            snapshot.verify(path, 64, b"replacement")?;
            assert!(snapshot.read(path, 2).is_err());
            assert_eq!(library.provenance(path, "$").unwrap().origin, origin);
            assert!(snapshot.read_optional("missing.bin", 64)?.is_none());
            assert!(snapshot.read("missing.bin", 64).is_err());
            assert!(snapshot.open_stream(DESCRIPTOR).is_err());
        }
        fixture.put("replacement", DESCRIPTOR, b"{}");
    } => [fixture.open(&["replacement"]).is_err()];

    equipment_mapping_preserves_item_keys_and_nonvisual_choices {
        use crate::{battle_model::document, items};
        crate::check::install! { fixture, "base";
            "bindings/items.jsonc" => json {"777":"items/sword","778":"items/shield","367":"items/plain"};
            "items/plain/item.jsonc" => json {"category":"utility"};
        }
        for name in ["sword", "shield"] {
            let model = format!("meshes/equipment/{name}");
            crate::check::install! { fixture, "base";
                format!("{model}/equipment.jsonc") => json {"parts":{}};
                format!("items/{name}/item.jsonc") => json {"category":name, "model":model};
            }
        }
        let library = fixture.open(&[])?;
        let mut snapshot = library.prepare(Diagnostics::new(true), &|| false);
        let item = |snapshot: &mut Snapshot, id| -> Result<items::Entry> {
            let key = snapshot.library().native_key::<items::Entry>(id)?;
            snapshot.capture_resource(&key)
        };
        let sword = item(&mut snapshot, 777)?;
        let shield = item(&mut snapshot, 778)?;
        assert_ne!(sword.category.index(), shield.category.index());
        for selected in [&sword, &shield] {
            let model = selected.model.as_ref().unwrap();
            let weapon = document::capture_equipment(&mut snapshot, model)?;
            assert!(weapon.parts.is_empty());
        }
        assert!(item(&mut snapshot, 367)?.model.is_none());
        assert!(item(&mut snapshot, 0).is_err());
        fixture.publish(
            "redirect",
            "items/sword/item.jsonc",
            json!({"category":"sword"}),
        );
        crate::observe!("equipment mapping after redirect";
            item(&mut fixture.snapshot(&["redirect"])?, 777)?.model.is_none();
            item(&mut snapshot, 777)?.model.is_some();
        );
    }

    automatic_mods_require_six_digits_and_sort_by_priority_then_name {
        let directory = fixture.path("mods");
        assert!(discover_mods(&directory)?.is_empty());
        fixture.write("base/data.txt", b"base");
        let files = [
            ("000000-first", "fixes"),
            ("000001-gamecube-augmentation", "artwork"),
            ("000020-a", "a"),
            ("000020-b", "b"),
            ("999999-last", "last"),
        ];
        for (name, value) in files.into_iter().rev() {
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
        assert_eq!(mods, files.map(|(name, _)| directory.join(name)));
        let library = fixture.open_packages(&mods)?;
        library.snapshot().verify("data.txt", 64, b"last")?;
        for path in [MANIFEST, "README.md", "screenshots/battle.png"] {
            assert!(!library.contains_key(path));
        }
        let [dev] = fixture.packages(["last"])?;
        let selected = select_mods(&directory, std::slice::from_ref(&dev))?;
        assert_eq!(selected.len(), mods.len());
        assert_eq!(selected.last(), Some(&dev));
        let mut incompatible = Manifest::new("last", "Last", "Development copy.");
        incompatible.resonance = ">9999".parse()?;
        fixture.publish("last", MANIFEST, incompatible);
        let invalid = fixture.open_packages(&selected);
        expect_failure(invalid, &["requires Resonance"]);
        for name in ["12345-short", "abcdef-invalid", "123456xname"] {
            let path = directory.join(name);
            fs::create_dir(&path)?;
            fs::write(path.join(MANIFEST), b"{}")?;
            assert!(discover_mods(&directory).is_err(), "accepted {name}");
            fs::remove_file(path.join(MANIFEST))?;
            fs::remove_dir(path)?;
        }
    }

    runtime_reuse_copies_requested_bytes_without_retaining_a_scene {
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
        second.verify_shared("shared.bin", 64, &shared)?;
        assert!(second.read("shared.bin", 1).is_err());
        let second = prepare(second, false)?;
        drop(first);
        crate::observe!("eviction after snapshot reuse";
            owner.upgrade().is_none(), "destination retained the source scene owner";
            unique.upgrade().is_none(), "unrequested source data survived eviction";
            !second.contains_key("unique.bin");
        );
        fixture.write("base/shared.bin", b"edited");
        library.snapshot().verify("shared.bin", 64, b"edited")?;
    } => [&*second.read("shared.bin")? => b"shared"];

    scenario_diffs_compose_on_reentry_and_validate_the_resulting_assets {
        let script = "fields/trail/scenario.sym";
        let patch = format!("{script}.patch");
        let source = "script scenario;\nevents { entry entry; }\npub task entry() {\n    native::audio_command(1);\n    end;\n}\n";
        fixture.put("base", script, source.as_bytes());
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
        let prepare = || crate::scenario::capture_program(&mut library.snapshot(), script);
        let first = prepare()?;
        assert_eq!(first.assets()[0].kind, "music");
        assert_eq!(first.assets()[0].path, "audio/music/remix");
        assert!(crate::scenario::capture(&mut library.snapshot(), script).is_err());
        edit("override", duel, "2");
        assert!(prepare()?.assets().is_empty());
        assert_eq!(first.assets()[0].path, "audio/music/remix");
        edit("override", duel, r#""fields/trail""#);
        expect_failure(prepare(), &["invalid music asset"]);
        edit("override", "1", remix);
        expect_failure(prepare(), &[&patch]);
        fixture.put("replacement", script, source.as_bytes());
        let replaced = fixture.open(&["songs", "override", "replacement"])?;
        replaced.snapshot().verify(script, 4096, source)?;
        fixture.put("replacement", &patch, b"ambiguous");
    } => [fixture.open(&["replacement"]).is_err()];
}
