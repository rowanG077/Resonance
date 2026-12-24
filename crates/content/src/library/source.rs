//! Storage only: every backend enters the same library index and snapshot.
use super::*;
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
                let mut pending = vec![String::new()];
                while let Some(parent) = pending.pop() {
                    for entry in fs::read_dir(root.join(&parent))? {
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
                        ensure_regular(kind, true, &root.display().to_string(), &path)?;
                        if kind.is_dir() {
                            pending.push(path.clone());
                        }
                        visit(&path, kind.is_dir())?;
                    }
                }
                Ok(())
            }
            Storage::Memory { files, .. } => files.keys().try_for_each(|path| visit(path, false)),
        }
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

pub(super) fn reject_links(path: &Path) -> Result<()> {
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
