use crate::{
    font::SubtitleCue,
    library::{Library, Snapshot, StreamReader},
    resources::{Key as ResourceKey, Resource},
    startup,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const BINDINGS: &str = "bindings/movies.jsonc";

/// Only an explicit title setting pairs a second opening with selector zero.
/// A library with just movies and bindings has a single opening.
pub fn alternate_opening(library: &Library) -> Result<Option<u32>> {
    if !library.contains_key(startup::PATH) {
        return Ok(None);
    }
    Ok(library
        .document::<startup::Definition>(startup::PATH)?
        .alternate_opening)
}

pub type Key = ResourceKey<Definition>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[asset_schema(as = "crate::media::links::VideoFile")]
    pub file: String,
    /// The selected audio language resolves this FLAC independently of subtitles.
    #[asset_schema(as = "crate::media::links::AudioFile")]
    pub audio: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitles: Option<crate::font::MovieSubtitles>,
}

impl Resource for Definition {
    const FAMILY: &'static str = "movie";
    const ROOT: &'static str = "movies";
    const ENTRY: &'static str = "movie.jsonc";

    fn validate(&self) -> Result<()> {
        crate::library::validate_path(&self.file)?;
        crate::library::validate_path(&self.audio)?;
        if let Some(subtitles) = &self.subtitles {
            subtitles.validate()?;
        }
        Ok(())
    }
}

pub struct Captured {
    pub stream: StreamReader,
    pub audio: StreamReader,
    pub subtitles: Vec<SubtitleCue>,
}

/// Pin the recording and both language selections to the same snapshot.
pub fn capture(snapshot: &mut Snapshot, key: &Key) -> Result<Captured> {
    let definition: Definition = snapshot.capture_resource(key)?;
    definition.validate()?;
    let stream = snapshot
        .open_stream(&definition.file)
        .with_context(|| format!("movie {key}: {}", definition.file))?;
    let audio = snapshot
        .open_stream(&definition.audio)
        .with_context(|| format!("movie {key}: {}", definition.audio))?;
    Ok(Captured {
        stream,
        audio,
        subtitles: definition.subtitles.map_or_else(Vec::new, |s| s.cues),
    })
}
