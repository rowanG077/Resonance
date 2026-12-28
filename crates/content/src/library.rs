//! Named, editable content and ordered mod overrides. Each preparation takes a
//! snapshot; readers reuse captured bytes instead of reopening mutable inputs.
use crate::localization::{self, Language, TextLanguage};
use crate::media::StorageKey;
use anyhow::{Context, Result, ensure};
use resonance_formats::PackageInventory;
use serde::{Deserialize, Serialize, de};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt,
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

mod opened;
use opened::Opened;
mod source;
pub use resonance_audio::stream::StreamReader;
pub use source::{Source, SourceOrigin, reject_links};
mod capture;
#[cfg(feature = "media-export")]
pub mod editable;
mod members;
pub use capture::Capture;
mod collection;
pub use collection::COLLECTION_SUFFIX;
mod mods;
pub use mods::{check_mod_root, discover_mods, init_mod, select_mods, starter_manifest};
pub use resonance_formats::{MANIFEST, Manifest};
mod metadata;
mod selection;
mod translations;
pub(crate) use resonance_formats::json::decode as decode_value;

/// The same strict JSONC codec is used by importers and selected runtime input.
pub fn decode<T: de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    Ok(serde_json::from_value(decode_value(bytes)?)?)
}

pub const VERSION: u32 = 159;
/// The game contract, independent of the release used to import its content.
pub const GAME: &str = "tales-of-symphonia";
pub const DESCRIPTOR: &str = "content.jsonc";
pub const FIELDS: &str = "bindings/fields.jsonc";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Descriptor {
    pub version: u32,
    pub game: String,
}

impl Descriptor {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == VERSION,
            "unsupported cooked layout {}; expected {VERSION}; recook the original game",
            self.version
        );
        ensure!(
            self.game == GAME,
            "unsupported cooked game {}; expected {GAME}",
            self.game
        );
        Ok(())
    }
}

/// One gameplay lookup namespace. IDs use canonical unsigned decimal keys; bank
/// members get a separate mapping under their named bank, not a new global ID.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, symphonia_script::AssetSchema)]
#[serde(transparent)]
pub struct Mappings(BTreeMap<u32, String>);

impl<'de> Deserialize<'de> for Mappings {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(MappingValues::<String>::deserialize(deserializer)?.0).map_err(de::Error::custom)
    }
}

/// Canonical decimal IDs shared by typed catalogues.
#[derive(Serialize)]
#[serde(transparent)]
pub(crate) struct MappingValues<T = serde_json::Value>(pub(crate) BTreeMap<u32, T>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for MappingValues<T> {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> de::Visitor<'de> for Visitor<T> {
            type Value = MappingValues<T>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object mapping decimal IDs to resources")
            }
            fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut entries = BTreeMap::new();
                while let Some((key, target)) = map.next_entry::<String, T>()? {
                    let id = key.parse::<u32>().map_err(de::Error::custom)?;
                    if id.to_string() != key {
                        return Err(de::Error::custom(format!(
                            "noncanonical mapping ID {key:?}"
                        )));
                    }
                    if entries.insert(id, target).is_some() {
                        return Err(de::Error::custom(format!("duplicate mapping ID {id}")));
                    }
                }
                Ok(MappingValues(entries))
            }
        }
        deserializer.deserialize_map(Visitor(std::marker::PhantomData))
    }
}

impl Mappings {
    pub fn new(entries: BTreeMap<u32, String>) -> Result<Self> {
        for target in entries.values() {
            validate_path(target)?;
        }
        Ok(Self(entries))
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &str)> {
        self.0.iter().map(|(&id, path)| (id, path.as_str()))
    }

    pub fn target(&self, id: u32) -> Result<&str> {
        self.0
            .get(&id)
            .map(String::as_str)
            .with_context(|| format!("unmapped resource ID {id}"))
    }

    /// Resolve a named declaration which requires one gameplay identity.
    pub fn id(&self, target: &str) -> Result<u32> {
        let mut matches = self
            .iter()
            .filter_map(|(id, name)| (name == target).then_some(id));
        let id = matches
            .next()
            .with_context(|| format!("unmapped resource {target}"))?;
        anyhow::ensure!(matches.next().is_none(), "ambiguous resource {target}");
        Ok(id)
    }
}

pub use resonance_formats::validate_path;

#[derive(Debug, Clone)]
pub struct Mod {
    pub name: String,
    pub root: PathBuf,
}

#[derive(Debug, Clone)]
struct Layer {
    manifest: Option<Manifest>,
    members: HashMap<String, crate::media::Binding>,
    translations: selection::Selection,
    /// Logical document to physical collection, including localized rows.
    collections: HashMap<String, Arc<str>>,
    name: String,
    source: Source,
}
impl Layer {
    fn new(name: String, source: Source) -> Self {
        Self {
            name,
            source,
            manifest: None,
            members: Default::default(),
            translations: Default::default(),
            collections: Default::default(),
        }
    }

    fn source_path<'a>(&'a self, path: &'a str) -> &'a str {
        let path = self.translations.physical_path(path);
        self.collections.get(path).map_or_else(
            || {
                self.members
                    .get(path)
                    .map_or(path, |entry| entry.source.as_str())
            },
            Arc::as_ref,
        )
    }

    fn describe(&self, path: &str) -> String {
        match self.collections.get(path) {
            Some(file) => format!("{}: {file} member {path}", self.name),
            None => format!("{}: {path}", self.name),
        }
    }

    fn contribution(&self, path: &str) -> Contribution {
        Contribution {
            layer: self.name.clone(),
            origin: self.source.origin(),
            path: self.source_path(path).into(),
        }
    }
    fn open(&self, path: &str) -> Result<Option<Opened>> {
        let path = self.translations.physical_path(path);
        self.source
            .open(path)
            .with_context(|| format!("{} ({}): {path}", self.name, self.source.origin()))
    }
}

/// Symbolic links are never content: not every supported platform has them,
/// and a link could leave its layer.
fn ensure_regular(kind: fs::FileType, directory: bool, layer: &str, path: &str) -> Result<()> {
    ensure!(
        !kind.is_symlink(),
        "symbolic links are not supported in content; copy the file or directory instead ({layer}: {path})"
    );
    ensure!(
        kind.is_file() || directory && kind.is_dir(),
        "content resource is not a regular file in {layer}: {path}"
    );
    Ok(())
}

#[derive(Debug, Default)]
struct IndexedFile {
    layer: Option<usize>,
    overrides: Option<OverrideChain>,
    /// Composed documents are resolved once at startup, shared by preparations.
    resolved: Option<Box<metadata::Document>>,
}

/// Record paths as well as layers. A translation can inherit the English
/// source and its patches before later layers replace or edit either table.
#[derive(Debug, Clone)]
struct TextEdits {
    source: String,
    patches: Vec<(usize, String)>,
}

impl TextEdits {
    fn new(source: &str) -> Self {
        Self {
            source: source.into(),
            patches: Vec::new(),
        }
    }
}

#[derive(Debug)]
struct Index {
    descriptor: Descriptor,
    language: String,
    languages: Vec<TextLanguage>,
    audio_language: String,
    audio_languages: Vec<TextLanguage>,
    layers: Vec<Layer>,
    files: BTreeMap<String, IndexedFile>,
    directories: HashSet<String>,
    script_patches: BTreeMap<String, TextEdits>,
    metadata: metadata::Metadata,
}

impl Index {
    fn document(&self, path: &str) -> Option<&metadata::Document> {
        self.files.get(path)?.resolved.as_deref()
    }

    fn select(&mut self, path: &str, ordinal: usize, layers: &[Layer]) {
        let selected = self.files.entry(path.to_owned()).or_default();
        // Composition records replacement documents and patches in their actual layer order.
        if path != DESCRIPTOR && path.ends_with(".jsonc") {
            return;
        }
        if let Some(previous) = selected.layer {
            // A full script replaces the patched source, including its last edit.
            let previous = self
                .script_patches
                .remove(path)
                .and_then(|mut edits| edits.patches.pop().map(|(ordinal, _)| ordinal))
                .unwrap_or(previous);
            Arc::make_mut(selected.overrides.get_or_insert_with(Default::default)).push(Override {
                path: path.to_owned(),
                previous: layers[previous].name.clone(),
                replacement: layers[ordinal].name.clone(),
            });
        }
        selected.layer = Some(ordinal);
    }

    /// Both script joins and a language's first table patch can inherit English.
    fn message_table(&self, path: &str) -> Result<&str> {
        if let Some((selected, _)) = self.files.get_key_value(path) {
            return Ok(selected);
        }
        let (_, logical) = path
            .strip_prefix("localization/")
            .and_then(|relative| relative.split_once('/'))
            .context("expected localization/<language>/<path>")?;
        let english = localization::path(Language::English, logical);
        self.files
            .get_key_value(&english)
            .map(|(selected, _)| selected.as_str())
            .with_context(|| format!("missing message table {english}"))
    }

    fn patch(&mut self, target: &str, ordinal: usize, layers: &[Layer]) -> Result<()> {
        let layer = &layers[ordinal];
        ensure!(
            target != "overlay.sym" && !target.ends_with(".patch.sym"),
            "cannot diff an already executed metadata patch: {target}.patch"
        );
        if target.ends_with(".messages") && !self.files.contains_key(target) {
            let english = self
                .message_table(target)
                .with_context(|| format!("{}: {target}.patch needs a message table", layer.name))?;
            // Keep only the selection. Reopen the files lazily for each preparation.
            let inherited = self
                .script_patches
                .get(english)
                .cloned()
                .unwrap_or_else(|| TextEdits::new(english));
            let base = &self.files[english];
            let (source, overrides) = (base.layer, base.overrides.clone());
            let file = self.files.entry(target.into()).or_default();
            file.layer = source;
            file.overrides = overrides;
            self.script_patches.insert(target.into(), inherited);
        }
        let file = self
            .files
            .get_mut(target)
            .with_context(|| format!("{}: {target}.patch needs an inherited script", layer.name))?;
        let base = file.layer.context("script has no base layer")?;
        let edits = self
            .script_patches
            .entry(target.into())
            .or_insert_with(|| TextEdits::new(target));
        ensure!(
            base != ordinal || edits.source != target,
            "{} supplies both {target} and {target}.patch",
            layer.name
        );
        let previous = edits.patches.last().map_or(base, |(ordinal, _)| *ordinal);
        Arc::make_mut(file.overrides.get_or_insert_with(Default::default)).push(Override {
            path: target.into(),
            previous: layers[previous].name.clone(),
            replacement: layer.name.clone(),
        });
        edits.patches.push((ordinal, target.into()));
        Ok(())
    }

    /// Make this layer visible before executing its metadata patches.
    fn select_layer(
        &mut self,
        ordinal: usize,
        layers: &[Layer],
        entries: Vec<(String, selection::Kind)>,
        namespace: &mut PackageInventory,
    ) -> Result<Vec<String>> {
        use selection::Kind;
        let mut paths = Vec::new();
        for (path, kind) in entries {
            if ordinal != 0 {
                namespace.overlay(&path, matches!(kind, Kind::Directory))?;
            }
            match kind {
                Kind::Collection => {
                    // Reserve the physical filename during layer conflict checks.
                    self.files.entry(path).or_default();
                }
                Kind::ScriptPatch => paths.push(path),
                Kind::Resource => {
                    if ordinal != 0 && path.contains('#') {
                        self.check_member_kind(&path, &layers[ordinal], layers)?;
                    }
                    self.select(&path, ordinal, layers);
                    if path.ends_with(".sym") || path.ends_with(".jsonc") {
                        paths.push(path);
                    }
                }
                _ => {}
            }
        }
        paths.sort();
        // A mod can supply an English edit and translate that edit in the same layer.
        let mut targets: Vec<_> = paths
            .iter()
            .filter_map(|path| path.strip_suffix(".patch"))
            .collect();
        targets.sort_by_key(|path| !path.starts_with("localization/english/"));
        for target in targets {
            namespace.overlay(target, false)?;
            self.patch(target, ordinal, layers)?;
        }
        // A language-only mod can supply an alternate image or recording
        // for a logical resource defined in a lower layer.
        let layer = &layers[ordinal];
        for path in layer.translations.media() {
            let inherited = self
                .files
                .get(path)
                .and_then(|f| f.layer)
                .with_context(|| format!("{}: missing media owner {path}", layer.name))?;
            if path.contains('#') {
                self.check_member_kind(path, layer, layers)?;
            }
            if inherited != ordinal {
                self.select(path, ordinal, layers);
            }
        }
        Ok(paths)
    }
}

/// Immutable admitted metadata shared by every preparation. Media remain lazy
/// and are pinned on their first selected read. Reopening creates a new namespace.
#[derive(Debug, Clone)]
pub struct Library {
    index: Arc<Index>,
}

// Listing can use the scanned declarations of every language before
// composition keeps just the selected text and audio for gameplay.
#[derive(Clone)]
struct Inputs {
    descriptor: Descriptor,
    layers: Vec<Layer>,
    choices: selection::Choices,
    inventories: Vec<selection::Inventory>,
}

impl Inputs {
    fn paths(root: &Path, mods: &[PathBuf]) -> Result<Self> {
        let layers = mods
            .iter()
            .map(|root| Layer::package(root))
            .collect::<Result<Vec<_>>>()?;
        Self::scan(Source::directory(root)?, layers)
    }

    fn directories(root: &Path, mods: &[Mod]) -> Result<Self> {
        let layers = mods
            .iter()
            .map(|m| Ok(Layer::new(m.name.clone(), Source::directory(&m.root)?)))
            .collect::<Result<Vec<_>>>()?;
        Self::scan(Source::directory(root)?, layers)
    }

    fn scan(base: Source, mods: impl IntoIterator<Item = Layer>) -> Result<Self> {
        let base = Layer::new("base".into(), base);
        let descriptor = base
            .open(DESCRIPTOR)?
            .context("missing content.jsonc; recook the original game")?;
        let descriptor: Descriptor =
            decode(&descriptor.read(4096)?).context("decode content.jsonc")?;
        descriptor.validate()?;
        let mut names = BTreeSet::from(["base".to_owned()]);
        let mut roots = BTreeSet::from([base.source.origin()]);
        let mut layers = vec![base];
        for layer in mods {
            let name = &layer.name;
            let source = &layer.source;
            ensure!(
                !name.trim().is_empty()
                    && !name.chars().any(char::is_control)
                    && names.insert(name.clone()),
                "invalid or duplicate mod name {name:?}"
            );
            ensure!(
                roots.insert(source.origin()),
                "content layer is enabled twice: {}",
                source.origin()
            );
            layers.push(layer);
        }
        let mut choices = selection::Choices::default();
        let inventories = layers
            .iter_mut()
            .map(|layer| choices.scan(layer))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            descriptor,
            layers,
            choices,
            inventories,
        })
    }

    fn select(self, languages: Option<(&str, &str)>) -> Result<Library> {
        let Self {
            descriptor,
            mut layers,
            mut choices,
            inventories,
        } = self;
        let (registry, root) = crate::resources::registry()?;
        use selection::Kind;
        let english = Language::English.name();
        let (text, audio) = languages.unwrap_or((english, english));
        let (language, audio_language) = choices.select(text, audio);
        let mut index = Index {
            descriptor,
            language,
            languages: Vec::new(),
            audio_language,
            audio_languages: Vec::new(),
            layers: Vec::new(),
            files: BTreeMap::new(),
            directories: HashSet::new(),
            script_patches: BTreeMap::new(),
            metadata: metadata::Metadata::new(registry),
        };
        if languages.is_some() {
            for (layer, inventory) in layers.iter_mut().zip(&inventories) {
                let translations = &mut layer.translations;
                for (path, kind) in &inventory.entries {
                    match kind {
                        Kind::Text => translations.insert(&index.language, path)?,
                        Kind::Audio => translations.insert(&index.audio_language, path)?,
                        _ => {}
                    }
                }
            }
        }
        let checks = metadata::compose(&mut index, &layers, inventories, root)?;
        let options = index
            .typed(crate::options::PATH)
            .and_then(|v| v.downcast_ref());
        (index.languages, index.audio_languages) = choices.finish(options)?;
        index.layers = layers;
        let library = Library {
            index: Arc::new(index),
        };
        library.validate_links(checks)?;
        Ok(library)
    }
}

impl Library {
    pub fn language(&self) -> &str {
        &self.index.language
    }

    pub fn languages(&self) -> &[TextLanguage] {
        &self.index.languages
    }

    pub fn audio_language(&self) -> &str {
        &self.index.audio_language
    }

    pub fn audio_languages(&self) -> &[TextLanguage] {
        &self.index.audio_languages
    }

    /// The alternate media use the same logical names across languages.
    pub fn localized_media(&self) -> impl Iterator<Item = &str> {
        self.index
            .layers
            .iter()
            .enumerate()
            .flat_map(move |(ordinal, layer)| {
                layer.translations.media().filter(move |path| {
                    self.index
                        .files
                        .get(*path)
                        .is_some_and(|file| file.layer == Some(ordinal))
                })
            })
    }

    /// Include outgoing overrides to restore their ordinary files. Compare
    /// resolved sources so masked translations never invalidate a live image.
    pub fn changed_localized_media(&self, previous: &Self) -> BTreeSet<String> {
        self.localized_media()
            .chain(previous.localized_media())
            .filter(|path| {
                self.media(path) != previous.media(path)
                    || self.provenance(path, "$") != previous.provenance(path, "$")
            })
            .map(str::to_owned)
            .collect()
    }

    pub fn descriptor(&self) -> &Descriptor {
        &self.index.descriptor
    }

    pub fn same_namespace(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.index, &other.index)
    }

    pub fn contains_key(&self, path: &str) -> bool {
        self.index.files.contains_key(path)
    }

    pub(crate) fn admitted_metadata(&self, path: &str, bytes: &Arc<[u8]>) -> bool {
        self.index
            .document(path)
            .is_some_and(|document| crate::same_bytes(&document.bytes, bytes))
            || path == DESCRIPTOR
                && serde_json::to_vec_pretty(self.descriptor())
                    .is_ok_and(|selected| selected.as_slice() == bytes.as_ref())
    }
    pub fn catalogue<T: crate::resources::Resource>(
        &self,
    ) -> Result<&crate::resources::Catalogue<T>> {
        self.index.metadata.catalogue()
    }

    pub fn document<T: Send + Sync + 'static>(&self, path: &str) -> Result<&T> {
        self.index
            .typed(path)
            .and_then(|value| value.downcast_ref())
            .with_context(|| format!("missing or incorrectly typed metadata {path}"))
    }

    pub fn document_arc<T: Send + Sync + 'static>(&self, path: &str) -> Result<Arc<T>> {
        self.index
            .typed(path)
            .cloned()
            .and_then(|value| value.downcast().ok())
            .with_context(|| format!("missing or incorrectly typed metadata {path}"))
    }

    pub fn asset_reference(
        &self,
        kind: &str,
        key: &str,
    ) -> Result<symphonia_script::authored::AssetReference> {
        Ok(symphonia_script::authored::AssetReference {
            family: self.checked_kind(kind, key, None)?.into(),
            key: key.into(),
        })
    }

    pub fn validate_asset_type(
        &self,
        expected: &str,
        reference: &symphonia_script::authored::AssetReference,
    ) -> Result<()> {
        self.checked_kind(expected, &reference.key, Some(&reference.family))
            .map(drop)
    }

    /// Direct typed dependencies from the final admitted Rust-schema reference index.
    pub fn referenced_resources<T: crate::resources::Resource>(
        &self,
        document: &str,
    ) -> Result<BTreeSet<crate::resources::Key<T>>> {
        let selected = self
            .index
            .document(document)
            .with_context(|| format!("unadmitted metadata document {document}"))?;
        self.catalogue::<T>()?;
        selected
            .references
            .get(T::FAMILY)
            .into_iter()
            .flat_map(|keys| keys.keys())
            .map(|key| crate::resources::Key::new(key.clone()))
            .collect()
    }

    /// Exact Rust-schema reference locations retain source array order for diagnostics.
    pub fn reference_properties<T: crate::resources::Resource>(
        &self,
        document: &str,
        key: &crate::resources::Key<T>,
        prefix: &str,
    ) -> Vec<&str> {
        self.index
            .document(document)
            .and_then(|selected| selected.references.get(T::FAMILY)?.get(key.as_str()))
            .into_iter()
            .flatten()
            .map(String::as_str)
            .filter(|property| property.starts_with(prefix))
            .collect()
    }

    pub fn provenance(&self, path: &str, property: &str) -> Option<Contribution> {
        if let Some(source) = self
            .index
            .metadata
            .provenance(path, property, &self.index.layers)
        {
            return Some(source);
        }
        let selected = self.index.files.get(path)?;
        if let Some(edits) = self.index.script_patches.get(path) {
            let (layer, target) = edits.patches.last()?;
            return Some(self.index.layers[*layer].contribution(&format!("{target}.patch")));
        }
        let layer = &self.index.layers[selected.layer?];
        (selected.resolved.is_none() || property.starts_with('$')).then(|| layer.contribution(path))
    }

    pub(crate) fn attribute(&self, document: &str, error: anyhow::Error) -> anyhow::Error {
        let property = error
            .downcast_ref::<crate::resources::PropertyError>()
            .map_or("$", |error| error.path.as_str());
        let context = match self.provenance(document, property) {
            Some(source) => format!("{document}{property}, written by {source}"),
            None => format!("{document}{property}"),
        };
        error.context(context)
    }

    pub fn validate_asset(
        &self,
        reference: &symphonia_script::authored::AssetReference,
    ) -> Result<()> {
        self.validate_asset_type(&reference.family, reference)
    }
    pub fn native_asset(
        &self,
        domain: &str,
        original: u32,
    ) -> Result<symphonia_script::authored::AssetReference> {
        self.native_asset_if_bound(domain, original)?
            .with_context(|| format!("unbound original {domain} selector {original}"))
    }

    pub fn native_key<T: crate::resources::Resource>(
        &self,
        id: u32,
    ) -> Result<crate::resources::Key<T>> {
        crate::resources::Key::new(self.native_asset(T::FAMILY, id)?.key)
    }

    /// First position of each resource in a native scan, including aliased selectors.
    pub fn native_priorities<T: crate::resources::Resource>(
        &self,
        path: &str,
    ) -> Result<BTreeMap<crate::resources::Key<T>, u32>> {
        let mut priorities = BTreeMap::new();
        if self.contains_key(path) {
            for (id, key) in self
                .document::<crate::resources::NativeBindings<T>>(path)?
                .iter()
            {
                priorities.entry(key.clone()).or_insert(id);
            }
        }
        Ok(priorities)
    }

    /// Command-line layer order is explicit; the last directory has priority.
    /// Each directory names its package and compatible engine versions in mod.jsonc.
    pub fn open_paths(root: &Path, mods: &[PathBuf]) -> Result<Self> {
        let english = Language::English.name();
        Self::open_paths_with_languages(root, mods, english, english)
    }

    pub fn open_paths_with_languages(
        root: &Path,
        mods: &[PathBuf],
        text: &str,
        audio: &str,
    ) -> Result<Self> {
        Inputs::paths(root, mods)?.select(Some((text, audio)))
    }

    /// Package metadata in the order selected by the player.
    pub fn manifests(&self) -> impl Iterator<Item = &Manifest> {
        self.index
            .layers
            .iter()
            .filter_map(|layer| layer.manifest.as_ref())
    }

    /// Build explicitly named layers for tools and synthetic inputs.
    pub fn open(root: &Path, mods: &[Mod]) -> Result<Self> {
        let english = Language::English.name();
        Self::open_with_languages(root, mods, english, english)
    }

    pub fn open_with_languages(root: &Path, mods: &[Mod], text: &str, audio: &str) -> Result<Self> {
        Inputs::directories(root, mods)?.select(Some((text, audio)))
    }

    /// All storage types share one ordered namespace, admission and capture path.
    pub fn from_sources(base: Source, mods: &[(String, Source)]) -> Result<Self> {
        let english = Language::English.name();
        Self::from_sources_with_languages(base, mods, english, english)
    }

    pub fn from_sources_with_languages(
        base: Source,
        mods: &[(String, Source)],
        text: &str,
        audio: &str,
    ) -> Result<Self> {
        Inputs::scan(
            base,
            mods.iter()
                .map(|(name, source)| Layer::new(name.clone(), source.clone())),
        )?
        .select(Some((text, audio)))
    }

    /// Replacements in the final namespace, including files a scene hasn't read yet.
    pub fn overrides(&self) -> impl Iterator<Item = &Override> {
        self.index
            .files
            .values()
            .filter_map(|file| file.overrides.as_ref())
            .flat_map(|chain| chain.iter())
    }

    /// The final property writers left by patches after the last full replacement.
    pub fn property_sources(&self, path: &str) -> impl Iterator<Item = (&str, &Contribution)> {
        self.index.metadata.property_sources(path)
    }

    /// Capture all admitted documents for a metadata-only inspection. This
    /// leaves scene media and ordinary gameplay scripts unopened.
    pub fn metadata_snapshot(&self) -> Result<Snapshot> {
        let mut snapshot = self.snapshot();
        for path in self.document_paths() {
            snapshot.read(path, crate::preparation::JSON_LIMIT)?;
        }
        Ok(snapshot)
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_with_tables(Default::default())
    }

    fn snapshot_with_tables(&self, message_tables: MessageTables) -> Snapshot {
        Snapshot {
            library: self.clone(),
            captured: Default::default(),
            message_tables,
            streams: BTreeMap::new(),
            reused: None,
            source: None,
            read_locks: BTreeMap::new(),
            missing: BTreeSet::new(),
        }
    }

    /// A scene can inherit the fixed startup inputs, but never another scene.
    /// Tools use `snapshot()` to keep seeing current filesystem edits.
    pub fn snapshot_with(&self, common: &crate::prepared::Files) -> Result<Snapshot> {
        ensure!(
            common
                .library()
                .is_some_and(|library| self.same_namespace(library)),
            "startup inputs belong to a different content namespace"
        );
        let mut snapshot = self.snapshot();
        snapshot.captured.common = Some(common.startup_bytes()?);
        snapshot
            .captured
            .overrides
            .include(&common.captured.overrides, |path| !script_input(path));
        Ok(snapshot)
    }
}

pub(crate) type OverrideChain = Arc<Vec<Override>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Override {
    pub path: String,
    pub previous: String,
    pub replacement: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contribution {
    pub layer: String,
    pub origin: SourceOrigin,
    pub path: String,
}
impl fmt::Display for Contribution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "layer {:?} ({}): {}", self.layer, self.origin, self.path)
    }
}

/// Scripts and their translated declarations must refresh together.
pub(crate) fn script_input(path: &str) -> bool {
    path.ends_with(".sym") || path.ends_with(".messages")
}

// Script joins and direct reads share the patched table. Only direct reads
// put a language-specific path into the scene's captured files.
type MessageTable = Arc<Mutex<Option<Arc<[u8]>>>>;
type MessageTables = Arc<Mutex<BTreeMap<String, MessageTable>>>;

/// Captures each input on its first read. Parsing and compilation all
/// use these same bytes. Startup-resolved metadata stays fixed; a new preparation
/// can capture edits to ordinary media without recomposing the namespace.
pub struct Snapshot {
    pub(crate) library: Library,
    pub(crate) captured: crate::prepared::Captured,
    message_tables: MessageTables,
    streams: BTreeMap<StorageKey, StreamReader>,
    // A temporary read source, discarded when producing Files; never an inherited scene owner.
    reused: Option<Arc<crate::prepared::Files>>,
    source: Option<Arc<Mutex<Snapshot>>>,
    read_locks: BTreeMap<StorageKey, Arc<Mutex<()>>>,
    missing: BTreeSet<StorageKey>,
}

impl Snapshot {
    pub fn library(&self) -> &Library {
        &self.library
    }
    pub fn catalogue<T: crate::resources::Resource>(
        &self,
    ) -> Result<&crate::resources::Catalogue<T>> {
        self.library.catalogue()
    }

    pub fn document<T: Send + Sync + 'static>(&mut self, path: &str) -> Result<&T> {
        self.read(path, crate::preparation::JSON_LIMIT)?;
        self.library.document(path)
    }

    pub fn document_arc<T: Send + Sync + 'static>(&mut self, path: &str) -> Result<Arc<T>> {
        self.read(path, crate::preparation::JSON_LIMIT)?;
        self.library.document_arc(path)
    }

    pub fn capture_catalogue<T: crate::resources::Resource>(
        &mut self,
        cancelled: &impl Fn() -> bool,
    ) -> Result<crate::resources::Catalogue<T>> {
        let catalogue = self.catalogue::<T>()?.clone();
        for (key, _) in catalogue.iter() {
            ensure!(!cancelled(), "{} preparation cancelled", T::FAMILY);
            self.read(&key.entry_path(), crate::preparation::JSON_LIMIT)?;
        }
        Ok(catalogue)
    }
    pub fn resource<T: crate::resources::Resource>(
        &mut self,
        key: &crate::resources::Key<T>,
    ) -> Result<&T> {
        self.read(&key.entry_path(), crate::preparation::JSON_LIMIT)?;
        self.catalogue::<T>()?.get(key)
    }

    pub fn capture_resource<T: crate::resources::Resource + Clone>(
        &mut self,
        key: &crate::resources::Key<T>,
    ) -> Result<T> {
        self.resource(key).cloned()
    }

    /// Runtime transitions may reuse requested bytes from their preceding
    /// preparation. Output Files own only those bytes, never this scene owner.
    pub fn reuse(&mut self, files: Arc<crate::prepared::Files>) -> Result<()> {
        // Views resolve first reads through their shared source alone.
        ensure!(
            self.source.is_none(),
            "reused inputs must be chosen before a capture is shared"
        );
        ensure!(
            files
                .library()
                .is_some_and(|library| self.uses_library(library)),
            "reused inputs belong to a different content namespace"
        );
        self.reused = Some(files);
        Ok(())
    }

    pub fn uses_library(&self, library: &Library) -> bool {
        self.library.same_namespace(library)
    }

    pub fn contains_key(&self, path: &str) -> bool {
        self.captured.get(path).is_some()
    }

    /// Enumerate the startup index without accessing the filesystem.
    pub fn files_under(&self, directory: &str) -> Result<BTreeSet<String>> {
        validate_path(directory)?;
        ensure!(
            !self.library.index.files.contains_key(directory),
            "content namespace is not a directory: {directory}"
        );
        let prefix = format!("{directory}/");
        Ok(self
            .library
            .index
            .files
            .range(prefix.clone()..)
            .take_while(|(path, _)| path.starts_with(&prefix))
            .map(|(path, _)| path.clone())
            .collect())
    }

    pub fn overrides(&self) -> &[Override] {
        self.captured.overrides.rows()
    }

    pub fn descriptor(&self) -> &Descriptor {
        self.library.descriptor()
    }

    pub fn read(&mut self, path: &str, limit: usize) -> Result<Arc<[u8]>> {
        self.observe(path, limit, false)?
            .with_context(|| format!("missing content resource {path}"))
    }

    /// Absence is retained too. Namespace additions require reopening the library.
    pub fn read_optional(&mut self, path: &str, limit: usize) -> Result<Option<Arc<[u8]>>> {
        self.observe(path, limit, true)
    }

    /// Reopen executable sources on each preparation. All readers within this
    /// preparation still observe the same bytes via the shared snapshot.
    fn selected_bytes(&self, path: &StorageKey) -> Option<Arc<[u8]>> {
        if script_input(path.as_str()) {
            return None;
        }
        if let Some(files) = &self.reused
            && let Some(bytes) = files.captured.get_key(path)
        {
            return Some(bytes.clone());
        }
        Some(self.library.index.document(path.as_str())?.bytes.clone())
    }

    fn record_overrides(&mut self, path: &str) {
        let chain = if let Some(seed) = &self.reused
            && !script_input(path)
            && seed.contains_key(path)
        {
            seed.captured.overrides.get(path)
        } else {
            self.library
                .index
                .files
                .get(path)
                .and_then(|file| file.overrides.as_ref())
        };
        self.captured.overrides.record(path, chain);
    }

    fn observe(&mut self, path: &str, limit: usize, optional: bool) -> Result<Option<Arc<[u8]>>> {
        if optional && path.contains('#') && self.library.media(path).is_none() {
            crate::media::validate_name(path)?;
            return Ok(None);
        }
        let key = self.storage_key(path)?;
        let bytes = self.read_key(&key, limit, optional)?;
        if bytes.is_some() {
            self.record_resident(path, &key);
        }
        Ok(bytes)
    }

    fn record_resident(&mut self, name: &str, key: &StorageKey) {
        // Shared readers merge by storage key. Propagate the public name
        // separately, including reads satisfied by an earlier alias.
        if self.captured.record_resident(name, key)
            && let Some(source) = &self.source
        {
            source.lock().unwrap().record_resident(name, key);
        }
    }

    fn read_key(
        &mut self,
        path: &StorageKey,
        limit: usize,
        optional: bool,
    ) -> Result<Option<Arc<[u8]>>> {
        if self.missing.contains(path) {
            ensure!(
                optional,
                "missing content resource {path} in this preparation"
            );
            return Ok(None);
        }
        if self.source.is_some() && !self.captured.bytes.contains_key(path) {
            return self.with_shared_reader(path, |reader| {
                let bytes = reader.read_key(path, limit, optional)?;
                if let Some(bytes) = &bytes {
                    reader.captured.record(path, bytes.clone());
                }
                Ok(bytes)
            });
        }
        let checked = |bytes: Arc<[u8]>| -> Result<_> {
            ensure!(
                bytes.len() <= limit,
                "content resource exceeds {limit} bytes: {path}"
            );
            Ok(Some(bytes))
        };
        if let Some(bytes) = self.captured.get_key(path) {
            return checked(bytes.clone());
        }
        let captured = if let Some(selection) = self.selected_bytes(path) {
            Some(selection)
        } else if path.as_str() == DESCRIPTOR {
            Some(serde_json::to_vec_pretty(self.library.descriptor())?.into())
        } else if let Some(stream) = self.streams.get(path) {
            let bytes = Opened::read_bounded(stream.clone(), stream.len()?, limit)
                .with_context(|| format!("read captured stream {path}"))?;
            self.captured.disk_bytes += bytes.len() as u64;
            Some(bytes)
        } else {
            self.open_optional(path, limit)?
                .map(|file| -> Result<_> {
                    let bytes = file
                        .read(limit)
                        .with_context(|| format!("read content {path}"))?;
                    self.captured.disk_bytes += bytes.len() as u64;
                    Ok(bytes)
                })
                .transpose()?
        };
        let Some(bytes) = captured else {
            ensure!(optional, "missing content resource {path}");
            self.missing.insert(path.clone());
            return Ok(None);
        };
        let result = checked(bytes.clone())?;
        self.captured.record(path, bytes);
        self.record_overrides(path.as_str());
        Ok(result)
    }

    /// Explicit metadata references can also point to ordinary files.
    /// Use the admitted value only when it belongs to the selected bytes and type.
    pub(crate) fn selected_json<T: de::DeserializeOwned + Send + Sync + 'static>(
        &mut self,
        path: &str,
        limit: usize,
    ) -> Result<Arc<T>> {
        let bytes = self.read(path, limit)?;
        if let Some(document) = self.library.index.document(path)
            && crate::same_bytes(&document.bytes, &bytes)
            && let Some(value) = document
                .typed
                .as_ref()
                .and_then(|value| value.clone().downcast::<T>().ok())
        {
            return Ok(value);
        }
        decode(&bytes)
            .map(Arc::new)
            .with_context(|| format!("decode content {path}"))
    }

    pub fn json<T: de::DeserializeOwned>(&mut self, path: &str, limit: usize) -> Result<T> {
        decode(&self.read(path, limit)?).with_context(|| format!("decode content {path}"))
    }

    pub fn field(&mut self, id: u32) -> Result<String> {
        let key = self
            .library
            .native_key::<crate::field::document::Definition>(id)?;
        self.library.resource_entry(
            <crate::field::document::Definition as crate::resources::Resource>::FAMILY,
            key.as_str(),
        )
    }

    pub fn movie(&mut self, id: u32) -> Result<String> {
        let key = self.library.native_key::<crate::movie::Definition>(id)?;
        Ok(self.capture_resource(&key)?.file)
    }

    /// Pin media needed after preparation, without putting it in the byte cache.
    pub(crate) fn pin_stream(&mut self, name: &str) -> Result<()> {
        let path = self.storage_key(name)?;
        if self.source.is_some() {
            return self.with_shared_reader(&path, |reader| reader.pin_key(&path));
        }
        self.pin_key(&path)
    }

    fn pin_key(&mut self, path: &StorageKey) -> Result<()> {
        let stream = self.stream_key(path)?;
        self.captured.pinned.insert(path.clone(), stream);
        Ok(())
    }

    /// Keep a stream on its originally selected file across replacements.
    pub fn open_stream(&mut self, name: &str) -> Result<StreamReader> {
        let path = self.storage_key(name)?;
        ensure!(name != DESCRIPTOR, "metadata is not a stream: {name}");
        self.stream_key(&path)
    }

    fn stream_key(&mut self, path: &StorageKey) -> Result<StreamReader> {
        if !self.streams.contains_key(path) && self.source.is_some() {
            return self.with_shared_reader(path, |reader| reader.stream_key(path));
        }
        if !self.streams.contains_key(path) {
            ensure!(
                self.library
                    .index
                    .files
                    .get(path.as_str())
                    .is_none_or(|file| file.resolved.is_none()),
                "resolved metadata is not a media stream: {path}"
            );
            let already_captured = self.captured.get_key(path).is_some();
            let captured = self
                .captured
                .get_key(path)
                .cloned()
                .or_else(|| self.selected_bytes(path));
            let stream = if let Some(bytes) = captured {
                self.captured.record(path, bytes.clone());
                StreamReader::from_bytes(bytes)
            } else {
                let file = self
                    .open_optional(path, usize::MAX)?
                    .with_context(|| format!("missing content stream {path}"))?;
                file.into_stream()?
            };
            if !already_captured {
                self.record_overrides(path.as_str());
            }
            self.streams.insert(path.clone(), stream);
        }
        // A repeated capture retains the same selected file even after atomic
        // path replacement. Media readers use positional I/O: duplicated OS
        // handles are not independent seek cursors on every platform.
        Ok(self.streams[path].clone())
    }

    fn open_optional(&mut self, key: &StorageKey, limit: usize) -> Result<Option<Opened>> {
        let path = key.as_str();
        if let Some(layer) = key.layer {
            return self.library.index.layers[layer].source.open(path);
        }
        ensure!(
            !self.library.index.directories.contains(path),
            "content resource is not a file: {path}"
        );
        let index = &self.library.index;
        if !index.files.contains_key(path) {
            return Ok(None);
        }
        let (file, table) =
            index.open_selected(&index.layers, &self.message_tables, path, limit)?;
        // Preparation views merge overrides by captured path. Keep the table's
        // edits on the script so a language change rereads just the script.
        if let Some(table) = table {
            let mut chain = table.clone();
            if let Some(script) = &index.files[path].overrides {
                Arc::make_mut(&mut chain).extend(script.iter().cloned());
            }
            self.captured.overrides.record(path, Some(&chain));
        }
        Ok(Some(file))
    }
}

struct Script<'a> {
    bytes: Arc<[u8]>,
    messages: Option<(&'a str, Arc<[u8]>)>,
}

impl Index {
    fn selected_file(&self, layers: &[Layer], path: &str) -> Result<Opened> {
        let layer = &layers[self.files[path]
            .layer
            .context("selected file has no source layer")?];
        let source = self
            .script_patches
            .get(path)
            .map_or(path, |edits| edits.source.as_str());
        layer
            .open(source)?
            .with_context(|| format!("selected content resource disappeared: {source}"))
    }

    /// Asset patches and scene snapshots read the same selected source. Join
    /// the selected, patched message table before applying script diffs.
    fn read_script(
        &self,
        layers: &[Layer],
        tables: &MessageTables,
        path: &str,
        language: &str,
        limit: usize,
    ) -> Result<Script<'_>> {
        let mut bytes = self.selected_file(layers, path)?.read(limit)?;
        let mut messages = None;
        if let Some(stem) = path.strip_suffix(".sym")
            && let Some(separator) = symphonia_script_compiler::message_separator(&bytes)
        {
            let name = self.message_table(&format!("localization/{language}/{stem}.messages"))?;
            let remaining = limit
                .checked_sub(bytes.len() + separator.len())
                .with_context(|| format!("content resource exceeds {limit} bytes: {path}"))?;
            let (table, _) = self.open_selected(layers, tables, name, remaining)?;
            let table = table.read(remaining)?;
            bytes = [bytes.as_ref(), separator.as_bytes(), table.as_ref()]
                .concat()
                .into();
            messages = Some((name, table));
        }
        if let Some(edits) = self.script_patches.get(path) {
            for (ordinal, target) in &edits.patches {
                bytes = apply_text_patch(&layers[*ordinal], target, &bytes, limit)?;
            }
        }
        Ok(Script { bytes, messages })
    }

    fn open_selected(
        &self,
        layers: &[Layer],
        tables: &MessageTables,
        path: &str,
        limit: usize,
    ) -> Result<(Opened, Option<&OverrideChain>)> {
        if !script_input(path) {
            return Ok((self.selected_file(layers, path)?, None));
        }
        // Release the map before waiting for a single table or doing I/O.
        // Only a script can request another file here, never a table.
        let table = path.ends_with(".messages").then(|| {
            tables
                .lock()
                .unwrap()
                .entry(path.into())
                .or_default()
                .clone()
        });
        let slot = table.as_ref().map(|table| table.lock().unwrap());
        if let Some(Some(bytes)) = slot.as_deref() {
            return Ok((Opened::Bytes(bytes.clone()), None));
        }
        let Script { bytes, messages } =
            self.read_script(layers, tables, path, &self.language, limit)?;
        // Validate after the last table patch, whether a script is joining
        // the table or a mod author is checking it directly.
        if let Some(mut slot) = slot {
            symphonia_script_compiler::validate_messages(path, std::str::from_utf8(&bytes)?)?;
            *slot = Some(bytes.clone());
        }
        let overrides = messages.and_then(|(name, _)| self.files[name].overrides.as_ref());
        Ok((Opened::Bytes(bytes), overrides))
    }
}

#[cfg(feature = "media-export")]
impl Library {
    /// Reapply ordinary patches and overlays without any localized replacements.
    /// English has overrides of its own, so it cannot serve as the baseline.
    pub(crate) fn unlocalized(&self) -> Result<Self> {
        let (base, mods) = self
            .index
            .layers
            .split_first()
            .context("missing base layer")?;
        let mods = mods
            .iter()
            .map(|layer| Layer::new(layer.name.clone(), layer.source.clone()));
        Inputs::scan(base.source.clone(), mods)?.select(None)
    }

    /// A replacement must still select the player's message table at load time.
    pub(crate) fn script_source(&self, path: &str) -> Result<Arc<[u8]>> {
        use crate::preparation::JSON_LIMIT;
        use symphonia_script_compiler::message_separator;

        let index = &self.index;
        if !index.script_patches.contains_key(path) {
            return index.selected_file(&index.layers, path)?.read(JSON_LIMIT);
        }
        let Script { bytes, messages } = index.read_script(
            &index.layers,
            &Default::default(),
            path,
            &index.language,
            JSON_LIMIT,
        )?;
        let Some((name, table)) = messages else {
            ensure!(
                message_separator(&bytes).is_none(),
                "{path}.patch adds a localization marker that would change how the replacement loads"
            );
            return Ok(bytes);
        };
        // Script diffs normalize line endings, including in the joined table.
        let table = std::str::from_utf8(&table)?.replace("\r\n", "\n");
        let source = bytes
            .strip_suffix(table.as_bytes())
            .filter(|source| message_separator(source) == Some(""))
            .with_context(|| {
                format!(
                    "{path}.patch changes the localization marker or {name}. \
                     Keep dialogue edits in {name}.patch to export the script separately."
                )
            })?;
        Ok(source.into())
    }
}

// Read through the regular layer boundary, including size and link checks.
// Diff headers are descriptive only. They never select a path to open or write.
fn apply_text_patch(layer: &Layer, path: &str, base: &[u8], limit: usize) -> Result<Arc<[u8]>> {
    let patch = format!("{path}.patch");
    let apply = || -> Result<_> {
        let bytes = layer
            .open(&patch)?
            .context("missing script patch")?
            .read(limit)?;
        let text = std::str::from_utf8(&bytes)?.replace("\r\n", "\n");
        let diff = diffy::Patch::from_str(&text)?;
        ensure!(!diff.hunks().is_empty(), "empty script patch");
        let base = std::str::from_utf8(base)?.replace("\r\n", "\n");
        let result = diffy::apply(&base, &diff)?;
        ensure!(
            result.len() <= limit,
            "patched script exceeds {limit} bytes"
        );
        Ok(result.into_bytes().into())
    };
    apply().with_context(|| format!("{}: applying {patch} to {path}", layer.name))
}

#[cfg(test)]
pub(crate) mod tests;
