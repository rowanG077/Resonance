//! Checked writes into a staged asset library.
use crate::{
    collections::{self, Document},
    prelude::*,
};
use resonance_content::{
    SceneClip, action,
    animation::{BankWriter, Motion, Skeleton},
    library,
    media::Binding,
    resources::Key,
};
use std::{fs, path::PathBuf};

pub(crate) type AssetFile = (String, Vec<u8>);
pub(crate) type AssetFiles = Vec<AssetFile>;

/// A conversion reads either an unfinished stage or an admitted installation.
/// Only the first can infer where a converter put its staged rows.
#[derive(Clone, Copy)]
pub(crate) struct Inputs<'a> {
    pub root: &'a Path,
    pub members: Option<&'a library::BaseMembers>,
}

impl<'a> From<&'a Path> for Inputs<'a> {
    fn from(root: &'a Path) -> Self {
        Self {
            root,
            members: None,
        }
    }
}

impl AsRef<Path> for Inputs<'_> {
    fn as_ref(&self) -> &Path {
        self.root
    }
}

impl ReadAssets for Inputs<'_> {
    fn members(&self) -> Option<&library::BaseMembers> {
        self.members
    }
}

impl ReadAssets for Path {}

/// Read access alone never authorizes writing into the previous library.
pub(crate) trait ReadAssets: AsRef<Path> {
    fn members(&self) -> Option<&library::BaseMembers> {
        None
    }

    fn binding(&self, name: &str) -> Result<Binding> {
        match self.members() {
            Some(members) => members
                .media(name)
                .cloned()
                .with_context(|| format!("missing cooked media {name}")),
            None => crate::media::read(self.as_ref(), name),
        }
    }

    /// Keep a loose document byte-for-byte, including comments in mod files.
    fn optional_bytes(&self, path: &str) -> Result<Option<Vec<u8>>> {
        Ok(
            match collections::select(self.as_ref(), self.members(), path)? {
                Some(Document::File(bytes)) => Some(bytes),
                Some(Document::Member(value)) => Some(resonance_formats::json::to_vec(&value)?),
                None => None,
            },
        )
    }

    fn bytes(&self, path: &str) -> Result<Vec<u8>> {
        if path.contains('#') {
            let entry = self.binding(path)?;
            (!entry.source.is_empty())
                .require_with(|| format!("silent recording has no file: {path}"))?;
            return read(&self.as_ref().join(entry.source.as_str()));
        }
        self.optional_bytes(path)?
            .with_context(|| format!("missing cooked {path}"))
    }

    fn reader(&self) -> impl resonance_content::media::Reader {
        resonance_content::media::reader(
            move |path| Ok(self.bytes(path)?.into()),
            move |name| self.binding(name),
        )
    }

    fn optional_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<Option<T>> {
        let Some(document) = collections::select(self.as_ref(), self.members(), path)? else {
            return Ok(None);
        };
        let value = match document {
            Document::File(bytes) => library::decode(&bytes),
            Document::Member(value) => serde_json::from_value(value).map_err(Into::into),
        };
        value
            .map(Some)
            .with_context(|| format!("decode cooked {path}"))
    }

    fn load<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.optional_json(path)?
            .with_context(|| format!("missing cooked {path}"))
    }

    fn entry<T: Resource>(&self, key: &Key<T>) -> Result<T> {
        self.load(&key.entry_path())
    }
}

/// Every write produces a checked, loose file relative to the stage.
pub(crate) trait Stage: ReadAssets {
    /// Inspect the whole stage before changing it, including files a
    /// particular pass will skip. All resulting names are root-relative.
    fn files(&self) -> Result<BTreeSet<String>> {
        let root = self.as_ref();
        let mut files = BTreeSet::new();
        inspect_files(root, &mut |path| {
            let path = path.strip_prefix(root)?;
            let name = asset_path(path)?;
            (Path::new(&name) == path && files.insert(name))
                .require_with(|| format!("ambiguous output path {}", path.display()))
        })?;
        Ok(files)
    }

    fn save_bytes(&self, path: impl AsRef<Path>, data: &[u8]) -> Result<()> {
        write(&self.as_ref().join(path), data)
    }

    fn save(&self, path: impl AsRef<Path>, data: &impl serde::Serialize) -> Result<()> {
        self.save_bytes(path, &resonance_formats::json::encode(data)?)
    }

    fn publish<T: Resource>(&self, key: &Key<T>, data: &T) -> Result<()> {
        let path = key.entry_path();
        data.validate().with_context(|| path.clone())?;
        self.save(path, data)
    }

    fn family<T: Resource>(&self, records: impl IntoIterator<Item = (Key<T>, T)>) -> Result<()> {
        for (key, value) in records {
            self.publish(&key, &value)?;
        }
        Ok(())
    }

    /// Native actions use motion slots on the participant's model.
    fn action(&self, key: &action::Key, execution: action::Execution) -> Result<()> {
        self.publish(
            key,
            &action::Definition {
                motions: BTreeMap::new(),
                execution,
            },
        )
    }

    fn write_files(&self, files: AssetFiles) -> Result<()> {
        for (path, bytes) in files {
            self.save_bytes(path, &bytes)?;
        }
        Ok(())
    }
}

impl Stage for Path {}

/// Preserve source order and reject duplicate keys before a map can hide them.
pub fn ordered<T: Resource>(
    keys: impl IntoIterator<Item = Key<T>>,
) -> Result<BTreeMap<Key<T>, i32>> {
    let mut order = BTreeMap::new();
    for (index, key) in keys.into_iter().enumerate() {
        declare!(order, key.clone() => i32::try_from(index)?, "duplicate entry {key}");
    }
    Ok(order)
}

/// Convert a relative filesystem path into the portable spelling used in assets.
pub(crate) fn asset_path(path: &Path) -> Result<String> {
    let logical = path
        .to_str()
        .context("non-UTF-8 asset path")?
        .replace('\\', "/");
    resonance_content::library::validate_path(&logical)?;
    Ok(logical)
}

pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let path = checked(path)?;
    fs::create_dir_all(path.parent().context("asset output has no parent")?)?;
    fs::write(&path, bytes).with_context(|| format!("write asset {}", path.display()))?;
    Ok(())
}

pub fn clip(motion: String, resource_slot: u16, animation_resource: Option<u32>) -> SceneClip {
    SceneClip {
        motion,
        resource_slot,
        animation_resource,
        ..Default::default()
    }
}

/// A public motion bank can span several GLBs. Rig grouping and shared
/// curves affect only the source recorded for each member.
pub struct Clips {
    bank: String,
    members: BTreeMap<String, Binding>,
    writer: BankWriter,
}

impl Clips {
    pub fn new(bank: String) -> Self {
        Self {
            bank,
            members: BTreeMap::new(),
            writer: BankWriter::default(),
        }
    }

    fn path(bank: &str, group: usize) -> String {
        // Avoid walking a second copy of the model directory tree at startup.
        // Bank components cannot contain dots. Always suffix the rig group so
        // a numbered component cannot collide with another bank's second rig.
        let stem = match bank.split_once('/') {
            Some((family, rest)) => format!("{family}/{}", rest.replace('/', ".")),
            None => bank.to_owned(),
        };
        format!("_packed/{stem}.{}.glb", group + 1)
    }

    fn member(&mut self, name: &str, entry: Binding) -> Result<String> {
        let key = format!("{}#{name}", self.bank);
        declare!(self.members, name.into() => entry, "duplicate motion {key}");
        Ok(key)
    }

    pub fn push(&mut self, name: &str, motion: &Motion, skeleton: &Skeleton) -> Result<String> {
        let group = self.writer.push(name, motion, skeleton)?;
        self.member(
            name,
            Binding {
                source: Self::path(&self.bank, group).into(),
                selector: resonance_content::media::Selector::Clip(name.into()),
            },
        )
    }

    /// Native slots with identical payloads still need individually addressable
    /// clip names. Only reuse within this bank and the caller's decoder.
    pub fn bind<K: Ord>(
        &mut self,
        cache: &mut BTreeMap<K, SceneClip>,
        payload: K,
        name: &str,
        resource_slot: u16,
        bake: impl FnOnce(&mut Self, &K) -> Result<SceneClip>,
    ) -> Result<SceneClip> {
        if let Some(clip) = cache.get(&payload) {
            let motion = self.share(name, &clip.motion)?;
            return Ok(SceneClip {
                motion,
                resource_slot,
                ..clip.clone()
            });
        }
        let clip = bake(self, &payload)?;
        cache.insert(payload, clip.clone());
        Ok(clip)
    }

    fn share(&mut self, name: &str, existing: &str) -> Result<String> {
        let entry = existing
            .split_once('#')
            .filter(|(bank, _)| *bank == self.bank)
            .and_then(|(_, member)| self.members.get(member))
            .with_context(|| format!("unknown motion {existing} in {}", self.bank))?;
        self.member(name, entry.clone())
    }

    pub fn write(self, library: &Path) -> Result<()> {
        crate::media::write(library, &self.bank, &self.members)?;
        for (group, bytes) in self.writer.finish()?.into_iter().enumerate() {
            write(&library.join(Self::path(&self.bank, group)), &bytes)?;
        }
        Ok(())
    }
}

/// Reuse media only within the explicitly supplied owner's cache.
pub fn shared_path<K: Ord>(
    seen: &mut BTreeMap<K, String>,
    key: K,
    create: impl FnOnce(&K) -> Result<String>,
) -> Result<String> {
    intern(seen, key, create).cloned()
}

/// A disposable output scope, checked against every protected input before use.
pub struct Destination {
    path: PathBuf,
}
impl Destination {
    pub fn new(path: &Path, protected: &[&Path]) -> Result<Self> {
        let path = checked(path)?;
        (!contains_path(&path, &std::env::current_dir()?)?)
            .require("output cannot contain the working directory")?;
        for input in protected {
            let input = checked(input)?;
            if input.exists() {
                inspect(&input)?;
            }
            require_disjoint(&path, &input)?;
        }
        (!path.exists() || path.is_dir())
            .require_with(|| format!("output must be a directory: {}", path.display()))?;
        Ok(Self { path })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn clear(&self) -> Result<()> {
        if self.path.exists() {
            inspect(&self.path)?;
        }
        clear_directory(&self.path)
    }
}

/// Check all participating roots before a multi-step import clears any of them.
pub fn check_separate_directory(directory: &Path, protected: &[&Path]) -> Result<()> {
    let directory = checked(directory)?;
    (!directory.try_exists()? || directory.is_dir())
        .require_with(|| format!("expected directory: {}", directory.display()))?;
    for path in protected {
        require_disjoint(&directory, &checked(path)?)?;
    }
    Ok(())
}

fn require_disjoint(path: &Path, input: &Path) -> Result<()> {
    (!contains_path(path, input)? && !contains_path(input, path)?).require_with(|| {
        format!(
            "output {} overlaps protected input {}",
            path.display(),
            input.display()
        )
    })
}

/// Filesystem identity also catches alternate spellings of an existing directory.
fn contains_path(parent: &Path, child: &Path) -> Result<bool> {
    if child.starts_with(parent) {
        return Ok(true);
    }
    if parent.try_exists()? {
        let parent = same_file::Handle::from_path(parent)?;
        for ancestor in child.ancestors() {
            if ancestor.try_exists()? && same_file::Handle::from_path(ancestor)? == parent {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The caller has inspected every existing entry before replacing this directory.
fn clear_directory(path: &Path) -> Result<()> {
    if path.try_exists()? {
        fs::remove_dir_all(path)?;
    }
    fs::create_dir_all(path)?;
    Ok(())
}

/// Focused conversion never mixes an existing library with another layout.
pub fn check_layout(library: &Path) -> Result<()> {
    let root = checked(library)?;
    (!checked(&root.join("content.json"))?.try_exists()?).require_with(|| {
        format!(
            "previous cooked layout in {}; run a full cook",
            root.display()
        )
    })?;
    let header = root.join(resonance_content::library::DESCRIPTOR);
    match fs::symlink_metadata(&header) {
        Ok(metadata) => {
            metadata
                .is_file()
                .require_with(|| format!("expected regular layout header: {}", header.display()))?;
            let descriptor: resonance_content::library::Descriptor =
                resonance_content::library::decode(&read(&header)?)?;
            descriptor.validate()
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn inspect(path: &Path) -> Result<()> {
    inspect_files(path, &mut |_| Ok(()))
}

fn inspect_files(path: &Path, visit: &mut impl FnMut(&Path) -> Result<()>) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    (!metadata.file_type().is_symlink() && (metadata.is_file() || metadata.is_dir()))
        .require_with(|| format!("expected regular input/output: {}", path.display()))?;
    if metadata.is_dir() {
        for entry in fs::read_dir(path)? {
            inspect_files(&entry?.path(), visit)?;
        }
    } else {
        visit(path)?;
    }
    Ok(())
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    let path = checked(path)?;
    fs::read(&path).with_context(|| format!("read {}", path.display()))
}

pub(crate) use resonance_content::library::reject_links as checked;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_cook_clears_only_its_disposable_scope() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let source = directory.path().join("source");
        let output = directory.path().join("output");
        fs::create_dir_all(&source)?;
        fs::write(source.join("original.bin"), b"original")?;
        let destination = Destination::new(&output, &[&source])?;
        destination.clear()?;
        let alternate = source.with_file_name("SOURCE");
        if alternate.is_dir() {
            assert!(Destination::new(&alternate, &[&source]).is_err());
            assert!(Destination::new(&alternate.join("child"), &[&source]).is_err());
        }
        let previous = ["items/old/item.jsonc", "audio/old.flac", "movies/old.m1v"];
        for path in previous {
            write(&output.join(path), b"previous output")?;
        }
        let legacy = output.join("content.json");
        fs::write(&legacy, br#"{"game":"tales-of-symphonia","version":107}"#)?;
        assert!(check_layout(&output).is_err());
        assert_eq!(fs::read(output.join("audio/old.flac"))?, b"previous output");
        fs::remove_file(legacy)?;
        crate::descriptor::cook(&output)?;
        let old_layout = resonance_content::library::Descriptor {
            version: resonance_content::library::VERSION - 1,
            game: resonance_content::library::GAME.into(),
        };
        output.save(resonance_content::library::DESCRIPTOR, &old_layout)?;
        assert!(check_layout(&output).is_err());
        assert_eq!(fs::read(output.join("audio/old.flac"))?, b"previous output");
        crate::descriptor::cook(&output)?;
        for path in [source.as_path(), directory.path(), &source.join("output")] {
            assert!(Destination::new(path, &[&source]).is_err(), "{path:?}");
        }
        check_layout(&output)?;
        // A script refresh replaces scripts and the stock menu declarations.
        write(&output.join("scripts/obsolete.script"), b"previous")?;
        write(&output.join("menus/extra/screen.jsonc"), b"custom")?;
        crate::cook_scripts(&output)?;
        observe!(
            !output.join("scripts/obsolete.script").exists(),
            fs::read(output.join("menus/extra/screen.jsonc"))? => b"custom",
        );
        for path in previous {
            assert_eq!(fs::read(output.join(path))?, b"previous output");
        }
        write(&output.join("obsolete/unused.bin"), b"previous output")?;
        destination.clear()?;
        assert!(fs::read_dir(&output)?.next().is_none());
        assert_eq!(fs::read(source.join("original.bin"))?, b"original");
        destination.clear()?;
        Ok(())
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn filesystem_asset_paths_use_portable_separators_and_stay_relative() -> Result<()> {
        let portable = "meshes/monsters/assassin/animations/motion-23.glb";
        for path in [
            portable,
            r"meshes/monsters\assassin\animations\motion-23.glb",
            r"meshes\monsters\assassin\animations\motion-23.glb",
        ] {
            assert_eq!(asset_path(Path::new(path))?, portable);
        }
        for path in [
            "",
            "../outside.glb",
            r"..\outside.glb",
            "/absolute.glb",
            r"C:\asset.glb",
        ] {
            assert!(asset_path(Path::new(path)).is_err(), "{path}");
        }
        Ok(())
    }
}
