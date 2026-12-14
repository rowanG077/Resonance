//! Stable party and character keys shared by field, battle and menu importers.
use anyhow::Result;
use resonance_content::{
    characters::{self, Entry},
    resources::NativeBindings,
};
use symphonia_constants::CharacterId;

pub fn native_bindings() -> Result<NativeBindings<Entry>> {
    crate::authoring::native_bindings::<Entry, symphonia_constants::PartyCharacterId>()
}

pub fn source_key(id: u32) -> Result<characters::Key> {
    crate::authoring::source_key(CharacterId::try_from(u8::try_from(id)?)?)
}
