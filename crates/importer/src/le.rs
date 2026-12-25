//! Bounds-checked little-endian reads for Steam packages and executable tables.
use anyhow::{Context, Result};

pub fn half(bytes: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        bytes
            .get(at..at.checked_add(2).context("Steam offset overflow")?)
            .context("truncated Steam halfword")?
            .try_into()?,
    ))
}

pub fn word(bytes: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(at..at.checked_add(4).context("Steam offset overflow")?)
            .context("truncated Steam word")?
            .try_into()?,
    ))
}

pub fn signed(bytes: &[u8], at: usize) -> Result<i16> {
    Ok(half(bytes, at)? as i16)
}

pub fn float(bytes: &[u8], at: usize) -> Result<f32> {
    Ok(f32::from_bits(word(bytes, at)?))
}
