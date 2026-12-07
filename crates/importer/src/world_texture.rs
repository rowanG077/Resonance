//! Decode GameCube TPL images, palette windows and mip levels for the mod.
use crate::prelude::*;
use resonance_content::{
    TextureWrap,
    texture::{Filter, Sampler, TextureLod},
};
use resonance_formats::texture::Pixels;

fn expand5(value: u16) -> u8 {
    let bits = (value & 31) as u8;
    (bits << 3) | (bits >> 2)
}

pub(super) fn rgb565(value: u16) -> [u8; 4] {
    let green = ((value >> 5) & 63) as u8;
    [
        expand5(value >> 11),
        (green << 2) | (green >> 4),
        expand5(value),
        255,
    ]
}

pub(crate) fn rgb5a3(value: u16) -> [u8; 4] {
    if value & 0x8000 != 0 {
        [
            expand5(value >> 10),
            expand5(value >> 5),
            expand5(value),
            255,
        ]
    } else {
        let alpha = (value >> 12) as u8;
        let four = |v: u16| (v & 15) as u8 * 17;
        [
            four(value >> 8),
            four(value >> 4),
            four(value),
            (alpha << 5) | (alpha << 2) | (alpha >> 1),
        ]
    }
}

// Palette formats 0..=2 use the same encodings as direct formats 3..=5.
fn color16(kind: u32, value: u16) -> Result<[u8; 4]> {
    Ok(match kind {
        0 => [value as u8, value as u8, value as u8, (value >> 8) as u8],
        1 => rgb565(value),
        2 => rgb5a3(value),
        _ => bail!("unsupported indexed texture palette {kind}"),
    })
}

/// CMPR and BC encode the same two RGB565 endpoints. The console uses
/// 5:3 interpolation and retains the midpoint RGB at zero alpha. BC uses
/// rounded thirds and transparent black. BC2 and BC3 always store four colors.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Palette {
    Cmpr,
    Bc1,
    Opaque,
}

impl Palette {
    pub fn colors(self, first: u16, second: u16) -> [[u8; 4]; 4] {
        let a = rgb565(first);
        let b = rgb565(second);
        let blend = |x: u16, y: u16, round: u16| {
            std::array::from_fn(|i| {
                ((x * u16::from(a[i]) + y * u16::from(b[i]) + round) / (x + y)) as u8
            })
        };
        let (low, high) = match (self, first <= second) {
            (Self::Cmpr, true) => {
                let mid = blend(1, 1, 0);
                (mid, [mid[0], mid[1], mid[2], 0])
            }
            (Self::Bc1, true) => (blend(1, 1, 0), [0; 4]),
            (Self::Cmpr, false) => (blend(5, 3, 0), blend(3, 5, 0)),
            _ => (blend(2, 1, 1), blend(1, 2, 1)),
        };
        [a, b, low, high]
    }
}

fn image(
    tpl: &[u8],
    width: usize,
    height: usize,
    format: u32,
    start: usize,
    palette: &[[u8; 4]],
) -> Result<(Vec<u8>, usize)> {
    let (block_width, block_height, block_bytes) = match format {
        0 | 8 | 14 => (8, 8, 32),
        1 | 2 | 9 => (8, 4, 32),
        3..=5 | 10 => (4, 4, 32),
        6 => (4, 4, 64),
        _ => bail!("unsupported texture format {format}"),
    };
    let columns = width.div_ceil(block_width);
    let rows = height.div_ceil(block_height);
    let size = columns * rows * block_bytes;
    let bytes = lookup!(tpl[start..start + size] => "truncated texture")?;
    let mut rgba = vec![0; width * height * 4];
    for (index, block) in bytes.chunks_exact(block_bytes).enumerate() {
        let left = index % columns * block_width;
        let top = index / columns * block_height;
        let mut palettes = [[[0; 4]; 4]; 4];
        if format == 14 {
            for (palette, sub) in palettes.iter_mut().zip(block.as_chunks::<8>().0) {
                native!(be sub; u16 { first: 0, second: 2 });
                *palette = Palette::Cmpr.colors(first, second);
            }
        }
        for y in 0..block_height.min(height - top) {
            for x in 0..block_width.min(width - left) {
                let pixel = y * block_width + x;
                let nibble = || {
                    let byte = block[pixel / 2];
                    if pixel.is_multiple_of(2) {
                        byte >> 4
                    } else {
                        byte & 15
                    }
                };
                let color = match format {
                    0 => [nibble() * 17; 4],
                    1 => [block[pixel]; 4],
                    2 => {
                        let value = block[pixel];
                        let intensity = (value & 15) * 17;
                        [intensity, intensity, intensity, (value >> 4) * 17]
                    }
                    3..=5 => color16(format - 3, dol::u16(block, pixel * 2)?)?,
                    6 => {
                        let i = pixel * 2;
                        [block[i + 1], block[32 + i], block[33 + i], block[i]]
                    }
                    8 | 9 => {
                        let index = if format == 8 { nibble() } else { block[pixel] };
                        *palette
                            .get(usize::from(index))
                            .context("indexed texture exceeds its palette")?
                    }
                    10 => *palette
                        .get(usize::from(dol::u16(block, pixel * 2)? & 0x3fff))
                        .context("CI14 texture palette index")?,
                    14 => {
                        let sub = y / 4 * 2 + x / 4;
                        let row = block[sub * 8 + 4 + y % 4];
                        let select = (row >> (6 - (x % 4) * 2)) & 3;
                        palettes[sub][usize::from(select)]
                    }
                    _ => unreachable!(),
                };
                let at = ((top + y) * width + left + x) * 4;
                rgba[at..at + 4].copy_from_slice(&color);
            }
        }
    }
    Ok((rgba, start + size))
}

pub(crate) fn model_palette(model: &[u8]) -> Result<&[u8]> {
    native!(be model; offset { start: 0, end: 4 });
    let tpl = lookup!(model[start..end] => "model palette exceeds source")?;
    ensure!(dol::u32(tpl, 0)? == 0x0020_af30, "missing model TPL");
    Ok(tpl)
}

pub(crate) fn tpl_texture(tpl: &[u8], index: usize) -> Result<(Vec<u8>, bool)> {
    let levels = tpl_pixels(tpl, index, 0, false, true)?;
    let alpha = has_alpha(&levels[0].rgba);
    Ok((resonance_formats::gpu::encode(&levels)?, alpha))
}

/// Decode the base image without re-encoding or reading any smaller levels.
pub(crate) fn tpl_base_image(tpl: &[u8], index: usize) -> Result<Pixels> {
    Ok(tpl_pixels(tpl, index, 0, false, false)?.remove(0))
}

fn table_entry(tpl: &[u8], index: usize) -> Result<usize> {
    native!(be tpl; count: offset @ 4 => index < count, "texture index exceeds TPL");
    Ok(dol::u32(tpl, 8)? as usize + index * 8)
}

/// Effect atlases reuse the same pixel indices with several palette windows.
pub(crate) fn tpl_pixels(
    tpl: &[u8],
    index: usize,
    palette_offset: usize,
    explicit_tail: bool,
    all_levels: bool,
) -> Result<Vec<Pixels>> {
    ensure!(dol::u32(tpl, 0)? == 0x0020_af30, "invalid TPL header");
    let entry = table_entry(tpl, index)?;
    native! { be tpl;
        descriptor: offset @ entry;
        index { width: descriptor + 2, height: descriptor };
        check (1..=4096).contains(&width) && (1..=4096).contains(&height),
            "invalid texture dimensions";
        format: u32 @ descriptor + 4;
    }
    let palette = if matches!(format, 8..=10) {
        native! { be tpl;
            header: offset @ entry + 4;
            check header != 0, "indexed texture has no palette";
            entries: index @ header;
            check explicit_tail || palette_offset < entries,
                "indexed texture palette window exceeds its table";
        }
        let capacity = match format {
            8 => 16,
            9 => 256,
            _ => 16384,
        };
        let kind = dol::u32(tpl, header + 4)?;
        let start = dol::u32(tpl, header + 8)? as usize;
        let count = if explicit_tail {
            let bytes = palette_offset
                .checked_add(capacity)
                .and_then(|entries| entries.checked_mul(2))
                .context("indexed palette offset overflows")?;
            native!(end = start.checked_add(bytes).context("indexed palette window overflows")? =>
                end <= tpl.len(), "indexed palette window exceeds TPL bytes");
            capacity
        } else {
            capacity.min(entries - palette_offset)
        };
        read_rows(palette_offset..palette_offset + count, |index| {
            color16(kind, dol::u16(tpl, start + index * 2)?)
        })?
    } else {
        requirements!("unindexed texture has no palette windows" => palette_offset == 0);
        Vec::new()
    };
    let mut offset = dol::u32(tpl, descriptor + 8)? as usize;
    let min_lod = *lookup!(tpl[descriptor + 33] => "missing texture LOD")?;
    let max_lod = *lookup!(tpl[descriptor + 34] => "missing texture LOD")?;
    let last = if !all_levels || min_lod == max_lod {
        0
    } else {
        u32::from(max_lod).min(width.max(height).ilog2())
    };
    let mut levels = Vec::new();
    for level in 0..=last {
        let w = (width >> level).max(1);
        let h = (height >> level).max(1);
        let (rgba, end) = image(tpl, w, h, format, offset, &palette)?;
        levels.push(Pixels {
            width: w as u32,
            height: h as u32,
            rgba,
        });
        offset = end;
    }
    Ok(levels)
}

pub(crate) fn tpl_palette_entries(tpl: &[u8], index: usize) -> Result<usize> {
    let header = dol::u32(tpl, table_entry(tpl, index)? + 4)? as usize;
    if header == 0 {
        return Ok(0);
    }
    Ok(usize::from(dol::u16(tpl, header)?))
}

pub(crate) fn tpl_palette_capacity(tpl: &[u8], index: usize) -> Result<usize> {
    let descriptor = dol::u32(tpl, table_entry(tpl, index)?)? as usize;
    Ok(match dol::u32(tpl, descriptor + 4)? {
        8 => 16,
        9 => 256,
        _ => 0,
    })
}

pub(super) fn wrap(value: u32, invalid: &str) -> Result<TextureWrap> {
    match value {
        0 => Ok(TextureWrap::Clamp),
        1 => Ok(TextureWrap::Repeat),
        2 => Ok(TextureWrap::Mirror),
        _ => bail!("{invalid} {value}"),
    }
}

pub(crate) fn sampler(tpl: &[u8], descriptor: usize) -> Result<Sampler> {
    let wrap = |offset: usize| wrap(dol::u32(tpl, descriptor + offset)?, "invalid texture wrap");
    let filter = |offset: usize| -> Result<Filter> {
        let value = dol::u32(tpl, descriptor + offset)?;
        Ok(match value {
            0 => Filter::Nearest,
            1 => Filter::Linear,
            2 => Filter::NearestMipmapNearest,
            3 => Filter::LinearMipmapNearest,
            4 => Filter::NearestMipmapLinear,
            5 => Filter::LinearMipmapLinear,
            _ => bail!("invalid texture filter {value}"),
        })
    };
    let lod = |offset: usize| {
        tpl.get(descriptor + offset)
            .copied()
            .context("texture LOD is truncated")
    };
    let sampler = Sampler {
        wrap: [wrap(12)?, wrap(16)?],
        min_filter: filter(20)?,
        mag_filter: filter(24)?,
        lod: TextureLod {
            bias: f32::from_bits(dol::u32(tpl, descriptor + 28)?),
            edge: lod(32)? != 0,
            min: lod(33)?,
            max: lod(34)?,
        },
    };
    sampler.validate()?;
    Ok(sampler)
}

pub(crate) use resonance_formats::texture::fingerprint as texture_key;

pub(crate) fn has_alpha(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] < 255)
}
