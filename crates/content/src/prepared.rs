//! Immutable bytes captured from current named content. Media streams retain their own handles.
use crate::{
    diagnostics::Diagnostics,
    library::{Override, OverrideChain, script_input},
    media::StorageKey,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(crate) type Bytes = BTreeMap<StorageKey, Arc<[u8]>>;
type Bindings = BTreeMap<String, crate::media::Binding>;

#[derive(Clone)]
pub(crate) struct Startup {
    pub(crate) bytes: Arc<Bytes>,
    pub(crate) bindings: Arc<Bindings>,
    resident_recordings: Arc<BTreeSet<String>>,
}

/// Selected inputs shared by an in-progress snapshot and its prepared views.
#[derive(Clone, Default)]
pub(crate) struct Captured {
    pub(crate) bytes: Arc<Bytes>,
    /// Only streams explicitly requested for later playback. Ordinary decoder
    /// inputs keep their own handles and expire when their snapshots close.
    pub(crate) pinned: BTreeMap<StorageKey, crate::library::StreamReader>,
    pub(crate) bindings: Arc<Bindings>,
    /// A song and a sound can share a FLAC. Only names read for their bytes
    /// count as resident, even if a stream opens from the same cached file.
    resident_recordings: Arc<BTreeSet<String>>,
    pub(crate) common: Option<Startup>,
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

impl Captured {
    pub(crate) fn binding(&self, name: &str) -> Option<&crate::media::Binding> {
        self.bindings
            .get(name)
            .or_else(|| self.common.as_ref()?.bindings.get(name))
    }

    fn key(&self, name: &str) -> Option<StorageKey> {
        if name.contains('#') {
            Some(self.binding(name)?.source.clone())
        } else {
            Some(name.into())
        }
    }

    fn resident_recording(&self, name: &str) -> bool {
        self.resident_recordings.contains(name)
            || self
                .common
                .as_ref()
                .is_some_and(|c| c.resident_recordings.contains(name))
    }

    pub(crate) fn record_resident(&mut self, name: &str, key: &StorageKey) -> bool {
        if key.layer.is_some() && key.as_str().ends_with(".flac") && !self.resident_recording(name)
        {
            Arc::make_mut(&mut self.resident_recordings).insert(name.into());
            return true;
        }
        false
    }

    fn get_member(&self, name: &str, binding: &crate::media::Binding) -> Option<&Arc<[u8]>> {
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
        self.bytes.get(key).or_else(|| {
            self.common
                .as_ref()
                .filter(|_| !script_input(key.as_str()))?
                .bytes
                .get(key)
        })
    }

    pub(crate) fn record(&mut self, key: &StorageKey, bytes: Arc<[u8]>) {
        Arc::make_mut(&mut self.bytes).insert(key.clone(), bytes);
    }
}

#[derive(Clone)]
pub struct Files {
    pub(crate) captured: Captured,
    diagnostics: Diagnostics,
    library: Option<crate::library::Library>,
    #[cfg(any(test, feature = "test-support"))]
    // Keep the original selection for each outstanding explicit metadata edit.
    edited_metadata: BTreeMap<String, Option<Arc<[u8]>>>,
}

impl Default for Files {
    fn default() -> Self {
        Self::new(Diagnostics::new(true))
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

    pub fn catalogue<T: crate::resources::Resource>(
        &self,
    ) -> Result<&crate::resources::Catalogue<T>> {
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
        if self.library().is_some() {
            return self.document_arc(path);
        }
        let value = self.json(path)?;
        validate(&value)?;
        Ok(Arc::new(value))
    }

    pub fn resource<T: crate::resources::Resource>(
        &self,
        key: &crate::resources::Key<T>,
    ) -> Result<&T> {
        ensure!(
            self.contains_key(&key.entry_path()),
            "unprepared resource {key}"
        );
        self.catalogue::<T>()?.get(key)
    }

    fn namespace(&self) -> Result<&crate::library::Library> {
        self.library()
            .context("prepared content namespace is unavailable")
    }

    /// The effective named namespace for a later, explicit preparation boundary
    /// such as a paused model viewer. Captured bytes themselves remain immutable.
    pub fn library(&self) -> Option<&crate::library::Library> {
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

    pub(crate) fn startup_bytes(&self) -> Result<Startup> {
        ensure!(
            self.captured.common.is_none(),
            "startup inputs cannot inherit a scene"
        );
        Ok(Startup {
            bytes: self.captured.bytes.clone(),
            bindings: self.captured.bindings.clone(),
            resident_recordings: self.captured.resident_recordings.clone(),
        })
    }

    pub fn from_snapshot(
        snapshot: crate::library::Snapshot,
        cancelled: impl Fn() -> bool,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        ensure!(!cancelled(), "asset preparation cancelled");
        Ok(Self {
            captured: snapshot.captured,
            diagnostics,
            library: Some(snapshot.library),
            #[cfg(any(test, feature = "test-support"))]
            edited_metadata: BTreeMap::new(),
        })
    }

    /// Read an immutable runtime view while the same preparation continues to
    /// discover dependencies, for example action-selected battle audio. Bytes
    /// are shared; this neither reopens paths nor starts a second snapshot.
    pub fn capture_snapshot(
        snapshot: &crate::library::Snapshot,
        cancelled: impl Fn() -> bool,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        ensure!(!cancelled(), "asset preparation cancelled");
        Ok(Self {
            captured: snapshot.captured.clone(),
            diagnostics,
            library: Some(snapshot.library.clone()),
            #[cfg(any(test, feature = "test-support"))]
            edited_metadata: BTreeMap::new(),
        })
    }

    pub fn disk_bytes(&self) -> u64 {
        self.captured.disk_bytes
    }

    /// Merge inputs selected at a later preparation boundary in this namespace.
    pub fn extend(&mut self, other: &Files) -> Result<()> {
        ensure!(
            self.library()
                .zip(other.library())
                .is_some_and(|(a, b)| a.same_namespace(b)),
            "prepared inputs belong to different content namespaces"
        );
        self.captured.pinned.extend(other.captured.pinned.clone());
        let recordings = Arc::make_mut(&mut self.captured.resident_recordings);
        recordings.extend(other.captured.resident_recordings.iter().cloned());
        if let Some(common) = &other.captured.common {
            recordings.extend(common.resident_recordings.iter().cloned());
        }
        Arc::make_mut(&mut self.captured.bindings).extend(
            other
                .bindings()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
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
        fn modules(files: &Files) -> impl Iterator<Item = (&StorageKey, &Arc<[u8]>)> {
            // Script inputs are always local to a capture, never inherited.
            files
                .captured
                .bytes
                .range(StorageKey::from("scripts/")..)
                .take_while(|(path, _)| {
                    path.layer.is_none() && path.as_str().starts_with("scripts/")
                })
                .filter(|(path, _)| path.as_str().ends_with(".sym"))
        }
        self.library()
            .zip(other.library())
            .is_some_and(|(a, b)| a.same_namespace(b))
            && modules(self).eq(modules(other))
    }

    /// Authored code comes from the captured bytes, without a second disk read.
    pub fn script_sources(&self) -> Result<BTreeMap<String, String>> {
        self.iter()
            .filter_map(|(path, bytes)| {
                path.strip_prefix("scripts/")
                    .and_then(|path| path.strip_suffix(".sym"))
                    .map(|module| (path, module, bytes))
            })
            .map(|(path, module, bytes)| {
                Ok((
                    module.replace('/', "::"),
                    std::str::from_utf8(bytes)
                        .with_context(|| format!("invalid cooked script UTF-8: {path}"))?
                        .to_owned(),
                ))
            })
            .collect()
    }
    pub fn resolve(&self, name: &str) -> Result<crate::media::Binding> {
        if !name.contains('#') {
            return Ok(crate::media::Binding::file(name));
        }
        self.captured
            .binding(name)
            .cloned()
            .with_context(|| format!("unprepared media {name}"))
    }

    pub fn bindings(&self) -> impl Iterator<Item = (&String, &crate::media::Binding)> {
        self.captured.bindings.iter().chain(
            self.captured
                .common
                .iter()
                .flat_map(|c| c.bindings.iter())
                .filter(|(name, _)| !self.captured.bindings.contains_key(*name)),
        )
    }

    pub fn read_optional(&self, path: &str) -> Option<Arc<[u8]>> {
        self.captured.get(path).cloned()
    }
    pub fn read(&self, path: &str) -> Result<Arc<[u8]>> {
        self.read_optional(path)
            .with_context(|| format!("unprepared cooked resource {path}"))
    }
    pub fn stream(&self, path: &str) -> Result<crate::library::StreamReader> {
        self.captured
            .pinned
            .get(&self.captured.key(path).context("unknown media stream")?)
            .cloned()
            .with_context(|| format!("unprepared media stream {path}"))
    }
    fn stored(&self) -> impl Iterator<Item = (&StorageKey, &Arc<[u8]>)> {
        let mut own = self.captured.bytes.iter().peekable();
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
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Arc<[u8]>)> {
        self.stored()
            .filter(|(key, _)| key.layer.is_none())
            .map(|(key, bytes)| (&key.path, bytes))
            .chain(self.bindings().filter_map(|(name, binding)| {
                Some((name, self.captured.get_member(name, binding)?))
            }))
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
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
    /// An omitted declaration has its default value. A declared file must exist
    /// in this preparation and decode successfully.
    pub fn json_or_default<T: serde::de::DeserializeOwned + Default>(
        &self,
        path: Option<&str>,
    ) -> Result<T> {
        path.map(|path| self.json(path))
            .transpose()
            .map(Option::unwrap_or_default)
    }
    /// Read a field from this captured named namespace.
    pub fn field(&self, key: &crate::field::document::Key) -> Result<crate::field::FieldAssets> {
        self.resource(key)?.assemble(
            key,
            self.library().context("field has no metadata namespace")?,
            self,
        )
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
        Arc::make_mut(&mut self.captured.bytes).insert(key, bytes);
    }
    pub fn remove(&mut self, path: &str) {
        self.edit_metadata(path, None);
        let Some(key) = self.captured.key(path) else {
            return;
        };
        // Explicit editing APIs materialize the inherited view locally. Runtime
        // preparations keep startup bytes shared and immutable.
        let bytes = Arc::make_mut(&mut self.captured.bytes);
        if let Some(common) = self.captured.common.take() {
            Arc::make_mut(&mut self.captured.resident_recordings)
                .extend(common.resident_recordings.iter().cloned());
            Arc::make_mut(&mut self.captured.bindings).extend(
                common
                    .bindings
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
            for (path, value) in common
                .bytes
                .iter()
                .filter(|(path, _)| !script_input(path.as_str()))
            {
                bytes.entry(path.clone()).or_insert_with(|| value.clone());
            }
        }
        bytes.remove(&key);
    }
    pub fn clear(&mut self) {
        self.library = None;
        self.edited_metadata.clear();
        self.captured.bytes = Default::default();
        self.captured.bindings = Default::default();
        self.captured.resident_recordings = Default::default();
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
        let capture = |mut snapshot: crate::library::Snapshot| {
            crate::preparation::scripts(&mut snapshot, &|| false)?;
            Files::from_snapshot(snapshot, || false, Diagnostics::default())
        };
        let common = capture(library.snapshot())?;
        let mut scene = capture(library.snapshot_with(&common)?)?;
        scene.insert(
            "fields/map/scenario.sym".into(),
            Arc::from(b"scene".as_slice()),
        );
        assert!(common.same_script_sources(&scene));
        assert!(!common.same_script_sources(&capture(fixture.open(&[])?.snapshot())?));
        fixture.write("base/scripts/menu/load.sym", b"second");
        assert!(!common.same_script_sources(&capture(library.snapshot_with(&common)?)?));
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
