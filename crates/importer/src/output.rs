//! Direct writes to final asset paths, replacing existing cooked output.
use anyhow::{Context, Result, ensure};
use resonance_content::resources::{Key, Resource};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::BufWriter,
    path::{Component, Path, PathBuf},
};

pub(crate) type AssetFile = (String, Vec<u8>);
pub(crate) type AssetFiles = Vec<AssetFile>;

/// Preserve source order and reject duplicate keys before a map can hide them.
pub(crate) fn ordered<T: Resource>(
    keys: impl IntoIterator<Item = Key<T>>,
) -> Result<BTreeMap<Key<T>, i32>> {
    let mut order = BTreeMap::new();
    for (index, key) in keys.into_iter().enumerate() {
        ensure!(
            order.insert(key.clone(), i32::try_from(index)?).is_none(),
            "duplicate entry {key}"
        );
    }
    Ok(order)
}

#[cfg(test)]
/// Convert a relative filesystem path into the portable spelling used in assets.
pub(crate) fn asset_path(path: &Path) -> Result<String> {
    let logical = path
        .to_str()
        .context("non-UTF-8 asset path")?
        .replace('\\', "/");
    resonance_content::library::validate_path(&logical)?;
    Ok(logical)
}

pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let path = checked(path)?;
    fs::create_dir_all(path.parent().context("asset output has no parent")?)?;
    fs::write(&path, bytes).with_context(|| format!("write asset {}", path.display()))?;
    Ok(())
}

/// Convert one native file into a replaceable output file, preserving the source.
pub(crate) fn convert_file(
    source: &Path,
    output: &Path,
    convert: impl FnOnce(&[u8]) -> Result<Vec<u8>>,
) -> Result<()> {
    let source = checked(source)?;
    let output = checked(output)?;
    ensure!(
        source.is_file(),
        "expected input file: {}",
        source.display()
    );
    if output.try_exists()? {
        ensure!(
            output.is_file(),
            "expected output file: {}",
            output.display()
        );
        ensure!(
            !same_file::is_same_file(&source, &output)?,
            "output {} overlaps protected input {}",
            output.display(),
            source.display()
        );
    }
    let bytes = fs::read(&source).with_context(|| format!("read {}", source.display()))?;
    write(&output, &convert(&bytes)?)
}

pub(crate) fn write_files<P: AsRef<Path>>(
    root: &Path,
    files: impl IntoIterator<Item = (P, Vec<u8>)>,
) -> Result<()> {
    for (path, bytes) in files {
        write(&root.join(path), &bytes)?;
    }
    Ok(())
}

pub(crate) fn flac(path: &Path, channels: u16, rate: u32, pcm: &[&[i16]]) -> Result<()> {
    let path = checked(path)?;
    fs::create_dir_all(path.parent().context("asset output has no parent")?)?;
    let encode = || {
        let output = BufWriter::new(fs::File::create(&path)?);
        let mut writer = resonance_asset_writer::flac::Writer::new(output, channels, rate)?;
        for samples in pcm {
            writer.write(samples)?;
        }
        writer.finish(None)
    };
    encode().with_context(|| format!("write asset {}", path.display()))
}

pub(crate) fn json(path: &Path, document: &impl serde::Serialize) -> Result<()> {
    write(path, &resonance_asset_writer::json::encode(document)?)
}

pub(crate) fn json_file<P>(path: P, value: &impl serde::Serialize) -> Result<(P, Vec<u8>)> {
    Ok((path, resonance_asset_writer::json::encode(value)?))
}

pub(crate) fn resource_file<T: Resource>(key: &Key<T>, value: &T) -> Result<(String, Vec<u8>)> {
    value.validate().with_context(|| key.entry_path())?;
    json_file(key.entry_path(), value)
}

pub(crate) fn resource<T: Resource>(library: &Path, key: &Key<T>, value: &T) -> Result<()> {
    let (path, bytes) = resource_file(key, value)?;
    write(&library.join(path), &bytes)
}

pub(crate) fn clip(
    motion: String,
    resource_slot: u16,
    animation_resource: Option<u32>,
) -> resonance_content::SceneClip {
    resonance_content::SceneClip {
        motion,
        joints: Default::default(),
        resource_slot,
        duration_seconds: 0.,
        animation_resource,
        pose_chains: Vec::new(),
    }
}

/// Reuse media only within the explicitly supplied owner's cache.
pub(crate) fn shared_path<K: Ord>(
    seen: &mut BTreeMap<K, String>,
    key: K,
    create: impl FnOnce(&K) -> Result<String>,
) -> Result<String> {
    if let Some(path) = seen.get(&key) {
        return Ok(path.clone());
    }
    let path = create(&key)?;
    seen.insert(key, path.clone());
    Ok(path)
}

/// A disposable output scope, checked against every protected input before use.
pub struct Destination {
    path: PathBuf,
    inputs: Vec<PathBuf>,
}
impl Destination {
    pub fn new(path: &Path, protected: &[&Path]) -> Result<Self> {
        let path = checked(path)?;
        ensure!(
            !contains_path(&path, &std::env::current_dir()?)?,
            "output cannot contain the working directory"
        );
        let mut inputs = Vec::with_capacity(protected.len());
        for input in protected {
            let input = checked(input)?;
            if input.exists() {
                inspect(&input)?;
            }
            require_disjoint(&path, &input)?;
            inputs.push(input);
        }
        ensure!(
            !path.exists() || path.is_dir(),
            "output must be a directory: {}",
            path.display()
        );
        Ok(Self { path, inputs })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// A native conversion reads the same source this destination protects.
    pub(crate) fn extraction(&self) -> Result<&Path> {
        let [source] = self.inputs.as_slice() else {
            anyhow::bail!("cooking requires one protected extraction root");
        };
        Ok(source)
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
    ensure!(
        !directory.try_exists()? || directory.is_dir(),
        "expected directory: {}",
        directory.display()
    );
    for path in protected {
        require_disjoint(&directory, &checked(path)?)?;
    }
    Ok(())
}

fn require_disjoint(path: &Path, input: &Path) -> Result<()> {
    ensure!(
        !contains_path(path, input)? && !contains_path(input, path)?,
        "output {} overlaps protected input {}",
        path.display(),
        input.display()
    );
    Ok(())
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
    ensure!(
        !checked(&root.join("content.json"))?.try_exists()?,
        "previous cooked layout in {}; run a full cook",
        root.display()
    );
    let header = root.join(resonance_content::library::DESCRIPTOR);
    match fs::symlink_metadata(&header) {
        Ok(metadata) => {
            ensure!(
                metadata.is_file(),
                "expected regular layout header: {}",
                header.display()
            );
            let descriptor: resonance_content::library::Descriptor =
                resonance_content::library::decode(&read(&header)?)?;
            descriptor.validate()
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Explicit library-relative ownership, independent of previous output bytes.
#[derive(Clone, Copy)]
pub(crate) enum Scope<'a> {
    Tree(&'a str),
    Entries {
        root: &'a str,
        entry: &'a str,
        recursive: bool,
    },
    File(&'a str),
}

impl Scope<'static> {
    pub(crate) fn entries<T: Resource>() -> Self {
        Self::Entries {
            root: T::ROOT,
            entry: T::ENTRY,
            recursive: true,
        }
    }
    pub(crate) fn children<T: Resource>() -> Self {
        Self::Entries {
            root: T::ROOT,
            entry: T::ENTRY,
            recursive: false,
        }
    }
}

/// The records and fixed documents of one focused import. Encode and validate
/// the complete metadata before retiring any previously published records.
#[derive(Default)]
pub(crate) struct Publication<'a> {
    pub scopes: Vec<Scope<'a>>,
    pub files: AssetFiles,
}

impl Publication<'_> {
    pub(crate) fn family<T: Resource>(
        mut self,
        records: impl IntoIterator<Item = (Key<T>, T)>,
    ) -> Result<Self> {
        self.scopes.push(Scope::entries::<T>());
        for (key, record) in records {
            self.files.push(resource_file(&key, &record)?);
        }
        Ok(self)
    }

    pub(crate) fn write<P: AsRef<str> + AsRef<Path>, const N: usize>(
        self,
        destination: &Destination,
        documents: [(P, Vec<u8>); N],
    ) -> Result<()> {
        let mut scopes = self.scopes;
        scopes.extend(documents.iter().map(|(path, _)| Scope::File(path.as_ref())));
        destination.clear_scopes(&scopes)?;
        write_files(destination.path(), self.files)?;
        write_files(destination.path(), documents)
    }
}

/// Validate every scope before removing any file. Adjacent facets stay intact.
pub(crate) fn clear_scopes(
    library: &Path,
    protected: &[&Path],
    scopes: &[Scope<'_>],
) -> Result<()> {
    Destination::new(library, protected)?.clear_scopes(scopes)
}

impl Destination {
    fn clear_scopes(&self, scopes: &[Scope<'_>]) -> Result<()> {
        check_layout(self.path())?;
        let mut roots = BTreeMap::<_, Vec<_>>::new();
        for scope in scopes {
            let relative = match scope {
                Scope::Tree(path) | Scope::File(path) => path,
                Scope::Entries { root, entry, .. } => {
                    resonance_content::library::validate_path(entry)?;
                    ensure!(!entry.contains('/'), "entry scope needs one filename");
                    root
                }
            };
            resonance_content::library::validate_path(relative)?;
            roots.entry(*relative).or_default().push(scope);
        }

        let mut files = BTreeSet::new();
        let mut trees = BTreeMap::new();
        for (relative, owners) in roots {
            let path = checked(&self.path().join(relative))?;
            if path.try_exists()? {
                let directory = path.is_dir();
                ensure!(
                    owners.iter().all(|owner| match owner {
                        Scope::File(_) => !directory && path.is_file(),
                        _ => directory,
                    }),
                    "output scope has the wrong file type: {}",
                    path.display()
                );
                inspect_files(&path, &mut |file| {
                    if owners.iter().any(|owner| match owner {
                        Scope::File(_) => true,
                        Scope::Tree(_) => false,
                        Scope::Entries {
                            entry, recursive, ..
                        } => {
                            file.file_name() == Some(std::ffi::OsStr::new(entry))
                                && (*recursive
                                    || file.parent().and_then(Path::parent) == Some(path.as_path()))
                        }
                    }) {
                        files.insert(file.to_owned());
                    }
                })?;
            }
            if owners.iter().any(|owner| matches!(owner, Scope::Tree(_))) {
                trees.insert(relative, path);
            }
        }
        for file in files {
            fs::remove_file(file)?;
        }
        for scope in scopes {
            if let Scope::Tree(root) = scope
                && let Some(path) = trees.remove(root)
            {
                clear_directory(&path)?;
            }
        }
        Ok(())
    }
}

pub(crate) fn inspect(path: &Path) -> Result<()> {
    inspect_files(path, &mut |_| {})
}

pub(super) fn inspect_files(path: &Path, visit: &mut impl FnMut(&Path)) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        !metadata.file_type().is_symlink() && (metadata.is_file() || metadata.is_dir()),
        "expected regular input/output: {}",
        path.display()
    );
    if metadata.is_dir() {
        for entry in fs::read_dir(path)? {
            inspect_files(&entry?.path(), visit)?;
        }
    } else {
        visit(path);
    }
    Ok(())
}

pub(crate) fn read(path: &Path) -> Result<Vec<u8>> {
    let path = checked(path)?;
    fs::read(&path).with_context(|| format!("read {}", path.display()))
}

/// Resolve `..` before checking ancestors; never follow a symbolic link.
fn checked(path: &Path) -> Result<PathBuf> {
    let mut result = PathBuf::new();
    for component in std::path::absolute(path)?.components() {
        match component {
            Component::CurDir => continue,
            Component::ParentDir => {
                result.pop();
            }
            part => result.push(part.as_os_str()),
        }
        match fs::symlink_metadata(&result) {
            Ok(metadata) => ensure!(
                !metadata.file_type().is_symlink(),
                "symbolic links are not supported: {}",
                result.display()
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(result)
}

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
        for path in ["items/old/item.jsonc", "audio/old.flac", "movies/old.mkv"] {
            write(&output.join(path), b"previous output")?;
        }
        let legacy = output.join("content.json");
        fs::write(&legacy, br#"{"game":"tales-of-symphonia","version":107}"#)?;
        assert!(clear_scopes(&output, &[&source], &[Scope::Tree("audio")]).is_err());
        assert_eq!(fs::read(output.join("audio/old.flac"))?, b"previous output");
        fs::remove_file(legacy)?;
        crate::descriptor::cook(&output)?;
        let old_layout = resonance_content::library::Descriptor {
            version: resonance_content::library::VERSION - 1,
            game: resonance_content::library::GAME.into(),
        };
        json(
            &output.join(resonance_content::library::DESCRIPTOR),
            &old_layout,
        )?;
        assert!(clear_scopes(&output, &[&source], &[Scope::Tree("audio")]).is_err());
        assert_eq!(fs::read(output.join("audio/old.flac"))?, b"previous output");
        crate::descriptor::cook(&output)?;
        assert!(Destination::new(&source, &[&source]).is_err());
        assert!(Destination::new(directory.path(), &[&source]).is_err());
        assert!(Destination::new(&source.join("output"), &[&source]).is_err());
        for path in [
            "items/old/icon.ktx2",
            "characters/hero/character.jsonc",
            "characters/hero/learning.jsonc",
            "bindings/items.jsonc",
            "bindings/voices.jsonc",
            "audio/unrelated/keep.flac",
        ] {
            write(&output.join(path), b"adjacent output")?;
        }
        for refused in [
            Scope::File("items"),
            Scope::File("../source/original.bin"),
            Scope::Entries {
                root: "items",
                entry: "../item.jsonc",
                recursive: true,
            },
        ] {
            assert!(clear_scopes(&output, &[&source], &[Scope::Tree("audio"), refused]).is_err());
            assert_eq!(fs::read(output.join("audio/old.flac"))?, b"previous output");
        }
        clear_scopes(
            &output,
            &[&source],
            &[
                Scope::entries::<resonance_content::items::Entry>(),
                Scope::entries::<resonance_content::characters::Entry>(),
                Scope::File("bindings/items.jsonc"),
                Scope::Tree("movies"),
            ],
        )?;
        for path in [
            "items/old/item.jsonc",
            "characters/hero/character.jsonc",
            "bindings/items.jsonc",
        ] {
            assert!(!output.join(path).exists(), "{path}");
        }
        for path in [
            "items/old/icon.ktx2",
            "characters/hero/learning.jsonc",
            "bindings/voices.jsonc",
            "audio/unrelated/keep.flac",
        ] {
            assert_eq!(fs::read(output.join(path))?, b"adjacent output", "{path}");
        }
        assert!(fs::read_dir(output.join("movies"))?.next().is_none());
        let retained_actions = [
            "battle/artes/action.jsonc",
            "battle/artes/old/arte.jsonc",
            "battle/artes/old/icon.ktx2",
            "battle/artes/normals/hero/idle/action.jsonc",
            "battle/artes/unison-openers/hero/action.jsonc",
            "battle/artes/enemies/wolf/action-1/action.jsonc",
        ];
        for path in retained_actions {
            write(&output.join(path), b"independent owner")?;
        }
        write(
            &output.join("battle/artes/old/action.jsonc"),
            b"retired action",
        )?;
        clear_scopes(
            &output,
            &[&source],
            &[Scope::children::<resonance_content::action::Definition>()],
        )?;
        assert!(!output.join("battle/artes/old/action.jsonc").exists());
        for path in retained_actions {
            assert_eq!(fs::read(output.join(path))?, b"independent owner", "{path}");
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
        for path in [
            "meshes/monsters/assassin/animations/motion-23.glb",
            r"meshes/monsters\assassin\animations\motion-23.glb",
            r"meshes\monsters\assassin\animations\motion-23.glb",
        ] {
            assert_eq!(
                asset_path(Path::new(path))?,
                "meshes/monsters/assassin/animations/motion-23.glb"
            );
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
