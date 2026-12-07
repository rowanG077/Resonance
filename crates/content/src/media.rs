//! Public media names survive changes to the layout of an import.
//! A preparation captures the selected mapping separately from the shared file.
use crate::{field_audio::speech::Clock, library::validate_path};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[cfg(feature = "media-export")]
pub mod export;
pub(crate) mod links;

/// Identity of one file in a capture. Only the library can qualify a file
/// with its supplying layer. The declaration on disk is always a plain path.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize)]
#[serde(transparent)]
pub struct StorageKey {
    #[serde(skip)]
    pub(crate) layer: Option<usize>,
    pub(crate) path: String,
}

impl StorageKey {
    pub fn as_str(&self) -> &str {
        &self.path
    }

    pub fn is_empty(&self) -> bool {
        self.path.is_empty()
    }
}

impl From<String> for StorageKey {
    fn from(path: String) -> Self {
        Self { layer: None, path }
    }
}

impl From<&str> for StorageKey {
    fn from(path: &str) -> Self {
        path.to_owned().into()
    }
}

impl std::fmt::Display for StorageKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.path)
    }
}

/// The importer, library and prepared snapshots all use the same selection.
/// The snapshot qualifies the source key with the layer that supplied it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Fields")]
pub struct Binding {
    #[serde(skip_serializing_if = "StorageKey::is_empty")]
    pub source: StorageKey,
    #[serde(flatten, skip_serializing_if = "Selector::is_whole")]
    pub selector: Selector,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Selector {
    Whole,
    Clip(String),
    Region([u32; 4]),
    Silence(Clock),
}

impl Selector {
    fn is_whole(&self) -> bool {
        matches!(self, Self::Whole)
    }
}

// Accept the flat authoring format in one pass. No ambiguous selector can
// enter either a collection or standalone replay evidence.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    #[serde(default)]
    source: String,
    clip: Option<String>,
    region: Option<[u32; 4]>,
    silence: Option<Clock>,
}

impl TryFrom<Fields> for Binding {
    type Error = &'static str;
    fn try_from(fields: Fields) -> Result<Self, Self::Error> {
        let selector = match (fields.clip, fields.region, fields.silence) {
            (None, None, None) => Selector::Whole,
            (Some(clip), None, None) => Selector::Clip(clip),
            (None, Some(region), None) => Selector::Region(region),
            (None, None, Some(clock)) if fields.source.is_empty() => Selector::Silence(clock),
            _ => {
                return Err("media needs one source with at most one selector, or a silence clock");
            }
        };
        Ok(Self {
            source: fields.source.into(),
            selector,
        })
    }
}

impl Binding {
    pub fn file(path: impl Into<StorageKey>) -> Self {
        Self {
            source: path.into(),
            selector: Selector::Whole,
        }
    }
    pub fn clip(&self) -> Option<&str> {
        match &self.selector {
            Selector::Clip(name) => Some(name),
            _ => None,
        }
    }
    /// Check a declaration in a collection. Loose files don't supply selectors.
    pub fn validate(&self) -> Result<()> {
        if let Some(clock) = self.silence() {
            ensure!(
                self.source.is_empty(),
                "silent media must contain only a clock"
            );
            return clock.validate_speech();
        }
        let path = self.source.as_str();
        validate_path(path)?;
        requirements! {
            "expected a private media source under _packed/" =>
                path.starts_with("_packed/"), !path.split('/').any(|p| p.starts_with('.'));
            "unsupported source {}", self.source => matches!(self.extension(), "glb" | "flac" | "ktx2");
        }
        if let Some(clip) = self.clip() {
            requirements!("invalid GLB clip {clip:?}" =>
                self.extension() == "glb",
                !clip.trim().is_empty(), !clip.contains('#'), !clip.chars().any(char::is_control)
            );
        }
        if let Some([x, y, w, h]) = self.region() {
            requirements!("invalid sprite rectangle" =>
                self.extension() == "ktx2",
                w > 0,
                h > 0,
                x.checked_add(w).is_some(),
                y.checked_add(h).is_some()
            );
        }
        Ok(())
    }
    pub fn extension(&self) -> &str {
        if self.silence().is_some() {
            "flac"
        } else {
            extension(self.source.as_str())
        }
    }
    pub fn region(&self) -> Option<[u32; 4]> {
        match self.selector {
            Selector::Region(region) => Some(region),
            _ => None,
        }
    }
    pub fn silence(&self) -> Option<Clock> {
        match self.selector {
            Selector::Silence(clock) => Some(clock),
            _ => None,
        }
    }
    pub fn motion(self) -> Result<crate::animation::MotionRef> {
        ensure!(
            self.extension() == "glb",
            "expected a motion, got {}",
            self.source
        );
        let clip = match self.selector {
            Selector::Clip(clip) => Some(clip),
            Selector::Whole => None,
            _ => anyhow::bail!("invalid motion selector for {}", self.source),
        };
        Ok(crate::animation::MotionRef {
            source: self.source,
            clip,
        })
    }
}

pub(crate) fn extension(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |(_, ext)| ext)
}

pub use resonance_formats::{loose_path, split_language, validate_media_name as validate_name};

pub fn validate_reference(reference: &str) -> Result<()> {
    if reference.contains('#') {
        return validate_name(reference);
    }
    validate_path(reference)?;
    requirements!("use a bank#member reference for {reference}" =>
        !["media/", "_packed/"]
            .iter()
            .any(|p| reference.starts_with(p))
    );
    Ok(())
}

/// Read from a live capture, prepared files, or a standalone evidence bundle.
/// Resolve separately so many member selections can share one physical read.
pub trait Reader {
    fn read(&mut self, path: &str) -> Result<Arc<[u8]>>;
    fn resolve(&mut self, name: &str) -> Result<Binding>;
    /// Optional source of already decoded metadata. Evidence and arbitrary
    /// callback readers supply their own bytes without a library.
    fn admissions(&self) -> Option<&crate::library::Library> {
        None
    }
}

impl<T: Reader + ?Sized> Reader for &mut T {
    fn read(&mut self, path: &str) -> Result<Arc<[u8]>> {
        (**self).read(path)
    }
    fn resolve(&mut self, name: &str) -> Result<Binding> {
        (**self).resolve(name)
    }
    fn admissions(&self) -> Option<&crate::library::Library> {
        (**self).admissions()
    }
}

pub fn reader(
    read: impl FnMut(&str) -> Result<Arc<[u8]>>,
    lookup: impl FnMut(&str) -> Result<Binding>,
) -> impl Reader {
    struct Callbacks<R, L>(R, L);
    impl<R, L> Reader for Callbacks<R, L>
    where
        R: FnMut(&str) -> Result<Arc<[u8]>>,
        L: FnMut(&str) -> Result<Binding>,
    {
        fn read(&mut self, path: &str) -> Result<Arc<[u8]>> {
            (self.0)(path)
        }
        fn resolve(&mut self, name: &str) -> Result<Binding> {
            if name.contains('#') {
                (self.1)(name)
            } else {
                Ok(Binding::file(name))
            }
        }
    }
    Callbacks(read, lookup)
}

pub fn plain(read: impl FnMut(&str) -> Result<Arc<[u8]>>) -> impl Reader {
    reader(read, |name| anyhow::bail!("no media collection for {name}"))
}

impl Reader for crate::library::Snapshot {
    fn read(&mut self, path: &str) -> Result<Arc<[u8]>> {
        self.read(path, crate::preparation::ASSET_LIMIT)
    }
    fn resolve(&mut self, name: &str) -> Result<Binding> {
        self.resolve(name)
    }
    fn admissions(&self) -> Option<&crate::library::Library> {
        Some(self.library())
    }
}

impl Reader for &crate::prepared::Files {
    fn read(&mut self, path: &str) -> Result<Arc<[u8]>> {
        crate::prepared::Files::read(self, path)
    }
    fn resolve(&mut self, name: &str) -> Result<Binding> {
        crate::prepared::Files::resolve(self, name)
    }
    fn admissions(&self) -> Option<&crate::library::Library> {
        self.library()
    }
}

impl crate::library::Snapshot {
    pub fn reader<'a>(&'a mut self, cancelled: &'a impl Fn() -> bool) -> impl Reader + 'a {
        struct Checked<'a>(&'a mut crate::library::Snapshot, &'a dyn Fn() -> bool);
        impl Reader for Checked<'_> {
            fn read(&mut self, path: &str) -> Result<Arc<[u8]>> {
                ensure!(!(self.1)(), "asset preparation cancelled");
                self.0.read(path, crate::preparation::ASSET_LIMIT)
            }
            fn resolve(&mut self, name: &str) -> Result<Binding> {
                ensure!(!(self.1)(), "asset preparation cancelled");
                self.0.resolve(name)
            }
            fn admissions(&self) -> Option<&crate::library::Library> {
                self.0.admissions()
            }
        }
        Checked(self, cancelled)
    }
}
