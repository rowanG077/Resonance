//! Storage only: every backend enters the same library index and snapshot.
use super::*;

/// Read independent paths concurrently. Keep results and errors in input
/// order so that scheduling cannot affect the assembled library.
pub(super) fn read_paths<P: Send + Default, T: Send>(
    paths: impl Iterator<Item = P>,
    read: impl Fn(P) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    let mut jobs: Vec<_> = paths.map(|path| (path, None)).collect();
    if jobs.len() < 128 {
        return jobs.into_iter().map(|(path, _)| read(path)).collect();
    }
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8)
        .min(jobs.len().div_ceil(32));
    // Work back from the larger catalogues before the many small audio files.
    let batches = Mutex::new(jobs.rchunks_mut(32));
    let worker = || loop {
        let Some(batch) = batches.lock().unwrap().next() else {
            break;
        };
        for (path, result) in batch {
            *result = Some(read(std::mem::take(path)));
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..workers {
            scope.spawn(worker);
        }
        worker();
    });
    jobs.into_iter()
        .map(|(_, result)| result.unwrap())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SourceOrigin {
    Directory(PathBuf),
    Memory(String),
}
impl fmt::Display for SourceOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Directory(path) => fmt::Display::fmt(&path.display(), f),
            Self::Memory(name) => write!(f, "memory:{name}"),
        }
    }
}

#[derive(Clone)]
pub struct Source(Arc<Storage>);
enum Storage {
    Directory(PathBuf),
    Memory {
        name: String,
        files: BTreeMap<String, Arc<[u8]>>,
    },
}
impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.origin(), f)
    }
}

fn directory_root(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    reject_links(&path)?;
    let path = fs::canonicalize(path)?;
    ensure!(path.is_dir(), "content source is not a directory");
    Ok(path)
}

impl Source {
    pub fn directory(path: &Path) -> Result<Self> {
        let root =
            directory_root(path).with_context(|| format!("content source {}", path.display()))?;
        Ok(Self(Arc::new(Storage::Directory(root))))
    }

    pub fn memory(name: impl Into<String>, files: BTreeMap<String, Arc<[u8]>>) -> Result<Self> {
        let name = name.into();
        ensure!(
            !name.trim().is_empty() && !name.chars().any(char::is_control),
            "invalid in-memory source name"
        );
        for path in files.keys() {
            validate_path(path)?;
        }
        Ok(Self(Arc::new(Storage::Memory { name, files })))
    }

    pub fn origin(&self) -> SourceOrigin {
        match &*self.0 {
            Storage::Directory(path) => SourceOrigin::Directory(path.clone()),
            Storage::Memory { name, .. } => SourceOrigin::Memory(name.clone()),
        }
    }

    pub(super) fn visit_entries(
        &self,
        mut visit: impl FnMut(&str, bool) -> Result<()>,
    ) -> Result<()> {
        match &*self.0 {
            Storage::Directory(root) => {
                let label = root.display().to_string();
                let children = |parent: &str| {
                    let mut children = Vec::new();
                    for entry in fs::read_dir(root.join(parent))? {
                        let entry = entry?;
                        let name = entry
                            .file_name()
                            .into_string()
                            .map_err(|_| anyhow::anyhow!("non-UTF-8 content name in {parent}"))?;
                        if name.starts_with('.') {
                            continue;
                        }
                        let path = if parent.is_empty() {
                            name
                        } else {
                            format!("{parent}/{name}")
                        };
                        let kind = entry.file_type()?;
                        ensure_regular(kind, true, &label, &path)?;
                        children.push((path, kind.is_dir()));
                    }
                    Ok(children)
                };
                let mut pending = vec![String::new()];
                while !pending.is_empty() {
                    let level = read_paths(pending.iter().map(String::as_str), children)?;
                    pending.clear();
                    for (path, directory) in level.into_iter().flatten() {
                        visit(&path, directory)?;
                        if directory {
                            pending.push(path);
                        }
                    }
                }
                Ok(())
            }
            Storage::Memory { files, .. } => files.keys().try_for_each(|path| visit(path, false)),
        }
    }

    /// Inspect a private file in an unpublished mod, with the same checks as gameplay.
    #[cfg(feature = "media-export")]
    pub(crate) fn read_media(&self, path: &str) -> Result<Arc<[u8]>> {
        self.open(path)?
            .with_context(|| format!("missing media file {path}"))?
            .read(crate::preparation::ASSET_LIMIT)
    }

    pub(super) fn open(&self, path: &str) -> Result<Option<Opened>> {
        validate_path(path)?;
        match &*self.0 {
            Storage::Directory(root) => Opened::file(root, path, &root.display().to_string()),
            Storage::Memory { files, .. } => Ok(files.get(path).cloned().map(Opened::Bytes)),
        }
        .with_context(|| format!("{}: {path}", self.origin()))
    }
}

/// Check every existing component, including the ancestors of a new export.
pub fn reject_links(path: &Path) -> Result<()> {
    let mut current = PathBuf::new();
    for part in std::path::absolute(path)?.components() {
        current.push(part);
        // A Windows drive prefix such as \\?\C: names a device until the root separator.
        if matches!(part, std::path::Component::Prefix(_)) {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) => ensure!(
                !metadata.file_type().is_symlink(),
                "symbolic links are not supported in content: {}",
                current.display()
            ),
            Err(error) if error.kind() == ErrorKind::NotFound => break,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
