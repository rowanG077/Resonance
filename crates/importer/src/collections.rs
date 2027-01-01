//! Converters write independent documents. Publication groups them by owner.
//! Full and focused imports use the same path for each generated document.
use crate::media;
use crate::prelude::*;
use resonance_content::{library, localization};
use serde_json::{Map, Value};
use std::{fs, path::PathBuf};

pub(crate) fn destination(path: &str) -> Option<String> {
    if !path.ends_with(".jsonc") {
        return None;
    }
    let bank = path.strip_suffix(media::SUFFIX);
    let parts: Vec<_> = path.split('/').collect();
    let owner = match parts.as_slice() {
        // Sparse translations fit in one collection per language and family.
        ["localization", _, _, _, ..] => parts[..3].join("/"),
        ["audio", "sounds", ..] if bank.is_some() => bank?.to_owned(),
        ["audio", "sounds", ..] => parts[..parts.len() - 2].join("/"),
        ["audio", "music", ..] => "audio/music".into(),
        ["fields", field, _, ..]
        | ["models", "field", "fields", field, ..]
        | ["overlays", "fields", field, ..] => format!("fields/{field}"),
        ["meshes", "monsters", enemy, ..] if bank.is_some() => format!("battle/enemies/{enemy}"),
        ["models", "previews", "monsters", enemy, ..]
        | ["battle", "enemies", enemy, ..]
        | ["battle", "artes", "enemies", enemy, ..] => format!("battle/enemies/{enemy}"),
        ["battle", "profiles" | "party", actor, _, ..] => format!("battle/party/{actor}"),
        ["battle", "effects", _, _, ..] if bank.is_some() => parts[..3].join("/"),
        ["battle", "scenes" | "arenas" | "skills", _, _, ..] => parts[..3].join("/"),
        ["battle", "artes" | "formations" | "encounter-pools", ..]
        | ["models" | "world", _, _, ..] => parts[..2].join("/"),
        [
            "localization" | "audio" | "battle" | "game" | "ui" | "fonts" | "effects",
            ..,
        ] => bank?.to_owned(),
        [family, _, _, ..] => (*family).to_owned(),
        _ => bank?.to_owned(),
    };
    Some(format!("{owner}{}", library::COLLECTION_SUFFIX))
}

pub(crate) fn read(root: &Path, file: &str) -> Result<Map<String, Value>> {
    let path = output::checked(&root.join(file))?;
    if !path.try_exists()? {
        return Ok(Map::new());
    }
    library::decode(&fs::read(path)?).with_context(|| format!("read {file}"))
}

/// Collection rows have already passed the JSONC reader and duplicate-key checks.
pub(crate) enum Document {
    File(Vec<u8>),
    Member(Value),
}

pub(crate) fn select(
    root: &Path,
    members: Option<&library::BaseMembers>,
    path: &str,
) -> Result<Option<Document>> {
    library::validate_path(path)?;
    let file = output::checked(&root.join(path))?;
    if file.try_exists()? {
        return Ok(Some(Document::File(fs::read(file)?)));
    }
    let owner = match members {
        Some(index) => index.supplier(path).map(str::to_owned),
        None => destination(path),
    };
    let Some(owner) = owner else {
        return Ok(None);
    };
    Ok(read(root, &owner)?.remove(path).map(Document::Member))
}

#[derive(Default)]
pub(crate) struct Changes<T> {
    pub writes: Vec<T>,
    pub removals: Vec<T>,
}

type Installed<'a> = (&'a Path, &'a library::BaseMembers);

/// The installed layout is authoritative for existing documents. An author
/// may have unpacked one entry or combined several families in a collection.
fn owner(previous: Option<Installed<'_>>, path: &str) -> Result<Option<String>> {
    if path.ends_with(".jsonc")
        && !path.ends_with(media::SUFFIX)
        && let Some((root, members)) = previous
    {
        if let Some(file) = members.supplier(path) {
            return Ok(Some(file.to_owned()));
        }
        if root.join(path).try_exists()? {
            return Ok(None);
        }
    }
    Ok(destination(path))
}

fn stale_translations(
    root: &Path,
    files: &BTreeSet<String>,
    removed: &[String],
) -> Result<Vec<String>> {
    let mut stale = Vec::new();
    for owner in files.iter().chain(removed) {
        if owner.starts_with("localization/")
            || owner.starts_with("_packed/")
            || owner.ends_with(media::SUFFIX)
        {
            continue;
        }
        let messages = owner
            .strip_suffix(".sym")
            .map(|stem| format!("{stem}.messages"));
        for language in Language::ALL {
            let name = localization::path(language, messages.as_deref().unwrap_or(owner));
            if !files.contains(&name)
                && (name.ends_with(".jsonc") || root.join(&name).try_exists()?)
            {
                library::validate_path(&name)?;
                stale.push(name);
            }
        }
    }
    Ok(stale)
}

/// Replace bank members wherever the admitted library found them, including
/// loose overrides. Other members keep their own bytes and selectors.
fn replace_banks(
    stage: &Path,
    (root, members): Installed<'_>,
    files: &mut BTreeSet<String>,
    removed: &[String],
    groups: &mut BTreeMap<String, Changes<String>>,
    batch: &mut Changes<PathBuf>,
) -> Result<()> {
    let banks = files
        .iter()
        .chain(removed)
        .filter_map(|path| path.strip_suffix(media::SUFFIX))
        .collect::<BTreeSet<_>>();
    let mut shared = BTreeSet::new();
    for (name, binding) in members.bindings() {
        let (bank, _) = name.split_once('#').context("missing media bank")?;
        if banks.contains(bank) {
            let file = members.supplier(name).context("missing media supplier")?;
            if file.ends_with(library::COLLECTION_SUFFIX) {
                groups
                    .entry(file.to_owned())
                    .or_default()
                    .removals
                    .push(name.to_owned());
            } else {
                batch.removals.push(file.into());
            }
        } else if files.contains(binding.source.as_str()) {
            shared.insert(binding.source.as_str());
        }
    }
    if !shared.is_empty() {
        let banks = banks.into_iter().map(str::to_owned).collect::<Vec<_>>();
        media::isolate(stage, root, files, banks, shared)?;
    }
    Ok(())
}

/// Scan once. Plan changes in logical names, then pack the affected physical
/// files into the same transaction used for validation and rollback.
pub(crate) fn group(
    stage: &Path,
    previous: Option<Installed<'_>>,
    mut removed: Vec<String>,
) -> Result<Changes<PathBuf>> {
    let mut files = stage.files()?;
    for path in &removed {
        library::validate_path(path)?;
    }
    let mut groups = BTreeMap::<String, Changes<String>>::new();
    let mut batch = Changes::default();
    if let Some(installed) = previous {
        removed.extend(stale_translations(installed.0, &files, &removed)?);
        replace_banks(
            stage,
            installed,
            &mut files,
            &removed,
            &mut groups,
            &mut batch,
        )?;
    }
    for path in removed {
        // Bank filenames are a staging convention. The actual members
        // were located by replace_banks.
        if path.ends_with(media::SUFFIX) {
            continue;
        }
        if let Some(file) = owner(previous, &path)? {
            groups.entry(file).or_default().removals.push(path);
        } else {
            batch.removals.push(path.into());
        }
    }
    for path in files {
        if let Some(file) = owner(previous, &path)? {
            groups.entry(file).or_default().writes.push(path);
        } else {
            batch.writes.push(path.into());
        }
    }
    for (file, changes) in groups {
        let mut rows = match previous {
            Some((root, _)) => read(root, &file)?,
            None => Map::new(),
        };
        let before = rows.len();
        for path in changes.removals {
            rows.remove(&path);
        }
        if before == rows.len() && changes.writes.is_empty() {
            continue;
        }
        for path in changes.writes {
            let input = stage.join(&path);
            if path.ends_with(media::SUFFIX) {
                rows.extend(read(stage, &path)?);
            } else {
                let value = library::decode(&fs::read(&input)?)
                    .with_context(|| format!("read {path} for {file}"))?;
                rows.insert(path, value);
            }
            fs::remove_file(&input)?;
            for parent in input.ancestors().skip(1) {
                if parent == stage || fs::read_dir(parent)?.next().transpose()?.is_some() {
                    break;
                }
                fs::remove_dir(parent)?;
            }
        }
        library::validate_path(&file)?;
        if rows.is_empty() {
            batch.removals.push(file.into());
        } else {
            stage.save_bytes(
                &file,
                &resonance_formats::json::to_vec(&Value::Object(rows))?,
            )?;
            batch.writes.push(file.into());
        }
    }
    Ok(batch)
}
