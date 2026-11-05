//! Physical instrument mappings and table views, independent of active voices.
use crate::cook::{
    bank::{Bank, ObjectKind},
    read,
};
use anyhow::{Result, ensure};
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
pub struct Key {
    pub object: u16,
    pub transpose: i8,
    /// Values 0..127 offset the incoming pan by -64..63; bit 7 selects surround.
    pub pan: u8,
    pub priority_delta: i16,
    pub reserved: u16,
}

pub fn key(bytes: &[u8], index: u8) -> Result<Key> {
    ensure!(bytes.len() == 128 * 8, "invalid keymap length");
    let entry = read::slice(bytes, usize::from(index) * 8, 8)?;
    Ok(Key {
        object: read::u16(entry, 0)?,
        transpose: entry[2] as i8,
        pan: entry[3],
        priority_delta: read::u16(entry, 4)? as i16,
        reserved: read::u16(entry, 6)?,
    })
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

#[derive(Clone, Copy, Serialize)]
pub struct LayerEntry {
    pub object: u16,
    pub minimum_key: u8,
    pub maximum_key: u8,
    pub transpose: i8,
    /// Multiplies incoming velocity and divides by 127.
    pub velocity_scale: u8,
    /// Accumulates across matching layers, in their authored order.
    pub priority_delta: i16,
    pub pan: u8,
    pub reserved: [u8; 3],
}

pub fn layer_entries(bytes: &[u8]) -> Result<impl Iterator<Item = Result<LayerEntry>> + '_> {
    let count = usize::from(read::u16(bytes, 2)?);
    ensure!(bytes.len() == 4 + count * 12, "invalid layer length");
    Ok(bytes[4..].as_chunks::<12>().0.iter().map(|entry| {
        Ok(LayerEntry {
            object: read::u16(entry, 0)?,
            minimum_key: entry[2],
            maximum_key: entry[3],
            transpose: entry[4] as i8,
            velocity_scale: entry[5],
            priority_delta: read::u16(entry, 6)? as i16,
            pan: entry[8],
            reserved: entry[9..12].try_into()?,
        })
    }))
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
