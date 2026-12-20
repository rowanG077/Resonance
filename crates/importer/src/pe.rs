//! Read initialized PE32 image data without loading or executing the program.
use crate::prelude::{lookup, native, terminated};
use anyhow::{Context, Result};
use resonance_content::Required;
use std::ops::Range;

pub use crate::le::{half, word};

/// A sequence of known x86 opcodes interleaved with little-endian immediates.
/// Check the whole span first, then consume the operands in declaration order.
/// Fixed bytes and ignored operands still contribute to the width.
macro_rules! instruction {
    (@value $operand:ident, [u8; $size:expr]) => { <[u8; $size]>::try_from($operand)? };
    (@value $operand:ident, $ty:ty) => { <$ty>::from_le_bytes($operand.try_into()?) };
    (@tail) => { &[] };
    (@tail $bytes:expr) => { &$bytes };
    ($image:expr, $address:expr, $error:literal;
        $($opcode:expr => $field:tt : $ty:tt),+ $(; $tail:expr)? $(,)?
    ) => {
        let tail: &[u8] = $crate::pe::instruction!(@tail $($tail)?);
        let width = |opcode: &[u8]| opcode.len();
        let size = tail.len() $(+ width(&$opcode) + size_of::<$ty>())+;
        let mut bytes = $image.slice($address, size)?;
        $(
            let Some(operands) = bytes.strip_prefix(&$opcode) else {
                anyhow::bail!($error)
            };
            let (operand, rest) = operands.split_at(size_of::<$ty>());
            let $field = $crate::pe::instruction!(@value operand, $ty);
            bytes = rest;
        )+
        anyhow::ensure!(bytes == tail, $error);
    };
}
pub(crate) use instruction;

pub(crate) fn string(bytes: &[u8], at: usize) -> Result<&str> {
    let bytes = lookup!(bytes[at..] => "string starts outside resource")?;
    let field = bytes.get(..4097).unwrap_or(bytes);
    Ok(std::str::from_utf8(terminated(
        field,
        "unterminated resource string",
    )?)?)
}

struct Section {
    memory: Range<u32>,
    raw: Range<usize>,
}

pub struct Image {
    bytes: Vec<u8>,
    base: u32,
    sections: Vec<Section>,
}

impl Image {
    pub fn parse(bytes: Vec<u8>) -> Result<Self> {
        (bytes.get(..2) == Some(b"MZ")).require("invalid DOS header")?;
        let pe = word(&bytes, 0x3c)? as usize;
        native!(header = lookup!(bytes[pe..] => "PE header offset outside file")? =>
            header.get(..4) == Some(b"PE\0\0") && half(header, 4)? == 0x14c,
            "expected an x86 PE image");
        native! { le header;
            index { count: 6, optional_size: 20 };
            check (1..=96).contains(&count) && optional_size >= 96, "invalid PE header dimensions";
        }
        let optional = lookup!(header[24..24 + optional_size] => "truncated PE optional header")?;
        (half(optional, 0)? == 0x10b).require("expected PE32 optional header")?;
        native! { le optional;
            u32 { base: 28, image_size: 56 };
            check base.checked_add(image_size).is_some(), "PE image address overflow";
            headers_size: offset @ 60;
        }
        native!(table = 24 + optional_size =>
            headers_size <= bytes.len() && pe + table + count * 40 <= headers_size,
            "PE sections exceed headers");
        let mut sections = Vec::<Section>::with_capacity(count);
        for row in header[table..].as_chunks::<40>().0.iter().take(count) {
            native! { le row;
                u32 { virtual_size: 8, rva: 12, raw_size: 16 };
                raw_start: offset @ 20;
                let raw_end = raw_start.checked_add(raw_size as usize)
                    .context("PE file range overflow")?;
                let memory_end = rva.checked_add(virtual_size.max(raw_size))
                    .context("PE section range overflow")?;
                check memory_end <= image_size && raw_end <= bytes.len(),
                    "PE section exceeds image or file";
                check raw_size == 0 || raw_start >= headers_size, "PE section overlaps headers";
            }
            let memory = rva..memory_end;
            let raw = raw_start..raw_end;
            for previous in &sections {
                native! {
                    check !overlap(&memory, &previous.memory), "overlapping PE virtual sections";
                    check !overlap(&raw, &previous.raw), "overlapping PE file sections";
                }
            }
            sections.push(Section { memory, raw });
        }
        Ok(Self {
            bytes,
            base,
            sections,
        })
    }

    fn tail(&self, address: u32) -> Result<&[u8]> {
        let rva = address
            .checked_sub(self.base)
            .context("PE address precedes image base")?;
        let section = self
            .sections
            .iter()
            .find(|s| s.memory.contains(&rva))
            .with_context(|| format!("PE address {address:#x} is outside sections"))?;
        native!(offset = (rva - section.memory.start) as usize =>
            offset < section.raw.len(), "PE address {address:#x} has no initialized file data");
        Ok(&self.bytes[section.raw.start + offset..section.raw.end])
    }

    pub fn slice(&self, address: u32, length: usize) -> Result<&[u8]> {
        self.tail(address)?
            .get(..length)
            .context("PE read crosses initialized section boundary")
    }

    pub fn bytes<const N: usize>(&self, address: u32) -> Result<&[u8; N]> {
        self.tail(address)?
            .first_chunk()
            .context("PE read crosses initialized section boundary")
    }

    /// One boundary check covers every row. Do not truncate a short final record.
    pub fn rows<const N: usize>(&self, address: u32, count: usize) -> Result<&[[u8; N]]> {
        let size = count.checked_mul(N).context("PE table size overflow")?;
        Ok(self.slice(address, size)?.as_chunks::<N>().0)
    }

    pub fn words<const N: usize>(&self, address: u32) -> Result<[u32; N]> {
        let rows = self.rows::<4>(address, N)?;
        Ok(std::array::from_fn(|i| u32::from_le_bytes(rows[i])))
    }

    pub fn floats<const N: usize>(&self, address: u32) -> Result<[f32; N]> {
        Ok(self.words(address)?.map(f32::from_bits))
    }

    /// Address of one branch in an executable jump table.
    pub fn case(&self, address: u32, count: usize, index: usize) -> Result<u32> {
        word(self.slice(address, count * 4)?, index * 4)
    }

    pub fn pointer(&self, address: u32) -> Result<&str> {
        self.text(self.word(address)?)
    }

    pub fn load_float(&self, address: u32) -> Result<f32> {
        self.float(self.word(address)?)
    }

    pub fn load_double(&self, address: u32) -> Result<f32> {
        self.double_as_float(self.word(address)?)
    }

    pub fn byte(&self, address: u32) -> Result<u8> {
        Ok(self.bytes::<1>(address)?[0])
    }

    pub fn small(&self, at: u32) -> Result<u16> {
        self.byte(at).map(u16::from)
    }

    pub fn narrow(&self, at: u32) -> Result<u16> {
        Ok(self.word(at)?.try_into()?)
    }

    pub fn half(&self, address: u32) -> Result<u16> {
        Ok(u16::from_le_bytes(*self.bytes(address)?))
    }

    pub fn word(&self, address: u32) -> Result<u32> {
        Ok(u32::from_le_bytes(*self.bytes(address)?))
    }

    /// Stack initializers store a sequence of packed words (RGBA or x/y).
    /// Menu code addresses locals via EBP. The HUD also writes via ESP.
    pub fn stack_words<const N: usize>(&self, cursor: &mut u32, hud: bool) -> Result<[[u8; 4]; N]> {
        crate::prelude::read_array(|_| {
            let at = *cursor;
            let code = self.slice(at, if hud { 11 } else { 10 })?;
            let offset = match code[..3] {
                [0xc7, 0x45, _] => 3,
                [0xc7, 0x85, _] => 6,
                [0xc7, 0x44, 0x24] if hud => 4,
                [0xc7, 0x84, 0x24] if hud => 7,
                _ if hud => anyhow::bail!("unexpected HUD initializer at {at:#x}"),
                _ => anyhow::bail!("unexpected menu color initializer at {at:#x}"),
            };
            *cursor += offset as u32 + 4;
            Ok(code[offset..offset + 4].try_into()?)
        })
    }

    /// Compare a fixed instruction without repeating its encoded length.
    pub fn matches(&self, address: u32, op: &[u8]) -> Result<bool> {
        Ok(self.slice(address, op.len())? == op)
    }

    /// Validate the instructions a decoder relies on before reading their operands.
    pub fn verify(&self, owner: &str, instructions: &[(u32, &[u8])]) -> Result<()> {
        for &(address, bytes) in instructions {
            self.matches(address, bytes)?
                .require_with(|| format!("{owner} changed at {address:#x}"))?;
        }
        Ok(())
    }

    pub fn float(&self, address: u32) -> Result<f32> {
        Ok(f32::from_le_bytes(*self.bytes(address)?))
    }

    /// Round the constant only once, when writing the single-precision asset.
    pub fn double_as_float(&self, address: u32) -> Result<f32> {
        Ok(f64::from_le_bytes(*self.bytes(address)?) as f32)
    }

    pub fn finite_double(&self, address: u32, invalid: &'static str) -> Result<f32> {
        let value = self.double_as_float(address)?;
        value.is_finite().require(invalid)?;
        Ok(value)
    }

    pub fn is_zero_initialized(&self, address: u32, length: usize) -> Result<bool> {
        let start = address
            .checked_sub(self.base)
            .context("PE address precedes image base")?;
        let end = start
            .checked_add(u32::try_from(length)?)
            .context("PE range overflow")?;
        let section = self
            .sections
            .iter()
            .find(|s| s.memory.start <= start && end <= s.memory.end)
            .context("PE range is outside sections")?;
        Ok((start - section.memory.start) as usize >= section.raw.len())
    }

    pub fn text(&self, address: u32) -> Result<&str> {
        let bytes = self.tail(address)?;
        let bytes = terminated(bytes.get(..4096).unwrap_or(bytes), "unterminated PE string")?;
        bytes.is_ascii().require("non-ASCII PE resource name")?;
        Ok(std::str::from_utf8(bytes)?)
    }
}

fn overlap<T: Ord>(a: &Range<T>, b: &Range<T>) -> bool {
    !a.is_empty() && !b.is_empty() && a.start < b.end && b.start < a.end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        let mut b = crate::battle_fixtures::native_row!(0x240;
            0x3c => 0x80u32, 0x84 => 0x14cu16, 0x86 => 1u16, 0x94 => 96u16, 0x98 => 0x10bu16,
            0xb4 => 0x400000u32, 0xd0 => 0x2000u32, 0xd4 => 0x200u32,
            0x100 => 0x100u32, 0x104 => 0x1000u32, 0x108 => 0x40u32, 0x10c => 0x200u32)
        .to_vec();
        b[..2].copy_from_slice(b"MZ");
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x200..0x209].copy_from_slice(b"BGM.AWB\0\xff");
        b
    }

    #[test]
    fn translates_virtual_addresses_and_rejects_uninitialized_data() -> Result<()> {
        let image = Image::parse(fixture())?;
        assert_eq!(image.text(0x401000)?, "BGM.AWB");
        assert_eq!(image.slice(0x401008, 1)?, [255]);
        assert!(image.is_zero_initialized(0x401040, 2)?);
        assert!(!image.is_zero_initialized(0x401008, 1)?);
        assert!(image.is_zero_initialized(0x4010ff, 2).is_err());
        for (address, size) in [(0x40103f, 2), (0x401040, 1), (0x400100, 1), (0x3fffff, 1)] {
            assert!(image.slice(address, size).is_err());
        }
        assert!(image.text(0x401008).is_err());
        Ok(())
    }

    #[test]
    fn rejects_truncated_and_overlapping_sections() {
        let b = fixture();
        crate::tests::rejects_native!(b, |data: &[u8]| Image::parse(data.to_vec()),
            [0, 63, 0x97, 0x120, 0x23f]; 0x104 => 0xfffffff0u32);
        let mut bad = b;
        crate::battle_fixtures::native_row!(mut bad; 0x86 => 2u16);
        bad.copy_within(0xf8..0x120, 0x120);
        assert!(Image::parse(bad).is_err());
    }
}
