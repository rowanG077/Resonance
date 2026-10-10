//! Recorded voices use full FLAC paths or exact silence clocks.
use crate::library::validate_path;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub enum Source {
    Wave(String),
    Silence { silence: Clock },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Clock {
    pub frames: u32,
    pub sample_rate: u32,
    pub channels: u16,
}

impl Clock {
    pub fn validate(self) -> Result<()> {
        ensure!(
            (1..=32_000_000).contains(&self.frames)
                && (8000..=96000).contains(&self.sample_rate)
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
            Self::Wave(path) => validate_path(path),
            Self::Silence { silence } => silence.validate(),
        }
    }
}

/// Language catalogues preserve alternate recordings. Only the selected
/// bindings in `bindings/voices.jsonc` participate in native dispatch.
pub(crate) fn register(registry: &mut crate::resources::Registry) -> Result<()> {
    use crate::{resources::NativeBindings, sound};
    registry
        .documents::<NativeBindings<sound::Definition>>(
            "voice_languages",
            &["audio/speech"],
            Some("bindings.jsonc"),
            "assets::VoiceLanguage",
        )?
        .validate_links(|bindings, path, library| {
            for (id, key) in bindings.iter() {
                sound::require_role_at(
                    library,
                    path,
                    &format!("$[\"{id}\"]"),
                    key,
                    sound::Role::RecordedVoice,
                )?;
            }
            Ok(())
        });
    Ok(())
}
