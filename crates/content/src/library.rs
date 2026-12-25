//! Named, editable content and ordered mod overrides. Each preparation takes a
//! snapshot; readers reuse captured bytes instead of reopening mutable inputs.
use crate::localization::{self, Language, TextLanguage};
use crate::media::StorageKey;
use crate::prelude::*;
use crate::prepared::ScriptSources;
use crate::resources::{Erased, Key, NativeBindings, Registry};
use anyhow::ensure;
use resonance_formats::PackageInventory;
use serde::de;
use std::any::TypeId;
use std::{
    collections::{HashMap, HashSet},
    fmt,
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use symphonia_script::authored::AssetReference;

mod opened;
use opened::Opened;
mod source;
pub use resonance_audio::stream::StreamReader;
pub use source::ordered;
pub use source::{Source, SourceOrigin, reject_links};
mod capture;
#[cfg(feature = "media-export")]
pub mod editable;
mod members;
pub use capture::Capture;
pub use members::BaseMembers;
mod collection;
pub use collection::COLLECTION_SUFFIX;
mod mods;
pub use mods::{check_mod_root, discover_mods, init_mod, select_mods, starter_manifest};
pub use resonance_formats::{MANIFEST, Manifest};
mod metadata;
mod selection;
pub(crate) use resonance_formats::json::decode as decode_value;

/// The same strict JSONC codec is used by importers and selected runtime input.
pub fn decode<T: de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    Ok(serde_json::from_value(decode_value(bytes)?)?)
}

/// Named selections always use the metadata and the bytes of one reader.
pub(crate) trait Documents: crate::media::Reader + Sized {
    /// Named content needs the catalogue from the same capture as its bytes.
    fn metadata(&self) -> Result<Library> {
        self.admissions()
            .cloned()
            .context("content namespace is unavailable")
    }

    /// Read first so a cached document cannot bypass selection or cancellation.
    /// Other files and readers without an index decode their own bytes.
    fn selected_json<T: de::DeserializeOwned + Send + Sync + 'static>(
        &mut self,
        path: &str,
        limit: usize,
    ) -> Result<Arc<T>> {
        let bytes = self.read_file(path, limit)?;
        decode_selected(self, path, &bytes).with_context(|| format!("decode content {path}"))
    }
}
impl<T: crate::media::Reader> Documents for T {}

/// Read and bound the input before calling this, so a shared admission never
/// bypasses dependency capture, cancellation or the reader's own selection.
pub(crate) fn decode_selected<T: de::DeserializeOwned + Send + Sync + 'static>(
    reader: &impl crate::media::Reader,
    path: &str,
    bytes: &Arc<[u8]>,
) -> Result<Arc<T>> {
    if let Some(namespace) = reader.admissions()
        && let Some(document) = namespace.index.selected(path, bytes)
        && let Ok(row) = document.typed.clone().downcast::<T>()
    {
        return Ok(row);
    }
    decode(bytes).map(Arc::new)
}

pub const VERSION: u32 = 165;
const ENGLISH: (&str, &str) = ("english", "english");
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
        (self.version == VERSION).require_with(|| {
            format!(
                "unsupported cooked layout {}; expected {VERSION}; recook the original game",
                self.version
            )
        })?;
        (self.game == GAME)
            .require_with(|| format!("unsupported cooked game {}; expected {GAME}", self.game))
    }
}

/// One gameplay lookup namespace. IDs use canonical unsigned decimal keys; bank
/// members get a separate mapping under their named bank, not a new global ID.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, symphonia_script::AssetSchema)]
#[serde(transparent)]
pub struct Mappings(BTreeMap<u32, String>);

impl<'de> Deserialize<'de> for Mappings {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(symphonia_script::schema::id_table(deserializer)?).map_err(de::Error::custom)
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
        matches
            .next()
            .is_none()
            .require_with(|| format!("ambiguous resource {target}"))?;
        Ok(id)
    }
}

pub use resonance_formats::validate_path;

#[derive(Debug, Clone)]
pub struct Mod {
    pub name: String,
    pub root: PathBuf,
}

/// The physical file that supplied a public member. Metadata enters
/// composition separately, while media retain their selector for runtime.
#[derive(Clone)]
struct Member {
    via: Arc<str>,
    media: Option<crate::media::Binding>,
}

#[derive(Clone)]
struct Layer {
    manifest: Option<Manifest>,
    members: Arc<HashMap<Arc<str>, Member>>,
    media: BTreeMap<String, Arc<str>>,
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
            media: Default::default(),
        }
    }

    fn physical<'a>(&'a self, path: &'a str) -> &'a str {
        self.media.get(path).map_or(path, Arc::as_ref)
    }

    fn source_path<'a>(&'a self, path: &'a str) -> &'a str {
        let path = self.physical(path);
        self.members.get(path).map_or(path, |entry| &entry.via)
    }

    fn describe(&self, path: &str) -> String {
        match self.members.get(path) {
            Some(entry) => format!("{}: {} member {path}", self.name, entry.via),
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
        let path = self.physical(path);
        self.source
            .open(path)
            .with_context(|| format!("{} ({}): {path}", self.name, self.source.origin()))
    }
}

/// Symbolic links are never content: not every supported platform has them,
/// and a link could leave its layer.
fn ensure_regular(kind: fs::FileType, directory: bool, layer: &str, path: &str) -> Result<()> {
    (!kind.is_symlink()).require_with(|| format!("symbolic links are not supported in content; copy the file or directory instead ({layer}: {path})"))?;
    (kind.is_file() || directory && kind.is_dir())
        .require_with(|| format!("content resource is not a regular file in {layer}: {path}"))
}

#[derive(Default)]
struct IndexedFile {
    layer: Option<usize>,
    overrides: Option<OverrideChain>,
    document: Option<Box<metadata::Document>>,
}

impl IndexedFile {
    fn select(
        &mut self,
        path: &str,
        ordinal: usize,
        layers: &[Layer],
        edits: &mut HashMap<String, TextEdits>,
    ) -> Result<()> {
        // A localized member must agree with the ordinary entry in its own
        // layer and the previous selection, including a base-language override.
        if path.contains('#') {
            layers[ordinal].check_member_kind(path, self.layer.map(|id| &layers[id]))?;
        }
        if let Some(base) = self.layer.replace(ordinal)
            && base != ordinal
        {
            // A whole script replaces its last patch as well as the original input.
            let previous = edits
                .remove(path)
                .and_then(|mut edits| edits.patches.pop())
                .map_or(base, |(layer, _)| layer);
            self.record_override(path, &layers[previous], &layers[ordinal]);
        }
        Ok(())
    }

    fn record_override(&mut self, path: &str, previous: &Layer, replacement: &Layer) {
        Arc::make_mut(self.overrides.get_or_insert_with(Default::default)).push(Override {
            path: path.into(),
            previous: previous.name.clone(),
            replacement: replacement.name.clone(),
        });
    }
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

struct Index {
    descriptor: Descriptor,
    language: String,
    languages: Vec<TextLanguage>,
    audio_language: String,
    audio_languages: Vec<TextLanguage>,
    layers: Vec<Layer>,
    files: BTreeMap<Arc<str>, IndexedFile>,
    // Diffs are rare and belong to script paths, never to metadata or media.
    edits: HashMap<String, TextEdits>,
    directories: HashSet<Arc<str>>,
    registry: &'static Registry,
    catalogues: BTreeMap<TypeId, Erased>,
    native: OnceLock<crate::resources::NativeIndex>,
    artes: OnceLock<Arc<crate::arte::Catalogue>>,
    scripts: Mutex<Option<ScriptSources>>,
    writers: BTreeMap<String, metadata::Writers>,
}

impl Index {
    fn document(&self, path: &str) -> Option<&metadata::Document> {
        self.files.get(path)?.document.as_deref()
    }

    fn selected(&self, path: &str, bytes: &Arc<[u8]>) -> Option<&metadata::Document> {
        self.document(path)
            .filter(|document| crate::same_bytes(&document.bytes, bytes))
    }

    fn open_file(&self, path: &str) -> Result<Opened> {
        let ordinal = self.files[path]
            .layer
            .context("selected file has no source layer")?;
        let source = self.edits.get(path).map_or(path, |edits| &edits.source);
        self.layers[ordinal]
            .open(source)?
            .with_context(|| format!("selected content resource disappeared: {source}"))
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
            .get_key_value(english.as_str())
            .map(|(selected, _)| selected.as_ref())
            .with_context(|| format!("missing message table {english}"))
    }

    fn patch(&mut self, target: &str, ordinal: usize) -> Result<()> {
        let layers = &self.layers;
        let layer = &layers[ordinal];
        (target != "overlay.sym" && !target.ends_with(".patch.sym")).require_with(|| {
            format!("cannot diff an already executed metadata patch: {target}.patch")
        })?;
        if target.ends_with(".messages") && !self.files.contains_key(target) {
            let english = self
                .message_table(target)
                .with_context(|| format!("{}: {target}.patch needs a message table", layer.name))?;
            // Keep only the selection. Reopen the files lazily for each preparation.
            let base = &self.files[english];
            let edits = self
                .edits
                .get(english)
                .cloned()
                .unwrap_or_else(|| TextEdits::new(english));
            let inherited = IndexedFile {
                layer: base.layer,
                overrides: base.overrides.clone(),
                document: None,
            };
            self.edits.insert(target.into(), edits);
            self.files.insert(target.into(), inherited);
        }
        let file = self
            .files
            .get_mut(target)
            .with_context(|| format!("{}: {target}.patch needs an inherited script", layer.name))?;
        let base = file.layer.context("script has no base layer")?;
        file.document
            .is_none()
            .require_with(|| format!("cannot apply a text diff to metadata: {target}"))?;
        let edits = self
            .edits
            .entry(target.into())
            .or_insert_with(|| TextEdits::new(target));
        (base != ordinal || edits.source != target)
            .require_with(|| format!("{} supplies both {target} and {target}.patch", layer.name))?;
        let previous = edits.patches.last().map_or(base, |(ordinal, _)| *ordinal);
        edits.patches.push((ordinal, target.into()));
        file.record_override(target, &layers[previous], layer);
        Ok(())
    }

    /// Make this layer visible before executing its metadata patches.
    fn select_layer(
        &mut self,
        ordinal: usize,
        entries: Vec<(Arc<str>, selection::Kind)>,
        namespace: &mut PackageInventory,
        reserved: &mut Vec<Arc<str>>,
    ) -> Result<Vec<Arc<str>>> {
        use selection::Kind;
        let mut paths = Vec::new();
        let mut patches = Vec::new();
        for (path, kind) in entries {
            if ordinal != 0 {
                namespace.overlay(path.clone(), matches!(kind, Kind::Directory))?;
            }
            match kind {
                Kind::Collection => reserved.push(path),
                Kind::ScriptPatch => {
                    patches.push((!path.starts_with("localization/english/"), path))
                }
                Kind::Resource if path.as_ref() != DESCRIPTOR && path.ends_with(".jsonc") => {
                    paths.push(path)
                }
                Kind::Resource => {
                    if ordinal == 0 {
                        self.files.entry(path).or_default().layer = Some(ordinal);
                    } else {
                        self.files.entry(path.clone()).or_default().select(
                            &path,
                            ordinal,
                            &self.layers,
                            &mut self.edits,
                        )?;
                    }
                }
                _ => {}
            }
        }
        paths.sort();
        // A mod can supply an English edit and translate that edit in the same layer.
        patches.sort_unstable();
        for (_, patch) in patches {
            let target = patch.strip_suffix(".patch").expect("script patch");
            namespace.overlay(target.into(), false)?;
            self.patch(target, ordinal)?;
        }
        // A language-only mod can supply an alternate image or recording
        // for a logical resource defined in a lower layer.
        let layer = &self.layers[ordinal];
        for path in layer.media.keys() {
            self.files
                .get_mut(path.as_str())
                .filter(|file| file.layer.is_some())
                .with_context(|| format!("{}: missing media owner {path}", layer.name))?
                .select(path, ordinal, &self.layers, &mut self.edits)?;
        }
        Ok(paths)
    }
}

/// Immutable admitted metadata shared by every preparation. Media remain lazy
/// and are pinned on their first selected read. Reopening creates a new namespace.
#[derive(Clone)]
pub struct Library {
    index: Arc<Index>,
}

impl fmt::Debug for Library {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Library")
            .field("language", &self.language())
            .field("audio_language", &self.audio_language())
            .field("layers", &self.index.layers.len())
            .field("files", &self.index.files.len())
            .field("families", &self.index.catalogues.len())
            .finish_non_exhaustive()
    }
}

// Listing can use the scanned declarations of every language before
// composition keeps just the selected text and audio for gameplay.
#[derive(Clone)]
struct Inputs {
    descriptor: Descriptor,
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
            let origin = layer.source.origin();
            (!name.trim().is_empty()
                && !name.chars().any(char::is_control)
                && names.insert(name.clone()))
            .require_with(|| format!("invalid or duplicate mod name {name:?}"))?;
            roots.insert(origin).require_with(|| {
                format!("content layer is enabled twice: {}", layer.source.origin())
            })?;
            layers.push(layer);
        }
        let mut choices = selection::Choices::default();
        let inventories = layers
            .into_iter()
            .enumerate()
            .map(|(ordinal, layer)| choices.scan(Some(ordinal), layer))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            descriptor,
            choices,
            inventories,
        })
    }

    fn select(mut self, languages: Option<(&str, &str)>) -> Result<Library> {
        let (registry, root) = crate::resources::registry()?;
        let (language, audio_language) = self.choices.select(languages.unwrap_or(ENGLISH));
        if languages.is_some() {
            for inventory in &mut self.inventories {
                inventory.localize(&language, &audio_language)?;
            }
        }
        let mut index = Index {
            descriptor: self.descriptor,
            language,
            audio_language,
            layers: Vec::with_capacity(self.inventories.len()),
            registry,
            languages: Vec::new(),
            audio_languages: Vec::new(),
            files: BTreeMap::new(),
            directories: HashSet::new(),
            edits: HashMap::new(),
            catalogues: BTreeMap::new(),
            native: OnceLock::new(),
            artes: OnceLock::new(),
            scripts: Mutex::default(),
            writers: BTreeMap::new(),
        };
        let checks = index.compose(self.inventories, root)?;
        let options = index
            .typed(crate::options::PATH)
            .and_then(|v| v.downcast_ref());
        (index.languages, index.audio_languages) = self.choices.finish(options)?;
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
                layer.media.keys().map(String::as_str).filter(move |path| {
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

    /// Walk the selected paths in namespace order without opening their files.
    pub fn files_under(&self, directory: &str) -> Result<impl Iterator<Item = &str>> {
        validate_path(directory)?;
        (!self.contains_key(directory))
            .require_with(|| format!("content namespace is not a directory: {directory}"))?;
        let prefix: Arc<str> = format!("{directory}/").into();
        Ok(self
            .index
            .files
            .range(prefix.clone()..)
            .take_while(move |(path, _)| path.starts_with(prefix.as_ref()))
            .map(|(path, _)| path.as_ref()))
    }

    pub(crate) fn script_cache(&self) -> std::sync::MutexGuard<'_, Option<ScriptSources>> {
        self.index.scripts.lock().unwrap()
    }

    pub fn same_namespace(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.index, &other.index)
    }

    pub fn contains_key(&self, path: &str) -> bool {
        self.index.files.contains_key(path)
    }

    pub(crate) fn admitted_metadata(&self, path: &str, bytes: &Arc<[u8]>) -> bool {
        self.index.selected(path, bytes).is_some()
            || path == DESCRIPTOR
                && serde_json::to_vec_pretty(self.descriptor())
                    .is_ok_and(|selected| selected.as_slice() == bytes.as_ref())
    }
    /// Join learning sheets and native priorities only for consumers of gameplay rules.
    /// Each language or mod selection has its own immutable index.
    pub fn artes(&self) -> Result<Arc<crate::arte::Catalogue>> {
        let slot = &self.index.artes;
        if let Some(ready) = slot.get() {
            return Ok(ready.clone());
        }
        let selected = crate::arte::Catalogue::from_library(self)?;
        Ok(slot.get_or_init(|| Arc::new(selected)).clone())
    }

    pub fn catalogue<T: Resource>(&self) -> Result<&Catalogue<T>> {
        self.index.catalogue()
    }

    /// Look up the admitted row without capturing the underlying file.
    /// Use Snapshot::resource when the selection must travel with the scene.
    pub fn entry<T: Resource>(&self, key: &Key<T>) -> Result<&T> {
        self.catalogue::<T>()?.get(key)
    }

    pub(crate) fn optional_document<T: Send + Sync + 'static>(
        &self,
        path: &str,
    ) -> Result<Option<&T>> {
        self.contains_key(path)
            .then(|| self.document(path))
            .transpose()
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

    pub fn asset_reference(&self, kind: &str, key: &str) -> Result<AssetReference> {
        Ok(AssetReference {
            family: self.checked_kind(kind, key, None)?.into(),
            key: key.into(),
        })
    }

    pub fn validate_asset_type(&self, expected: &str, reference: &AssetReference) -> Result<()> {
        self.checked_kind(expected, &reference.key, Some(&reference.family))
            .map(drop)
    }

    /// Resolve slots only against this library's immutable full catalogue.
    pub fn referenced_resources<T: Resource>(
        &self,
        document: &str,
    ) -> Result<impl Iterator<Item = &Key<T>>> {
        let selected = self
            .index
            .document(document)
            .with_context(|| format!("unadmitted metadata document {document}"))?;
        let rows = self.catalogue::<T>()?;
        Ok(selected
            .resources(T::FAMILY)
            .map(|(slot, _)| rows.key(slot).expect("admitted resource slot")))
    }

    /// Exact Rust-schema reference locations retain source array order for diagnostics.
    pub fn reference_properties<T: Resource>(
        &self,
        document: &str,
        key: &Key<T>,
        prefix: &str,
    ) -> Vec<&str> {
        let Ok(slot) = self.catalogue().and_then(|rows| rows.resolve(key)) else {
            return Vec::new();
        };
        self.index
            .document(document)
            .into_iter()
            .flat_map(|doc| doc.resources(T::FAMILY))
            .filter_map(|(target, property)| {
                (target == slot && property.starts_with(prefix)).then_some(property)
            })
            .collect()
    }

    pub fn provenance(&self, path: &str, property: &str) -> Option<Contribution> {
        self.index.provenance(path, property)
    }

    /// A semantic check can combine fields contributed by different mods.
    /// Attribute it to the changed descendants or the enclosing definition.
    pub fn property_context(&self, document: &str, property: &str) -> String {
        let mut sources = String::new();
        for (field, writer) in self
            .property_sources(document)
            .filter(|(field, _)| field.starts_with(property))
        {
            sources.push_str(&format!("\n  {field} written by {writer}"));
        }
        if sources.is_empty()
            && let Some(source) = self.provenance(document, property)
        {
            sources = format!(" written by {source}");
        }
        format!("{document}{property}{sources}")
    }

    pub(crate) fn attribute(&self, document: &str, error: anyhow::Error) -> anyhow::Error {
        let property = error
            .downcast_ref::<crate::resources::PropertyError>()
            .map_or("$", |error| error.path.as_str());
        let context = self.property_context(document, property);
        error.context(context)
    }

    pub fn validate_asset(&self, reference: &AssetReference) -> Result<()> {
        self.validate_asset_type(&reference.family, reference)
    }
    pub fn native_key<T: Resource>(&self, id: u32) -> Result<Key<T>> {
        self.native_binding(T::FAMILY, id)?
            .cloned()
            .with_context(|| format!("unbound original {} selector {id}", T::FAMILY))
    }

    /// Convert an untyped script or save reference only through the selected catalogue.
    pub fn resource_key<T: Resource>(&self, reference: &AssetReference) -> Result<&Key<T>> {
        (reference.family == T::FAMILY)
            .require_with(|| format!("expected {}, got {}", T::FAMILY, reference.family))?;
        self.catalogue()?.named(&reference.key)
    }

    /// First position of each resource in a native scan, including aliased selectors.
    pub fn native_priorities<T: Resource>(&self, path: &str) -> Result<BTreeMap<Key<T>, u32>> {
        let mut priorities = BTreeMap::new();
        if let Some(bindings) = self.optional_document::<NativeBindings<T>>(path)? {
            for (id, key) in bindings.iter() {
                priorities.entry(key.clone()).or_insert(id);
            }
        }
        Ok(priorities)
    }

    /// Command-line layer order is explicit; the last directory has priority.
    /// Each directory names its package and compatible engine versions in mod.jsonc.
    pub fn open_paths(root: &Path, mods: &[PathBuf]) -> Result<Self> {
        Inputs::paths(root, mods)?.select(Some(ENGLISH))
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
        Inputs::directories(root, mods)?.select(Some(ENGLISH))
    }

    pub fn open_with_languages(root: &Path, mods: &[Mod], text: &str, audio: &str) -> Result<Self> {
        Inputs::directories(root, mods)?.select(Some((text, audio)))
    }

    /// All storage types share one ordered namespace, admission and capture path.
    pub fn from_sources(base: Source, mods: &[(String, Source)]) -> Result<Self> {
        Self::from_sources_with_languages(base, mods, ENGLISH.0, ENGLISH.1)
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
        self.index.property_sources(path)
    }

    pub fn snapshot(&self) -> Snapshot<'static> {
        self.prepare(Diagnostics::default(), &|| false)
    }

    /// Each preparation owns one cancellation and recovery policy. Concurrent
    /// views inherit both, even when reading inputs already held in memory.
    pub fn prepare<'job>(
        &self,
        diagnostics: Diagnostics,
        cancelled: Cancelled<'job>,
    ) -> Snapshot<'job> {
        Snapshot {
            diagnostics,
            cancelled,
            library: self.clone(),
            captured: Default::default(),
            message_tables: Default::default(),
            scripts: None,
            streams: BTreeMap::new(),
            reused: None,
            source: None,
            read_locks: BTreeMap::new(),
            missing: BTreeSet::new(),
        }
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

pub type Cancelled<'job> = &'job (dyn Fn() -> bool + Sync);

/// Captures each input on its first read. Parsing and compilation all
/// use these same bytes. Startup-resolved metadata stays fixed; a new preparation
/// can capture edits to ordinary media without recomposing the namespace.
pub struct Snapshot<'job> {
    cancelled: Cancelled<'job>,
    pub(crate) diagnostics: Diagnostics,
    pub(crate) library: Library,
    pub(crate) captured: crate::prepared::Captured,
    message_tables: MessageTables,
    pub(crate) scripts: Option<ScriptSources>,
    streams: BTreeMap<StorageKey, StreamReader>,
    // A temporary read source, discarded when producing Files; never an inherited scene owner.
    reused: Option<Arc<crate::prepared::Files>>,
    source: Option<Arc<Mutex<Snapshot<'job>>>>,
    read_locks: BTreeMap<StorageKey, Arc<Mutex<()>>>,
    missing: BTreeSet<StorageKey>,
}

impl Snapshot<'static> {
    /// A battle selects its formation on the game thread before handing the
    /// pinned inputs to a cancellable worker. Views already belong to a job.
    pub fn scoped<'job>(
        self,
        diagnostics: Diagnostics,
        cancelled: Cancelled<'job>,
    ) -> Result<Snapshot<'job>> {
        self.source
            .is_none()
            .require("cannot change the policy of a preparation view")?;
        Ok(Snapshot {
            diagnostics,
            cancelled,
            source: None,
            ..self
        })
    }
}

impl<'job> Snapshot<'job> {
    pub fn check(&self) -> Result<()> {
        ensure!(
            !(self.cancelled)(),
            crate::diagnostics::PreparationCancelled
        );
        Ok(())
    }

    pub fn cancelled(&self) -> Cancelled<'job> {
        self.cancelled
    }

    pub fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }

    /// Cancellation takes precedence over recovery of an optional dependency.
    pub fn preload<T>(
        &mut self,
        scope: &str,
        load: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<Option<T>> {
        self.diagnostics
            .clone()
            .preload(scope, &self.cancelled(), || load(self))
    }

    /// A scene can inherit the fixed startup inputs, but never another scene.
    /// Tools use `snapshot()` to keep seeing current filesystem edits.
    pub fn with_common(mut self, common: &crate::prepared::Files) -> Result<Self> {
        (self.source.is_none()
            && self.reused.is_none()
            && self.captured.common.is_none()
            && self.captured.local.bytes.is_empty()
            && self.captured.local.bindings.is_empty()
            && self.streams.is_empty()
            && self.missing.is_empty())
        .require("choose startup inputs before capturing a scene")?;
        common
            .library()
            .is_some_and(|library| self.uses_library(library))
            .require("startup inputs belong to a different content namespace")?;
        self.captured.common = Some(common.startup_bytes()?);
        self.captured
            .overrides
            .include(&common.captured.overrides, |path| !script_input(path));
        Ok(self)
    }

    pub fn library(&self) -> &Library {
        &self.library
    }
    pub fn catalogue<T: Resource>(&self) -> Result<&Catalogue<T>> {
        self.library.catalogue()
    }

    pub fn document<T: Send + Sync + 'static>(&mut self, path: &str) -> Result<&T> {
        self.read(path, JSON_LIMIT)?;
        self.library.document(path)
    }

    pub fn document_arc<T: Send + Sync + 'static>(&mut self, path: &str) -> Result<Arc<T>> {
        self.read(path, JSON_LIMIT)?;
        self.library.document_arc(path)
    }

    pub(crate) fn capture_document<T: Clone + Send + Sync + 'static>(
        &mut self,
        path: &str,
    ) -> Result<T> {
        self.document(path).cloned()
    }

    pub fn capture_catalogue<T: Resource>(&mut self) -> Result<Catalogue<T>> {
        let catalogue = self.catalogue::<T>()?.clone();
        for (key, _) in catalogue.iter() {
            self.read(&key.entry_path(), JSON_LIMIT)?;
        }
        Ok(catalogue)
    }
    pub fn resource<T: Resource>(&mut self, key: &Key<T>) -> Result<&T> {
        self.read(&key.entry_path(), JSON_LIMIT)?;
        self.library.entry(key)
    }

    pub fn capture_resource<T: Resource + Clone>(&mut self, key: &Key<T>) -> Result<T> {
        self.resource(key).cloned()
    }

    /// Runtime transitions may reuse requested bytes from their preceding
    /// preparation. Output Files own only those bytes, never this scene owner.
    pub fn reuse(&mut self, files: Arc<crate::prepared::Files>) -> Result<()> {
        // Views resolve first reads through their shared source alone.
        self.source
            .is_none()
            .require("reused inputs must be chosen before a capture is shared")?;
        files
            .library()
            .is_some_and(|library| self.uses_library(library))
            .require("reused inputs belong to a different content namespace")?;
        self.reused = Some(files);
        Ok(())
    }

    /// Add a prepared selection to this capture. First reads still win and
    /// later lookups continue using the original seed, even on failure.
    pub fn include(&mut self, files: &Arc<crate::prepared::Files>) -> Result<()> {
        let previous = self.reused.clone();
        self.reuse(files.clone())?;
        let result = files
            .keys()
            .try_for_each(|name| self.read(name, crate::preparation::ASSET_LIMIT).map(drop));
        self.reused = previous;
        result
    }

    pub fn uses_library(&self, library: &Library) -> bool {
        self.library.same_namespace(library)
    }

    pub fn contains_key(&self, path: &str) -> bool {
        self.captured.get(path).is_some()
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
        self.check()?;
        if optional && path.contains('#') && self.library.media(path).is_none() {
            crate::media::validate_name(path)?;
            return Ok(None);
        }
        let key = self.storage_key(path)?;
        let bytes = if let Some(bytes) = self.captured.get_key(&key) {
            Self::bounded(&key, bytes, limit)?
        } else {
            self.select_path(&key, self.source.clone(), Some(limit), |reader| {
                reader.load(&key, limit, optional)
            })?
        };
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

    fn bounded(path: &StorageKey, bytes: &Arc<[u8]>, limit: usize) -> Result<Option<Arc<[u8]>>> {
        (bytes.len() <= limit)
            .require_with(|| format!("content resource exceeds {limit} bytes: {path}"))?;
        Ok(Some(bytes.clone()))
    }

    fn load(
        &mut self,
        path: &StorageKey,
        limit: usize,
        optional: bool,
    ) -> Result<Option<Arc<[u8]>>> {
        if let Some(bytes) = self.captured.get_key(path) {
            return Self::bounded(path, bytes, limit);
        }
        let bytes = if let Some(bytes) = self.selected_bytes(path) {
            bytes
        } else if path.as_str() == DESCRIPTOR {
            serde_json::to_vec_pretty(self.library.descriptor())?.into()
        } else {
            let bytes = if let Some(stream) = self.streams.get(path) {
                Opened::read_bounded(stream.clone(), stream.len()?, limit)
                    .with_context(|| format!("read captured stream {path}"))?
            } else if let Some(file) = self.open_optional(path, limit)? {
                file.read(limit)
                    .with_context(|| format!("read content {path}"))?
            } else {
                optional.require_with(|| format!("missing content resource {path}"))?;
                self.missing.insert(path.clone());
                return Ok(None);
            };
            self.captured.disk_bytes += bytes.len() as u64;
            bytes
        };
        let selected = Self::bounded(path, &bytes, limit)?;
        self.captured.record(path, bytes);
        self.record_overrides(path.as_str());
        Ok(selected)
    }

    pub fn json<T: de::DeserializeOwned>(&mut self, path: &str, limit: usize) -> Result<T> {
        decode(&self.read(path, limit)?).with_context(|| format!("decode content {path}"))
    }

    pub fn field(&mut self, id: u32) -> Result<String> {
        use crate::field::document::Definition;
        let key = self.library.native_key::<Definition>(id)?;
        self.library
            .resource_entry(Definition::FAMILY, key.as_str())
    }

    pub fn movie(&mut self, id: u32) -> Result<String> {
        let key = self.library.native_key::<crate::movie::Definition>(id)?;
        Ok(self.capture_resource(&key)?.file)
    }

    /// Only playback requests survive publication. Pin the immediate
    /// preparation, without extending the lifetime of an ancestor's stream.
    pub(crate) fn pin_stream(&mut self, name: &str) -> Result<()> {
        let path = self.storage_key(name)?;
        let stream = self.open_stream(name)?;
        if let Some(source) = &self.source {
            source
                .lock()
                .unwrap()
                .captured
                .pinned
                .insert(path.clone(), stream.clone());
        }
        self.captured.pinned.insert(path, stream);
        Ok(())
    }

    /// Keep a stream on its originally selected file across replacements.
    pub fn open_stream(&mut self, name: &str) -> Result<StreamReader> {
        self.check()?;
        let path = self.storage_key(name)?;
        (name != DESCRIPTOR).require_with(|| format!("metadata is not a stream: {name}"))?;
        if let Some(stream) = self.streams.get(&path) {
            return Ok(stream.clone());
        }
        self.select_path(&path, self.source.clone(), None, |reader| {
            if let Some(stream) = reader.streams.get(&path) {
                return Ok(stream.clone());
            }
            reader
                .library
                .index
                .document(path.as_str())
                .is_none()
                .require_with(|| format!("resolved metadata is not a media stream: {path}"))?;
            let stream = if let Some(bytes) = reader
                .captured
                .get_key(&path)
                .cloned()
                .or_else(|| reader.selected_bytes(&path))
            {
                reader.captured.record(&path, bytes.clone());
                StreamReader::from_bytes(bytes)
            } else {
                reader
                    .open_optional(&path, usize::MAX)?
                    .with_context(|| format!("missing content stream {path}"))?
                    .into_stream()?
            };
            reader.record_overrides(path.as_str());
            reader.streams.insert(path.clone(), stream.clone());
            Ok(stream)
        })
    }

    fn open_optional(&mut self, key: &StorageKey, limit: usize) -> Result<Option<Opened>> {
        let path = key.as_str();
        if self.missing.contains(key) {
            return Ok(None);
        }
        if let Some(layer) = key.layer {
            return self.library.index.layers[layer].source.open(path);
        }
        (!self.library.index.directories.contains(path))
            .require_with(|| format!("content resource is not a file: {path}"))?;
        let index = &self.library.index;
        if !index.files.contains_key(path) {
            return Ok(None);
        }
        let (file, table) = index.open_selected(&self.message_tables, path, limit)?;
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
    /// Asset patches and scene snapshots read the same selected source. Join
    /// the selected, patched message table before applying script diffs.
    fn read_script(
        &self,
        tables: &MessageTables,
        path: &str,
        language: &str,
        limit: usize,
    ) -> Result<Script<'_>> {
        let mut bytes = self.open_file(path)?.read(limit)?;
        let mut messages = None;
        if let Some(stem) = path.strip_suffix(".sym")
            && let Some(separator) = symphonia_script::compiler::message_separator(&bytes)
        {
            let name = self.message_table(&format!("localization/{language}/{stem}.messages"))?;
            let remaining = limit
                .checked_sub(bytes.len() + separator.len())
                .with_context(|| format!("content resource exceeds {limit} bytes: {path}"))?;
            let (table, _) = self.open_selected(tables, name, remaining)?;
            let table = table.read(remaining)?;
            bytes = [bytes.as_ref(), separator.as_bytes(), table.as_ref()]
                .concat()
                .into();
            messages = Some((name, table));
        }
        if let Some(edits) = self.edits.get(path) {
            for (ordinal, target) in &edits.patches {
                bytes = apply_text_patch(&self.layers[*ordinal], target, &bytes, limit)?;
            }
        }
        Ok(Script { bytes, messages })
    }

    fn open_selected(
        &self,
        tables: &MessageTables,
        path: &str,
        limit: usize,
    ) -> Result<(Opened, Option<&OverrideChain>)> {
        if !script_input(path) {
            return Ok((self.open_file(path)?, None));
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
        let Script { bytes, messages } = self.read_script(tables, path, &self.language, limit)?;
        // Validate after the last table patch, whether a script is joining
        // the table or a mod author is checking it directly.
        if let Some(mut slot) = slot {
            symphonia_script::compiler::validate_messages(path, std::str::from_utf8(&bytes)?)?;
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
        use symphonia_script::compiler::message_separator;

        let index = &self.index;
        if !index.edits.contains_key(path) {
            return index.open_file(path)?.read(JSON_LIMIT);
        }
        let Script { bytes, messages } =
            index.read_script(&Default::default(), path, &index.language, JSON_LIMIT)?;
        let Some((name, table)) = messages else {
            message_separator(&bytes).is_none().require_with(|| format!("{path}.patch adds a localization marker that would change how the replacement loads"))?;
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
        (!diff.hunks().is_empty()).require("empty script patch")?;
        let base = std::str::from_utf8(base)?.replace("\r\n", "\n");
        let result = diffy::apply(&base, &diff)?;
        (result.len() <= limit).require_with(|| format!("patched script exceeds {limit} bytes"))?;
        Ok(result.into_bytes().into())
    };
    apply().with_context(|| format!("{}: applying {patch} to {path}", layer.name))
}

#[cfg(test)]
pub(crate) mod tests;
