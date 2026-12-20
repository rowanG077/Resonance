//! Storage only: every backend enters the same library index and snapshot.
use super::*;
use crate::Required;

/// Read independent paths concurrently. Keep results and errors in input
/// order so that scheduling cannot affect the assembled library.
pub(super) fn read_paths<P: Send, T: Send>(
    paths: impl Iterator<Item = P>,
    read: impl Fn(P) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    ordered(paths, (128, 8, 32), "content reader panicked", read)
}

/// Each worker takes a batch and fills its slots. Keep both error precedence
/// and publication order independent of the order in which the jobs complete.
pub fn ordered<P: Send, T: Send>(
    paths: impl Iterator<Item = P>,
    (threshold, max_workers, batch_size): (usize, usize, usize),
    panic: &'static str,
    read: impl Fn(P) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    (batch_size != 0).require("empty work batch")?;
    // Most scene loads and small layer scans can run straight through
    // the iterator. A parallel slot consumes its input exactly once.
    if paths.size_hint().1.is_some_and(|count| count < threshold) {
        return paths.map(read).collect();
    }
    let mut jobs: Vec<_> = paths.map(|path| (Some(path), None)).collect();
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(max_workers)
        .min(jobs.len().div_ceil(batch_size));
    if jobs.len() < threshold || workers < 2 {
        return jobs
            .into_iter()
            .map(|(path, _)| read(path.unwrap()))
            .collect();
    }
    // Claim a prefix in input order. On failure, finish earlier batches
    // so the first reported error is deterministic and abandon the tail.
    let pending = Mutex::new(Some(jobs.chunks_mut(batch_size)));
    let worker = || loop {
        let Some(batch) = pending.lock().unwrap().as_mut().and_then(Iterator::next) else {
            break;
        };
        for (path, result) in batch {
            if result.insert(read(path.take().unwrap())).is_err() {
                pending.lock().unwrap().take();
                return;
            }
        }
    };
    std::thread::scope(|scope| -> Result<()> {
        let handles: Vec<_> = (0..workers).map(|_| scope.spawn(worker)).collect();
        // Always join every worker before returning or mutating any target.
        let failures = handles.into_iter().filter_map(|h| h.join().err()).count();
        (failures == 0).require_with(|| format!("{panic}"))
    })?;
    jobs.into_iter().filter_map(|(_, result)| result).collect()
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
    path.is_dir().require("content source is not a directory")?;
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
        (!name.trim().is_empty() && !name.chars().any(char::is_control))
            .require("invalid in-memory source name")?;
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

    pub(crate) fn visit_entries(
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
    #[cfg(any(test, feature = "media-export"))]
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

/// Resolve an absolute path, rejecting links along the way. Check the prefix
/// before each parent traversal. Missing output directories may be followed
/// by `..` and further existing components that must also be checked.
pub fn reject_links(path: &Path) -> Result<PathBuf> {
    use std::path::Component;
    let mut current = PathBuf::new();
    for part in std::path::absolute(path)?.components() {
        match part {
            Component::CurDir => continue,
            Component::ParentDir => {
                current.pop();
            }
            _ => current.push(part),
        }
        // A Windows drive prefix such as \\?\C: names a device until the root separator.
        if matches!(part, Component::Prefix(_)) {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) => (!metadata.file_type().is_symlink()).require_with(|| {
                format!(
                    "symbolic links are not supported in content: {}",
                    current.display()
                )
            })?,
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(current)
}
