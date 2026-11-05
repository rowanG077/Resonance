//! Bounds-checked little-endian reads for Steam packages and executable tables.
use anyhow::{Context, Result, ensure};

/// An absolute byte offset and a record index are different units in Steam tables.
pub fn chunk<const N: usize>(bytes: &[u8], offset: usize) -> Option<&[u8; N]> {
    bytes.get(offset..)?.first_chunk()
}

pub fn row<const N: usize>(table: &[u8], index: impl Into<usize>) -> Option<&[u8; N]> {
    table.as_chunks::<N>().0.get(index.into())
}

fn field<const N: usize>(bytes: &[u8], at: usize, missing: &'static str) -> Result<[u8; N]> {
    at.checked_add(N).context("Steam offset overflow")?;
    chunk(bytes, at).copied().context(missing)
}

pub fn half(bytes: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(field(
        bytes,
        at,
        "truncated Steam halfword",
    )?))
}

pub fn word(bytes: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(field(
        bytes,
        at,
        "truncated Steam word",
    )?))
}

pub fn signed(bytes: &[u8], at: usize) -> Result<i16> {
    Ok(half(bytes, at)? as i16)
}

pub fn float(bytes: &[u8], at: usize) -> Result<f32> {
    Ok(f32::from_bits(word(bytes, at)?))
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
        ensure!(value.is_finite(), "non-finite {} at {at:#x}", self.1);
        Ok(value)
    }

    pub fn vector<const N: usize>(&self, at: usize) -> Result<[f32; N]> {
        let mut values = [0.; N];
        for (index, value) in values.iter_mut().enumerate() {
            *value = self.get(at + index * 4)?;
        }
        Ok(values)
    }
}
