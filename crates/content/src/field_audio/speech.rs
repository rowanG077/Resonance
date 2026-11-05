//! Voices use named takes, standalone FLAC files or exact silence clocks.
use anyhow::{Result, ensure};

#[symphonia_script::asset(PartialEq, Eq)]
#[serde(untagged)]
pub enum Source {
    Wave(#[asset_schema(as = "crate::media::links::Voice")] String),
    Silence { silence: Clock },
}

#[symphonia_script::asset(strict, Copy, PartialEq, Eq)]
pub struct Clock {
    pub frames: u32,
    pub sample_rate: u32,
    pub channels: u16,
}

impl Clock {
    pub fn validate(self) -> Result<()> {
        ensure!(
            (1..=super::MAX_VOICE_FRAMES).contains(&self.frames)
                && crate::field_audio::VOICE_RATES.contains(&self.sample_rate)
                && (1..=2).contains(&self.channels),
            "invalid speech silence clock"
        );
        Ok(())
    }
}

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
            Self::Silence { silence } => silence.validate(),
        }
    }

    /// Resolve silence at preparation time, after dub and mod selection.
    /// Keep a recorded take's public name for the normal snapshot reader.
    pub fn resolve(&self, mut reader: impl crate::media::Reader) -> Result<Self> {
        if let Self::Wave(name) = self
            && name.contains('#')
        {
            let binding = reader.resolve(name)?;
            ensure!(
                binding.extension() == "flac",
                "expected a voice recording at {name}"
            );
            if let Some(silence) = binding.silence() {
                return Ok(Self::Silence { silence });
            }
        }
        Ok(self.clone())
    }
}
