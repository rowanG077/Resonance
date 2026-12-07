//! Bounded converter pixels and KTX dimensions; authored mip levels stay intact.
use crate::ktx2::{BC7, Format, RGBA, profile};
use anyhow::{Context, Result, ensure};
use image::{ImageDecoder, ImageEncoder};
use std::{
    borrow::Cow,
    io::{Cursor, Read},
};

pub mod dds;

#[cfg(test)]
mod tests;

pub const MAX_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_DIMENSION: u32 = 16384;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
impl Pixels {
    pub(crate) fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgba,
        }
    }
    pub(crate) fn size(&self) -> [u32; 2] {
        [self.width, self.height]
    }

    pub fn validate(&self) -> Result<()> {
        let bytes = byte_count(self.width, self.height)?;
        ensure!(
            self.rgba.len() == bytes,
            "texture pixel count differs from its dimensions"
        );
        Ok(())
    }
    /// Extend the right and bottom edges to whole 4×4 blocks without changing
    /// any existing pixel. The padding is transparent and continues the edge
    /// colors, so filtering at the original edge meets no unrelated color.
    pub fn pad_to_blocks(&mut self) {
        let [w, h] = self.size();
        *self = self.remap(w.next_multiple_of(4), h.next_multiple_of(4), |x, y| {
            (x.min(w - 1), y.min(h - 1), x >= w || y >= h)
        });
    }

    fn remap(
        &self,
        width: u32,
        height: u32,
        source: impl Fn(u32, u32) -> (u32, u32, bool),
    ) -> Self {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let (sx, sy, transparent) = source(x, y);
                let at = ((sy * self.width + sx) * 4) as usize;
                rgba.extend_from_slice(&self.rgba[at..at + 4]);
                if transparent {
                    *rgba.last_mut().unwrap() = 0;
                }
            }
        }
        Self::new(width, height, rgba)
    }

    pub fn png(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes).write_image(
            &self.rgba,
            self.width,
            self.height,
            image::ExtendedColorType::Rgba8,
        )?;
        Ok(bytes)
    }
}

/// What the console shows when a texture repeats along `axes`. It wraps with
/// `coordinate & (size - 1)`, which skips texels unless the size is a power of
/// two, and is periodic over the next power of two. Each level is extended to
/// that size by the same lookup, so the result repeats exactly as the console
/// samples it, without resampling. Other axes keep their size.
pub fn console_wrapped(levels: &[Pixels], axes: [bool; 2]) -> Vec<Pixels> {
    let Some(first) = levels.first() else {
        return Vec::new();
    };
    let period = first.size().map(u32::next_power_of_two);
    levels
        .iter()
        .enumerate()
        .map(|(level, source)| {
            let size = source.size();
            let [width, height] = [0, 1].map(|i| {
                if axes[i] {
                    (period[i] >> level).max(1)
                } else {
                    size[i]
                }
            });
            let [mx, my] = [0, 1].map(|i| if axes[i] { size[i] - 1 } else { u32::MAX });
            source.remap(width, height, |x, y| (x & mx, y & my, false))
        })
        .collect()
}

pub(crate) fn payloads(levels: &[Pixels]) -> Vec<&[u8]> {
    levels.iter().map(|p| p.rgba.as_slice()).collect()
}

/// Identity of the complete source artwork, including dimensions and every mip.
pub fn fingerprint(levels: &[Pixels]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update((levels.len() as u32).to_le_bytes());
    for level in levels {
        hash.update(level.width.to_le_bytes());
        hash.update(level.height.to_le_bytes());
        hash.update(&level.rgba);
    }
    hash.finalize().into()
}
pub(crate) fn mip(width: u32, height: u32, level: usize) -> [u32; 2] {
    [width, height].map(|side| (side >> level).max(1))
}

fn byte_count(width: u32, height: u32) -> Result<usize> {
    ensure!(
        (1..=MAX_DIMENSION).contains(&width) && (1..=MAX_DIMENSION).contains(&height),
        "texture dimensions must be 1–16384 pixels"
    );
    let bytes = u64::from(width) * u64::from(height) * 4;
    ensure!(
        bytes <= MAX_BYTES as u64,
        "decoded texture exceeds pixel budget"
    );
    Ok(bytes as usize)
}

/// Decode the actual stored channels; color interpretation is explicit at the
/// texture resource, so embedded display profiles never rewrite native texels.
pub fn png(bytes: &[u8]) -> Result<Pixels> {
    ensure!(bytes.len() <= MAX_BYTES, "PNG exceeds encoded byte budget");
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_BYTES as u64);
    let decoder = image::codecs::png::PngDecoder::with_limits(Cursor::new(bytes), limits)?;
    let (width, height) = decoder.dimensions();
    byte_count(width, height)?;
    // Authoring is RGBA8, including exact imported pixels. Reject precision loss
    // instead of silently truncating a replacement with sixteen-bit channels.
    ensure!(
        decoder.color_type().bits_per_pixel() / u16::from(decoder.color_type().channel_count())
            <= 8,
        "texture PNGs require at most 8 bits per channel"
    );
    let rgba = image::DynamicImage::from_decoder(decoder)?
        .into_rgba8()
        .into_raw();
    Ok(Pixels::new(width, height, rgba))
}

/// Check the complete decoded allocation before creating or expanding pixel buffers.
pub fn validate_mip_layout(width: u32, height: u32, count: usize) -> Result<()> {
    byte_count(width, height)?;
    ensure!(
        count > 0 && count <= width.max(height).ilog2() as usize + 1,
        "invalid texture mip level count"
    );
    let total: u64 = (0..count)
        .map(|i| {
            let [w, h] = mip(width, height, i);
            u64::from(w) * u64::from(h) * 4
        })
        .sum();
    ensure!(
        total <= MAX_BYTES as u64,
        "complete mip chain exceeds decoded budget"
    );
    Ok(())
}

pub fn validate_levels(levels: &[Pixels]) -> Result<()> {
    let first = levels.first().context("texture has no image levels")?;
    validate_mip_layout(first.width, first.height, levels.len())?;
    for (index, level) in levels.iter().enumerate() {
        level.validate()?;
        let [w, h] = mip(first.width, first.height, index);
        ensure!(
            level.size() == [w, h],
            "mip {index} dimensions must be {w}×{h}"
        );
    }
    Ok(())
}

/// Read dimensions from the KTX2 header without decoding its image payload.
pub fn dimensions(bytes: &[u8]) -> Result<[u32; 2]> {
    let header = ktx2::Header::from_bytes(bytes.first_chunk().context("truncated KTX2 header")?)?;
    ensure!(
        header.pixel_depth == 0 && header.layer_count == 0 && header.face_count == 1,
        "UI images require a two-dimensional KTX2 image"
    );
    byte_count(header.pixel_width, header.pixel_height)?;
    Ok([header.pixel_width, header.pixel_height])
}

/// Sprite sheets are split into independently sampled images after decoding.
pub fn sheet_dimensions(bytes: &[u8]) -> Result<[u32; 2]> {
    Ok(sheet(bytes)?.0)
}

fn sheet(bytes: &[u8]) -> Result<([u32; 2], Format)> {
    let size = dimensions(bytes)?;
    let header = ktx2::Reader::new(bytes)?.header();
    let format = header
        .format
        .filter(|f| header.level_count == 1 && RGBA.contains(f))
        .context("sprite sheets require a single RGBA8 level")?;
    Ok((size, format))
}

/// Check a pixel rectangle in left, top, width, height order.
pub fn validate_region([width, height]: [u32; 2], [x, y, w, h]: [u32; 4]) -> Result<()> {
    ensure!(
        w > 0
            && h > 0
            && x.checked_add(w).is_some_and(|right| right <= width)
            && y.checked_add(h).is_some_and(|bottom| bottom <= height),
        "sprite region [{x}, {y}, {w}, {h}] outside {width}×{height} sheet"
    );
    Ok(())
}

/// Extract just the selected texels from a tightly packed RGBA8 sheet.
pub fn rgba_region(size: [u32; 2], rgba: &[u8], region: [u32; 4]) -> Result<Vec<u8>> {
    validate_region(size, region)?;
    ensure!(
        byte_count(size[0], size[1])? == rgba.len(),
        "atlas pixel count differs from its dimensions"
    );
    let [x, y, width, height] = region;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in y..y + height {
        let start = ((row * size[0] + x) * 4) as usize;
        pixels.extend_from_slice(&rgba[start..start + width as usize * 4]);
    }
    Ok(pixels)
}

/// Write a standalone page with the original sheet's transfer and RGBA bytes.
pub fn extract_page(bytes: &[u8], region: [u32; 4]) -> Result<Vec<u8>> {
    let (size, format) = sheet(bytes)?;
    validate_region(size, region)?;
    let pixels = rgba_region(size, &ktx2(bytes)?[0].rgba, region)?;
    Ok(crate::ktx2::encode(
        region[2],
        region[3],
        &[&pixels],
        format,
        crate::ktx2::ZSTD,
    )?)
}

/// Recover RGBA pixels from lossless images or GPU blocks, including all mips.
pub fn ktx2(bytes: &[u8]) -> Result<Vec<Pixels>> {
    Ok(decoded(bytes)?.0)
}

/// Retain the original transfer when encoding a non-BC7 adapter's fallback.
pub(crate) fn decoded(bytes: &[u8]) -> Result<(Vec<Pixels>, Format)> {
    let reader = ktx2::Reader::new(bytes)?;
    let header = reader.header();
    let format = header
        .format
        .context("texture requires a native pixel format")?;
    const EXPECTED: &str = "expected converter RGBA8 or BC7 KTX2 profile";
    let (storage, transfer) = profile(Some(format)).context(EXPECTED)?;
    let codec = (storage == BC7).then_some(Codec::BC7);
    ensure!(
        header.type_size == 1
            && header.pixel_depth == 0
            && header.layer_count == 0
            && header.face_count == 1,
        EXPECTED
    );
    byte_count(header.pixel_width, header.pixel_height)?;
    let basic = ktx2::dfd::Basic::from_format(format)?.0;
    ensure!(
        reader.dfd_blocks() == [ktx2::dfd::Block::Basic(basic)]
            && reader.supercompression_global_data().is_empty(),
        "unsupported converter texture color metadata"
    );
    let mut metadata_length = 0;
    for (key, value) in reader.key_value_data() {
        metadata_length += (4 + key.len() + 1 + value.len()).next_multiple_of(4);
        ensure!(
            match key {
                "KTXwriter" | "KTXwriterScParams" => true,
                "KTXorientation" => value == b"rd" || value == b"rd\0",
                "KTXswizzle" => value == b"rgba" || value == b"rgba\0",
                _ => false,
            },
            "unsupported converter texture metadata {key}"
        );
    }
    ensure!(
        metadata_length == header.index.kvd_byte_length as usize,
        "malformed converter texture metadata"
    );
    ensure!(
        (1..=header.pixel_width.max(header.pixel_height).ilog2() + 1).contains(&header.level_count),
        "invalid converter mip count"
    );
    let mut total = 0;
    let mut levels = Vec::new();
    for (index, level) in reader.levels().enumerate() {
        let [width, height] = mip(header.pixel_width, header.pixel_height, index);
        let size = byte_count(width, height)?;
        let stored_size = codec.map_or(size, |c| c.size(width, height));
        total += size;
        ensure!(
            total <= MAX_BYTES && level.uncompressed_byte_length == stored_size as u64,
            "invalid converter mip length"
        );
        let data = level_bytes(level.data, header.supercompression_scheme, stored_size)?;
        levels.push(decode_level(width, height, data, codec)?);
    }
    validate_levels(&levels)?;
    Ok((levels, RGBA[transfer]))
}

fn level_bytes(
    data: &[u8],
    scheme: Option<ktx2::SupercompressionScheme>,
    size: usize,
) -> Result<Cow<'_, [u8]>> {
    let bytes = match scheme {
        None => Cow::Borrowed(data),
        Some(ktx2::SupercompressionScheme::Zstandard) => {
            let mut decoder = ruzstd::decoding::StreamingDecoder::new(data)?;
            let mut bytes = Vec::new();
            (&mut decoder)
                .take(size as u64 + 1)
                .read_to_end(&mut bytes)?;
            ensure!(
                decoder.into_inner().is_empty(),
                "trailing converter compressed data"
            );
            Cow::Owned(bytes)
        }
        _ => anyhow::bail!("unsupported converter texture compression"),
    };
    ensure!(bytes.len() == size, "truncated converter mip");
    Ok(bytes)
}

// All supported block codecs decode into one RGBA 4×4 tile. Only the
// in-bounds portion of an edge tile belongs to the authored mip.
#[derive(Clone, Copy)]
struct Codec(usize, fn(&[u8], &mut [u8], usize));
impl Codec {
    const BC7: Self = Self(crate::ktx2::BLOCK_BYTES, bcdec_rs::bc7);
    fn size(self, width: u32, height: u32) -> usize {
        (width.div_ceil(4) * height.div_ceil(4)) as usize * self.0
    }
}

fn decode_level(
    width: u32,
    height: u32,
    bytes: Cow<'_, [u8]>,
    codec: Option<Codec>,
) -> Result<Pixels> {
    let Some(codec @ Codec(stride, decode)) = codec else {
        return Ok(Pixels::new(width, height, bytes.into_owned()));
    };
    let columns = width.div_ceil(4);
    ensure!(
        bytes.len() == codec.size(width, height),
        "invalid GPU block payload"
    );
    let mut pixels = vec![0; (width * height * 4) as usize];
    for (index, block) in bytes.chunks_exact(stride).enumerate() {
        let (bx, by) = (index as u32 % columns * 4, index as u32 / columns * 4);
        let mut decoded = [0; 64];
        decode(block, &mut decoded, 16);
        // Mips below one block keep only their own pixels.
        let length = 4.min(width - bx) as usize * 4;
        for y in 0..4.min(height - by) {
            let to = (((by + y) * width + bx) * 4) as usize;
            let from = y as usize * 16;
            pixels[to..to + length].copy_from_slice(&decoded[from..from + length]);
        }
    }
    Ok(Pixels::new(width, height, pixels))
}
