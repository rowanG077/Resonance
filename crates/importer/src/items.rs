//! Stable item keys shared by field, battle and menu importers.
use anyhow::Result;
use resonance_content::items;
use symphonia_constants::ItemId;

pub fn source_key(id: u32) -> Result<items::Key> {
    crate::authoring::source_key(ItemId::try_from(u16::try_from(id)?)?)
}
