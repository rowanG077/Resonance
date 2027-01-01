//! JSON files and independent slots for player saves.
mod slots;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
pub use slots::{SlotId, Store, WriteTask, default_directory, read_bounded, replace_file};

pub const MAX_FILE_BYTES: usize = 1024 * 1024;

/// Version of the serialized save state, independent of asset contents.
pub const VERSION: u32 = 33;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub version: u32,
    pub label: String,
    pub location: String,
    pub played_ticks: u64,
    pub saved_unix_seconds: u64,
}
impl Header {
    pub const MAX_TEXT_BYTES: usize = 256;

    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == VERSION,
            "unsupported save version {}; expected {VERSION}",
            self.version
        );
        ensure!(
            self.label.len() <= Self::MAX_TEXT_BYTES && self.location.len() <= Self::MAX_TEXT_BYTES,
            "invalid save metadata"
        );
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save<T> {
    pub header: Header,
    /// Optional base64 PNG of the scene, separate from the playable checkpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot: Option<String>,
    pub state: T,
}

impl<T> Save<T> {
    pub fn into_parts(self) -> (Header, T) {
        (self.header, self.state)
    }
}

pub fn encode<T: Serialize>(header: &Header, state: &T) -> Result<Vec<u8>> {
    encode_with_screenshot(header, state, None)
}

pub fn encode_with_screenshot<T: Serialize>(
    header: &Header,
    state: &T,
    screenshot: Option<String>,
) -> Result<Vec<u8>> {
    header.validate()?;
    let bytes = serde_json::to_vec_pretty(&Save {
        header: header.clone(),
        screenshot,
        state,
    })?;
    ensure!(bytes.len() <= MAX_FILE_BYTES, "save exceeds 1 MiB");
    Ok(bytes)
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<Save<T>> {
    ensure!(bytes.len() <= MAX_FILE_BYTES, "save exceeds 1 MiB");
    let save: Save<T> = match serde_json::from_slice(bytes) {
        Ok(save) => save,
        Err(error) => {
            // An older state may fail to decode before we can report its version.
            if let Ok(save) = serde_json::from_slice::<Save<serde::de::IgnoredAny>>(bytes) {
                save.header.validate()?;
            }
            return Err(error.into());
        }
    };
    save.header.validate()?;
    Ok(save)
}
