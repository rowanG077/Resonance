//! Single 2D DDS images and their authored mip levels, without color conversion.
use super::*;

pub fn decode(bytes: &[u8]) -> Result<Vec<Pixels>> {
    let word = |at| -> Result<u32> {
        Ok(u32::from_le_bytes(
            bytes
                .get(at..at + 4)
                .context("truncated DDS header")?
                .try_into()?,
        ))
    };
    ensure!(
        bytes.len() <= MAX_BYTES && bytes.get(..4) == Some(b"DDS "),
        "expected bounded DDS image"
    );
    ensure!(
        word(4)? == 124 && word(76)? == 32,
        "invalid DDS header size"
    );
    let (width, height) = (word(16)?, word(12)?);
    byte_count(width, height)?;
    ensure!(
        word(24)? <= 1 && word(112)? == 0,
        "DDS arrays, volumes and cube maps are unsupported"
    );
    let count = word(28)?.max(1);
    ensure!(count <= width.max(height).ilog2() + 1, "too many DDS mips");
    let fourcc = word(84)?;
    let (mut at, format, opaque) = if fourcc == u32::from_le_bytes(*b"DX10") {
        ensure!(
            word(132)? == 3 && word(136)? & 4 == 0 && word(140)? == 1,
            "expected one 2D DDS image"
        );
        let opaque = match word(144)? {
            0 | 1 => false,
            3 => true, // DDS_ALPHA_MODE_OPAQUE
            mode => anyhow::bail!("unsupported DDS alpha mode {mode}"),
        };
        (148, word(128)?, opaque)
    } else {
        let format = match &fourcc.to_le_bytes() {
            b"DXT1" => 71,
            b"DXT3" => 74,
            b"DXT5" => 77,
            _ if fourcc == 0 && word(88)? == 32 => {
                match [word(92)?, word(96)?, word(100)?, word(104)?] {
                    [0xff, 0xff00, 0xff0000, 0xff000000] => 28,
                    [0xff0000, 0xff00, 0xff, 0xff000000] => 87,
                    _ => anyhow::bail!("expected RGBA8 or BGRA8 DDS channels"),
                }
            }
            _ => anyhow::bail!("unsupported DDS pixel format"),
        };
        (128, format, false)
    };
    type Decoder = fn(&[u8], &mut [u8], usize);
    let codec: Option<(usize, Decoder)> = match format {
        28 | 29 | 87 | 91 => None,
        71 | 72 => Some((8, bcdec_rs::bc1)),
        74 | 75 => Some((16, bcdec_rs::bc2)),
        77 | 78 => Some((16, bcdec_rs::bc3)),
        98 | 99 => Some((16, bcdec_rs::bc7)),
        _ => anyhow::bail!("unsupported DDS format {format}"),
    };
    if codec.is_none() {
        ensure!(
            word(8)? & 8 == 0 || word(20)? == width * 4,
            "DDS rows must be tightly packed"
        );
    }
    let mut levels = Vec::new();
    let mut total = 0;
    for index in 0..count as usize {
        let [w, h] = mip(width, height, index);
        let size = byte_count(w, h)?;
        let length = codec.map_or(size, |(block, _)| {
            (w.div_ceil(4) * h.div_ceil(4)) as usize * block
        });
        let payload = bytes.get(at..at + length).context("truncated DDS mip")?;
        at += length;
        total += size;
        ensure!(total <= MAX_BYTES, "DDS mip chain exceeds decoded budget");
        let mut rgba = match codec {
            Some((block, decode)) => decode_blocks(w, h, payload, block, decode)?,
            None => payload.to_vec(),
        };
        if matches!(format, 87 | 91) {
            for pixel in rgba.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
        }
        if opaque {
            for pixel in rgba.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
        }
        levels.push(Pixels {
            width: w,
            height: h,
            rgba,
        });
    }
    ensure!(at == bytes.len(), "unexpected trailing DDS bytes");
    validate_levels(&levels)?;
    Ok(levels)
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
