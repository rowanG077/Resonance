//! Real on-disk layers for admission, preparation and publication tests.
//! Each open reads the current inventory. A retained library or snapshot is
//! deliberately never refreshed by a subsequent edit.
use super::*;

#[track_caller]
pub(super) fn expect_failure<T>(result: Result<T>, fragments: &[&str]) {
    observe_error("operation", result, fragments)
}

#[track_caller]
fn observe_error<T>(scope: impl fmt::Display, result: Result<T>, fragments: &[&str]) {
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

pub(in crate::library) fn prepare(snapshot: Snapshot, strict: bool) -> Result<Files> {
    Files::from_snapshot(snapshot, || false, Diagnostics::new(strict))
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

pub(crate) struct Fixture(pub(crate) tempfile::TempDir);

impl Fixture {
    pub(crate) fn new() -> Self {
        let fixture = Self(tempfile::tempdir().unwrap());
        let descriptor = Descriptor {
            version: VERSION,
            game: GAME.into(),
        };
        fixture.write(
            &format!("base/{DESCRIPTOR}"),
            serde_json::to_vec(&descriptor).unwrap(),
        );
        fixture
    }

    pub(in crate::library) fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    pub(in crate::library) fn packages<const N: usize>(
        &self,
        names: [&str; N],
    ) -> Result<[PathBuf; N]> {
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

    pub(crate) fn publish(&self, layer: &str, path: &str, document: Value) {
        self.write(
            &format!("{layer}/{path}"),
            serde_json::to_vec(&document).unwrap(),
        );
    }

    /// A set of ordinary documents, each with its own file and provenance.
    pub(in crate::library) fn documents(&self, layer: &str, files: Value) {
        let Value::Object(files) = files else {
            panic!("expected a path to document map")
        };
        for (path, document) in files {
            self.publish(layer, &path, document);
        }
    }

    /// Keep the compiler, schema and VM in the loop even for a one-field edit.
    pub(in crate::library) fn patch(&self, layer: &str, path: &str, kind: &str, body: &str) {
        let source = format!(
            "script assets; use assets::{kind}; use std;\npub fn patch(original: {kind}) -> {kind} {{\n{body}\n}}"
        );
        self.write(&format!("{layer}/{path}"), source);
    }

    pub(in crate::library) fn overlay(&self, layer: &str, changes: &str) {
        let body = format!("let mut library = original;\n{changes}\nreturn library;");
        self.patch(layer, "overlay.sym", "Library", &body);
    }

    pub(super) fn diff(&self, layer: &str, path: &str, before: &str, after: &str) {
        let change = diffy::create_patch(before, after);
        self.write(&format!("{layer}/{path}.patch"), change.to_string());
    }

    #[track_caller]
    pub(crate) fn rejects(&self, layers: &[&str], fragments: &[&str]) {
        observe_error(
            format_args!("layers {layers:?}"),
            self.open(layers),
            fragments,
        );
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
        let library = self.open(&[])?;
        let snapshot = library.metadata_snapshot()?;
        Files::from_snapshot(snapshot, || false, diagnostics)
    }

    pub(super) fn field_bindings(&self, layer: &str, ids: &[(u32, &str)]) {
        let values: BTreeMap<_, _> = ids
            .iter()
            .map(|(id, name)| (*id, format!("fields/{name}")))
            .collect();
        self.publish(layer, FIELDS, json!(values));
    }

    pub(super) fn field(&self, layer: &str, name: &str) {
        self.publish(
            layer,
            &format!("fields/{name}/field.jsonc"),
            json!({
                "script":format!("fields/{name}/scenario.sym"),
                "scene":format!("fields/{name}/scene.jsonc"),
                "actors":format!("fields/{name}/actors.jsonc")
            }),
        );
    }

    pub(crate) fn enemy(&self, name: &str) -> Result<Value> {
        let preview = format!("models/previews/{name}");
        let monster = format!("monsters/{name}");
        let action = format!("battle/artes/{name}");
        self.documents("base", json!({
            (format!("{preview}/model.jsonc")): {
                "parts":[{"resource":0,"mesh":"body.glb","textures":[],"materials":[]}]
            },
            (format!("{monster}/monster.jsonc")): {
                "number":1,"name":name,"location":"test","category":"unknown","unseen_count_group":0,
                "statistics":[{"hp":1,"tp":0,"initial_hp":0,"initial_tp":0,"attack":1,"thrust":0,
                    "defense":0,"intelligence":0,"accuracy":0,"evasion":0,"luck":0,"level":1,"experience":0,"gald":0}],
                "drops":[null,null],"drop_chances":[0,0],"grade":0,"steal":null,"steal_chance":0,
                "attack_element":null,"preview":preview
            },
            (format!("{action}/action.jsonc")): {
                "execution":{"kind":"martial","duration":20,"recovery":1,"events":[]}
            }
        }));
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

        self.field("base", "start");
        let gems: Vec<_> = (1..=5).map(|i| format!("items/gem-{i}")).collect();
        for key in &gems {
            self.publish(
                "base",
                &format!("{key}/item.jsonc"),
                json!({"category":"utility"}),
            );
        }
        let effects: BTreeMap<_, _> = menu_data::MealEffect::ALL
            .map(|effect| (effect, "Effect"))
            .into();
        self.documents("base", json!({
            "characters/lloyd/character.jsonc": {"name":"Lloyd","growth":{},
                "initial":{"costume":"costumes/lloyd/default","title":"titles/lloyd/default","stats":{"hp":1}}},
            "titles/lloyd/default/title.jsonc":{"character":"characters/lloyd"},
            "costumes/lloyd/default/costume.jsonc":{"character":"characters/lloyd"},
            (crate::session::PARTY_RULES): {"experience":[0,0],"initial":{
                "start_field":"fields/start","new_game_plus_field":"fields/start","start_position":[0,0,0],
                "start_heading":0,"members":["characters/lloyd"],"formation":["characters/lloyd"],
                "leader":"characters/lloyd","chef":"characters/lloyd"}},
            (crate::ex_skills::PATH): {"gem_items":gems,"labels":{},"activation_labels":{}},
            "ex-skills/test/skill.jsonc": {"text":{"name":"Test","description":"Description"}},
            (crate::foraging::PATH): {"pools":{},"fields":{}},
            (crate::cooking::PATH): {"preferences":{},"bonus_skill":null,"affinity_owner":null,
                "labels":{},"effect_names":effects},
            (menu_data::CRAFTING_PATH): {"labels":{"heading":"Craft","confirmation":"Craft?",
                "yes":"Yes","no":"No","missing_materials":"Missing","inventory_full":"Full"}},
            (menu_data::WORLD_MAP_PATH): {"names":{"sylvarant":"Sylvarant","tethe_alla":"Tethe'alla"},"field_locations":{}},
            (menu_data::MONSTER_BOOK_PATH): {"labels":{}},
            (menu_data::GRADE_SHOP_PATH): grade::fixture(),
            (menu_data::PRESENTATION_PATH): {"labels":{},
                "items":{"item_categories":[],"inventory_categories":[],"item_group_prompt":"Choose","item_bottle_count":"Count"},
                "status":{"technical_type":"Technical","strike_type":"Strike","conditions":{
                    "poison":"Poison","severe_poison":"Severe poison","paralysis":"Paralysis","petrified":"Petrified",
                    "curse":"Curse","attack_up":"Attack up","attack_down":"Attack down","defense_up":"Defense up",
                    "defense_down":"Defense down","accuracy_up":"Accuracy up","accuracy_down":"Accuracy down",
                    "magic_attack_up":"Magic up","magic_attack_down":"Magic down","magic_defense_up":"Magic defense",
                    "knockout":"Knockout"}}}
        }));
        let mut groups = serde_json::Map::new();
        for (name, count) in ["action", "skill_magic", "position"]
            .into_iter()
            .zip(strategy::STRATEGY_COUNTS)
        {
            let options: Vec<_> = (0..count).map(|i| {
                let mut value=json!({"name":format!("choice-{i}"),"text":{"name":format!("Choice {i}"),"description":["Description"]}});
                if name == "position" && i > 0 { value["lane"] = json!("front"); }
                value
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
