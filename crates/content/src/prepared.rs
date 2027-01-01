//! Immutable bytes captured from current named content. Media streams retain their own handles.
use crate::prelude::*;
use crate::{
    library::{Override, OverrideChain, StreamReader, script_input},
    media::{Binding, StorageKey},
    resources::Key,
};

use symphonia_script::compiler::{Diagnostic, Import, SourceResolver, scenario::Definitions};

/// Startup and scene selections have the same representation. Sharing these
/// three sets never retains a scene's streams, diagnostic report or counters.
#[derive(Clone, Default)]
pub(crate) struct Inputs {
    pub(crate) bytes: Arc<BTreeMap<StorageKey, Arc<[u8]>>>,
    pub(crate) bindings: Arc<BTreeMap<Arc<str>, Binding>>,
    /// Songs and sounds can share a FLAC. Opening a stream does not make
    /// any of its public aliases resident.
    resident_recordings: Arc<BTreeSet<String>>,
}

impl Inputs {
    fn include_bindings(&mut self, other: &Self) {
        Arc::make_mut(&mut self.resident_recordings)
            .extend(other.resident_recordings.iter().cloned());
        Arc::make_mut(&mut self.bindings).extend(
            other
                .bindings
                .iter()
                .map(|(name, binding)| (name.clone(), binding.clone())),
        );
    }
}

/// Selected inputs shared by an in-progress snapshot and its prepared views.
#[derive(Clone, Default)]
pub(crate) struct Captured {
    pub(crate) local: Inputs,
    pub(crate) common: Option<Inputs>,
    /// Only streams explicitly requested for later playback. Ordinary decoder
    /// inputs keep their own handles and expire when their snapshots close.
    pub(crate) pinned: BTreeMap<StorageKey, StreamReader>,
    pub(crate) disk_bytes: u64,
    pub(crate) overrides: Overrides,
}

/// A path has one immutable override chain in a namespace. Preserve first-read order
/// for sequential preparations and materialize the public diagnostic slice on demand.
#[derive(Clone, Default)]
pub(crate) struct Overrides {
    chains: indexmap::IndexMap<String, OverrideChain>,
    report: std::sync::OnceLock<Arc<[Override]>>,
}

impl Overrides {
    pub(super) fn get(&self, path: &str) -> Option<&OverrideChain> {
        self.chains.get(path)
    }

    pub(super) fn record(&mut self, path: &str, chain: Option<&OverrideChain>) {
        if let Some(chain) = chain
            && !self.chains.contains_key(path)
        {
            self.chains.insert(path.into(), chain.clone());
            self.report.take();
        }
    }

    pub(super) fn include(&mut self, other: &Self, selected: impl Fn(&str) -> bool) {
        for (path, chain) in &other.chains {
            if selected(path) {
                self.record(path, Some(chain));
            }
        }
    }

    fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.chains.retain(|path, _| keep(path));
        self.report.take();
    }

    pub(super) fn sort(&mut self) {
        self.chains.sort_keys();
        self.report.take();
    }

    pub(super) fn rows(&self) -> &[Override] {
        self.report.get_or_init(|| {
            self.chains
                .values()
                .flat_map(|chain| chain.iter().cloned())
                .collect()
        })
    }
}

/// A compiler sees precisely the immutable modules read for this entry.
/// Holding their bytes leaves the snapshot free to capture dependent media.
#[derive(Clone)]
pub struct ScriptSources(Arc<Modules>);

struct Module {
    path: Arc<str>,
    bytes: Arc<[u8]>,
    import: Import,
}

struct Modules {
    // In capture order, so an unchanged tree compares without reindexing it.
    files: indexmap::IndexMap<Arc<str>, Arc<Module>>,
    definitions: std::sync::OnceLock<Result<Definitions, Diagnostic>>,
}

impl ScriptSources {
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .files
            .iter()
            .map(|(name, file)| (name.as_ref(), std::str::from_utf8(&file.bytes).unwrap()))
    }

    pub(crate) fn definitions(&self) -> Result<&Definitions> {
        let registry = crate::resources::registry()?.0;
        Ok(self
            .0
            .definitions
            .get_or_init(|| {
                let mut definitions = Definitions::from_sources(self)?;
                for descriptor in &registry.descriptors {
                    if let crate::resources::Pattern::Resource { family, root, .. } =
                        descriptor.pattern
                    {
                        definitions.register_asset_root(family, root);
                    }
                }
                Ok(definitions)
            })
            .as_ref()
            .map_err(Clone::clone)?)
    }
}

impl SourceResolver for ScriptSources {
    fn source(&self, module: &str) -> Option<&str> {
        std::str::from_utf8(&self.0.files.get(module)?.bytes).ok()
    }
    fn import(&self, module: &str) -> Option<&Import> {
        Some(&self.0.files.get(module)?.import)
    }
}

impl Captured {
    // Executable inputs are always local, even during startup inheritance.
    fn modules(&self) -> impl Iterator<Item = (&Arc<str>, &Arc<[u8]>)> {
        self.local
            .bytes
            .range(StorageKey::from("scripts/")..)
            .take_while(|(path, _)| path.layer.is_none() && path.as_str().starts_with("scripts/"))
            .filter(|(path, _)| path.as_str().ends_with(".sym"))
            .map(|(path, bytes)| (&path.path, bytes))
    }

    pub(crate) fn script_sources(&self, library: Option<&Library>) -> Result<ScriptSources> {
        // File discovery, validation and compilation all run outside the cache lock.
        let cached = library.and_then(|l| l.script_cache().clone());
        let last = cached.as_ref();
        if let Some(tree) = last
            && tree
                .0
                .files
                .values()
                .map(|m| (&m.path, &m.bytes))
                .eq(self.modules())
        {
            return Ok(tree.clone());
        }
        let mut files = indexmap::IndexMap::with_capacity(last.map_or(0, |s| s.0.files.len()));
        // Within a namespace a fresh read can change a module without
        // changing its neighbours. Only syntax is independent of its imports.
        for (index, (path, bytes)) in self.modules().enumerate() {
            if let Some((name, module)) = last.and_then(|s| s.0.files.get_index(index))
                && module.path == *path
                && module.bytes == *bytes
            {
                files.insert(name.clone(), module.clone());
                continue;
            }
            std::str::from_utf8(bytes)
                .with_context(|| format!("invalid cooked script UTF-8: {path}"))?;
            let name = path["scripts/".len()..path.len() - ".sym".len()].replace('/', "::");
            let module = Module {
                path: path.clone(),
                bytes: bytes.clone(),
                import: Import::default(),
            };
            files.insert(name.into(), Arc::new(module));
        }
        let sources = ScriptSources(Arc::new(Modules {
            files,
            definitions: Default::default(),
        }));
        if let Some(library) = library {
            *library.script_cache() = Some(sources.clone());
        }
        Ok(sources)
    }

    fn inputs(&self) -> impl DoubleEndedIterator<Item = &Inputs> {
        std::iter::once(&self.local).chain(&self.common)
    }

    pub(crate) fn binding(&self, name: &str) -> Option<&Binding> {
        self.inputs().find_map(|inputs| inputs.bindings.get(name))
    }

    fn key(&self, name: &str) -> Option<StorageKey> {
        if name.contains('#') {
            Some(self.binding(name)?.source.clone())
        } else {
            Some(name.into())
        }
    }

    fn resident_recording(&self, name: &str) -> bool {
        self.inputs()
            .any(|inputs| inputs.resident_recordings.contains(name))
    }

    pub(crate) fn record_resident(&mut self, name: &str, key: &StorageKey) -> bool {
        if key.layer.is_some() && key.as_str().ends_with(".flac") && !self.resident_recording(name)
        {
            Arc::make_mut(&mut self.local.resident_recordings).insert(name.into());
            return true;
        }
        false
    }

    fn get_member(&self, name: &str, binding: &Binding) -> Option<&Arc<[u8]>> {
        if binding.extension() == "flac" && !self.resident_recording(name) {
            return None;
        }
        self.get_key(&binding.source)
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Arc<[u8]>> {
        if name.contains('#') {
            self.get_member(name, self.binding(name)?)
        } else {
            self.get_key(&name.into())
        }
    }

    pub(crate) fn get_key(&self, key: &StorageKey) -> Option<&Arc<[u8]>> {
        self.local.bytes.get(key).or_else(|| {
            if script_input(key.as_str()) {
                return None;
            }
            self.common.as_ref()?.bytes.get(key)
        })
    }

    pub(crate) fn record(&mut self, key: &StorageKey, bytes: Arc<[u8]>) {
        Arc::make_mut(&mut self.local.bytes).insert(key.clone(), bytes);
    }
}

#[derive(Clone)]
pub struct Files {
    pub(crate) captured: Captured,
    diagnostics: Diagnostics,
    library: Option<Library>,
    #[cfg(any(test, feature = "test-support"))]
    // Keep the original selection for each outstanding explicit metadata edit.
    edited_metadata: BTreeMap<String, Option<Arc<[u8]>>>,
}

impl Default for Files {
    fn default() -> Self {
        Self::new(Diagnostics::new(true))
    }
}

impl Snapshot<'_> {
    /// A worker may have captured only part of the joined startup inputs.
    /// Both maps are ordered, so each iterator advances once. Executable
    /// sources are recaptured on every entry, even with a matching seed.
    pub fn inherits(&self, files: &Files) -> bool {
        let Some(seed) = &self.captured.common else {
            return false;
        };
        let part = &files.captured.local;
        let mut bytes = seed.bytes.iter();
        let mut bindings = seed.bindings.iter();
        files.captured.common.is_none()
            && files
                .library()
                .is_some_and(|library| self.uses_library(library))
            && (Arc::ptr_eq(&seed.bytes, &part.bytes)
                || part.bytes.iter().all(|(path, value)| {
                    script_input(path.as_str())
                        || bytes.any(|(name, held)| name == path && Arc::ptr_eq(held, value))
                }))
            && (Arc::ptr_eq(&seed.bindings, &part.bindings)
                || part
                    .bindings
                    .iter()
                    .all(|entry| bindings.any(|held| held == entry)))
            && part
                .resident_recordings
                .is_subset(&seed.resident_recordings)
    }
}

impl Files {
    pub fn new(diagnostics: Diagnostics) -> Self {
        Self {
            captured: Captured::default(),
            diagnostics,
            library: None,
            #[cfg(any(test, feature = "test-support"))]
            edited_metadata: BTreeMap::new(),
        }
    }

    pub fn artes(&self) -> Result<Arc<crate::arte::Catalogue>> {
        self.namespace()?.artes()
    }

    pub fn catalogue<T: Resource>(&self) -> Result<&Catalogue<T>> {
        self.namespace()?.catalogue()
    }

    pub fn document<T: Send + Sync + 'static>(&self, path: &str) -> Result<&T> {
        self.namespace()?.document(path)
    }

    pub fn document_arc<T: Send + Sync + 'static>(&self, path: &str) -> Result<Arc<T>> {
        self.read(path)?;
        self.namespace()?.document_arc(path)
    }

    /// Share a registered document from its admitted namespace. Standalone files
    /// carry only bytes, so apply the same validator registered for this path.
    pub fn validated_document<T>(
        &self,
        path: &str,
        validate: fn(&T) -> Result<()>,
    ) -> Result<Arc<T>>
    where
        T: serde::de::DeserializeOwned + Send + Sync + 'static,
    {
        if let Some(library) = self.library() {
            return library.document_arc(path);
        }
        let value = self.json(path)?;
        validate(&value)?;
        Ok(Arc::new(value))
    }

    pub fn resource<T: Resource>(&self, key: &Key<T>) -> Result<&T> {
        self.contains_key(&key.entry_path())
            .require_with(|| format!("unprepared resource {key}"))?;
        self.namespace()?.entry(key)
    }

    pub fn namespace(&self) -> Result<&Library> {
        self.library()
            .context("prepared content namespace is unavailable")
    }

    /// The effective named namespace for a later, explicit preparation boundary
    /// such as a paused model viewer. Captured bytes themselves remain immutable.
    pub fn library(&self) -> Option<&Library> {
        #[cfg(any(test, feature = "test-support"))]
        if !self.edited_metadata.is_empty() {
            return None;
        }
        self.library.as_ref()
    }

    /// Keep a byte reader for cached graphics without retaining the metadata
    /// catalogues that selected the files.
    pub fn without_library(mut self) -> Self {
        self.library = None;
        self
    }

    pub(crate) fn startup_bytes(&self) -> Result<Inputs> {
        self.captured
            .common
            .is_none()
            .require("startup inputs cannot inherit a scene")?;
        Ok(self.captured.local.clone())
    }

    pub fn from_snapshot(snapshot: Snapshot) -> Result<Self> {
        snapshot.check()?;
        Ok(Self {
            captured: snapshot.captured,
            library: Some(snapshot.library),
            ..Self::new(snapshot.diagnostics)
        })
    }

    /// Read an immutable runtime view while the same preparation continues to
    /// discover dependencies, for example action-selected battle audio. Bytes
    /// are shared; this neither reopens paths nor starts a second snapshot.
    pub fn capture_snapshot(snapshot: &Snapshot) -> Result<Self> {
        snapshot.check()?;
        Ok(Self {
            captured: snapshot.captured.clone(),
            library: Some(snapshot.library.clone()),
            ..Self::new(snapshot.diagnostics.clone())
        })
    }

    pub fn disk_bytes(&self) -> u64 {
        self.captured.disk_bytes
    }

    /// Merge inputs selected at a later preparation boundary in this namespace.
    pub fn extend(&mut self, other: &Files) -> Result<()> {
        self.library()
            .zip(other.library())
            .is_some_and(|(a, b)| a.same_namespace(b))
            .require("prepared inputs belong to different content namespaces")?;
        self.captured.pinned.extend(other.captured.pinned.clone());
        // Import common mappings first, then let the local view take precedence.
        for inputs in other.captured.inputs().rev() {
            self.captured.local.include_bindings(inputs);
        }
        let selected = |path: &str| {
            other.contains_key(path)
                || other
                    .captured
                    .key(path)
                    .is_some_and(|key| other.captured.pinned.contains_key(&key))
        };
        self.captured.overrides.retain(|path| !selected(path));
        self.captured
            .overrides
            .include(&other.captured.overrides, selected);
        for (path, bytes) in other.stored() {
            if self
                .captured
                .get_key(path)
                .is_none_or(|held| !Arc::ptr_eq(held, bytes))
            {
                self.captured.record(path, bytes.clone());
            }
        }
        self.captured.disk_bytes += other.disk_bytes();
        Ok(())
    }

    /// Script sources are recaptured on each entry, even for a shared namespace.
    /// Compare the selected modules without decoding or copying their contents.
    pub fn same_script_sources(&self, other: &Self) -> bool {
        self.library()
            .zip(other.library())
            .is_some_and(|(a, b)| a.same_namespace(b))
            && self.captured.modules().eq(other.captured.modules())
    }

    pub fn script_sources(&self) -> Result<ScriptSources> {
        self.captured.script_sources(self.library())
    }
    pub fn resolve(&self, name: &str) -> Result<Binding> {
        if !name.contains('#') {
            return Ok(Binding::file(name));
        }
        self.captured
            .binding(name)
            .cloned()
            .with_context(|| format!("unprepared media {name}"))
    }

    pub fn bindings(&self) -> impl Iterator<Item = (&str, &Binding)> {
        let local = &self.captured.local.bindings;
        let inherited = self
            .captured
            .common
            .iter()
            .flat_map(|c| c.bindings.iter())
            .filter(|(name, _)| !local.contains_key(*name));
        local
            .iter()
            .chain(inherited)
            .map(|(name, binding)| (name.as_ref(), binding))
    }

    pub fn read_optional(&self, path: &str) -> Option<Arc<[u8]>> {
        self.captured.get(path).cloned()
    }
    pub fn read(&self, path: &str) -> Result<Arc<[u8]>> {
        self.read_optional(path)
            .with_context(|| format!("unprepared cooked resource {path}"))
    }
    pub fn stream(&self, path: &str) -> Result<StreamReader> {
        self.captured
            .pinned
            .get(&self.captured.key(path).context("unknown media stream")?)
            .cloned()
            .with_context(|| format!("unprepared media stream {path}"))
    }
    fn stored(&self) -> impl Iterator<Item = (&StorageKey, &Arc<[u8]>)> {
        let mut own = self.captured.local.bytes.iter().peekable();
        let mut common = self
            .captured
            .common
            .iter()
            .flat_map(|common| common.bytes.iter())
            .filter(|(path, _)| !script_input(path.as_str()))
            .peekable();
        std::iter::from_fn(move || match (own.peek(), common.peek()) {
            (Some((a, _)), Some((b, _))) if a <= b => {
                if a == b {
                    common.next();
                }
                own.next()
            }
            (Some(_), None) => own.next(),
            (_, Some(_)) => common.next(),
            _ => None,
        })
    }
    /// Public dependency names, including each resident alias for a shared file.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Arc<[u8]>)> {
        self.stored()
            .filter(|(key, _)| key.layer.is_none())
            .map(|(key, bytes)| (key.as_str(), bytes))
            .chain(self.bindings().filter_map(|(name, binding)| {
                Some((name, self.captured.get_member(name, binding)?))
            }))
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.iter().map(|(path, _)| path)
    }
    pub fn len(&self) -> usize {
        self.iter().count()
    }
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }
    pub fn contains_key(&self, path: &str) -> bool {
        self.captured.get(path).is_some()
    }
    pub fn json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        crate::library::decode(&self.read(path)?).with_context(|| format!("decode {path}"))
    }
    /// Read a field from this captured named namespace.
    pub fn field(&self, key: &crate::field::document::Key) -> Result<crate::field::FieldAssets> {
        self.resource(key)?.assemble(key, self)
    }

    /// Let fixture variants share captured inputs while keeping failures and
    /// severity policies local to one preparation.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_diagnostics(self, diagnostics: Diagnostics) -> Self {
        Self {
            diagnostics,
            ..self
        }
    }

    pub fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }
    pub fn overrides(&self) -> &[Override] {
        self.captured.overrides.rows()
    }
}

// Only fixtures may edit individual bytes after preparation. In the game,
// changes must pass through the library before capturing a new selection.
#[cfg(any(test, feature = "test-support"))]
impl Files {
    fn edit_metadata(&mut self, path: &str, replacement: Option<&Arc<[u8]>>) {
        let Some(library) = &self.library else { return };
        if !path.ends_with(".jsonc") {
            return;
        }
        let original = match self.edited_metadata.get(path) {
            Some(bytes) => bytes.as_ref(),
            None => self.captured.get(path),
        };
        let unchanged = match (original, replacement) {
            (Some(a), Some(b)) => crate::same_bytes(a, b),
            (None, None) => true,
            _ => false,
        };
        if unchanged || replacement.is_some_and(|bytes| library.admitted_metadata(path, bytes)) {
            self.edited_metadata.remove(path);
        } else if !self.edited_metadata.contains_key(path) {
            let original = original.cloned();
            self.edited_metadata.insert(path.into(), original);
        }
    }
    pub fn insert(&mut self, path: String, bytes: Arc<[u8]>) {
        self.edit_metadata(&path, Some(&bytes));
        let key = self.captured.key(&path).expect("unknown media member");
        self.captured.record_resident(&path, &key);
        Arc::make_mut(&mut self.captured.local.bytes).insert(key, bytes);
    }
    pub fn remove(&mut self, path: &str) {
        self.edit_metadata(path, None);
        let Some(key) = self.captured.key(path) else {
            return;
        };
        // Explicit editing APIs materialize the inherited view locally. Runtime
        // preparations keep startup bytes shared and immutable.
        if let Some(common) = self.captured.common.take() {
            self.captured.local.include_bindings(&common);
            let bytes = Arc::make_mut(&mut self.captured.local.bytes);
            for (path, value) in common
                .bytes
                .iter()
                .filter(|(path, _)| !script_input(path.as_str()))
            {
                bytes.entry(path.clone()).or_insert_with(|| value.clone());
            }
        }
        Arc::make_mut(&mut self.captured.local.bytes).remove(&key);
    }
    pub fn clear(&mut self) {
        self.library = None;
        self.edited_metadata.clear();
        self.captured.local = Inputs::default();
        self.captured.pinned.clear();
        self.captured.common = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_scripts_require_the_same_namespace_and_recaptured_modules() -> Result<()> {
        let fixture = crate::library::tests::Fixture::new();
        fixture.write("base/scripts/menu/load.sym", b"first");
        let library = fixture.open(&[])?;
        let capture = |mut snapshot: Snapshot| {
            crate::preparation::scripts(&mut snapshot)?;
            Files::from_snapshot(snapshot)
        };
        let common = capture(library.snapshot())?;
        let mut scene = capture(library.snapshot().with_common(&common)?)?;
        scene.insert(
            "fields/map/scenario.sym".into(),
            Arc::from(b"scene".as_slice()),
        );
        assert!(common.same_script_sources(&scene));
        assert!(!common.same_script_sources(&capture(fixture.snapshot(&[])?)?));
        fixture.write("base/scripts/menu/load.sym", b"second");
        assert!(!common.same_script_sources(&capture(library.snapshot().with_common(&common)?)?));
        scene.remove("scripts/menu/load.sym");
        assert!(!common.same_script_sources(&scene));
        Ok(())
    }

    #[test]
    fn replacing_bytes_keeps_retained_snapshots() {
        let mut files = Files::default();
        files.insert("sample.bin".into(), Arc::from(b"sample".as_slice()));
        let retained = files.clone();
        files.insert("sample.bin".into(), Arc::from(b"edited".as_slice()));
        assert_eq!(&*files.read("sample.bin").unwrap(), b"edited");
        assert_eq!(&*retained.read("sample.bin").unwrap(), b"sample");
        files.remove("sample.bin");
        assert!(files.read("sample.bin").is_err());
    }
}
