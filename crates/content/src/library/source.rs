//! Storage only: every backend enters the same library index and snapshot.
use super::*;
use std::io::{Seek, SeekFrom};
use zip::read::HasZipMetadata;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SourceOrigin {
    Directory(PathBuf),
    Archive(PathBuf),
    Memory(String),
}
impl fmt::Display for SourceOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Directory(path) => fmt::Display::fmt(&path.display(), f),
            Self::Archive(path) => write!(f, "{} (archive)", path.display()),
            Self::Memory(name) => write!(f, "memory:{name}"),
        }
    }
}

#[derive(Clone)]
pub struct Source(Arc<Storage>);
enum Storage {
    Directory(PathBuf),
    Archive {
        path: PathBuf,
        reader: zip::ZipArchive<StreamReader>,
    },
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
        Ok(Self(Arc::new(Storage::Directory(directory_root(path)?))))
    }

    /// Validate the archive's own name index; inflate selected entries lazily.
    pub fn archive(path: &Path) -> Result<Self> {
        let root = directory_root(
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new(".")),
        )?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .context("archive has no UTF-8 filename")?;
        let opened = Opened::file(&root, name, "archive")?.context("missing content archive")?;
        let Opened::File { file, path, .. } = opened else {
            unreachable!()
        };
        let stream = StreamReader::new(file)?;
        let mut reader = zip::ZipArchive::new(stream.clone())
            .with_context(|| format!("open content archive {}", path.display()))?;
        let mut offsets = Vec::new();
        for index in 0..reader.len() {
            let file = reader.by_index_raw(index)?;
            if file.get_metadata().is_utf8 {
                std::str::from_utf8(file.name_raw()).with_context(|| {
                    format!("archive {} has a non-UTF-8 content name", path.display())
                })?;
            }
            ensure!(
                !file.encrypted(),
                "encrypted content archives are unsupported"
            );
            ensure!(
                matches!(
                    file.compression(),
                    zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated
                ),
                "unsupported content archive compression: {:?}",
                file.compression()
            );
            let directory = file.is_dir();
            let kind = file.unix_mode().unwrap_or(0) & 0o170000;
            ensure!(
                kind == 0 || kind == if directory { 0o040000 } else { 0o100000 },
                "archive content must be regular files or directories: {}",
                file.name()
            );
            let name = file.name().strip_suffix('/').unwrap_or(file.name());
            validate_path(name).with_context(|| format!("archive {}", path.display()))?;
            offsets.push(file.central_header_start());
        }
        for directory in reader
            .file_names()
            .filter_map(|name| name.strip_suffix('/'))
        {
            ensure!(
                reader.index_for_name(directory).is_none(),
                "duplicate archive content path {directory}"
            );
        }
        // zip indexes duplicate names by replacement. Verify its retained central
        // records cover the directory, so no earlier same-name record was lost.
        offsets.sort_unstable();
        let mut next = reader.central_directory_start();
        let mut framing = stream;
        for offset in offsets {
            ensure!(
                offset == next,
                "duplicate or ambiguous archive central directory: {}",
                path.display()
            );
            framing.seek(SeekFrom::Start(offset + 28))?;
            let mut lengths = [0; 6];
            framing.read_exact(&mut lengths)?;
            next = offset
                + 46
                + lengths
                    .chunks_exact(2)
                    .map(|b| u64::from(u16::from_le_bytes([b[0], b[1]])))
                    .sum::<u64>();
        }
        Ok(Self(Arc::new(Storage::Archive { path, reader })))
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
            Storage::Archive { path, .. } => SourceOrigin::Archive(path.clone()),
            Storage::Memory { name, .. } => SourceOrigin::Memory(name.clone()),
        }
    }

    pub(super) fn from_path(path: &Path) -> Result<Self> {
        (|| {
            reject_links(path)?;
            if path.is_file() {
                Self::archive(path)
            } else {
                Self::directory(path)
            }
        })()
        .with_context(|| format!("content source {}", path.display()))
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
            Storage::Archive { reader, .. } => reader.file_names().try_for_each(|name| match name
                .strip_suffix('/')
            {
                Some(directory) => visit(directory, true),
                None => visit(name, false),
            }),
            Storage::Memory { files, .. } => files.keys().try_for_each(|path| visit(path, false)),
        }
    }

    pub(super) fn open(&self, path: &str, limit: usize) -> Result<Option<Opened>> {
        validate_path(path)?;
        match &*self.0 {
            Storage::Directory(root) => Opened::file(root, path, &root.display().to_string()),
            Storage::Memory { files, .. } => Ok(files.get(path).cloned().map(Opened::Bytes)),
            Storage::Archive { reader, .. } => {
                let Some(index) = reader.index_for_name(path) else {
                    ensure!(
                        reader.index_for_name(&format!("{path}/")).is_none(),
                        "content resource is not a file: {path}"
                    );
                    return Ok(None);
                };
                let mut reader = reader.clone();
                let file = reader.by_index(index)?;
                let size = file.size();
                // Filesystem streams retain an FD. ZIP streams must inflate in
                // memory, so bound that allocation even without a byte-read limit.
                ensure!(
                    size <= 2 * 1024 * 1024 * 1024,
                    "archive entry exceeds 2 GiB: {path}"
                );
                ensure!(
                    size <= limit as u64,
                    "content resource exceeds {limit} bytes: {path}"
                );
                let bytes = Opened::read_bounded(file, size, size as usize)?;
                ensure!(
                    bytes.len() as u64 == size,
                    "archive content length changed: {path}"
                );
                Ok(Some(Opened::Bytes(bytes)))
            }
        }
        .with_context(|| format!("{}: {path}", self.origin()))
    }
}

pub(super) fn reject_links(path: &Path) -> Result<()> {
    let mut current = PathBuf::new();
    for part in std::path::absolute(path)?.components() {
        current.push(part);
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
