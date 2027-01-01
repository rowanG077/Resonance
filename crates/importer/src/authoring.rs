//! Resource names and native bindings shared by conversion passes.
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
