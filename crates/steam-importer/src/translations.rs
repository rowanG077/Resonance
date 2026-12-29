//! Keep common data in its existing owner. Only differing properties and
//! translated images accompany the per-language scenario message tables.
use crate::Language;
use anyhow::{Context, Result, ensure};
use resonance_content::{library, localization};
use resonance_importer::output;
use serde_json::Value;
use std::path::Path;

pub(crate) fn stage(
    language: Language,
    output: &Path,
    cook: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let work = tempfile::tempdir_in(output)?;
    cook(work.path())?;
    publish(language, output, work.path())
}

pub(crate) fn files(root: &Path) -> Result<Vec<String>> {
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
        if path.ends_with(".jsonc") {
            publish_json(
                language,
                root,
                &path,
                &library::decode(&base)?,
                &library::decode(&translated)?,
            )?;
        } else {
            ensure!(
                !path.ends_with(".sym"),
                "unexpected translated script {path}"
            );
            output::write(&root.join(localization::path(language, &path)), &translated)?;
        }
    }
    Ok(())
}

pub(crate) fn publish_json(
    language: Language,
    root: &Path,
    path: &str,
    base: &Value,
    translated: &Value,
) -> Result<()> {
    let changes = localization::difference(base, translated);
    if changes.is_empty() {
        return Ok(());
    }
    ensure!(
        changes.get("").is_none_or(Value::is_string) && !path.starts_with("bindings/"),
        "localized resource identities changed in {path}"
    );
    output::json(&root.join(localization::path(language, path)), &changes)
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
            // JSONC translations can be rows of different collections. The
            // publication step checks the admitted library for these rows.
            if !stage.join(&translation).try_exists()?
                && (translation.ends_with(".jsonc") || inputs.join(&translation).try_exists()?)
            {
                retired.push(translation);
            }
        }
    }
    Ok(())
}
