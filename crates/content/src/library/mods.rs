//! An installed mod is a directory with its own package metadata.
//! The player chooses its position independently of its public name.
use super::*;
use crate::Required;
use resonance_formats::{MANIFEST_LIMIT, README};
use std::io::Write;

fn manifest(source: &Source) -> Result<Manifest> {
    let bytes = source.open(MANIFEST)?.with_context(|| {
        format!("missing {MANIFEST} in {}. Choose the mod root or run `resonance mod init <directory>`", source.origin())
    })?.read(MANIFEST_LIMIT)?;
    Manifest::parse(&bytes).with_context(|| format!("{}: {MANIFEST}", source.origin()))
}

impl Layer {
    pub(super) fn package(root: &Path) -> Result<Self> {
        let source = Source::directory(root)?;
        let manifest = manifest(&source)?;
        manifest
            .check_compatibility()
            .with_context(|| root.display().to_string())?;
        let mut layer = Self::new(format!("mod {}", manifest.name), source);
        layer.manifest = Some(manifest);
        Ok(layer)
    }
}

/// Derive editable defaults from the folder, independent of install priority.
pub fn starter_manifest(folder: &str) -> Result<Manifest> {
    let name = unnumbered(folder).unwrap_or(folder);
    let name = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    (!name.is_empty()).require("choose a folder name containing letters or digits")?;
    let title = name
        .split('-')
        .map(|word| {
            let mut chars = word.chars();
            let initial = chars.next().unwrap();
            format!("{}{}", initial.to_uppercase(), chars.as_str())
        })
        .collect::<Vec<_>>()
        .join(" ");
    Ok(Manifest::new(
        &name,
        &title,
        "Describe what this mod changes.",
    ))
}

/// Make a mod root without opening the game or overwriting authored files.
pub fn init_mod(root: &Path) -> Result<()> {
    reject_links(root)?;
    let absolute = std::path::absolute(root)?;
    let folder = absolute
        .file_name()
        .and_then(|n| n.to_str())
        .context("choose a named mod folder")?;
    let package = starter_manifest(folder)?;
    let title = &package.title;
    for parent in absolute.ancestors() {
        for marker in [MANIFEST, DESCRIPTOR] {
            (!parent.join(marker).try_exists()?).require_with(|| {
                format!("already inside a library or mod at {}", parent.display())
            })?;
        }
    }
    if root.try_exists()?
        && let Some(problem) = nested_package(root)?
    {
        anyhow::bail!("{problem}");
    }
    let mut bytes = serde_json::to_vec_pretty(&package)?;
    bytes.push(b'\n');
    let readme = root.join(README);
    reject_links(&readme)?;
    fs::create_dir_all(root)?;
    if readme.try_exists()? {
        readme
            .is_file()
            .require_with(|| format!("{} must be a regular file", readme.display()))?;
    } else {
        writeln!(
            File::create_new(&readme)?,
            "# {title}\n\nDescribe what changes and how to try it.\n\n<!-- Add a screenshot with ![Describe the scene](screenshots/example.png) -->"
        )?;
    }
    // Publish the manifest last. Discovery ignores incomplete directories.
    File::create_new(root.join(MANIFEST))?.write_all(&bytes)?;
    Ok(())
}

fn unnumbered(name: &str) -> Option<&str> {
    let (priority, label) = name.split_once('-')?;
    (priority.len() == 6
        && priority.bytes().all(|b| b.is_ascii_digit())
        && !label.trim().is_empty())
    .then_some(label)
}

fn check_numbered(name: &str) -> Result<()> {
    unnumbered(name)
        .is_some()
        .require_with(|| format!("invalid mod directory {name:?}. Expected NNNNNN-modname"))
}

// Catch the common extra directory left by extracting a ZIP. A directory
// of loose assets without a package is still a valid target for mod init.
fn nested_package(root: &Path) -> Result<Option<String>> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') || !entry.file_type()?.is_dir() {
            continue;
        }
        let child = entry.path();
        match fs::symlink_metadata(child.join(MANIFEST)) {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            result => ensure_regular(
                result?.file_type(),
                false,
                &child.display().to_string(),
                MANIFEST,
            )?,
        }
        return Ok(Some(format!(
            "Found {MANIFEST} in {}. Move the contents of that folder up into {}",
            child.display(),
            root.display()
        )));
    }
    Ok(None)
}

/// Automatic installations occupy one numbered directory below the container.
pub fn check_mod_root(directory: &Path, root: &Path) -> Result<()> {
    reject_links(root)?;
    let directory = std::path::absolute(directory)?;
    let root = std::path::absolute(root)?;
    if let Ok(relative) = root.strip_prefix(&directory) {
        (relative.components().count() == 1).require_with(|| {
            format!(
                "choose a numbered mod root directly inside {}",
                directory.display()
            )
        })?;
        check_numbered(relative.to_str().context("non-UTF-8 mod directory name")?)?;
    }
    Ok(())
}

/// Discover installed packages in priority order. Files and unfinished folders
/// such as the importer's staging directory are not installed mods.
pub fn discover_mods(directory: &Path) -> Result<Vec<PathBuf>> {
    reject_links(directory)?;
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("read mods {}", directory.display()));
        }
    };
    let mut mods = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().context("non-UTF-8 mod directory name")?;
        if name.starts_with('.') {
            continue;
        }
        let kind = entry.file_type()?;
        ensure_regular(kind, true, "mods", name)?;
        if kind.is_file() {
            continue;
        }
        let path = entry.path();
        match fs::symlink_metadata(path.join(MANIFEST)) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if unnumbered(name).is_some() && fs::read_dir(&path)?.next().transpose()?.is_some()
                {
                    let hint = nested_package(&path)?.unwrap_or_default();
                    eprintln!(
                        "Warning: skipping {} without {MANIFEST}. {hint}",
                        path.display()
                    );
                }
                continue;
            }
            result => ensure_regular(result?.file_type(), false, name, MANIFEST)?,
        }
        check_numbered(name)?;
        mods.push(path);
    }
    mods.sort();
    Ok(mods)
}

/// An explicit development copy replaces its installed copy even if it has
/// a different folder name. Equal names within one group remain an error.
pub fn select_mods(directory: &Path, explicit: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let automatic = discover_mods(directory)?;
    if automatic.is_empty() || explicit.is_empty() {
        return Ok(if explicit.is_empty() {
            automatic
        } else {
            explicit.to_vec()
        });
    }
    let name = |p: &PathBuf| Ok(manifest(&Source::directory(p)?)?.name);
    let explicit_names = explicit.iter().map(name).collect::<Result<HashSet<_>>>()?;
    let mut installed = HashSet::new();
    let mut selected = Vec::new();
    for path in automatic {
        let id = name(&path)?;
        installed
            .insert(id.clone())
            .require_with(|| format!("duplicate automatic mod name {id:?}"))?;
        if !explicit_names.contains(&id) {
            selected.push(path);
        }
    }
    selected.extend_from_slice(explicit);
    Ok(selected)
}
