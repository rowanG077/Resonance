//! Portable paths shared by directory loading and ZIP submission.
use anyhow::{Context, Result, ensure};
use std::sync::Arc;

pub fn validate_asset_path(name: &str) -> Result<()> {
    let path = std::path::Path::new(name);
    ensure!(
        !name.is_empty()
            && !name.starts_with("_sources/")
            && !name.contains(['\\', ':', '#'])
            && !path.is_absolute()
            && path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
        "unsafe asset path {name}"
    );
    Ok(())
}

// Windows also reserves these names when followed by an extension.
fn reserved_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap();
    match stem.as_bytes() {
        [_, _, _] => ["CON", "PRN", "AUX", "NUL"]
            .iter()
            .any(|name| stem.eq_ignore_ascii_case(name)),
        [prefix @ .., b'1'..=b'9'] if prefix.len() == 3 => {
            prefix.eq_ignore_ascii_case(b"COM") || prefix.eq_ignore_ascii_case(b"LPT")
        }
        _ => false,
    }
}

/// Logical resource paths have one spelling and never leave their content root.
pub fn validate_path(path: &str) -> Result<()> {
    validate_asset_path(path)?;
    ensure!(
        !path.chars().any(char::is_control)
            && !path.contains(['<', '>', '"', '|', '?', '*'])
            && path.split('/').all(|part| !part.is_empty()
                && !part.ends_with([' ', '.'])
                && !reserved_name(part)),
        "invalid content path {path:?}"
    );
    Ok(())
}

pub(crate) fn valid_id(id: &str, limit: usize) -> bool {
    (1..=limit).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

pub fn validate_media_name(name: &str) -> Result<()> {
    let (bank, member) = name.split_once('#').context("expected bank#member")?;
    validate_path(bank)?;
    validate_path(member)?;
    ensure!(
        !bank.contains('.') && !bank.starts_with("localization/") && valid_id(member, 128),
        "invalid media name {name}"
    );
    Ok(())
}

pub fn loose_path(name: &str, extension: &str) -> Result<String> {
    validate_media_name(name)?;
    ensure!(
        matches!(extension, "glb" | "ktx2" | "flac"),
        "unsupported media kind {extension}"
    );
    Ok(format!("media/{}.{extension}", name.replace('#', "/")))
}

/// Convert a loose file to the same public name a collection would declare.
fn loose_member(loose: &str) -> Result<String> {
    let (bank, file) = loose
        .rsplit_once('/')
        .context("expected media/<bank>/<member>.<ext>")?;
    let (member, ext) = file
        .rsplit_once('.')
        .context("expected a media extension")?;
    let name = format!("{bank}#{member}");
    ensure!(
        loose_path(&name, ext)?.strip_prefix("media/") == Some(loose),
        "invalid loose media {loose}"
    );
    Ok(name)
}

pub fn split_language(path: &str) -> (Option<&str>, &str) {
    match path
        .strip_prefix("localization/")
        .and_then(|p| p.split_once('/'))
    {
        Some((language, path)) => (Some(language), path),
        None => (None, path),
    }
}

/// The ZIP checker and the game agree on which paths are assets, private
/// media storage (possibly supplying one named member), or documentation.
pub enum PackageEntry {
    Content,
    Storage(Option<Arc<str>>),
    Ignored,
}

fn validate_package_path(path: &str, directory: bool) -> Result<PackageEntry> {
    use super::{MANIFEST, README};
    use PackageEntry::*;

    validate_path(path)?;
    if path.split('/').any(|part| part.starts_with('.'))
        || path == "screenshots"
        || path.starts_with("screenshots/")
    {
        return Ok(Ignored);
    }
    if matches!(path, MANIFEST | README) {
        ensure!(!directory, "expected a file at {path}");
        return Ok(Ignored);
    }
    ensure!(
        path != "content.jsonc",
        "a mod cannot override content.jsonc"
    );
    ensure!(
        !path.ends_with("/mod.jsonc"),
        "nested mod manifest {path}. Put each mod in its own package"
    );

    let (language, relative) = split_language(path);
    ensure!(
        !relative.starts_with("_sources/"),
        "reserved content path {path}"
    );
    if relative.starts_with("_packed/") {
        return Ok(Storage(None));
    }
    if let Some(loose) = relative.strip_prefix("media/") {
        if directory {
            return Ok(Storage(None));
        }
        let name = loose_member(loose).with_context(|| format!("invalid media file {path}"))?;
        let key = match language {
            Some(id) => format!("localization/{id}/{name}"),
            None => name,
        };
        return Ok(Storage(Some(key.into())));
    }
    ensure!(
        directory || !path.ends_with(".json"),
        "metadata must use .jsonc: {path}"
    );
    if !directory
        && language.is_none()
        && let Some(stem) = path.strip_suffix(".jsonc.patch")
    {
        anyhow::bail!(
            "unexpected {path}. Use {stem}.patch.sym for a typed patch or localization/<language>/{path} for a translation diff"
        );
    }
    Ok(Content)
}

/// A package is checked before language selection. ZIP entries may be in
/// any order and need not include explicit directories.
#[derive(Default, Debug, Clone)]
pub struct PackageInventory {
    names: std::collections::HashMap<String, Declaration>,
}

#[derive(Debug, Clone)]
struct Declaration {
    path: Arc<str>,
    directory: bool,
    // Collection, loose media file, or patch supplying this logical name.
    via: Option<Arc<str>>,
}

impl Declaration {
    fn source(&self) -> &Arc<str> {
        self.via.as_ref().unwrap_or(&self.path)
    }
}

/// A media member belongs to its bank, just as a file belongs to its folder.
fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(path), |p| {
        p.rsplit_once(['/', '#']).map(|(parent, _)| parent)
    })
}

impl PackageInventory {
    pub fn insert(&mut self, file: impl Into<Arc<str>>, directory: bool) -> Result<PackageEntry> {
        let file = file.into();
        let path = file.as_ref();
        let kind = validate_package_path(path, directory)?;
        self.record(file.clone(), directory, None, false)?;
        match &kind {
            PackageEntry::Storage(Some(key)) => self.member(key.clone(), file)?,
            PackageEntry::Content if !directory => {
                if let Some(stem) = path.strip_suffix(".patch.sym") {
                    self.member(format!("{stem}.jsonc").into(), file)?;
                } else if let Some(target) = path.strip_suffix(".patch")
                    && (target.ends_with(".sym") || target.starts_with("localization/"))
                {
                    self.member(target.into(), file)?;
                }
            }
            _ => {}
        }
        Ok(kind)
    }

    pub fn member(&mut self, name: Arc<str>, source: Arc<str>) -> Result<()> {
        self.record(name, false, Some(source), false)
    }

    /// The merged namespace permits a later layer to replace the exact same file.
    pub fn overlay(&mut self, name: Arc<str>, directory: bool) -> Result<()> {
        self.record(name, directory, None, true)
    }

    fn record(
        &mut self,
        path: Arc<str>,
        directory: bool,
        mut via: Option<Arc<str>>,
        replace: bool,
    ) -> Result<()> {
        use std::collections::hash_map::Entry;
        for name in ancestors(&path) {
            let folder = directory || name != path.as_ref();
            match self.names.entry(name.to_lowercase()) {
                Entry::Occupied(entry) => {
                    let first = entry.get();
                    first.check(name, folder)?;
                    ensure!(
                        folder || replace,
                        "package supplies both {} and {} for {name}",
                        first.source(),
                        via.as_deref().unwrap_or(&path)
                    );
                    // An existing exact name has already registered every parent.
                    return Ok(());
                }
                Entry::Vacant(slot) => {
                    slot.insert(Declaration {
                        path: if folder { name.into() } else { path.clone() },
                        directory: folder,
                        via: if folder { None } else { via.take() },
                    });
                }
            }
        }
        Ok(())
    }

    /// Check a proposed export against both declarations and implicit directories.
    pub fn supplier(&self, path: &str) -> Result<Option<&Arc<str>>> {
        for name in ancestors(path) {
            if let Some(entry) = self.names.get(&name.to_lowercase()) {
                entry.check(name, name != path)?;
                return Ok((name == path).then(|| entry.source()));
            }
        }
        Ok(None)
    }

    /// A full document replaces its translations too. A line diff in any
    /// language needs the input it had before the export.
    pub fn translation_diff(&self, owner: &str) -> Option<&str> {
        self.names.values().find_map(|entry| {
            let path = entry.via.as_deref()?;
            (path.ends_with(".patch")
                && matches!(split_language(&entry.path), (Some(_), target) if target == owner))
            .then_some(path)
        })
    }

    pub fn remove(&mut self, name: &str) {
        self.names.remove(&name.to_lowercase());
    }

    pub fn directories(self) -> impl Iterator<Item = Arc<str>> {
        self.names
            .into_values()
            .filter(|n| n.directory)
            .map(|n| n.path)
    }
}

impl Declaration {
    fn check(&self, name: &str, directory: bool) -> Result<()> {
        ensure!(
            self.path.as_ref() == name,
            "case-conflicting content paths: {} and {name}",
            self.path
        );
        ensure!(
            self.directory == directory,
            "content path is both file and directory: {name}"
        );
        Ok(())
    }
}
