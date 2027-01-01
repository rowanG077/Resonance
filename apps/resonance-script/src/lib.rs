//! Editor source snapshots, including immutable cooked standard modules.
mod scenario;
use anyhow::{Context, Result, bail, ensure};
pub use scenario::{Scenario, read_scenario};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use symphonia_script::compiler::{SourceResolver, format_modules, message_separator};

fn valid_module(module: &str) -> Result<()> {
    ensure!(
        module
            .split("::")
            .all(symphonia_script::authored::identifier),
        "invalid module ID {module:?}; use ASCII identifiers separated by ::"
    );
    Ok(())
}

/// Reject symbolic links anywhere in an existing path or output prefix.
pub fn reject_symlinks(path: &Path) -> Result<()> {
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part);
        if matches!(part, std::path::Component::Prefix(_)) {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                bail!("symbolic link in source path: {}", current.display())
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(source) => return Err(source).with_context(|| current.display().to_string()),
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

impl SourceFile {
    fn separator(&self) -> Option<&'static str> {
        message_separator(self.source.as_bytes())
    }
}

impl SourceTree {
    /// A logical `field::start` lives at `field/start.sym` below root.
    /// Symlinks are rejected, so source discovery cannot escape the given root.
    pub fn load(root: impl AsRef<Path>) -> Result<Self> {
        Self::read(root.as_ref(), false)
    }

    /// Load editable project modules; the reserved standard library comes from
    /// the caller's immutable cooked snapshot and is not opened here.
    pub fn load_project(root: impl AsRef<Path>) -> Result<Self> {
        Self::read(root.as_ref(), true)
    }

    fn read(root: &Path, project_only: bool) -> Result<Self> {
        reject_symlinks(root)?;
        let root = fs::canonicalize(root).with_context(|| root.display().to_string())?;
        let mut files = BTreeMap::new();
        for path in source_files(&root, "sym", project_only)? {
            let file = || path.display().to_string();
            let module = path
                .strip_prefix(&root)?
                .with_extension("")
                .to_str()
                .with_context(file)?
                .replace(std::path::MAIN_SEPARATOR, "::");
            valid_module(&module)?;
            let source = fs::read_to_string(&path).with_context(file)?;
            files.insert(
                module,
                SourceFile {
                    path,
                    original_len: source.len(),
                    source,
                },
            );
        }
        Ok(Self { files })
    }

    /// Join translations for validation, including imports and scenario parts.
    /// Keep the original source available for formatting.
    pub fn with_messages(mut self, root: Option<&Path>, modules: &[String]) -> Result<Self> {
        modules.iter().try_for_each(|module| valid_module(module))?;
        if !self.files.values().any(|file| file.separator().is_some()) {
            return Ok(self);
        }
        for module in symphonia_script::compiler::selected_sources(modules, &self)? {
            let file = self
                .files
                .get_mut(&module)
                .expect("resolved project module");
            let Some(separator) = file.separator() else {
                continue;
            };
            let root = root
                .with_context(|| format!("{} requires --messages-root DIR", file.path.display()))?;
            let table = root
                .join(module.replace("::", "/"))
                .with_extension("messages");
            let messages = scenario::read_messages(&table, None)?;
            file.source.push_str(separator);
            file.source.push_str(&messages);
        }
        Ok(self)
    }

    pub fn modules(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    /// Keep translations out of the source written back to disk.
    pub fn format(
        mut self,
        mut modules: Vec<String>,
        messages: Option<&Path>,
        check: bool,
    ) -> Result<()> {
        if modules.is_empty() {
            modules.extend(self.modules().map(str::to_owned));
        }
        if messages.is_some() {
            self = self.with_messages(messages, &modules)?;
        } else {
            modules.iter().try_for_each(|module| valid_module(module))?;
        }
        let mut changes = Vec::new();
        for (module, formatted) in format_modules(&modules, &self)? {
            if self.original_source(&module) == Some(formatted.as_str()) {
                continue;
            }
            if check {
                changes.push(module);
                continue;
            }
            let path = &self.files[&module].path;
            fs::write(path, formatted).with_context(|| path.display().to_string())?;
            println!("formatted {module}");
        }
        ensure!(
            changes.is_empty(),
            "formatting differs: {}",
            changes.join(", ")
        );
        Ok(())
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

/// Walk regular files without following symlinks. When reading an editable
/// project, leave its reserved top-level standard library unopened.
pub fn source_files(root: &Path, extension: &str, project_only: bool) -> Result<Vec<PathBuf>> {
    reject_symlinks(root)?;
    let mut files = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        let entries = fs::read_dir(&directory).with_context(|| directory.display().to_string())?;
        for entry in entries {
            let entry = entry.with_context(|| directory.display().to_string())?;
            let path = entry.path();
            let file = || path.display().to_string();
            let kind = entry.file_type().with_context(file)?;
            ensure!(
                !kind.is_symlink(),
                "symbolic link in source path: {}",
                path.display()
            );
            if project_only
                && directory == root
                && matches!(entry.file_name().to_str(), Some("std" | "std.sym"))
            {
                continue;
            }
            if kind.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == extension) {
                if kind.is_file() {
                    files.push(path);
                } else if extension == "sym" {
                    bail!("source path is not a regular file: {}", path.display());
                }
            }
        }
    }
    files.sort();
    Ok(files)
}
