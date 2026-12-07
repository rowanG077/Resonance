//! Prepared skit availability and notification text, independent of save data.
use anyhow::Result;
use serde::Serialize;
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
    /// Only selected poses have verified pixel densities. Cutouts and tracks
    /// stay with their admitted document, even across a scene reload.
    pub portrait_scales: BTreeMap<u32, [u32; 2]>,
    #[serde(flatten)]
    pub native_portraits: document::portraits::Bindings,
    #[serde(skip)]
    pub voices: BTreeMap<crate::sound::Key, SkitMedia>,
    #[serde(skip)]
    pub voice_bindings: crate::resources::NativeBindings<crate::sound::Definition>,
}

#[symphonia_script::asset(strict, Default, PartialEq, Eq)]
pub struct PortraitRecipe {
    pub tracks: [Vec<PortraitFrame>; 3],
    pub repeat: [bool; 3],
}
impl PortraitRecipe {
    /// The native compositor copies the body, eyes and mouth in this order.
    pub const COPY_ORDER: [usize; 3] = [2, 0, 1];
}
#[symphonia_script::asset(strict, PartialEq, Eq)]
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
    /// The original clock is shared by recorded and silent cues. The scene
    /// applies its speed once, after any per-recording rate override.
    pub source: crate::field_audio::speech::Clock,
    pub recording: Option<String>,
    pub playback_rate: u32,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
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
    pub fn portrait(&self, id: u32) -> Option<&document::portraits::Document> {
        self.portrait_scales.get(&id)?;
        Some(&self.portrait_catalogue.entry(id as usize).ok()?.1)
    }
    pub fn native_portrait(&self, selector: u32) -> Result<u32> {
        self.portrait_handle(self.native_portraits.portraits.target(selector)?)
    }
    pub fn validate(&self) -> Result<()> {
        use crate::resources::Resource;
        for (_, definition) in self.definitions.iter() {
            definition.validate()?;
        }
        requirements! {
            "unavailable skit replay script" =>
                self.preview_order
                    .iter()
                    .all(|key| self.definitions.get(key).is_ok());
            "invalid skit media clock" =>
                self.voices.values().all(|m| m.source.frames > 0
                    && crate::field_audio::VOICE_RATES.contains(&m.playback_rate));
        }
        Ok(())
    }
}
