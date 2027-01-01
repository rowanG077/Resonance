//! Voices use named takes, standalone FLAC files or exact silence clocks.
use crate::prelude::*;

#[symphonia_script::asset(PartialEq, Eq)]
#[serde(untagged)]
pub enum Source {
    Wave(#[asset_schema(as = "crate::media::links::Voice")] String),
    Silence { silence: Clock },
}

pub use resonance_audio::flac::Format as Clock;

impl Source {
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Wave(path) => Some(path),
            Self::Silence { .. } => None,
        }
    }
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Wave(path) => crate::media::validate_reference(path),
            Self::Silence { silence } => silence.validate_speech(),
        }
    }

    /// Resolve silence at preparation time, after dub and mod selection.
    /// Keep a recorded take's public name for the normal snapshot reader.
    pub fn resolve(&self, mut reader: impl crate::media::Reader) -> Result<Self> {
        if let Self::Wave(name) = self
            && name.contains('#')
        {
            let binding = reader.resolve(name)?;
            (binding.extension() == "flac")
                .require_with(|| format!("expected a voice recording at {name}"))?;
            if let Some(silence) = binding.silence() {
                return Ok(Self::Silence { silence });
            }
        }
        Ok(self.clone())
    }
}
