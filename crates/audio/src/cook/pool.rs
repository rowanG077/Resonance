//! Physical instrument mappings and table views, independent of active voices.
use crate::cook::{
    bank::{Bank, ObjectKind},
    read,
};
use anyhow::{Result, ensure};
use serde::Serialize;

read::records! {
    #[derive(Clone, Copy, Serialize)]
    pub struct Key {
        object: u16 = 0, transpose: i8 = 2,
        /// Values 0..127 offset the incoming pan by -64..63; bit 7 selects surround.
        pan: u8 = 3, priority_delta: i16 = 4, reserved: u16 = 6,
    }

    #[derive(Clone, Copy, Serialize)]
    pub struct LayerEntry {
        object: u16 = 0, minimum_key: u8 = 2, maximum_key: u8 = 3, transpose: i8 = 4,
        /// Multiplies incoming velocity and divides by 127.
        velocity_scale: u8 = 5,
        /// Accumulates across matching layers, in their authored order.
        priority_delta: i16 = 6, pan: u8 = 8, reserved: [u8; 3] = 9,
    }
}

pub fn key(bytes: &[u8], index: u8) -> Result<Key> {
    ensure!(bytes.len() == 128 * 8, "invalid keymap length");
    Key::read(read::slice(bytes, usize::from(index) * 8, 8)?)
}

#[derive(Serialize)]
pub struct Keymap {
    pub id: u16,
    /// Indexed by the original MIDI key, including disabled (65535) entries.
    pub keys: Vec<Key>,
}

pub fn keymap(bank: &Bank<'_>, id: u16) -> Result<Keymap> {
    let bytes = bank.object(ObjectKind::Keymap, id)?;
    Ok(Keymap {
        id,
        keys: (0..128)
            .map(|index| key(bytes, index))
            .collect::<Result<_>>()?,
    })
}

pub fn layer_entries(bytes: &[u8]) -> Result<impl Iterator<Item = Result<LayerEntry>> + '_> {
    let count = usize::from(read::u16(bytes, 2)?);
    ensure!(bytes.len() == 4 + count * 12, "invalid layer length");
    Ok(bytes[4..].chunks_exact(12).map(LayerEntry::read))
}

#[derive(Serialize)]
pub struct Layer {
    pub id: u16,
    pub reserved: u16,
    pub entries: Vec<LayerEntry>,
}

pub fn layer(bank: &Bank<'_>, id: u16) -> Result<Layer> {
    let bytes = bank.object(ObjectKind::Layer, id)?;
    Ok(Layer {
        id,
        reserved: read::u16(bytes, 0)?,
        entries: layer_entries(bytes)?.collect::<Result<_>>()?,
    })
}
