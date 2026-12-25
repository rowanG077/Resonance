//! Immutable bytes captured from current named content. Media streams retain their own handles.
use crate::{
    diagnostics::Diagnostics,
    library::{Override, OverrideChain, script_input},
};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, sync::Arc};

pub(crate) type Bytes = BTreeMap<String, Arc<[u8]>>;

/// Selected inputs shared by an in-progress snapshot and its prepared views.
#[derive(Clone, Default)]
pub(crate) struct Captured {
    pub(crate) bytes: Arc<Bytes>,
    /// Only streams explicitly requested for later playback. Ordinary decoder
    /// inputs keep their own handles and expire when their snapshots close.
    pub(crate) pinned: BTreeMap<String, crate::library::StreamReader>,
    pub(crate) common: Option<Arc<Bytes>>,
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
    pub(crate) fn get(&self, path: &str) -> Option<&Arc<[u8]>> {
        self.bytes.get(path).or_else(|| {
            self.common
                .as_ref()
                .filter(|_| !script_input(path))?
                .get(path)
        })
    }

    pub(crate) fn record(&mut self, path: &str, bytes: Arc<[u8]>) {
        Arc::make_mut(&mut self.bytes).insert(path.into(), bytes);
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

    pub(crate) fn startup_bytes(&self) -> Result<Arc<Bytes>> {
        ensure!(
            self.captured.common.is_none(),
            "startup inputs cannot inherit a scene"
        );
        Ok(self.captured.bytes.clone())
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
        let selected =
            |path: &str| other.contains_key(path) || other.captured.pinned.contains_key(path);
        self.captured.overrides.retain(|path| !selected(path));
        self.captured
            .overrides
            .include(&other.captured.overrides, selected);
        for (path, bytes) in other.iter() {
            if self
                .captured
                .get(path)
                .is_none_or(|held| !Arc::ptr_eq(held, bytes))
            {
                self.captured.record(path, bytes.clone());
            }
        }
        self.captured.disk_bytes += other.disk_bytes();
        Ok(())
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
            .get(path)
            .cloned()
            .with_context(|| format!("unprepared media stream {path}"))
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Arc<[u8]>)> {
        let mut own = self.captured.bytes.iter().peekable();
        let mut common = self
            .captured
            .common
            .iter()
            .flat_map(|bytes| bytes.iter())
            .filter(|(path, _)| !script_input(path))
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
            |path| self.read(path),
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
        Arc::make_mut(&mut self.captured.bytes).insert(path, bytes);
    }
    pub fn remove(&mut self, path: &str) {
        self.edit_metadata(path, None);
        // Explicit editing APIs materialize the inherited view locally. Runtime
        // preparations keep startup bytes shared and immutable.
        let bytes = Arc::make_mut(&mut self.captured.bytes);
        if let Some(common) = self.captured.common.take() {
            for (path, value) in common.iter().filter(|(path, _)| !script_input(path)) {
                bytes.entry(path.clone()).or_insert_with(|| value.clone());
            }
        }
        bytes.remove(path);
    }
    pub fn clear(&mut self) {
        self.library = None;
        self.edited_metadata.clear();
        self.captured.bytes = Default::default();
        self.captured.pinned.clear();
        self.captured.common = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
