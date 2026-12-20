//! Keep common data in its existing owner. Only differing properties and
//! translated images accompany the per-language scenario message tables.
use crate::prelude::*;
use resonance_content::{library, localization};
use serde_json::Value;

pub(crate) fn stage(
    language: Language,
    output: &Path,
    cook: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let work = tempfile::tempdir_in(output)?;
    cook(work.path())?;
    publish(language, output, work.path())
}

fn publish(language: Language, root: &Path, stage: &Path) -> Result<()> {
    for path in stage.files()? {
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
            (!path.ends_with(".sym"))
                .require_with(|| format!("unexpected translated script {path}"))?;
            root.save_bytes(localization::path(language, &path), &translated)?;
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
    (changes.get("").is_none_or(Value::is_string) && !path.starts_with("bindings/"))
        .require_with(|| format!("localized resource identities changed in {path}"))?;
    root.save(localization::path(language, path), &changes)
}
