//! Current typed observations. Canonical metadata copies belong to external evidence.
use anyhow::{Context, Result, ensure};
use resonance_content::{
    self as content,
    battle_action::EnemyEvent,
    battle_enemy::document as enemy,
    diagnostics::Diagnostics,
    library::{Library, Snapshot},
    preparation::JSON_LIMIT,
    prepared::Files,
    resources::{NativeBindings, Resource},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};
use symphonia_script::schema::{AssetSchema, Graph};

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Domain {
    Techniques,
    Formations,
    World,
    Unison,
    Items,
    Monsters,
}
#[derive(Clone, Copy, clap::ValueEnum)]
pub enum EntryKind {
    Effects,
    Scene,
    Model,
    Arena,
}

fn normalized<T: AssetSchema + Serialize + ?Sized>(value: &T) -> Result<Value> {
    normalized_as::<T>(value)
}

fn normalized_as<T: AssetSchema + ?Sized>(value: impl Serialize) -> Result<Value> {
    let mut graph = Graph::default();
    let root = graph.register::<T>();
    graph
        .normalize(root, serde_json::to_value(value)?)
        .map_err(anyhow::Error::msg)
}
fn bindings<T: Resource>(snapshot: &mut Snapshot, path: &str) -> Result<Value> {
    Ok(serde_json::to_value(
        snapshot.document::<NativeBindings<T>>(path)?,
    )?)
}
fn catalogue<T: Resource>(snapshot: &mut Snapshot) -> Result<Value> {
    let catalogue = snapshot.catalogue::<T>()?.clone();
    let mut entries = serde_json::Map::new();
    for (key, _) in catalogue.iter() {
        entries.insert(
            key.to_string(),
            snapshot.json(&key.entry_path(), JSON_LIMIT)?,
        );
    }
    Ok(Value::Object(entries))
}
pub(super) fn inputs(root: &Path) -> Result<BTreeMap<String, Value>> {
    fn walk(path: &Path, result: &mut BTreeMap<String, Value>) -> Result<()> {
        let kind = fs::symlink_metadata(path)?.file_type();
        ensure!(
            !kind.is_symlink(),
            "symbolic links are unsupported: {}",
            path.display()
        );
        if kind.is_dir() {
            for entry in fs::read_dir(path)? {
                walk(&entry?.path(), result)?;
            }
        } else if path
            .extension()
            .is_some_and(|extension| extension == "jsonc" || extension == "sym")
        {
            ensure!(kind.is_file(), "nonregular metadata input");
            result.insert(
                path.to_string_lossy().into(),
                json!({"path":path,"sha256":super::pair::file_hash(path)?}),
            );
        }
        Ok(())
    }
    let mut result = BTreeMap::new();
    walk(root, &mut result)?;
    Ok(result)
}
pub fn observe(root: &Path, read: impl FnOnce(&mut Snapshot) -> Result<Value>) -> Result<()> {
    let before = inputs(root)?;
    let library = Library::open(root, &[])?;
    let mut snapshot = library.snapshot();
    let mut value = read(&mut snapshot)?;
    ensure!(
        inputs(root)? == before,
        "metadata source generation changed during observation"
    );
    let files = Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?;
    let media = files.bindings().collect::<BTreeMap<_, _>>();
    let mut pins = BTreeMap::new();
    let mut documents = BTreeMap::<_, Value>::new();
    for (name, bytes) in files.iter() {
        // The observer opens only the base layer. Members that share one file
        // need one byte pin and an independent selector pin per public name.
        let path = media
            .get(name)
            .map_or(name.as_str(), |binding| binding.source.as_str());
        if pins.contains_key(path) {
            continue;
        }
        let mut pin = json!({"path":root.join(path),"sha256":super::sha256(bytes)});
        if path.ends_with(".jsonc") {
            if let Some(source) = library.provenance(path, "$") {
                pin["path"] = json!(root.join(source.path));
            }
            pin["text"] = std::str::from_utf8(bytes)?.into();
            documents.insert(
                path,
                content::library::decode(bytes).with_context(|| path.to_owned())?,
            );
        }
        pins.insert(path, pin);
    }
    value["files"] = serde_json::to_value(pins)?;
    value["media"] = serde_json::to_value(&media)?;
    value["documents"] = serde_json::to_value(documents)?;
    value["source_inputs"] = serde_json::to_value(before)?;
    println!("{value}");
    Ok(())
}
pub fn document(snapshot: &mut Snapshot, path: &str) -> Result<Value> {
    if path.contains('#') {
        return Ok(json!({"value":snapshot.resolve(path)?}));
    }
    ensure!(path.ends_with(".jsonc"), "metadata entry must be JSONC");
    content::library::validate_path(path)?;
    if !snapshot.library().contains_key(path) {
        return Ok(json!({"value":null}));
    }
    let value = snapshot.json::<Value>(path, JSON_LIMIT)?;
    if path.ends_with("/sound.jsonc")
        && let Some(source) = value["source"].as_str().or_else(|| value["file"].as_str())
    {
        // Capture the clock or recording selection with the definition.
        snapshot.resolve(source)?;
    }
    Ok(json!({"value":value}))
}
pub fn enemy(snapshot: &mut Snapshot, original: u8) -> Result<Value> {
    let key = snapshot
        .document::<NativeBindings<enemy::Entry>>(enemy::MAPPINGS)?
        .target(u32::from(original))?
        .clone();
    let captured = enemy::capture(snapshot, &key, &Diagnostics::new(true), &|| false)?;
    // Poses use named clips in documents and numeric slots in native observations.
    let motion_slots = captured
        .actions
        .values()
        .filter_map(content::action::Definition::enemy)
        .flat_map(|track| track.events())
        .filter_map(|(_, event)| match event {
            EnemyEvent::Pose(pose) | EnemyEvent::PartialPose { pose, .. } => {
                Some((content::battle_motion::name(pose.clip), pose.clip))
            }
            _ => None,
        })
        .collect::<BTreeMap<_, _>>();
    Ok(json!({
        "entry": key.entry_path(),
        "rules": normalized(&captured.definition)?,
        "actions": normalized_as::<BTreeMap<content::action::Key, content::action::Definition>>(
            captured.actions.iter().collect::<BTreeMap<_, _>>()
        )?,
        "motion_slots": motion_slots,
        "body": captured.artwork.as_ref().map(|artwork| &artwork.source),
        "preview": captured.artwork.as_ref().map(|artwork| &artwork.preview),
    }))
}
pub fn rules(snapshot: &mut Snapshot, domain: Domain) -> Result<Value> {
    Ok(match domain {
        Domain::Techniques => {
            snapshot.capture_catalogue::<content::arte::document::Entry>(&|| false)?;
            snapshot.capture_catalogue::<content::characters::Entry>(&|| false)?;
            snapshot.capture_catalogue::<content::characters::Learning>(&|| false)?;
            let catalogue = content::arte::Catalogue::from_library(snapshot.library())?;
            let mut definitions = BTreeMap::new();
            for (key, entry) in catalogue.entries().iter() {
                let mut rules = normalized(&entry.rules)?;
                rules["element"] = json!(entry.rules.element_index());
                definitions.insert(key, rules);
            }
            json!({"catalogue":{"definitions":definitions, "learning":catalogue.learning()},
                "characters":bindings::<content::characters::Entry>(snapshot,"bindings/characters.jsonc")?,
                "artes":bindings::<content::arte::document::Entry>(snapshot,"bindings/artes.jsonc")?})
        }
        Domain::Formations => {
            let formations =
                snapshot.capture_catalogue::<content::battle_rules::Formation>(&|| false)?;
            let mut records = BTreeMap::new();
            for (key, formation) in formations.iter() {
                let slots = formation.slots()?;
                let resources: Vec<_> = slots
                    .resources
                    .iter()
                    .map(|(enemy, hidden)| {
                        json!({
                            "enemy":enemy, "hidden_name":hidden
                        })
                    })
                    .collect();
                let actors: Vec<_> = slots.actors.iter().map(|(slot, actor)| json!({
                    "resource":slot, "variant":actor.variant, "texture_variant":actor.texture_variant,
                    "weapon_variant":actor.weapon_variant, "position":actor.position,
                    "unsupported_reason":actor.unsupported_reason
                })).collect();
                records.insert(
                    key,
                    json!({"settings":formation.settings(),"resources":resources,"actors":actors}),
                );
            }
            let pools =
                snapshot.capture_catalogue::<content::battle_rules::FormationPool>(&|| false)?;
            json!({"records":records,"pools":pools.iter().collect::<BTreeMap<_, _>>(),
                "formations":bindings::<content::battle_rules::Formation>(snapshot,"bindings/formations.jsonc")?,
                "enemies":bindings::<enemy::Entry>(snapshot,enemy::MAPPINGS)?})
        }
        Domain::World => {
            let world = snapshot.capture_resource(&content::resources::Key::<
                content::overworld::document::Definition,
            >::new("world")?)?;
            let encounters: content::overworld::EncounterTables =
                snapshot.json(&world.encounters, content::preparation::JSON_LIMIT)?;
            use content::overworld::{Terrain, World};
            let worlds = [
                (World::Sylvarant, false, "sylvarant"),
                (World::TetheAlla, false, "tethe_alla"),
                (World::TetheAlla, true, "tethe_alla_late"),
            ]
            .map(|(world, later, kind)| {
                let continent = encounters.definition().continent(world);
                let mut names = Vec::new();
                for (name, region) in &continent.regions {
                    let id = usize::from(region.id);
                    if names.len() <= id {
                        names.resize(id + 1, None);
                    }
                    names[id] = Some(name);
                }
                let areas: Vec<_> = names
                    .iter()
                    .enumerate()
                    .map(|(id, name)| {
                        name.as_ref().map(|_| {
                            let groups = Terrain::ALL.map(|terrain| {
                                encounters
                                    .groups(world, later, id as u8, terrain)
                                    .expect("occupied encounter region")
                                    .pair()
                            });
                            json!({"encounter_groups": groups})
                        })
                    })
                    .collect();
                json!({"kind":kind, "area_names":names, "areas":areas,
                    "arena_by_terrain":continent.arenas})
            });
            json!({"entry":world.encounters,"worlds":worlds,
                "arenas":bindings::<content::battle_stage::document::Definition>(snapshot,content::battle_stage::document::MAPPINGS)?})
        }
        Domain::Unison => {
            json!({"unison":normalized(snapshot.document::<content::battle_rules::Unison>(content::battle_unison::PATH)?)?,
            "matching":bindings::<content::arte::document::Entry>(snapshot,content::battle_rules::UNISON_MATCHING)?})
        }
        Domain::Items => json!({"items":catalogue::<content::items::Entry>(snapshot)?}),
        Domain::Monsters => {
            json!({"monsters":catalogue::<content::monster::Monster>(snapshot)?,
            "bindings":bindings::<content::monster::Monster>(snapshot,content::monster::BINDINGS)?})
        }
    })
}
fn entry_key<T: Resource>(path: &str) -> Result<content::resources::Key<T>> {
    content::resources::Key::new(
        path.strip_suffix(T::ENTRY)
            .and_then(|path| path.strip_suffix('/'))
            .context("wrong conventional entry filename")?,
    )
}
fn bank_value(bank: content::battle_effect::SourceBank) -> Result<Value> {
    Ok(json!({"programs":bank.programs,"actors":normalized(&bank.actors)?,"art":bank.art}))
}
pub fn entry(snapshot: &mut Snapshot, kind: EntryKind, path: &str) -> Result<Value> {
    let diagnostics = Diagnostics::new(true);
    let value = match kind {
        EntryKind::Effects => {
            let bank =
                content::battle_effect::document::capture(snapshot, path, &diagnostics, &|| false)?;
            bank_value(bank)?
        }
        EntryKind::Scene => {
            let key = entry_key::<content::battle_scene::document::Definition>(path)?;
            let (scene, bank) =
                content::battle_scene::document::capture(snapshot, &key, &diagnostics, &|| false)?;
            json!({"scene":scene,"effects":bank.map(bank_value).transpose()?})
        }
        EntryKind::Model => {
            let key = entry_key::<content::model_preview::ModelPreview>(path)?;
            let mut model = snapshot.capture_resource(&key)?;
            content::model_preview::document::prepare(&mut model, snapshot)?;
            normalized(&model)?
        }
        EntryKind::Arena => {
            let key = entry_key::<content::battle_stage::document::Definition>(path)?;
            normalized(&snapshot.capture_resource(&key)?)?
        }
    };
    Ok(json!({"value":value}))
}
