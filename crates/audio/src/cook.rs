//! Offline compilation of the original MusyX resources.
//!
//! This module compiles resources directly in Rust. Its outputs are typed
//! musical data and decoded PCM for the importer. Playback shares
//! resonance-audio's synthesis core and reads only the cooked package.
pub mod bank;
pub mod compile;
pub mod decode;
pub mod dsp;
pub mod instrument;
pub mod interpolation;
pub mod parameters;
pub mod pool;
pub mod song;

#[cfg(test)]
mod tests;

mod read {
    use anyhow::{Context, Result};

    pub fn slice(data: &[u8], at: usize, size: usize) -> Result<&[u8]> {
        data.get(at..at.checked_add(size).context("sound range overflow")?)
            .context("sound resource is truncated")
    }
    pub fn array<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N]> {
        Ok(slice(data, at, N)?.try_into()?)
    }

    /// Consecutive big-endian words, e.g. a directory row or instruction pair.
    pub fn words<const N: usize>(data: &[u8], at: usize) -> Result<[u32; N]> {
        let words = slice(data, at, N * 4)?.as_chunks::<4>().0;
        Ok(std::array::from_fn(|i| u32::from_be_bytes(words[i])))
    }

    /// Big-endian records list the source offsets next to their public fields.
    /// Field order in the editable representation need not match physical order.
    macro_rules! records {
        ($(
            $(#[$meta:meta])* pub struct $name:ident {
                $($(#[$doc:meta])* $field:ident: $ty:tt = $offset:literal),+ $(,)?
            }
        )*) => {$(
            $(#[$meta])* pub struct $name {
                $($(#[$doc])* pub $field: $ty),+
            }
            impl $name {
                fn read(bytes: &[u8]) -> anyhow::Result<Self> {
                    Ok(Self { $($field: read::records!(@field bytes, $offset, $ty)),+ })
                }
            }
        )*};
        (@field $bytes:ident, $at:literal, [u8; $size:literal]) => { read::array($bytes, $at)? };
        (@field $bytes:ident, $at:literal, $ty:ident) => {
            $ty::from_be_bytes(read::array($bytes, $at)?)
        };
    }
    pub(super) use records;

    pub fn u16(data: &[u8], at: usize) -> Result<u16> {
        Ok(u16::from_be_bytes(array(data, at)?))
    }
    pub fn u32(data: &[u8], at: usize) -> Result<u32> {
        Ok(u32::from_be_bytes(array(data, at)?))
    }
}
