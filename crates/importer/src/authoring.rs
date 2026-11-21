//! Resource names and prerequisites shared by native conversion stages.
use crate::prelude::*;
use resonance_content::resources::Key;
use symphonia_constants::KnownId;

pub fn source_key<T: Resource>(id: impl KnownId) -> Result<Key<T>> {
    let name = id
        .resource_name()
        .context("native ID has no maintained resource name")?;
    Key::new(format!("{}/{name}", T::ROOT))
}

/// Steam and the GameCube mod use the same public path for each recording.
pub fn music_recording(key: &resonance_content::music::Key) -> String {
    format!("{key}.flac")
}

pub fn native_bindings<T: Resource, I: KnownId>() -> Result<NativeBindings<T>> {
    NativeBindings::new(read_rows(
        I::ALL.iter().filter(|id| id.resource_name().is_some()),
        |id| Ok((id.value(), source_key(*id)?)),
    )?)
}

pub fn optional_document(library: &Path, path: &str) -> Result<Option<Vec<u8>>> {
    resonance_content::library::validate_path(path)?;
    // Intermediate passes read staged files. Focused cooks read published banks.
    let file = output::checked(&library.join(path))?;
    if file.try_exists()? {
        return Ok(Some(std::fs::read(file)?));
    }
    Ok(crate::collections::member(library, path)?
        .as_ref()
        .map(resonance_formats::json::to_vec)
        .transpose()?)
}

pub fn reader(library: &Path) -> impl resonance_content::media::Reader {
    resonance_content::media::reader(
        |path| Ok(read_document(library, path)?.into()),
        |name| crate::media::read(library, name),
    )
}

pub fn read_document(library: &Path, path: &str) -> Result<Vec<u8>> {
    if path.contains('#') {
        let entry = crate::media::read(library, path)?;
        anyhow::ensure!(
            !entry.source.is_empty(),
            "silent recording has no file: {path}"
        );
        return output::read(&library.join(entry.source.as_str()));
    }
    optional_document(library, path)?.with_context(|| format!("missing cooked {path}"))
}

pub fn optional_json<T: serde::de::DeserializeOwned>(
    library: &Path,
    path: &str,
) -> Result<Option<T>> {
    optional_document(library, path)?
        .as_deref()
        .map(resonance_content::library::decode)
        .transpose()
        .with_context(|| format!("decode cooked {path}"))
}

pub fn read_json<T: serde::de::DeserializeOwned>(library: &Path, path: &str) -> Result<T> {
    optional_json(library, path)?.with_context(|| format!("missing cooked {path}"))
}

/// Merge later discoveries without hiding a repeated native selector.
pub(crate) fn extend<T: Resource>(
    bindings: &mut NativeBindings<T>,
    extra: impl IntoIterator<Item = (u32, Key<T>)>,
) -> Result<()> {
    let existing = bindings.iter().map(|(id, key)| (id, key.clone()));
    *bindings = NativeBindings::new(existing.chain(extra))?;
    Ok(())
}

pub fn native_keys<T: Resource>(
    library: &Path,
    path: &str,
    ids: impl IntoIterator<Item = u32>,
) -> Result<BTreeSet<Key<T>>> {
    let mut ids = ids.into_iter().peekable();
    if ids.peek().is_none() {
        return Ok(Default::default());
    }
    let bindings: NativeBindings<T> = read_json(library, path)?;
    ids.map(|id| bindings.target(id).cloned()).collect()
}

pub fn native_key<T: Resource>(library: &Path, path: &str, id: u32) -> Result<Key<T>> {
    let bindings: NativeBindings<T> = read_json(library, path)?;
    bindings.target(id).cloned()
}
