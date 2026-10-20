//! Recorded music owns its optional room preset, independently of native aliases.
use crate::{
    field_audio::reverb,
    resources::{Key as ResourceKey, Resource},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};

pub type Key = ResourceKey<Definition>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverb: Option<reverb::Parameters>,
}

impl Resource for Definition {
    const FAMILY: &'static str = "music";
    const ROOT: &'static str = "audio/music";
    const ENTRY: &'static str = "music.jsonc";

    fn validate(&self) -> Result<()> {
        crate::library::validate_path(&self.file)?;
        if let Some(reverb) = self.reverb {
            reverb.validate()?;
        }
        Ok(())
    }
}

/// Pin recorded media without keeping its complete PCM in the metadata cache.
pub fn capture(
    snapshot: &mut crate::library::Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<crate::library::StreamReader> {
    anyhow::ensure!(!cancelled(), "music preparation cancelled");
    anyhow::ensure!(path.ends_with(".flac"), "music must reference a FLAC file");
    let file = snapshot.open_stream(path)?;
    anyhow::ensure!(!cancelled(), "music preparation cancelled");
    Ok(file)
}
