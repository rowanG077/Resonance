//! Named world authoring roots. Terrain, models and rules have explicit owners;
//! preparation follows current references instead of a persisted file inventory.
use super::*;
use crate::{
    library::Snapshot,
    preparation::{ASSET_LIMIT, JSON_LIMIT},
};
use anyhow::Context;
use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::Arc,
};

pub const PATH: &str = "world/world.jsonc";
pub const ACTORS: &str = "bindings/world-actors.jsonc";
pub const MARKERS: &str = "bindings/world-markers.jsonc";
pub const LOCATIONS: &str = "bindings/world-locations.jsonc";

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub script: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "crate::field_audio::document::Definition::is_empty"
    )]
    pub audio: crate::field_audio::document::Definition,
    pub movement: String,
    pub encounters: String,
    pub continents: BTreeMap<World, String>,
    pub dust: [String; 4],
    pub skies: [ModelKey; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rheairds_item: Option<crate::items::Key>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Continent {
    /// Row-major positions retain their native travel/collision identity.
    pub terrain: Vec<Tile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Tile {
    pub column: u8,
    pub row: u8,
    pub base: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternate: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Terrain {
    pub collision: String,
    pub parts: Vec<crate::ScenePart>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub parts: Vec<crate::ScenePart>,
    /// A selected body may declare a separate seated flight pose and rig.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rider: Option<ModelKey>,
    #[serde(default, skip_serializing_if = "MarkerPresentation::is_plain")]
    pub marker_presentation: MarkerPresentation,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MarkerPresentation {
    #[default]
    Plain,
    Portal,
    FieldPoint,
}
impl MarkerPresentation {
    fn is_plain(&self) -> bool {
        *self == Self::Plain
    }
}

pub type ModelKey = crate::resources::Key<Model>;

impl crate::resources::Resource for Model {
    const FAMILY: &'static str = "world_model";
    const ROOT: &'static str = "world/models";
    const ENTRY: &'static str = "model.jsonc";

    fn validate(&self) -> Result<()> {
        ensure!(
            !self.parts.is_empty(),
            "world model needs at least one GLB part"
        );
        for part in &self.parts {
            part.validate_definition(|_| true)?;
        }
        Ok(())
    }
}

pub mod cinematics;
pub use cinematics::Presentation;

impl Continent {
    pub fn validate(&self, path: &str) -> Result<()> {
        ensure!(
            self.terrain.len() == TILE_COLUMNS * TILE_ROWS,
            "incomplete world terrain in {path}"
        );
        for (index, tile) in self.terrain.iter().enumerate() {
            ensure!(
                TileCoordinate::new(tile.column, tile.row)?.index() == index,
                "unordered world terrain in {path}"
            );
            for reference in std::iter::once(&tile.base).chain(&tile.alternate) {
                crate::library::validate_path(reference)?;
            }
        }
        Ok(())
    }
}

impl Definition {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.continents.len() == 2
                && self.continents.contains_key(&World::Sylvarant)
                && self.continents.contains_key(&World::TetheAlla),
            "both world continents are required"
        );
        for path in [&self.script, &self.movement, &self.encounters]
            .into_iter()
            .chain(&self.messages)
            .chain(&self.dust)
            .chain(self.continents.values())
        {
            crate::library::validate_path(path)?;
        }
        Ok(())
    }
}

impl crate::resources::Resource for Definition {
    const FAMILY: &'static str = "world";
    const ROOT: &'static str = "world";
    const ENTRY: &'static str = "world.jsonc";
    fn validate(&self) -> Result<()> {
        self.validate()
    }
    fn validate_links(
        &self,
        owner: &crate::resources::Key<Self>,
        library: &crate::library::Library,
    ) -> Result<()> {
        self.audio.validate_links(library, &owner.entry_path())
    }
}

pub fn present(snapshot: &mut Snapshot) -> Result<bool> {
    Ok(snapshot.read_optional(PATH, JSON_LIMIT)?.is_some())
}

pub fn capture(
    snapshot: &mut Snapshot,
    cancelled: &impl Fn() -> bool,
) -> Result<(Definition, Package)> {
    ensure!(!cancelled(), "world preparation cancelled");
    let definition =
        snapshot.capture_resource(&crate::resources::Key::<Definition>::new("world")?)?;
    crate::scenario::capture(snapshot, &definition.script, cancelled)?;
    let mut worlds: [Vec<TerrainTile>; 2] = Default::default();
    for (&world, path) in &definition.continents {
        let continent = snapshot.selected_json::<Continent>(path, JSON_LIMIT)?;
        continent.validate(path)?;
        for tile in &continent.terrain {
            ensure!(!cancelled(), "world preparation cancelled");
            worlds[world.index()].push(TerrainTile {
                column: tile.column,
                row: tile.row,
                base: terrain(snapshot, &tile.base, cancelled)?,
                alternate: tile
                    .alternate
                    .as_ref()
                    .map(|path| terrain(snapshot, path, cancelled))
                    .transpose()?,
            });
        }
    }
    let landmarks = Landmarks::from_catalogue(&snapshot.capture_catalogue::<Landmark>(cancelled)?)?;
    let native_actors = snapshot
        .document::<crate::resources::NativeBindings<Model>>(ACTORS)?
        .clone();
    let native_markers = snapshot
        .document::<crate::resources::NativeBindings<Model>>(MARKERS)?
        .clone();
    let mut models = BTreeMap::new();
    capture_models(
        snapshot,
        &mut models,
        native_actors
            .iter()
            .chain(native_markers.iter())
            .map(|(_, key)| key)
            .chain(&definition.skies)
            .chain(landmarks.worlds.iter().flatten().filter_map(
                |location| match &location.marker {
                    Marker::Model(key) => Some(key),
                    _ => None,
                },
            )),
        cancelled,
    )?;
    for path in definition.dust.iter().chain(definition.messages.iter()) {
        snapshot
            .read(path, ASSET_LIMIT)
            .with_context(|| format!("{PATH} refers to {path}"))?;
    }
    let package = Package {
        script: definition.script.clone(),
        messages: definition.messages.clone(),
        movement: Arc::unwrap_or_clone(snapshot.selected_json(&definition.movement, JSON_LIMIT)?),
        encounters: Arc::unwrap_or_clone(
            snapshot.selected_json(&definition.encounters, JSON_LIMIT)?,
        ),
        landmarks,
        worlds,
        visuals: Visuals {
            dust: definition.dust.clone(),
            models,
            native_actors,
            skies: definition.skies.clone(),
            cinematics: BTreeMap::new(),
        },
        rheairds_item: definition.rheairds_item.clone(),
    };
    package.validate_content(|_| true)?;
    ensure!(!cancelled(), "world preparation cancelled");
    Ok((definition, package))
}

/// Capture selected owners through the same namespace and model preparation path.
pub fn model_closure<'a>(
    library: &crate::library::Library,
    keys: impl IntoIterator<Item = &'a ModelKey>,
) -> Result<std::collections::BTreeSet<ModelKey>> {
    let mut pending: Vec<_> = keys.into_iter().cloned().collect();
    let mut selected = std::collections::BTreeSet::new();
    while let Some(key) = pending.pop() {
        if selected.insert(key.clone())
            && let Some(rider) = &library.catalogue::<Model>()?.get(&key)?.rider
        {
            pending.push(rider.clone());
        }
    }
    Ok(selected)
}
pub fn capture_models<'a>(
    snapshot: &mut Snapshot,
    models: &mut BTreeMap<ModelKey, Vec<crate::ScenePart>>,
    keys: impl IntoIterator<Item = &'a ModelKey>,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    for key in model_closure(snapshot.library(), keys)? {
        if let Entry::Vacant(slot) = models.entry(key) {
            let parts = model(snapshot, slot.key(), cancelled)?;
            slot.insert(parts);
        }
    }
    Ok(())
}

fn model(
    snapshot: &mut Snapshot,
    key: &ModelKey,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<crate::ScenePart>> {
    ensure!(!cancelled(), "world model preparation cancelled");
    let definition = snapshot.capture_resource(key)?;
    prepare_parts(snapshot, definition.parts, &key.entry_path(), cancelled)
}

fn terrain(
    snapshot: &mut Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<TileResources> {
    ensure!(!cancelled(), "world terrain preparation cancelled");
    let terrain = Arc::unwrap_or_clone(snapshot.selected_json::<Terrain>(path, JSON_LIMIT)?);
    let ground = super::collision_mesh::decode(&snapshot.read(&terrain.collision, ASSET_LIMIT)?)
        .with_context(|| format!("{path} collision {}", terrain.collision))?;
    Ok(TileResources {
        ground,
        parts: prepare_parts(snapshot, terrain.parts, path, cancelled)?,
    })
}

fn prepare_parts(
    snapshot: &mut Snapshot,
    mut parts: Vec<crate::ScenePart>,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<crate::ScenePart>> {
    for part in &mut parts {
        part.prepare_bones(&snapshot.read(&part.mesh, ASSET_LIMIT)?)
            .with_context(|| format!("{path} mesh {}", part.mesh))?;
        part.validate(|_| true).with_context(|| path.to_owned())?;
        for resource in &part.textures {
            ensure!(!cancelled(), "world model preparation cancelled");
            snapshot
                .read(resource, ASSET_LIMIT)
                .with_context(|| format!("{path} refers to {resource}"))?;
        }
        part.prepare_motions(
            |motion| {
                ensure!(!cancelled(), "world motion preparation cancelled");
                snapshot.read(motion, ASSET_LIMIT)
            },
            &format!("{path} motion"),
        )?;
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; loads only the named world markers"]
    fn named_world_marker_mods_share_owners_and_override_one_machine_id() -> Result<()> {
        use crate::{library::Library, resources::NativeBindings};
        use std::{fs, path::Path};
        fn markers(snapshot: &mut Snapshot) -> Result<BTreeMap<u32, Vec<crate::ScenePart>>> {
            let bindings: NativeBindings<Model> = snapshot.json(MARKERS, JSON_LIMIT)?;
            assert_eq!(bindings.target(16)?, bindings.target(272)?);
            let mut models = BTreeMap::new();
            capture_models(
                snapshot,
                &mut models,
                bindings.iter().map(|(_, key)| key),
                &|| false,
            )?;
            Ok(bindings
                .iter()
                .map(|(id, key)| (id, models[key].clone()))
                .collect())
        }
        let root =
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
        let root = Path::new(&root);
        let modifications = tempfile::tempdir()?;
        let library = Library::open_paths(root, &[modifications.path().to_owned()])?;
        let mut retained = library.snapshot();
        let before = markers(&mut retained)?;
        assert_eq!(before.keys().filter(|&&id| id < 256).count(), 17);
        assert_eq!(before.keys().filter(|&&id| id >= 256).count(), 10);
        let key = ModelKey::new("world/models/markers/stone-guidepost")?;
        let mut model: Model = retained.capture_resource(&key)?;
        model.parts[0].translation = [10., 20., 30.];
        let path = modifications.path().join(key.entry_path());
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, serde_json::to_vec(&model)?)?;
        let mut shared_view =
            Library::open_paths(root, &[modifications.path().to_owned()])?.snapshot();
        let shared = markers(&mut shared_view)?;
        assert_eq!(shared[&16][0].translation, [10., 20., 30.]);
        assert_eq!(shared[&272][0].translation, [10., 20., 30.]);
        model.parts[0].translation = [40., 50., 60.];
        let separate = ModelKey::new("world/models/markers/my-guidepost")?;
        let path = modifications.path().join(separate.entry_path());
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, serde_json::to_vec(&model)?)?;
        let bindings: NativeBindings<Model> = shared_view.json(MARKERS, JSON_LIMIT)?;
        let changed_bindings = NativeBindings::new(bindings.iter().map(|(id, key)| {
            (
                id,
                if id == 272 {
                    separate.clone()
                } else {
                    key.clone()
                },
            )
        }))?;
        let path = modifications.path().join(MARKERS);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, serde_json::to_vec(&changed_bindings)?)?;
        let mut changed_view =
            Library::open_paths(root, &[modifications.path().to_owned()])?.snapshot();
        let mut models = BTreeMap::new();
        capture_models(
            &mut changed_view,
            &mut models,
            changed_bindings.iter().map(|(_, key)| key),
            &|| false,
        )?;
        let changed: BTreeMap<_, _> = changed_bindings
            .iter()
            .map(|(id, key)| (id, models[key].clone()))
            .collect();
        assert_eq!(changed[&16][0].translation, [10., 20., 30.]);
        assert_eq!(changed[&272][0].translation, [40., 50., 60.]);
        for (&id, original) in &before {
            if id != 16 && id != 272 {
                assert_eq!(
                    serde_json::to_value(original)?,
                    serde_json::to_value(&changed[&id])?
                );
            }
        }
        assert_eq!(
            serde_json::to_value(markers(&mut retained)?)?,
            serde_json::to_value(before)?
        );
        Ok(())
    }

    #[test]
    fn continent_coordinates_are_complete_ordered_and_path_safe() -> Result<()> {
        let original = Continent {
            terrain: (0..TILE_COLUMNS * TILE_ROWS)
                .map(|index| Tile {
                    column: (index % TILE_COLUMNS) as u8,
                    row: (index / TILE_COLUMNS) as u8,
                    base: format!("world/test/terrain/{index}/terrain.json"),
                    alternate: None,
                })
                .collect(),
        };
        original.validate("test continent")?;
        let mut invalid = original.clone();
        invalid.terrain.pop();
        assert!(invalid.validate("test continent").is_err());
        let mut invalid = original.clone();
        invalid.terrain.swap(0, 1);
        assert!(invalid.validate("test continent").is_err());
        let mut invalid = original.clone();
        invalid.terrain[1].column = 0;
        assert!(invalid.validate("test continent").is_err());
        let mut invalid = original;
        invalid.terrain[0].alternate = Some("../outside.json".into());
        assert!(invalid.validate("test continent").is_err());
        Ok(())
    }
}
