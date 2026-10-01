//! Keep common data in its existing owner. Only differing properties and
//! translated images accompany the per-language scenario message tables.
use crate::Language;
use anyhow::{Context, Result, ensure};
use resonance_content::{library, localization};
use resonance_importer::output;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

pub(crate) fn stage(
    language: Language,
    output: &Path,
    cook: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let work = tempfile::tempdir_in(output)?;
    cook(work.path())?;
    publish(language, output, work.path())
}

fn files(root: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    output::inspect_files(root, &mut |path| names.push(path.to_owned()))?;
    names
        .into_iter()
        .map(|path| {
            let name = path
                .strip_prefix(root)?
                .to_str()
                .context("invalid translation path")?
                .replace('\\', "/");
            library::validate_path(&name)?;
            Ok(name)
        })
        .collect()
}

fn publish(language: Language, root: &Path, stage: &Path) -> Result<()> {
    for path in files(stage)? {
        let translated = output::read(&stage.join(&path))?;
        let base = output::read(&root.join(&path))
            .with_context(|| format!("missing English owner for {path}"))?;
        if translated == base {
            continue;
        }
        let destination = root.join(localization::path(language, &path));
        if path.ends_with(".jsonc") {
            let mut changes = BTreeMap::new();
            difference(
                &library::decode(&base)?,
                &library::decode(&translated)?,
                "",
                &mut changes,
            );
            if changes.is_empty() {
                continue;
            }
            ensure!(
                changes.get("").is_none_or(Value::is_string)
                    && (!path.starts_with("bindings/")
                        || path == resonance_content::battle_rules::MARTIAL_ATTACKS),
                "localized resource identities changed in {path}"
            );
            output::json(&destination, &changes)?;
        } else {
            ensure!(
                !path.ends_with(".sym"),
                "unexpected translated script {path}"
            );
            output::write(&destination, &translated)?;
        }
    }
    Ok(())
}

// JSON Pointer addresses are relative to the English document. Replacing
// variable-length collections as a unit also handles translated line wraps.
fn difference(
    base: &Value,
    translated: &Value,
    pointer: &str,
    changes: &mut BTreeMap<String, Value>,
) {
    match (base, translated) {
        (Value::Object(a), Value::Object(b))
            if a.len() == b.len() && a.keys().all(|k| b.contains_key(k)) =>
        {
            for (key, value) in b {
                let segment = key.replace('~', "~0").replace('/', "~1");
                difference(&a[key], value, &format!("{pointer}/{segment}"), changes);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (index, (old, new)) in a.iter().zip(b).enumerate() {
                difference(old, new, &format!("{pointer}/{index}"), changes);
            }
        }
        _ if base != translated => {
            changes.insert(pointer.to_owned(), translated.clone());
        }
        _ => {}
    }
}

/// When a changed value becomes identical to English, remove its old override.
pub(crate) fn retire(inputs: &Path, stage: &Path, retired: &mut Vec<String>) -> Result<()> {
    let mut owners = files(stage)?;
    owners.extend(retired.iter().cloned());
    for path in owners {
        if path.starts_with("localization/") {
            continue;
        }
        let logical = match path.strip_suffix(".sym") {
            Some(stem) => format!("{stem}.messages"),
            None => path,
        };
        for language in Language::ALL {
            let translation = localization::path(language, &logical);
            if !stage.join(&translation).try_exists()? && inputs.join(&translation).try_exists()? {
                retired.push(translation);
            }
        }
    }
    Ok(())
}
