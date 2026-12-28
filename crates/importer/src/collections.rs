//! Converters write independent documents. Publication groups them by owner.
//! Full and focused imports use the same path for each generated document.
use crate::{media, output};
use anyhow::{Context, Result};
use resonance_content::library;
use serde_json::{Map, Value};
use std::{collections::BTreeMap, fs, path::Path};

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
        | ["battle", "enemies" | "native-enemy-actions", enemy, ..]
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

pub(crate) fn member(root: &Path, path: &str) -> Result<Option<Value>> {
    let Some(file) = destination(path) else {
        return Ok(None);
    };
    Ok(read(root, &file)?.remove(path))
}

#[derive(Default)]
struct Changes {
    writes: Vec<String>,
    removals: Vec<String>,
}

/// Merge only changed documents when a development cook updates part of a bank.
pub(crate) fn group(
    stage: &Path,
    previous: Option<&Path>,
    removed: Vec<String>,
) -> Result<Vec<String>> {
    let mut files = Vec::new();
    output::inspect_files(stage, &mut |file| {
        if file.extension().is_some_and(|ext| ext == "jsonc") {
            files.push(file.to_owned());
        }
    })?;
    let mut groups = BTreeMap::<String, Changes>::new();
    let mut retired = Vec::new();
    for path in removed {
        library::validate_path(&path)?;
        if let Some(file) = destination(&path) {
            groups.entry(file).or_default().removals.push(path);
        } else {
            retired.push(path);
        }
    }
    for file in files {
        let path = output::asset_path(file.strip_prefix(stage)?)?;
        if let Some(file) = destination(&path) {
            groups.entry(file).or_default().writes.push(path);
        }
    }
    for (file, changes) in groups {
        let mut rows = match previous {
            Some(root) => read(root, &file)?,
            None => Map::new(),
        };
        // A focused cook replaces each staged bank in full. Retire renamed
        // and deleted members while preserving unrelated banks and documents.
        if previous.is_some() {
            let banks = changes
                .writes
                .iter()
                .chain(&changes.removals)
                .filter_map(|path| path.strip_suffix(media::SUFFIX))
                .collect::<std::collections::BTreeSet<_>>();
            if !banks.is_empty() {
                rows.retain(|name, _| {
                    name.split_once('#')
                        .is_none_or(|(bank, _)| !banks.contains(bank))
                });
            }
        }
        for path in changes.removals {
            rows.remove(&path);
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
        if rows.is_empty() {
            retired.push(file);
        } else {
            output::write(
                &stage.join(file),
                &resonance_asset_writer::json::to_vec(&Value::Object(rows))?,
            )?;
        }
    }
    Ok(retired)
}
