//! Decode GameCube TPL images, palette windows and mip levels for the mod.
use crate::prelude::*;
use resonance_content::{
    TextureWrap,
    texture::{Filter, Sampler, TextureLod},
};
use resonance_formats::texture::{
    Pixels,
    block::{cmpr, rgb5a3, rgb565},
};

// Palette formats 0..=2 use the same encodings as direct formats 3..=5.
fn color16(kind: u32, value: u16) -> Result<[u8; 4]> {
    Ok(match kind {
        0 => [value as u8, value as u8, value as u8, (value >> 8) as u8],
        1 => rgb565(value),
        2 => rgb5a3(value),
        _ => bail!("unsupported indexed texture palette {kind}"),
    })
}

fn image(data: &mut &[u8], size: [u32; 2], format: u32, palette: &[[u8; 4]]) -> Result<Pixels> {
    let [width, height] = size.map(|n| n as usize);
    let (block_width, block_height, block_bytes) = match format {
        0 | 8 | 14 => (8, 8, 32),
        1 | 2 | 9 => (8, 4, 32),
        3..=5 | 10 => (4, 4, 32),
        6 => (4, 4, 64),
        _ => bail!("unsupported texture format {format}"),
    };
    let columns = width.div_ceil(block_width);
    let rows = height.div_ceil(block_height);
    let (bytes, rest) = data
        .split_at_checked(columns * rows * block_bytes)
        .context("truncated texture")?;
    *data = rest;
    let mut rgba = vec![0; width * height * 4];
    for (index, block) in bytes.chunks_exact(block_bytes).enumerate() {
        let left = index % columns * block_width;
        let top = index / columns * block_height;
        let mut palettes = [[[0; 4]; 4]; 4];
        if format == 14 {
            for (palette, sub) in palettes.iter_mut().zip(block.as_chunks::<8>().0) {
                native!(be sub; u16 { first: 0, second: 2 });
                *palette = cmpr(first, second);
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
                        *lookup!(palette[usize::from(index)] => "indexed texture exceeds its palette")?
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
    Ok(Pixels {
        width: size[0],
        height: size[1],
        rgba,
    })
}

pub(crate) fn model_palette(model: &[u8]) -> Result<&[u8]> {
    native!(be model; offset { start: 0, end: 4 });
    let tpl = lookup!(model[start..end] => "model palette exceeds source")?;
    (dol::u32(tpl, 0)? == 0x0020_af30).require("missing model TPL")?;
    Ok(tpl)
}

/// One TPL descriptor can supply hundreds of palette windows. Keep offsets
/// and dimensions on the borrowed entry, so every consumer addresses the same
/// image and palette, including when restoring just the top mip.
pub(crate) struct Texture<'a> {
    tpl: &'a [u8],
    descriptor: usize,
    entry: usize,
    pub size: [u32; 2],
    pub format: u32,
}

impl<'a> Texture<'a> {
    pub fn read(tpl: &'a [u8], index: usize) -> Result<Self> {
        native! { be tpl;
            check dol::u32(tpl, 0)? == 0x0020_af30, "invalid TPL header";
            count: offset @ 4 => index < count, "texture index exceeds TPL";
            table: offset @ 8;
            let entry = table + index * 8;
            descriptor: offset @ entry;
            wide { width: descriptor + 2, height: descriptor };
            format: u32 @ descriptor + 4;
        }
        Ok(Self {
            tpl,
            descriptor,
            entry,
            size: [width, height],
            format,
        })
    }

    /// The scene page selector is defined only for the two byte-indexed formats.
    pub fn capacity(&self) -> usize {
        match self.format {
            8 => 16,
            9 => 256,
            _ => 0,
        }
    }

    fn palette(&self) -> Result<usize> {
        Ok(dol::u32(self.tpl, self.entry + 4)? as usize)
    }

    pub fn entries(&self) -> Result<usize> {
        match self.palette()? {
            0 => Ok(0),
            header => Ok(dol::u16(self.tpl, header)? as usize),
        }
    }

    fn colors(&self, offset: usize, tail: bool) -> Result<Vec<[u8; 4]>> {
        if !matches!(self.format, 8..=10) {
            (offset == 0).require("unindexed texture has no palette windows")?;
            return Ok(Vec::new());
        }
        let tpl = self.tpl;
        let header = self.palette()?;
        native! { be tpl;
            check header != 0, "indexed texture has no palette";
            entries: index @ header => tail || offset < entries,
                "indexed texture palette window exceeds its table";
            kind: u32 @ header + 4;
            start: offset @ header + 8;
        }
        let capacity = if self.format == 10 {
            16384
        } else {
            self.capacity()
        };
        let end = if tail {
            let end = offset
                .checked_add(capacity)
                .context("indexed palette offset overflows")?;
            (end <= tpl.len().saturating_sub(start) / 2)
                .require("indexed palette window exceeds TPL bytes")?;
            end
        } else {
            entries.min(offset + capacity)
        };
        read_rows(offset..end, |i| {
            color16(kind, dol::u16(tpl, start + i * 2)?)
        })
    }

    pub fn base(&self) -> Result<Pixels> {
        Ok(self.pixels(0, false, false)?.remove(0))
    }

    pub fn pixels(&self, offset: usize, tail: bool, mips: bool) -> Result<Vec<Pixels>> {
        let [width, height] = self.size;
        ((1..=4096).contains(&width) && (1..=4096).contains(&height))
            .require("invalid texture dimensions")?;
        let palette = self.colors(offset, tail)?;
        let start = dol::u32(self.tpl, self.descriptor + 8)? as usize;
        let &[min, max] =
            le::chunk(self.tpl, self.descriptor + 33).context("missing texture LOD")?;
        let last = if mips && min != max {
            u32::from(max).min(width.max(height).ilog2())
        } else {
            0
        };
        let mut data = self.tpl.get(start..).context("truncated texture")?;
        resonance_formats::texture::read_mips(self.size, last as usize + 1, |_, size| {
            image(&mut data, size, self.format, &palette)
        })
    }

    pub fn sampler(&self) -> Result<Sampler> {
        let header = &self.tpl[self.descriptor..];
        native! { be header;
            u32 { u:12, v:16, min_filter:20, mag_filter:24 };
            bias: f32 @ 28;
            let lod = le::chunk(header,32).context("texture LOD is truncated")?;
        }
        let filter = |value| -> Result<Filter> {
            use Filter::*;
            let filters = [
                Nearest,
                Linear,
                NearestMipmapNearest,
                LinearMipmapNearest,
                NearestMipmapLinear,
                LinearMipmapLinear,
            ];
            lookup!(filters[value as usize] => "invalid texture filter {value}").copied()
        };
        let &[edge, min, max] = lod;
        let sampler = Sampler {
            wrap: [
                wrap(u, "invalid texture wrap")?,
                wrap(v, "invalid texture wrap")?,
            ],
            min_filter: filter(min_filter)?,
            mag_filter: filter(mag_filter)?,
            lod: TextureLod {
                bias,
                edge: edge != 0,
                min,
                max,
            },
        };
        sampler.validate()?;
        Ok(sampler)
    }
}
pub(super) fn wrap(value: u32, invalid: &str) -> Result<TextureWrap> {
    match value {
        0 => Ok(TextureWrap::Clamp),
        1 => Ok(TextureWrap::Repeat),
        2 => Ok(TextureWrap::Mirror),
        _ => bail!("{invalid} {value}"),
    }
}

pub(crate) use resonance_formats::texture::fingerprint as texture_key;

pub(crate) fn has_alpha(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] < 255)
}
