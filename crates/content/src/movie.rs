use crate::{
    library::Snapshot,
    resources::{Key as ResourceKey, Resource},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
pub const BINDINGS: &str = "bindings/movies.jsonc";

pub type Key = ResourceKey<Definition>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitles: Option<crate::font::MovieSubtitles>,
}

impl Resource for Definition {
    const FAMILY: &'static str = "movie";
    const ROOT: &'static str = "movies";
    const ENTRY: &'static str = "movie.jsonc";

    fn validate(&self) -> Result<()> {
        crate::library::validate_path(&self.file)?;
        if let Some(subtitles) = &self.subtitles {
            subtitles.validate()?;
        }
        Ok(())
    }
}

/// The first audio track is retained; selection is always a stable logical movie.
pub fn capture(snapshot: &mut Snapshot, key: &Key) -> Result<crate::library::StreamReader> {
    let definition: Definition = snapshot.capture_resource(key)?;
    definition.validate()?;
    snapshot
        .open_stream(&definition.file)
        .with_context(|| format!("movie {key}: {}", definition.file))
}
