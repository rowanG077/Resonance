//! Reads of explicit prerequisites produced by earlier native conversion stages.
use anyhow::{Context, Result};
use resonance_content::resources::{Key, NativeBindings, Resource};
use std::{collections::BTreeSet, path::Path};
use symphonia_constants::KnownId;

pub(crate) fn source_key<T: Resource>(id: impl KnownId) -> Result<Key<T>> {
    let name = id
        .resource_name()
        .context("native ID has no maintained resource name")?;
    Key::new(format!("{}/{name}", T::ROOT))
}

pub(crate) fn native_bindings<T: Resource, I: KnownId>() -> Result<NativeBindings<T>> {
    NativeBindings::new(
        I::ALL
            .iter()
            .filter(|id| id.resource_name().is_some())
            .map(|id| Ok((id.value(), source_key(*id)?)))
            .collect::<Result<Vec<_>>>()?,
    )
}

pub(crate) fn document_exists(library: &Path, path: &str) -> bool {
    library.join(path).is_file()
}

pub(crate) fn read_document(library: &Path, path: &str) -> Result<Vec<u8>> {
    resonance_content::library::validate_path(path)?;
    crate::output::read(&library.join(path)).with_context(|| format!("read cooked {path}"))
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(library: &Path, path: &str) -> Result<T> {
    resonance_content::library::decode(&read_document(library, path)?)
        .with_context(|| format!("decode cooked {path}"))
}

pub(crate) fn native_keys<T: Resource>(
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

pub(crate) fn native_key<T: Resource>(library: &Path, path: &str, id: u32) -> Result<Key<T>> {
    let bindings: NativeBindings<T> = read_json(library, path)?;
    bindings.target(id).cloned()
}
