//! Recorded music owns its optional room preset, independently of native aliases.
use crate::prelude::*;
use crate::{field_audio::reverb, resources::Key as ResourceKey};

pub type Key = ResourceKey<Definition>;

#[symphonia_script::asset(omit_none, strict)]
pub struct Definition {
    #[asset_schema(as = "crate::media::links::Recording")]
    pub file: String,
    pub reverb: Option<reverb::Parameters>,
}

impl Resource for Definition {
    resource_paths!("music", "audio/music");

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
) -> Result<crate::library::StreamReader> {
    let binding = snapshot.resolve(path)?;
    (binding.extension() == "flac" && binding.silence().is_none())
        .require_with(|| format!("music must reference a FLAC recording: {path}"))?;
    let file = snapshot
        .open_stream(path)
        .with_context(|| format!("open music recording {path}"))?;
    snapshot.check()?;
    Ok(file)
}
