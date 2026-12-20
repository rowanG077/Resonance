//! Real on-disk layers for admission, preparation and publication tests.
//! Each open reads the current inventory. A retained library or snapshot is
//! deliberately never refreshed by a subsequent edit.
use super::*;

pub(crate) fn installed_root() -> Result<PathBuf> {
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(PathBuf::from)
        .context("set RESONANCE_TEST_ASSETS")
}

#[track_caller]
pub(crate) fn expect_failure<T>(result: Result<T>, fragments: &[&str]) {
    observe_error("operation", result, fragments)
}

#[track_caller]
pub(crate) fn observe_error<T, E: fmt::Display>(
    scope: impl fmt::Display,
    result: Result<T, E>,
    fragments: &[&str],
) {
    let Err(error) = result else {
        panic!("{scope} succeeded, expected rejection mentioning {fragments:?}")
    };
    let message = format!("{error:#}");
    for fragment in fragments {
        assert!(
            message.contains(fragment),
            "{scope} missing {fragment:?} in {message}"
        );
    }
}

pub(crate) fn prepare(snapshot: Snapshot, strict: bool) -> Result<Files> {
    Ok(Files::from_snapshot(snapshot)?.with_diagnostics(Diagnostics::new(strict)))
}

pub(in crate::library) fn read_all(mut stream: impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(feature = "media-export")]
#[derive(Clone, Copy)]
pub(in crate::library) enum Destination<'a> {
    Write(&'a Path, &'a str),
    Reject(&'a Path),
    Conflict(&'a Path, &'a str),
}

impl Snapshot<'_> {
    #[track_caller]
    pub(crate) fn verify(
        &mut self,
        path: &str,
        limit: usize,
        expected: impl AsRef<[u8]>,
    ) -> Result<()> {
        assert_eq!(&*self.read(path, limit)?, expected.as_ref(), "{path}");
        Ok(())
    }

    #[track_caller]
    pub(in crate::library) fn verify_shared(
        &mut self,
        path: &str,
        limit: usize,
        expected: &Arc<[u8]>,
    ) -> Result<()> {
        assert!(
            Arc::ptr_eq(&self.read(path, limit)?, expected),
            "copied {path}"
        );
        Ok(())
    }
}

pub(crate) struct Fixture(pub(crate) tempfile::TempDir);

impl Fixture {
    pub(crate) fn new() -> Self {
        let fixture = Self(tempfile::tempdir().unwrap());
        fixture.base(
            DESCRIPTOR,
            Descriptor {
                version: VERSION,
                game: GAME.into(),
            },
        );
        fixture
    }

    pub(crate) fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    pub(crate) fn packages<const N: usize>(&self, names: [&str; N]) -> Result<[PathBuf; N]> {
        let paths = names.map(|name| self.path(name));
        for path in &paths {
            init_mod(path)?;
        }
        Ok(paths)
    }

    pub(crate) fn write(&self, relative: &str, bytes: impl AsRef<[u8]>) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// Raw and encoded files share the same layer-relative addressing.
    pub(crate) fn put(&self, layer: &str, path: &str, bytes: impl AsRef<[u8]>) {
        self.write(&format!("{layer}/{path}"), bytes);
    }

    pub(crate) fn publish(&self, layer: &str, path: &str, document: impl Serialize) {
        self.put(layer, path, serde_json::to_vec(&document).unwrap());
    }

    /// Reopen the current selection on each edit. Validation and reference
    /// checking must see the same typed document as a gameplay caller.
    pub(crate) fn row<T: Resource + Clone>(&self, key: &Key<T>) -> Result<T> {
        self.open(&[])?.entry(key).cloned()
    }
    pub(crate) fn replace<T: Resource>(&self, key: &Key<T>, row: &T) {
        self.base(&key.entry_path(), row);
    }

    pub(crate) fn base(&self, path: &str, document: impl Serialize) {
        self.publish("base", path, document);
    }

    /// Reopen manifest-bearing packages, including all normal compatibility checks.
    pub(crate) fn open_packages(&self, packages: &[PathBuf]) -> Result<Library> {
        Library::open_paths(&self.path("base"), packages)
    }

    pub(crate) fn localized(
        &self,
        packages: &[PathBuf],
        text: &str,
        audio: &str,
    ) -> Result<Library> {
        Library::open_paths_with_languages(&self.path("base"), packages, text, audio)
    }

    pub(crate) fn snapshot(&self, mods: &[&str]) -> Result<Snapshot<'static>> {
        Ok(self.open(mods)?.snapshot())
    }

    /// Keep the compiler, schema and VM in the loop even for a one-field edit.
    pub(crate) fn patch(&self, layer: &str, path: &str, kind: &str, body: &str) {
        let source = format!(
            "script assets; use assets::{kind}; use std;\npub fn patch(original: {kind}) -> {kind} {{\n{body}\n}}"
        );
        self.put(layer, path, source);
    }

    pub(crate) fn change(&self, layer: &str, path: &str, kind: &str, changes: &str) {
        self.patch(
            layer,
            path,
            kind,
            &format!("let mut value = original;\n{changes}\nreturn value;"),
        );
    }

    pub(crate) fn overlay(&self, layer: &str, changes: &str) {
        let body = format!("let mut library = original;\n{changes}\nreturn library;");
        self.patch(layer, "overlay.sym", "Library", &body);
    }

    pub(crate) fn diff(&self, layer: &str, path: &str, before: &str, after: &str) {
        let change = diffy::create_patch(before, after);
        self.put(layer, &format!("{path}.patch"), change.to_string());
    }

    #[track_caller]
    pub(crate) fn rejects(&self, layers: &[&str], fragments: &[&str]) {
        observe_error(
            format_args!("layers {layers:?}"),
            self.open(layers),
            fragments,
        );
    }

    /// Replace a single document and reopen just that layer over the live base.
    pub(crate) fn admit(
        &self,
        layer: &str,
        path: &str,
        document: impl Serialize,
    ) -> Result<Library> {
        self.publish(layer, path, document);
        self.open((layer != "base").then_some(layer).as_slice())
    }

    /// A valid library may still lack playback files. Require admission to
    /// succeed before checking the stricter publication diagnostic.
    #[track_caller]
    pub(super) fn missing_media(&self, layers: &[&str], fragments: &[&str]) -> Result<()> {
        observe_error(
            format_args!("check media {layers:?}"),
            self.open(layers)?.check_media_references(),
            fragments,
        );
        Ok(())
    }

    #[cfg(feature = "media-export")]
    #[track_caller]
    pub(in crate::library) fn destinations(
        &self,
        mods: &[PathBuf],
        name: &str,
        cases: &[Destination<'_>],
    ) -> Result<()> {
        use Destination::*;
        let asset = editable::Asset::open(&self.path("base"), mods, name)?;
        for &case in cases {
            match case {
                Write(root, path) => {
                    assert_eq!(asset.destination(root)?, root.join(path), "{name}")
                }
                Reject(root) => assert!(
                    asset.destination(root).is_err(),
                    "accepted {name} in {root:?}"
                ),
                Conflict(root, reason) => {
                    let error = asset.destination(root).unwrap_err();
                    assert!(
                        error.to_string().contains(reason),
                        "{name} in {root:?} expected {reason:?}, got {error}"
                    );
                }
            }
        }
        Ok(())
    }

    #[cfg(feature = "media-export")]
    pub(super) fn check_packages(&self, mods: &[PathBuf], all: bool) -> Result<Vec<String>> {
        let mut selections = Vec::new();
        editable::check_mods(&self.path("base"), mods, all, |library| {
            selections.push(format!(
                "{}/{}",
                library.language(),
                library.audio_language()
            ));
            Ok(())
        })?;
        Ok(selections)
    }

    pub(super) fn layered_sources(
        &self,
        layer: &str,
    ) -> Result<impl Iterator<Item = (Source, Source)>> {
        Ok(self.sources("base")?.into_iter().zip(self.sources(layer)?))
    }

    fn sources(&self, layer: &str) -> Result<[Source; 2]> {
        let root = self.path(layer);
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

    pub(crate) fn files(&self, diagnostics: Diagnostics) -> Result<Files> {
        Ok(Files::from_snapshot(self.open(&[])?.snapshot())?.with_diagnostics(diagnostics))
    }

    pub(super) fn field_bindings(&self, layer: &str, ids: &[(u32, &str)]) {
        let values: BTreeMap<_, _> = ids
            .iter()
            .map(|(id, name)| (*id, format!("fields/{name}")))
            .collect();
        self.publish(layer, FIELDS, values);
    }

    pub(crate) fn sound(&self, layer: &str, name: &str, sound: Value) {
        self.publish(layer, &format!("audio/sounds/{name}/sound.jsonc"), sound);
    }

    pub(crate) fn voice(&self, layer: &str, name: &str, source: impl Serialize) {
        self.sound(layer, name, json!({"kind":"voice","source":source}));
    }

    pub(crate) fn field(&self, layer: &str, name: &str) {
        let root = format!("fields/{name}");
        self.publish(
            layer,
            &format!("{root}/field.jsonc"),
            json!({
                "script":format!("{root}/scenario.sym"),
                "scene":format!("{root}/scene.jsonc"),
                "actors":format!("{root}/actors.jsonc")
            }),
        );
    }

    /// The files and the original selectors are independent. In particular,
    /// replacing just the binding table must leave the field files inherited.
    pub(super) fn fields(&self, fields: &[(u32, &str)]) {
        for &(_, name) in fields {
            self.field("base", name);
        }
        self.field_bindings("base", fields);
    }

    pub(crate) fn enemy(&self, name: &str) -> Result<Value> {
        let preview = format!("models/previews/{name}");
        let monster = format!("monsters/{name}");
        let action = format!("battle/artes/{name}");
        crate::check::install! { self, "base";
            format!("{preview}/model.jsonc") => json {
                "parts":[{"resource":0,"mesh":"body.glb","textures":[],"materials":[]}]
            };
            format!("{monster}/monster.jsonc") => json {
                "number":1,"name":name,"location":"test","category":"unknown","unseen_count_group":0,
                "statistics":[{"hp":1,"tp":0,"initial_hp":0,"initial_tp":0,"attack":1,"thrust":0,
                    "defense":0,"intelligence":0,"accuracy":0,"evasion":0,"luck":0,"level":1,"experience":0,"gald":0}],
                "drops":[null,null],"drop_chances":[0,0],"grade":0,"steal":null,"steal_chance":0,
                "attack_element":null,"preview":preview
            };
            format!("{action}/action.jsonc") => json {
                "execution":{"kind":"martial","duration":20,"recovery":1,"events":[]}
            };
        }
        let mut rules = serde_json::to_value(crate::battle_enemy::rules::tests::fixture()?)?;
        for row in rules["actions"]["rows"].as_array_mut().unwrap() {
            row["execution"] = action.clone().into();
        }
        let entry = json!({"monster":monster,"rules":rules});
        self.base(&format!("battle/enemies/{name}/enemy.jsonc"), &entry);
        Ok(entry)
    }

    pub(crate) fn menu(&self) -> Result<()> {
        use crate::{grade, menu_data, strategy};

        self.field("base", "start");
        let gems: Vec<_> = (1..=5).map(|i| format!("items/gem-{i}")).collect();
        for key in &gems {
            self.base(&format!("{key}/item.jsonc"), json!({"category":"utility"}));
        }
        let effects: BTreeMap<_, _> = menu_data::MealEffect::ALL
            .map(|effect| (effect, "Effect"))
            .into();
        crate::check::install! { self, "base";
            "characters/lloyd/character.jsonc" => json {"name":"Lloyd","growth":{},
                "initial":{"costume":"costumes/lloyd/default","title":"titles/lloyd/default","stats":{"hp":1}}};
            "titles/lloyd/default/title.jsonc" => json {"character":"characters/lloyd"};
            "costumes/lloyd/default/costume.jsonc" => json {"character":"characters/lloyd"};
            crate::session::PARTY_RULES => json {"experience":[0,0],"initial":{
                "start_field":"fields/start","new_game_plus_field":"fields/start","start_position":[0,0,0],
                "start_heading":0,"members":["characters/lloyd"],"formation":["characters/lloyd"],
                "leader":"characters/lloyd","chef":"characters/lloyd"}};
            crate::ex_skills::PATH => json {"gem_items":gems,"labels":{},"activation_labels":{}};
            "ex-skills/test/skill.jsonc" => json {"text":{"name":"Test","description":"Description"}};
            crate::foraging::PATH => json {"pools":{},"fields":{}};
            crate::cooking::PATH => json {"preferences":{},"bonus_skill":null,"affinity_owner":null,
                "labels":{},"effect_names":effects};
            menu_data::CRAFTING_PATH => json {"labels":{"heading":"Craft","confirmation":"Craft?",
                "yes":"Yes","no":"No","missing_materials":"Missing","inventory_full":"Full"}};
            menu_data::WORLD_MAP_PATH => json {"names":["Sylvarant","Tethe'alla"],"field_locations":{}};
            menu_data::MONSTER_BOOK_PATH => json {"labels":{}};
            menu_data::GRADE_SHOP_PATH => json (grade::fixture());
            menu_data::PRESENTATION_PATH => json {"labels":{},
                "items":{"item_categories":[],"inventory_categories":[],"item_group_prompt":"Choose","item_bottle_count":"Count"},
                "status":{"technical_type":"Technical","strike_type":"Strike","conditions":{
                    "poison":"Poison","severe_poison":"Severe poison","paralysis":"Paralysis","petrified":"Petrified",
                    "curse":"Curse","attack_up":"Attack up","attack_down":"Attack down","defense_up":"Defense up",
                    "defense_down":"Defense down","accuracy_up":"Accuracy up","accuracy_down":"Accuracy down",
                    "magic_attack_up":"Magic up","magic_attack_down":"Magic down","magic_defense_up":"Magic defense",
                    "knockout":"Knockout"}}};
        }
        let groups = strategy::STRATEGY_COUNTS.map(|count|
            (0..count).map(|i|json!({"text":{"name":format!("Choice {i}"),"description":["Description"]}})).collect::<Vec<_>>());
        self.base(strategy::PATH,json!({
            "groups":groups,"group_labels":["action","skill_magic","position"],
            "positions":["front","front","front","front","front","front"],"default_position":"front",
            "presets":vec![json!({"name":"Preset","default":[0,0,0]});3],
            "keyboard":"ABCDEFGHIJ".repeat(9),
            "keys":[" "," "," ","Right","Left","Delete","Confirm","Cancel","Initial"],"labels":{}
        }));
        Ok(())
    }

    pub(crate) fn open(&self, names: &[&str]) -> Result<Library> {
        Library::open(
            &self.path("base"),
            &names
                .iter()
                .map(|name| Mod {
                    name: (*name).into(),
                    root: self.path(name),
                })
                .collect::<Vec<_>>(),
        )
    }
}
