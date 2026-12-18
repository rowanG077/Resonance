//! Prepared skit availability and notification text, independent of save data.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const TILE_SIZE: u32 = 8;
pub const MAX_PORTRAITS: usize = 32;
pub mod document;

#[derive(Debug, Clone, Default, Serialize)]
pub struct SkitCatalog {
    #[serde(skip)]
    pub selected: Option<document::Key>,
    #[serde(skip)]
    pub definitions: crate::resources::Catalogue<document::Definition>,
    #[serde(skip)]
    pub bindings: crate::resources::NativeBindings<document::Definition>,
    #[serde(skip)]
    pub portrait_catalogue: crate::resources::Catalogue<document::portraits::Document>,
    /// Catalogue order for the Katz' Village replay service.
    pub preview_order: Vec<document::Key>,
    #[serde(default)]
    pub portraits: BTreeMap<u32, PortraitAsset>,
    #[serde(flatten)]
    pub native_portraits: document::portraits::Bindings,
    #[serde(skip)]
    pub voices: BTreeMap<crate::sound::Key, SkitMedia>,
    #[serde(skip)]
    pub voice_bindings: crate::resources::NativeBindings<crate::sound::Definition>,
}

fn allow_skip() -> bool {
    true
}
fn is_allowed(value: &bool) -> bool {
    *value
}

/// Original images stay independent; each portrait maintains its own tile canvas.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortraitAsset {
    pub size: [u32; 2],
    /// Stored pixels per tile coordinate, shared by every image of the portrait
    /// so that its tiles can be combined without resampling.
    pub scale: [u32; 2],
    pub images: Vec<PortraitImage>,
    #[serde(default)]
    pub states: BTreeMap<String, PortraitImage>,
    #[serde(skip)]
    pub native_states: BTreeMap<Vec<PortraitTile>, String>,
    #[serde(default)]
    pub initial: String,
    #[serde(default)]
    pub tracks: BTreeMap<String, document::portraits::NamedTrack>,
    #[serde(default)]
    pub layers: BTreeMap<String, u16>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortraitImage {
    pub texture: String,
    /// Original tile coordinates, independent of replacement resolution.
    pub size: [u32; 2],
}
#[derive(
    symphonia_script::AssetSchema, Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize,
)]
#[serde(deny_unknown_fields)]
pub struct PortraitRecipe {
    pub tracks: [Vec<PortraitFrame>; 3],
    pub repeat: [bool; 3],
}
impl PortraitRecipe {
    /// The native compositor copies the body, eyes and mouth in this order.
    pub const COPY_ORDER: [usize; 3] = [2, 0, 1];
}
#[derive(symphonia_script::AssetSchema, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortraitFrame {
    pub ticks: i16,
    pub image: Option<u16>,
    pub position: [i16; 2],
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PortraitTile {
    pub image: u16,
    pub block: u32,
}
#[derive(Debug, Clone, Serialize)]
pub struct SkitMedia {
    /// Silent timing tracks need no audio payload. Cooking verifies their PCM.
    pub voice: Option<crate::field_audio::Voice>,
    pub frames: u32,
    pub sample_rate: u32,
}

#[derive(
    symphonia_script::AssetSchema, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum SkitTrigger {
    Entry,
    Exploration,
}

impl SkitCatalog {
    pub fn native_skit(&self, selector: u32) -> Result<&document::Key> {
        let key = self.bindings.target(selector)?;
        self.definitions.get(key)?;
        Ok(key)
    }
    pub fn portrait_handle(&self, key: &document::portraits::Key) -> Result<u32> {
        Ok(u32::try_from(self.portrait_catalogue.resolve(key)?)?)
    }
    pub fn native_portrait(&self, selector: u32) -> Result<u32> {
        self.portrait_handle(self.native_portraits.portraits.target(selector)?)
    }
    pub fn validate(&self) -> Result<()> {
        use crate::resources::Resource;
        for (_, definition) in self.definitions.iter() {
            definition.validate()?;
        }
        ensure!(
            self.preview_order
                .iter()
                .all(|key| self.definitions.get(key).is_ok()),
            "unavailable skit replay script"
        );
        for portrait in self.portraits.values() {
            ensure!(
                portrait.size.iter().all(|&v| v > 0 && v <= 1024),
                "invalid portrait dimensions"
            );
            for image in portrait.images.iter().chain(portrait.states.values()) {
                crate::validate_asset_path(&image.texture)?;
                ensure!(
                    image.size.iter().all(|&v| v > 0 && v <= 1024),
                    "invalid portrait image dimensions"
                );
            }
        }
        ensure!(
            self.voices
                .values()
                .all(|m| m.frames > 0 && (8000..=96000).contains(&m.sample_rate)),
            "invalid skit media clock"
        );
        Ok(())
    }
}
