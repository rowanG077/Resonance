//! Bounds-checked little-endian reads for Steam packages and executable tables.
use anyhow::{Context, Result};
use resonance_content::Required;

/// An absolute byte offset and a record index are different units in Steam tables.
pub fn chunk<const N: usize>(bytes: &[u8], offset: usize) -> Option<&[u8; N]> {
    bytes.get(offset..)?.first_chunk()
}

pub fn row<const N: usize>(table: &[u8], index: impl Into<usize>) -> Option<&[u8; N]> {
    table.as_chunks::<N>().0.get(index.into())
}

// A typed load always checks address arithmetic before looking for the
// complete field. Derive its width and byte conversion from one type.
macro_rules! readers {
    ($($name:ident: $ty:ty => $missing:literal),+ $(,)?) => {
        $(pub fn $name(bytes: &[u8], at: usize) -> Result<$ty> {
            at.checked_add(size_of::<$ty>()).context("Steam offset overflow")?;
            Ok(<$ty>::from_le_bytes(*chunk(bytes, at).context($missing)?))
        })+
    };
}
readers! {
    half: u16 => "truncated Steam halfword",
    word: u32 => "truncated Steam word",
    double_word: u64 => "truncated Steam double word",
    signed: i16 => "truncated Steam halfword",
    float: f32 => "truncated Steam word",
}

/// Consecutive absolute pointers delimit an action's hit, contact and pose streams.
pub fn section<'a>(bytes: &'a [u8], at: usize, missing: &'static str) -> Result<&'a [u8]> {
    let start = word(bytes, at)? as usize;
    let end = word(bytes, at + 4)? as usize;
    bytes.get(start..end).context(missing)
}

/// Validate each coordinate at its native byte offset, including vector components.
pub struct Floats<'a>(pub &'a [u8], pub &'static str);

impl Floats<'_> {
    pub fn get(&self, at: usize) -> Result<f32> {
        let value = float(self.0, at)?;
        value
            .is_finite()
            .require_with(|| format!("non-finite {} at {at:#x}", self.1))?;
        Ok(value)
    }

    pub fn vector<const N: usize>(&self, at: usize) -> Result<[f32; N]> {
        crate::prelude::read_array(|i| self.get(at + i * 4))
    }
}
