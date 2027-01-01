//! Checked 2D DDS images. All authored extents must exist before a caller
//! can expand a single pixel, including readers that only need the base image.
use super::*;

pub fn decode(bytes: &[u8]) -> Result<Vec<Pixels>> {
    Ok(read(bytes, None)?.collect())
}

/// Steam TOTEXP_P stores a length-prefixed legacy surface. Its RGB565 expansion
/// and interpolation differ from those of the general-purpose DDS codecs.
pub fn steam(
    bytes: &[u8],
    expected: [u32; 2],
) -> Result<impl ExactSizeIterator<Item = Pixels> + '_> {
    let (length, image) = bytes.split_first_chunk().context("truncated Steam word")?;
    ensure!(
        u32::from_le_bytes(*length) as usize == image.len(),
        "Steam DDS length mismatch"
    );
    read(image, Some(expected))
}

fn read(
    bytes: &[u8],
    descriptor: Option<[u32; 2]>,
) -> Result<impl ExactSizeIterator<Item = Pixels> + '_> {
    ensure!(
        bytes.len() <= MAX_BYTES && bytes.starts_with(b"DDS "),
        "expected bounded DDS image"
    );
    let (header, mut data) = bytes
        .split_first_chunk::<128>()
        .context("truncated DDS header")?;
    let word = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    ensure!(word(4) == 124 && word(76) == 32, "invalid DDS header size");
    let (flags, width, height, count) = (word(8), word(16), word(12), word(28));
    ensure!(
        word(24) <= 1 && word(112) == 0,
        "DDS arrays, volumes and cube maps are unsupported"
    );
    let steam = descriptor.is_some();
    if steam {
        ensure!(flags & 0x1007 == 0x1007, "missing DDS texture fields");
        ensure!(
            word(24) == 0 && word(116) == 0 && word(120) == 0 && flags & 0x800000 == 0,
            "unsupported DDS volume, cube or complex surface"
        );
        ensure!(word(108) & 0x1000 != 0, "DDS is not a texture");
        ensure!(
            word(80) == 4 && header[88..108] == [0; 20],
            "unsupported DDS pixel format"
        );
        if flags & 0x20000 != 0 {
            ensure!(count != 0, "DDS mip count is zero");
        } else {
            ensure!(count <= 1, "DDS mip count has no flag");
        }
    }

    let mut opaque = false;
    let format = match &header[84..88] {
        b"DXT1" => 71,
        b"DXT3" => 74,
        b"DXT5" => 77,
        other if steam => anyhow::bail!("unsupported DDS compression {other:?}"),
        b"DX10" => {
            let (dx, rest) = data
                .split_first_chunk::<20>()
                .context("truncated DDS header")?;
            data = rest;
            let fields = dx.as_chunks::<4>().0;
            let [format, dimension, flags, layers, alpha] =
                std::array::from_fn(|i| u32::from_le_bytes(fields[i]));
            ensure!(
                dimension == 3 && flags & 4 == 0 && layers == 1,
                "expected one 2D DDS image"
            );
            opaque = match alpha {
                0 | 1 => false,
                3 => true,
                mode => anyhow::bail!("unsupported DDS alpha mode {mode}"),
            };
            format
        }
        _ if word(84) == 0 && word(88) == 32 => match [word(92), word(96), word(100), word(104)] {
            [0xff, 0xff00, 0xff0000, 0xff000000] => 28,
            [0xff0000, 0xff00, 0xff, 0xff000000] => 87,
            _ => anyhow::bail!("expected RGBA8 or BGRA8 DDS channels"),
        },
        _ => anyhow::bail!("unsupported DDS pixel format"),
    };
    let codec = match format {
        28 | 29 | 87 | 91 => Codec::Rgba,
        71 | 72 => Codec::Blocks(8, if steam { block::bc1 } else { bcdec_rs::bc1 }),
        74 | 75 => Codec::Blocks(16, if steam { block::bc2 } else { bcdec_rs::bc2 }),
        77 | 78 => Codec::Blocks(16, if steam { block::bc3 } else { bcdec_rs::bc3 }),
        98 | 99 => Codec::BC7,
        _ => anyhow::bail!("unsupported DDS format {format}"),
    };
    let ranges: Vec<_> = read_mips([width, height], count.max(1) as usize, |index, size| {
        let length = codec.size(size);
        if index == 0 {
            if matches!(codec, Codec::Rgba) {
                ensure!(
                    flags & 8 == 0 || word(20) == width * 4,
                    "DDS rows must be tightly packed"
                );
            } else if steam && flags & 0x80000 != 0 {
                ensure!(
                    word(20) as usize == length,
                    "incorrect DDS base level length"
                );
            }
        }
        let (payload, rest) = data.split_at_checked(length).context("truncated DDS mip")?;
        data = rest;
        Ok((size, payload))
    })?;
    ensure!(data.is_empty(), "unexpected trailing DDS bytes");
    if let Some(size) = descriptor {
        ensure!(
            size == [width, height],
            "Steam texture descriptor and DDS dimensions differ"
        );
    }
    let bgra = matches!(format, 87 | 91);
    Ok(ranges.into_iter().map(move |(size, payload)| {
        let mut level = codec.decode(size, Cow::Borrowed(payload));
        if opaque || bgra {
            for pixel in level.rgba.as_chunks_mut::<4>().0 {
                if bgra {
                    pixel.swap(0, 2);
                }
                if opaque {
                    pixel[3] = 255;
                }
            }
        }
        level
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_bgra_mips_preserve_channels_and_transparent_pixels() -> Result<()> {
        let mut bytes = vec![0; 128];
        bytes[..4].copy_from_slice(b"DDS ");
        for (at, value) in [
            (4, 124u32),
            (12, 2),
            (16, 2),
            (28, 2),
            (76, 32),
            (88, 32),
            (92, 0xff0000),
            (96, 0xff00),
            (100, 0xff),
            (104, 0xff000000),
        ] {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes.extend(0..20);
        bytes[131] = 0;
        let levels = decode(&bytes)?;
        assert_eq!(levels.len(), 2);
        assert_eq!([levels[1].width, levels[1].height], [1, 1]);
        assert_eq!(
            levels[0].rgba,
            [2, 1, 0, 0, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15]
        );
        assert_eq!(levels[1].rgba, [18, 17, 16, 19]);
        assert_eq!(
            ktx2(&crate::ktx2::encode_levels(
                2,
                2,
                &[&levels[0].rgba, &levels[1].rgba]
            )?)?,
            levels
        );
        bytes.pop();
        assert!(decode(&bytes).is_err());
        Ok(())
    }
}
