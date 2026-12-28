//! Recorded music owns its optional room preset, independently of native aliases.
use crate::{
    field_audio::reverb,
    resources::{Key as ResourceKey, Resource},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub type Key = ResourceKey<Definition>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[asset_schema(as = "crate::media::links::Recording")]
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverb: Option<reverb::Parameters>,
}

impl Resource for Definition {
    const FAMILY: &'static str = "music";
    const ROOT: &'static str = "audio/music";
    const ENTRY: &'static str = "music.jsonc";

    fn validate(&self) -> Result<()> {
        crate::media::validate_reference(&self.file)?;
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
    let binding = snapshot.resolve(path)?;
    anyhow::ensure!(
        binding.extension() == "flac" && binding.silence().is_none(),
        "music must reference a FLAC recording: {path}"
    );
    let file = snapshot
        .open_stream(path)
        .with_context(|| format!("open music recording {path}"))?;
    anyhow::ensure!(!cancelled(), "music preparation cancelled");
    Ok(file)
}
