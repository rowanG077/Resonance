use super::*;
mod metadata;
mod music;
mod skits;
mod textures;
mod victories;

#[test]
fn scenes_share_startup_inputs_but_cannot_retain_other_scenes() -> Result<()> {
    use crate::{diagnostics::Diagnostics, prepared::Files};
    let fixture = Fixture::new();
    fixture.write("base/common.bin", b"common");
    fixture.write("base/field-a.bin", b"field a");
    let library = fixture.open(&[])?;
    let mut snapshot = library.snapshot();
    let common_bytes = snapshot.read("common.bin", 64)?;
    let common = Files::from_snapshot(snapshot, || false, Diagnostics::default())?;

    let mut snapshot = library.snapshot_with(&common)?;
    assert!(Arc::ptr_eq(
        &common_bytes,
        &snapshot.read("common.bin", 64)?
    ));
    let field_bytes = snapshot.read("field-a.bin", 64)?;
    let field_weak = Arc::downgrade(&field_bytes);
    drop(field_bytes);
    let first = Files::from_snapshot(snapshot, || false, Diagnostics::default())?;
    assert!(
        library.snapshot_with(&first).is_err(),
        "scene inheritance would defeat eviction"
    );
    let second = Files::from_snapshot(
        library.snapshot_with(&common)?,
        || false,
        Diagnostics::default(),
    )?;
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
    use crate::{diagnostics::Diagnostics, prepared::Files};
    let fixture = Fixture::new();
    fixture.write("base/a.bin", b"a");
    fixture.write("base/z.bin", b"z");
    fixture.write("base/m.bin", b"m");
    let library = fixture.open(&[])?;
    let mut snapshot = library.snapshot();
    snapshot.read("a.bin", 64)?;
    snapshot.read("z.bin", 64)?;
    let common = Files::from_snapshot(snapshot, || false, Diagnostics::default())?;
    let mut snapshot = library.snapshot_with(&common)?;
    snapshot.read("m.bin", 64)?;
    let original = Files::from_snapshot(snapshot, || false, Diagnostics::default())?;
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
    use serde_json::json;
    let fixture = Fixture::new();
    let key = enemies::Key::new("battle/enemies/test")?;
    let path = key.entry_path();
    let mesh = resonance_asset_writer::gltf::pack_glb(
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
    assert_eq!(
        read(&mut modified.snapshot(), &strict)?
            .definition
            .guard_recovery_bonus,
        7
    );
    edited["artwork"]["attachment_nodes"]["0"] = "missing".into();
    fixture.publish("mod", &path, edited.clone());
    // An explicitly selected malformed body is fatal in both diagnostic modes.
    for diagnostics in [Diagnostics::default(), Diagnostics::new(true)] {
        assert!(read(&mut fixture.open(&["mod"])?.snapshot(), &diagnostics).is_err());
    }
    assert_eq!(
        read(&mut modified.snapshot(), &strict)?
            .definition
            .guard_recovery_bonus,
        7
    );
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
    let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
    assert!(error.contains("battle/artes/missing"), "{error}");
    fixture.write(&format!("mod/{path}"), b"invalid JSON");
    assert!(fixture.open(&["mod"]).is_err());
    Ok(())
}

pub(crate) struct Fixture(pub(crate) tempfile::TempDir);

impl Fixture {
    pub(crate) fn new() -> Self {
        let fixture = Self(tempfile::tempdir().unwrap());
        fixture.write(
            &format!("base/{DESCRIPTOR}"),
            &serde_json::to_vec(&Descriptor {
                version: VERSION,
                game: GAME.into(),
            })
            .unwrap(),
        );
        fixture
    }

    pub(crate) fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.0.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// Write one ordinary source document in its selected layer.
    pub(crate) fn publish(&self, layer: &str, path: &str, document: serde_json::Value) {
        self.write(
            &format!("{layer}/{path}"),
            &serde_json::to_vec(&document).unwrap(),
        );
    }

    fn layered_sources(&self, layer: &str) -> Result<impl Iterator<Item = (Source, Source)>> {
        Ok(self.sources("base")?.into_iter().zip(self.sources(layer)?))
    }

    fn sources(&self, layer: &str) -> Result<[Source; 2]> {
        let root = self.0.path().join(layer);
        let directory = Source::directory(&root)?;
        let mut files = BTreeMap::new();
        directory.visit_entries(|path, is_directory| {
            if is_directory {
                return Ok(());
            }
            let bytes: Arc<[u8]> = fs::read(root.join(path))?.into();
            files.insert(path.into(), bytes);
            Ok(())
        })?;
        Ok([directory, Source::memory(layer, files)?])
    }

    pub(crate) fn files(
        &self,
        diagnostics: crate::diagnostics::Diagnostics,
    ) -> Result<crate::prepared::Files> {
        let library = self.open(&[])?;
        let snapshot = library.metadata_snapshot()?;
        crate::prepared::Files::from_snapshot(snapshot, || false, diagnostics)
    }

    fn field(&self, layer: &str, name: &str) {
        self.publish(
            layer,
            &format!("fields/{name}/field.jsonc"),
            serde_json::json!({
                "script":format!("fields/{name}/scenario.sym"),
                "scene":format!("fields/{name}/scene.jsonc"),
                "actors":format!("fields/{name}/actors.jsonc")
            }),
        );
    }

    pub(crate) fn enemy(&self, name: &str) -> Result<serde_json::Value> {
        use serde_json::json;
        let preview = format!("models/previews/{name}");
        self.publish(
            "base",
            &format!("{preview}/model.jsonc"),
            json!({
            "parts":[{"resource":0,"mesh":"body.glb","textures":[],"materials":[]}]}),
        );
        let monster = format!("monsters/{name}");
        self.publish("base",&format!("{monster}/monster.jsonc"),json!({
            "number":1,"name":name,"location":"test","category":"unknown","unseen_count_group":0,
            "statistics":[{"hp":1,"tp":0,"initial_hp":0,"initial_tp":0,"attack":1,"thrust":0,
                "defense":0,"intelligence":0,"accuracy":0,"evasion":0,"luck":0,"level":1,"experience":0,"gald":0}],
            "drops":[null,null],"drop_chances":[0,0],"grade":0,"steal":null,"steal_chance":0,
            "attack_element":null,"preview":preview}));
        let action = format!("battle/artes/{name}");
        self.publish(
            "base",
            &format!("{action}/action.jsonc"),
            json!({
            "execution":{"kind":"martial","duration":20,"recovery":1,"events":[]}}),
        );
        let mut rules = serde_json::to_value(crate::battle_enemy::rules::tests::fixture()?)?;
        for row in rules["actions"]["rows"].as_array_mut().unwrap() {
            row["execution"] = action.clone().into();
        }
        let entry = json!({"monster":monster,"rules":rules});
        self.publish(
            "base",
            &format!("battle/enemies/{name}/enemy.jsonc"),
            entry.clone(),
        );
        Ok(entry)
    }

    pub(crate) fn menu(&self) -> Result<()> {
        use crate::{grade, menu_data, strategy};
        use serde_json::json;
        self.field("base", "start");
        self.publish("base","characters/lloyd/character.jsonc",json!({"name":"Lloyd","growth":{},
            "initial":{"costume":"costumes/lloyd/default","title":"titles/lloyd/default","stats":{"hp":1}}}));
        self.publish(
            "base",
            "titles/lloyd/default/title.jsonc",
            json!({"character":"characters/lloyd"}),
        );
        self.publish(
            "base",
            "costumes/lloyd/default/costume.jsonc",
            json!({"character":"characters/lloyd"}),
        );
        self.publish("base",crate::session::PARTY_RULES,json!({"experience":[0,0],"initial":{
            "start_field":"fields/start","new_game_plus_field":"fields/start","start_position":[0,0,0],
            "start_heading":0,"members":["characters/lloyd"],"formation":["characters/lloyd"],
            "leader":"characters/lloyd","chef":"characters/lloyd"}}));
        let gems: Vec<_> = (1..=5).map(|i| format!("items/gem-{i}")).collect();
        for key in &gems {
            self.publish(
                "base",
                &format!("{key}/item.jsonc"),
                json!({"category":"utility"}),
            );
        }
        self.publish(
            "base",
            crate::ex_skills::PATH,
            json!({"gem_items":gems,"labels":{},"activation_labels":{}}),
        );
        self.publish(
            "base",
            "ex-skills/test/skill.jsonc",
            json!({"text":{"name":"Test","description":"Description"}}),
        );
        self.publish(
            "base",
            crate::foraging::PATH,
            json!({"pools":{},"fields":{}}),
        );
        let effects: BTreeMap<_, _> = menu_data::MealEffect::ALL
            .into_iter()
            .map(|effect| (effect, json!("Effect")))
            .collect();
        self.publish(
            "base",
            crate::cooking::PATH,
            json!({"preferences":{},"bonus_skill":null,"affinity_owner":null,
            "labels":{},"effect_names":effects}),
        );
        self.publish(
            "base",
            menu_data::CRAFTING_PATH,
            json!({"labels":{"heading":"Craft","confirmation":"Craft?",
            "yes":"Yes","no":"No","missing_materials":"Missing","inventory_full":"Full"}}),
        );
        self.publish("base",menu_data::WORLD_MAP_PATH,json!({"names":{"sylvarant":"Sylvarant","tethe_alla":"Tethe'alla"},"field_locations":{}}));
        self.publish("base", menu_data::MONSTER_BOOK_PATH, json!({"labels":{}}));
        self.publish("base",menu_data::PRESENTATION_PATH,json!({"labels":{},
            "items":{"item_categories":[],"inventory_categories":[],"item_group_prompt":"Choose","item_bottle_count":"Count"},
            "status":{"technical_type":"Technical","strike_type":"Strike","conditions":{
                "poison":"Poison","severe_poison":"Severe poison","paralysis":"Paralysis","petrified":"Petrified",
                "curse":"Curse","attack_up":"Attack up","attack_down":"Attack down","defense_up":"Defense up",
                "defense_down":"Defense down","accuracy_up":"Accuracy up","accuracy_down":"Accuracy down",
                "magic_attack_up":"Magic up","magic_attack_down":"Magic down","magic_defense_up":"Magic defense",
                "knockout":"Knockout"}}}));
        self.publish(
            "base",
            menu_data::GRADE_SHOP_PATH,
            serde_json::to_value(grade::fixture())?,
        );
        let mut groups = serde_json::Map::new();
        for (name, count) in [("action", 9), ("skill_magic", 9), ("position", 7)] {
            let options:Vec<_>=(0..count).map(|i|{
                let mut value=json!({"name":format!("choice-{i}"),"text":{"name":format!("Choice {i}"),"description":["Description"]}});
                if name=="position" && i>0 {value["lane"]=json!("front");} value
            }).collect();
            groups.insert(name.into(), json!({"name":name,"options":options}));
        }
        self.publish("base",strategy::PATH,json!({"groups":groups,"default_position":"front",
            "presets":vec![json!({"name":"Preset","default":{"action":"choice-0","skill_magic":"choice-0","position":"choice-0"}});3],
            "keyboard":{"rows":vec!["ABCDEFGHIJ";9],"actions":{"move_right":"Right","move_left":"Left",
                "delete":"Delete","confirm":"Confirm","cancel":"Cancel","initial":"Initial"}},"labels":{}}));
        Ok(())
    }

    pub(crate) fn open(&self, names: &[&str]) -> Result<Library> {
        Library::open(
            &self.0.path().join("base"),
            &names
                .iter()
                .map(|name| Mod {
                    name: (*name).into(),
                    root: self.0.path().join(name),
                })
                .collect::<Vec<_>>(),
        )
    }
}

#[test]
fn game_identity_is_semantic_and_source_metadata_is_rejected() -> Result<()> {
    let fixture = Fixture::new();
    let library = fixture.open(&[])?;
    assert_eq!(library.descriptor().game, GAME);
    for invalid in [
        serde_json::json!({"version": VERSION - 1, "game": GAME}),
        serde_json::json!({"version": VERSION, "game": "GQSEAF"}),
        serde_json::json!({"version": VERSION, "game": GAME, "revision": 0}),
        serde_json::json!({"version": VERSION, "game": GAME, "platform": "steam"}),
    ] {
        fixture.write(
            &format!("base/{DESCRIPTOR}"),
            &serde_json::to_vec(&invalid)?,
        );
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
        fixture.publish(
            layer,
            FIELDS,
            serde_json::json!({
            "1":format!("fields/{first}"),"2":"fields/second"}),
        );
    }
    let mods = [
        fixture.0.path().join("one/translation"),
        fixture.0.path().join("two/translation"),
    ];
    for path in &mods {
        init_mod(path)?;
    }
    let base = fixture.0.path().join("base");
    assert!(
        Library::open_paths(&base, &mods).is_err(),
        "duplicate package name"
    );
    let corrected = Manifest::new("correction", "Correction", "Correct the translation.");
    fs::write(mods[1].join(MANIFEST), serde_json::to_vec(&corrected)?)?;
    let library = Library::open_paths(&base, &mods)?;
    let mut snapshot = library.snapshot();
    assert_eq!(snapshot.field(1)?, "fields/corrected/field.jsonc");
    assert_eq!(snapshot.field(2)?, "fields/second/field.jsonc");
    assert_eq!(
        Library::open_paths(
            &fixture.0.path().join("base"),
            &[mods[1].clone(), mods[0].clone()]
        )?
        .snapshot()
        .field(1)?,
        "fields/translated/field.jsonc"
    );
    assert!(
        Library::open_paths(
            &fixture.0.path().join("base"),
            &[mods[0].clone(), mods[0].clone()]
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn battle_pool_selection_and_worker_keep_one_effective_formation_table() -> Result<()> {
    use crate::battle_rules;
    use serde_json::json;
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
    fixture.publish(
        "base",
        &pool.entry_path(),
        json!({"choices":[{"formation":wolves,"weight":1}]}),
    );
    fixture.publish(
        "mod",
        &pool.entry_path(),
        json!({"choices":[{"formation":boars,"weight":1}]}),
    );
    let library = fixture.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    let selected = snapshot.resource(&pool)?.select(0)?;
    assert_eq!(selected, boars);
    fixture.publish(
        "mod",
        &boars.entry_path(),
        json!({"actors":[{"enemy":"battle/enemies/bear"}]}),
    );
    fixture.publish(
        "mod",
        &pool.entry_path(),
        json!({"choices":[{"formation":wolves,"weight":1}]}),
    );
    assert_eq!(snapshot.resource(&pool)?.select(0)?, selected);
    assert_eq!(
        snapshot.resource(&selected)?.actors[0].enemy.as_str(),
        "battle/enemies/boar"
    );
    let held = crate::prepared::Files::from_snapshot(
        snapshot,
        || false,
        crate::diagnostics::Diagnostics::new(true),
    )?;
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
    assert!(
        fixture
            .open(&[])?
            .snapshot()
            .read_optional(path, 1024)?
            .is_some()
    );
    fixture.write("mod/world/optional.bin", b"mod root");
    let modified = fixture.open(&["mod"])?;
    let mut snapshot = modified.snapshot();
    assert_eq!(&*snapshot.read_optional(path, 1024)?.unwrap(), b"mod root");
    fs::remove_file(fixture.0.path().join("mod/world/optional.bin"))?;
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
    fixture.write(&format!("base/{script}"), common.trim_end().as_bytes());
    fixture.write("base/ui/sign.bin", b"base");
    fixture.write("base/localization/english/ui/sign.bin", b"Shop");
    let messages = |text: &str| format!("messages32 {{\n    line_0000 = u\"{text}\\0\";\n}}\n");
    let english = "localization/english/fields/village/scenario.messages";
    fixture.write(&format!("base/{english}"), messages("Hello").as_bytes());
    let french = "localization/french/fields/village/scenario.messages";
    fixture.write(&format!("base/{french}"), messages("Bonjour").as_bytes());
    fixture.write(&format!("mod/{french}"), messages("Salut").as_bytes());
    fixture.write(&format!("mod/{script}.patch"), b"--- a/scenario.sym\n+++ b/scenario.sym\n@@ -5 +5 @@\n-    line_0000 = u\"Salut\\0\";\n+    line_0000 = u\"Coucou\\0\";\n");
    let base = fixture.0.path().join("base");
    let mods = [fixture.0.path().join("mod")];
    init_mod(&mods[0])?;
    init_mod(&fixture.0.path().join("other"))?;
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
    let expected = format!("{common}{}", messages("Hello"));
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
        format!("{common}{}", messages("Coucou")).as_bytes()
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
    fixture.write(&format!("other/{english}"), messages("Hi").as_bytes());
    let fallback = Library::open_paths_with_languages(
        &base,
        &[fixture.0.path().join("other")],
        "german",
        "english",
    )?
    .snapshot()
    .concurrent();
    // A direct stream and another worker's fallback join share one table.
    let mut table = String::new();
    fallback
        .view()
        .open_stream(english)?
        .read_to_string(&mut table)?;
    fixture.write(&format!("other/{english}"), messages("Changed").as_bytes());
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
        format!("{}task unexpected() {{ end; }}\n", messages("Salut")).as_bytes(),
    );
    // The completed capture still owns the validated table before the script
    // patch. A new preparation must reopen it even when inheriting other files.
    assert_eq!(&*snapshot.read(french, 128)?, messages("Salut").as_bytes());
    let seed = Arc::new(crate::prepared::Files::from_snapshot(
        snapshot,
        || false,
        Default::default(),
    )?);
    let mut next = selected.snapshot_with(&seed)?;
    next.reuse(seed)?;
    assert!(next.read(french, 128).is_err());
    assert!(next.read(script, 128).is_err());
    #[cfg(feature = "media-export")]
    {
        // The script diff works in English, but fails with the base French table.
        let source = format!("{common}{}", messages("Changed"));
        let patch = diffy::create_patch(&source, &source.replace("Changed", "Hey")).to_string();
        fixture.write(&format!("other/{script}.patch"), patch.as_bytes());
        let error =
            editable::check_mods(&base, &[fixture.0.path().join("other")], false, |_| Ok(()))
                .unwrap_err();
        let error = format!("{error:#}");
        assert!(
            error.contains("french") && error.contains(script),
            "{error}"
        );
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
    input.publish(
        "base",
        "items/gel/item.jsonc",
        serde_json::json!({"category":"gel"}),
    );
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
        let key = crate::items::Key::new("items/gel")?;
        assert_eq!(
            library.catalogue::<crate::items::Entry>()?.get(&key)?.price,
            250
        );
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
    let key = crate::items::Key::new("items/gel")?;
    assert_eq!(
        input
            .open(&["patch"])?
            .catalogue::<crate::items::Entry>()?
            .get(&key)?
            .price,
        999
    );
    let later = b"script library; pub fn price() -> u32 { return 750; }";
    input.write("later/scripts/shared.sym", later);
    let library = input.open(&["patch", "later"])?;
    assert_eq!(
        library.catalogue::<crate::items::Entry>()?.get(&key)?.price,
        999
    );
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
        let error = format!(
            "{:#}",
            Library::from_sources(base, &[("mod".into(), modification)]).unwrap_err()
        );
        assert!(error.contains("case-conflicting content paths"), "{error}");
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
    use crate::{diagnostics::Diagnostics, prepared::Files};
    let fixture = Fixture::new();
    fixture.write("base/fields/iselia/dialogue.txt", br#"["original"]"#);
    fixture.write("base/fields/iselia/wall.png", b"unchanged image");
    let library = fixture.open(&[])?;
    let mut snapshot = library.snapshot();
    snapshot.read("fields/iselia/dialogue.txt", 4096)?;
    snapshot.read("fields/iselia/wall.png", 4096)?;
    fixture.write("base/fields/iselia/dialogue.txt", br#"["edited"]"#);

    let first = Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?;
    assert_eq!(
        &*first.read("fields/iselia/dialogue.txt")?,
        br#"["original"]"#
    );
    let mut snapshot = library.snapshot();
    snapshot.read("fields/iselia/dialogue.txt", 4096)?;
    snapshot.read("fields/iselia/wall.png", 4096)?;
    let second = Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?;
    assert_eq!(
        &*second.read("fields/iselia/dialogue.txt")?,
        br#"["edited"]"#
    );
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
    fixture.publish(
        "base",
        FIELDS,
        serde_json::json!({"1":"fields/iselia-1","2":"fields/triet"}),
    );
    fixture.write("base/fields/iselia-1/dialogue.txt", b"original dialogue");
    fixture.write(
        "dialogue/fields/iselia-1/dialogue.txt",
        b"replacement dialogue",
    );
    fixture.write(
        "world/bindings/fields.patch.sym",
        br#"script assets; use assets::FieldBindings;
        pub fn patch(original: FieldBindings) -> FieldBindings {
            let mut result = original; result[2] = "fields/alternate";
            result[3] = "fields/new-room"; return result;
        }"#,
    );
    let mut snapshot = fixture.open(&["dialogue", "world"])?.snapshot();
    assert_eq!(snapshot.field(1)?, "fields/iselia-1/field.jsonc");
    assert_eq!(snapshot.field(2)?, "fields/alternate/field.jsonc");
    assert_eq!(snapshot.field(3)?, "fields/new-room/field.jsonc");
    let path = "fields/iselia-1/dialogue.txt";
    assert_eq!(&*snapshot.read(path, 4096)?, b"replacement dialogue");
    let bindings = snapshot
        .document::<crate::resources::NativeBindings<crate::field::document::Definition>>(FIELDS)?;
    assert_eq!(bindings.iter().count(), 3);
    assert!(
        snapshot
            .overrides()
            .iter()
            .any(|row| row.path == FIELDS && row.replacement == "world")
    );
    assert!(
        snapshot
            .overrides()
            .iter()
            .any(|row| row.path == path && row.replacement == "dialogue")
    );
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
        fixture.publish(
            layer,
            FIELDS,
            serde_json::json!({"1":format!("fields/{target}")}),
        );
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
    let prepare =
        |snapshot| crate::prepared::Files::from_snapshot(snapshot, || false, Default::default());
    let mut startup = library.snapshot();
    startup.open_stream("data/rules.bin")?;
    let startup = prepare(startup)?;
    for stream_first in [false, true] {
        let mut inherited = library.snapshot_with(&startup)?;
        if stream_first {
            inherited.open_stream("data/rules.bin")?;
        }
        assert_eq!(&*inherited.read("data/rules.bin", 64)?, b"three");
        assert_eq!(inherited.overrides(), startup.overrides());
    }
    let mut scene = prepare(library.snapshot())?;
    let captured = prepare(snapshot)?;
    scene.extend(&captured)?;
    assert_eq!(scene.overrides(), captured.overrides());
    scene.extend(&captured)?;
    assert_eq!(scene.overrides(), captured.overrides());
    let mut reversed = fixture.open(&["last", "first"])?.snapshot();
    assert_eq!(reversed.field(1)?, "fields/two/field.jsonc");
    assert_eq!(&*reversed.read("data/rules.bin", 4096)?, b"two");
    let incompatible = prepare(reversed)?;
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
    fixture.publish("base", FIELDS, serde_json::json!({"1":"fields/iselia"}));
    fixture.write("base/scripts/start.sym", b"before");
    let library = fixture.open(&[])?;
    let mut first = library.snapshot();
    let original = first.read("scripts/start.sym", 64)?;
    assert_eq!(first.field(1)?, "fields/iselia/field.jsonc");
    fixture.write("base/scripts/start.sym", b"after");
    fixture.publish("base", FIELDS, serde_json::json!({"1":"fields/triet"}));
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
    fixture.publish(
        "base",
        "bindings/sounds.jsonc",
        serde_json::json!({"12":"audio/sounds/church/bell"}),
    );
    fixture.publish(
        "base",
        "bindings/voices.jsonc",
        serde_json::json!({"12":"audio/sounds/forest/bird"}),
    );
    fixture.publish(
        "base",
        "audio/sounds/church/bell/sound.jsonc",
        serde_json::json!({"kind":"effect","file":"bell.flac"}),
    );
    fixture.publish(
        "base",
        "audio/sounds/forest/bird/sound.jsonc",
        serde_json::json!({"kind":"voice","source":"bird.flac"}),
    );
    let library = fixture.open(&[])?;
    assert_eq!(
        library.native_asset("sound", 12)?.key,
        "audio/sounds/church/bell"
    );
    assert_eq!(
        library.native_asset("voice", 12)?.key,
        "audio/sounds/forest/bird"
    );
    fixture.publish(
        "mod",
        "bindings/voices.jsonc",
        serde_json::json!({"12":"audio/sounds/forest/missing"}),
    );
    let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
    assert!(
        error.contains("bindings/voices.jsonc") && error.contains("audio/sounds/forest/missing"),
        "{error}"
    );
    Ok(())
}

#[test]
fn malformed_override_does_not_fall_back_and_no_legacy_layout_is_guessed() -> Result<()> {
    let fixture = Fixture::new();
    fixture.field("base", "iselia");
    fixture.publish("base", FIELDS, serde_json::json!({"1":"fields/iselia"}));
    fixture.write("broken/bindings/fields.jsonc", b"malformed JSON");
    let error = format!("{:#}", fixture.open(&["broken"]).unwrap_err());
    assert!(error.contains(FIELDS), "{error}");
    fixture.publish("broken", FIELDS, serde_json::json!({"1":"../outside"}));
    let error = format!("{:#}", fixture.open(&["broken"]).unwrap_err());
    assert!(error.contains("outside"), "{error}");
    fixture.write("whole/bindings/fields.jsonc", br#"{"1":"fields/iselia"}"#);
    fixture.write("whole/bindings/fields.patch.sym", b"script assets;");
    let error = format!("{:#}", fixture.open(&["whole"]).unwrap_err());
    assert!(error.contains("supplies both"), "{error}");
    fixture.publish(
        "base",
        DESCRIPTOR,
        serde_json::json!({"version":VERSION+1,"game":GAME}),
    );
    assert!(fixture.open(&[]).is_err());
    fs::remove_file(fixture.0.path().join("base").join(DESCRIPTOR))?;
    assert!(fixture.open(&[]).is_err());
    Ok(())
}

#[test]
fn streams_use_mod_selection_and_metadata_cannot_be_overridden() -> Result<()> {
    let fixture = Fixture::new();
    fixture.write("base/movies/opening/video.m1v", b"original");
    fixture.write("replacement/movies/opening/video.m1v", b"replacement");
    for (base, replacement) in fixture.layered_sources("replacement")? {
        let origin = replacement.origin();
        let library = Library::from_sources(base, &[("replacement".into(), replacement)])?;
        let mut snapshot = library.snapshot();
        let mut bytes = Vec::new();
        let mut stream = snapshot.open_stream("movies/opening/video.m1v")?;
        let mut prefix = [0; 2];
        stream.read_exact(&mut prefix)?;
        assert_eq!(&prefix, b"re");
        snapshot
            .open_stream("movies/opening/video.m1v")?
            .read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"replacement");
        bytes.clear();
        stream.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"placement");
        assert!(snapshot.read("movies/opening/video.m1v", 2).is_err());
        assert_eq!(
            &*snapshot.read("movies/opening/video.m1v", 64)?,
            b"replacement"
        );
        assert!(snapshot.read("movies/opening/video.m1v", 2).is_err());
        assert_eq!(
            library
                .provenance("movies/opening/video.m1v", "$")
                .unwrap()
                .origin,
            origin
        );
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
    use serde_json::json;
    let fixture = Fixture::new();
    fixture.publish(
        "base",
        "bindings/items.jsonc",
        json!({"777":"items/sword","778":"items/shield","367":"items/plain"}),
    );
    for (name, category) in [("sword", "sword"), ("shield", "shield")] {
        fixture.publish(
            "base",
            &format!("meshes/equipment/{name}/equipment.jsonc"),
            json!({"parts":{}}),
        );
        fixture.publish(
            "base",
            &format!("items/{name}/item.jsonc"),
            json!({"category":category,
            "model":format!("meshes/equipment/{name}")}),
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
    let diagnostics = crate::diagnostics::Diagnostics::new(true);
    let sword = item(&mut snapshot, 777)?;
    let shield = item(&mut snapshot, 778)?;
    assert_ne!(sword.category.index(), shield.category.index());
    for selected in [&sword, &shield] {
        assert!(
            document::capture_equipment(
                &mut snapshot,
                selected.model.as_ref().unwrap(),
                &diagnostics,
                &|| false
            )?
            .parts
            .is_empty()
        );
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
    let directory = fixture.0.path().join("mods");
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
    let library = Library::open_paths(&fixture.0.path().join("base"), &mods)?;
    assert_eq!(&*library.snapshot().read("data.txt", 64)?, b"last");
    for path in [MANIFEST, "README.md", "screenshots/battle.png"] {
        assert!(!library.contains_key(path));
    }
    let dev = fixture.0.path().join("last");
    init_mod(&dev)?;
    let selected = select_mods(&directory, std::slice::from_ref(&dev))?;
    assert_eq!(selected.len(), mods.len());
    assert_eq!(selected.last(), Some(&dev));
    let mut incompatible = Manifest::new("last", "Last", "Development copy.");
    incompatible.resonance = ">9999".parse()?;
    fs::write(dev.join(MANIFEST), serde_json::to_vec(&incompatible)?)?;
    let error = Library::open_paths(&fixture.0.path().join("base"), &selected).unwrap_err();
    assert!(format!("{error:#}").contains("requires Resonance"));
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
    use crate::{diagnostics::Diagnostics, prepared::Files};
    let fixture = Fixture::new();
    fixture.write("base/shared.bin", b"shared");
    fixture.write("base/unique.bin", b"unique");
    let library = fixture.open(&[])?;
    let mut first = library.snapshot();
    let shared = first.read("shared.bin", 64)?;
    let unique = Arc::downgrade(&first.read("unique.bin", 64)?);
    let first = Arc::new(Files::from_snapshot(
        first,
        || false,
        Diagnostics::default(),
    )?);
    let owner = Arc::downgrade(&first);
    let mut second = library.snapshot();
    second.reuse(first.clone())?;
    assert!(Arc::ptr_eq(&shared, &second.read("shared.bin", 64)?));
    assert!(second.read("shared.bin", 1).is_err());
    let second = Files::from_snapshot(second, || false, Diagnostics::default())?;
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
            serde_json::json!({"file":format!("audio/music/{name}/music.flac")}),
        );
    }
    let edit = |layer: &str, from: &str, to: &str| {
        let diff = format!(
            "--- a/{script}\n+++ b/{script}\n@@ -3,3 +3,3 @@\n pub task entry() {{\n-    native::audio_command({from});\n+    native::audio_command({to});\n     end;\n"
        );
        fixture.write(&format!("{layer}/{patch}"), diff.as_bytes());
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
    assert!(format!("{:#}", prepare().err().unwrap()).contains("invalid music asset"));
    edit("override", "1", remix);
    assert!(format!("{:#}", prepare().err().unwrap()).contains(&patch));
    fixture.write(&format!("replacement/{script}"), source.as_bytes());
    let replaced = fixture.open(&["songs", "override", "replacement"])?;
    assert_eq!(&*replaced.snapshot().read(script, 4096)?, source.as_bytes());
    fixture.write(&format!("replacement/{patch}"), b"ambiguous");
    assert!(fixture.open(&["replacement"]).is_err());
    Ok(())
}
