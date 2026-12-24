use crate::{Error, module_id};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use symphonia_script_compiler::{SourceResolver, message_separator, validate_messages};

pub(crate) fn reject_symlinks(path: &Path) -> Result<(), Error> {
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part);
        if matches!(part, std::path::Component::Prefix(_)) {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(Error::SourcePath(current));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(source) => {
                return Err(Error::Io {
                    path: current,
                    source,
                });
            }
        }
    }
    Ok(())
}

/// Keep the cooked standard library separate from a source project's modules.
pub struct StandardSources<'a> {
    pub project: &'a dyn SourceResolver,
    pub standard: &'a dyn SourceResolver,
}

impl SourceResolver for StandardSources<'_> {
    fn source(&self, module: &str) -> Option<&str> {
        if module == "std" || module.starts_with("std::") {
            self.standard.source(module)
        } else {
            self.project.source(module)
        }
    }
}

/// One consistent source snapshot for a preparation operation. No file can be
/// changed between the cache comparison and the compiler reading that input.
#[derive(Debug)]
pub struct SourceTree {
    files: BTreeMap<String, SourceFile>,
}

#[derive(Debug)]
struct SourceFile {
    path: PathBuf,
    source: String,
    original_len: usize,
}

impl SourceTree {
    /// A logical `field::start` lives at `field/start.sym` below root.
    /// Symlinks are rejected, so source discovery cannot escape the given root.
    pub fn load(root: impl AsRef<Path>) -> Result<Self, Error> {
        Self::read(root.as_ref(), false)
    }

    /// Load editable project modules; the reserved standard library comes from
    /// the caller's immutable cooked snapshot and is not opened here.
    pub fn load_project(root: impl AsRef<Path>) -> Result<Self, Error> {
        Self::read(root.as_ref(), true)
    }

    fn read(root: &Path, project_only: bool) -> Result<Self, Error> {
        reject_symlinks(root)?;
        let root = fs::canonicalize(root).map_err(|source| Error::Io {
            path: root.into(),
            source,
        })?;
        let mut files = BTreeMap::new();
        let mut pending = vec![root.clone()];
        while let Some(directory) = pending.pop() {
            let entries = fs::read_dir(&directory).map_err(|source| Error::Io {
                path: directory,
                source,
            })?;
            for entry in entries {
                let entry = entry.map_err(|source| Error::Io {
                    path: root.clone(),
                    source,
                })?;
                let path = entry.path();
                let kind = entry.file_type().map_err(|source| Error::Io {
                    path: path.clone(),
                    source,
                })?;
                if kind.is_symlink() {
                    return Err(Error::SourcePath(path));
                }
                if project_only
                    && path.parent() == Some(root.as_path())
                    && matches!(entry.file_name().to_str(), Some("std" | "std.sym"))
                {
                    continue;
                }
                if kind.is_dir() {
                    pending.push(path);
                } else if path.extension().is_some_and(|ext| ext == "sym") {
                    if !kind.is_file() {
                        return Err(Error::SourcePath(path));
                    }
                    let relative = path
                        .strip_prefix(&root)
                        .expect("directory entry remains under root");
                    let module = relative
                        .with_extension("")
                        .components()
                        .map(|part| {
                            part.as_os_str()
                                .to_str()
                                .ok_or_else(|| Error::SourcePath(path.clone()))
                        })
                        .collect::<Result<Vec<_>, _>>()?
                        .join("::");
                    module_id(&module)?;
                    let source = fs::read_to_string(&path).map_err(|source| Error::Io {
                        path: path.clone(),
                        source,
                    })?;
                    files.insert(
                        module,
                        SourceFile {
                            path,
                            original_len: source.len(),
                            source,
                        },
                    );
                }
            }
        }
        Ok(Self { files })
    }

    /// Join translations for validation, including imports and scenario parts.
    /// Keep the original source available for formatting.
    pub fn with_messages(mut self, root: Option<&Path>, modules: &[String]) -> Result<Self, Error> {
        if !self
            .files
            .values()
            .any(|file| message_separator(file.source.as_bytes()).is_some())
        {
            return Ok(self);
        }
        for module in symphonia_script_compiler::selected_sources(modules, &self)? {
            let file = self
                .files
                .get_mut(&module)
                .expect("resolved project module");
            let Some(separator) = message_separator(file.source.as_bytes()) else {
                continue;
            };
            let root = root.ok_or_else(|| {
                Error::Usage(format!(
                    "{} requires --messages-root DIR",
                    file.path.display()
                ))
            })?;
            let table = root
                .join(module.replace("::", "/"))
                .with_extension("messages");
            reject_symlinks(&table)?;
            let read_error = |source| Error::Io {
                path: table.clone(),
                source,
            };
            if !fs::symlink_metadata(&table).map_err(read_error)?.is_file() {
                return Err(Error::SourcePath(table));
            }
            let messages = fs::read_to_string(&table).map_err(read_error)?;
            validate_messages(&table.display().to_string(), &messages)?;
            file.source.push_str(separator);
            file.source.push_str(&messages);
        }
        Ok(self)
    }

    pub fn modules(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    pub fn path(&self, module: &str) -> Option<&Path> {
        self.files.get(module).map(|file| file.path.as_path())
    }
}

impl SourceResolver for SourceTree {
    fn source(&self, module: &str) -> Option<&str> {
        self.files.get(module).map(|file| file.source.as_str())
    }

    fn original_source(&self, module: &str) -> Option<&str> {
        let file = self.files.get(module)?;
        Some(&file.source[..file.original_len])
    }
}
