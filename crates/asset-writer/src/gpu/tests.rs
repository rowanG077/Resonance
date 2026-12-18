use super::*;
use crate::texture::Pixels;

#[test]
fn mips_without_zero_alpha_keep_the_ordinary_encoding() -> Result<()> {
    use texture_compressor::{Effort, Format as BcFormat, ImageView, Settings};
    let mut levels = [(128, 64), (64, 32), (32, 16)]
        .into_iter()
        .map(|(width, height)| Pixels {
            width,
            height,
            rgba: (0..width * height)
                .flat_map(|i| {
                    [
                        (i * 37) as u8,
                        (i * 71 + 19) as u8,
                        (i * 13 + 23) as u8,
                        if i / width < height / 2 {
                            255
                        } else {
                            (i % 254 + 1) as u8
                        },
                    ]
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    for transparent_mip in [false, true] {
        if transparent_mip {
            for pixel in levels[1].rgba.as_chunks_mut::<4>().0.iter_mut().step_by(3) {
                pixel[3] = 0;
            }
        }
        let actual = encode(&levels)?;
        for (index, (source, actual)) in levels
            .iter()
            .zip(Reader::new(actual.as_slice())?.levels())
            .enumerate()
        {
            if transparent_mip && index == 1 {
                continue;
            }
            let expected = texture_compressor::encode(
                ImageView::rgba8(
                    &source.rgba,
                    source.width,
                    source.height,
                    source.width as usize * 4,
                )?,
                &Settings::new(BcFormat::Bc7, Effort::Quality),
            )?;
            assert_eq!(actual.data, expected, "mip {index}");
        }
    }
    Ok(())
}

#[test]
fn bc7_keeps_zero_alpha_and_fully_opaque_textures_in_every_mip() -> Result<()> {
    let mut levels = [(64, 64), (32, 32), (16, 16), (8, 8), (4, 4), (2, 2), (1, 1)]
        .into_iter()
        .map(|(width, height)| Pixels {
            width,
            height,
            rgba: (0..width * height)
                .flat_map(|i| {
                    // Invisible RGB still affects the encoder's shared endpoints.
                    // Include flat transparent blocks, cutouts, and soft edges.
                    let alpha = match (i / 16) % 3 {
                        0 => 0,
                        1 => {
                            if i % 3 == 0 {
                                0
                            } else {
                                255
                            }
                        }
                        _ => [0, 1, 4, 31, 100, 170, 254, 255][i as usize % 8],
                    };
                    [
                        (i * 37) as u8,
                        (i * 71 + 19) as u8,
                        (i * 13 + 23) as u8,
                        alpha,
                    ]
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    for opaque in [false, true] {
        if opaque {
            for level in &mut levels {
                for pixel in level.rgba.as_chunks_mut::<4>().0 {
                    pixel[3] = 255;
                }
            }
        }
        let encoded = encode(&levels)?;
        assert!(is_native_compressed(&encoded)?);
        for (source, decoded) in levels.iter().zip(crate::texture::ktx2(&encoded)?) {
            for (pixel, (expected, actual)) in source
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .zip(decoded.rgba.as_chunks::<4>().0)
                .enumerate()
            {
                if expected[3] == 0 || opaque {
                    assert_eq!(
                        actual[3], expected[3],
                        "{}x{}, pixel {pixel}: alpha endpoint changed",
                        source.width, source.height
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn native_bc7_keeps_authored_mips_and_rgba_fallback() -> Result<()> {
    // Distinct quadrants per level expose a swapped axis or a wrong crop.
    let levels = [(12, 8), (6, 4), (3, 2), (1, 1)]
        .into_iter()
        .enumerate()
        .map(|(level, (width, height))| Pixels {
            width,
            height,
            rgba: (0..height)
                .flat_map(|y| {
                    (0..width).flat_map(move |x| {
                        let right = u8::from(x * 2 >= width);
                        let lower = u8::from(y * 2 >= height);
                        [
                            right * 200,
                            lower * 200,
                            level as u8 * 60,
                            255 - lower * 255,
                        ]
                    })
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    let bytes = encode(&levels)?;
    let reader = Reader::new(bytes.as_slice())?;
    assert_eq!(reader.header().format, Some(Format::BC7_UNORM_BLOCK));
    assert_eq!(reader.header().level_count, 4);
    let decoded = crate::texture::ktx2(&bytes)?;
    for (decoded, level) in decoded.iter().zip(&levels) {
        assert_eq!((decoded.width, decoded.height), (level.width, level.height));
        for (pixel, (actual, expected)) in decoded
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(level.rgba.as_chunks::<4>().0)
            .enumerate()
        {
            for (channel, (&actual, &value)) in actual.iter().zip(expected).enumerate() {
                // Bound visible color error and alpha independently; hidden
                // RGB does not contribute to this visual error bound.
                if channel == 3 || expected[3] != 0 {
                    assert!(
                        actual.abs_diff(value) <= 8,
                        "{}x{} pixel {pixel}, channel {channel}: {actual} != {value}; expected {expected:?}",
                        level.width,
                        level.height
                    );
                }
            }
        }
    }
    let rgba = rgba8(&bytes)?;
    let pixels = decoded
        .iter()
        .map(|level| level.rgba.as_slice())
        .collect::<Vec<_>>();
    assert_eq!(rgba, crate::ktx2::encode_raw_levels(12, 8, &pixels)?);
    assert_eq!(crate::texture::ktx2(&rgba)?, decoded);
    let srgb = crate::ktx2::with_transfer(bytes, true)?;
    assert_eq!(
        Reader::new(srgb.as_slice())?.header().format,
        Some(Format::BC7_SRGB_BLOCK)
    );
    let rgba = rgba8(&srgb)?;
    let header = Reader::new(rgba.as_slice())?.header();
    assert_eq!(header.format, Some(Format::R8G8B8A8_SRGB));
    assert_eq!(
        (header.pixel_width, header.pixel_height, header.level_count),
        (12, 8, 4)
    );
    assert_eq!(crate::texture::ktx2(&rgba)?, decoded);
    Ok(())
}

#[test]
fn partial_blocks_preserve_dimensions_and_keep_padding_and_wrap_explicit() -> Result<()> {
    let (width, height) = (6u32, 5u32);
    let mut rgba = (0..width * height * 4)
        .map(|i| (i * 37 % 251) as u8 | 1)
        .collect::<Vec<_>>();
    rgba[3] = 0;
    rgba[7] = 255;
    let source = |x: u32, y: u32| &rgba[((y * width + x) * 4) as usize..][..4];
    let original = Pixels {
        width,
        height,
        rgba: rgba.clone(),
    };
    let encoded = encode_rgba8(width, height, &rgba)?;
    assert!(is_native_compressed(&encoded)?);
    assert_eq!(crate::texture::ktx2(&encoded)?[0].rgba[3], 0);
    let levels = vec![
        original.clone(),
        Pixels {
            width: 3,
            height: 2,
            rgba: [12, 34, 56, 0, 78, 90, 123, 255, 45, 67, 89, 127].repeat(2),
        },
        Pixels {
            width: 1,
            height: 1,
            rgba: vec![245, 123, 17, 1],
        },
    ];
    let encoded = encode(&levels)?;
    let header = Reader::new(encoded.as_slice())?.header();
    assert_eq!(
        (header.pixel_width, header.pixel_height, header.level_count),
        (6, 5, 3)
    );
    assert_eq!(header.format, Some(Format::BC7_UNORM_BLOCK));
    let decoded = crate::texture::ktx2(&encoded)?;
    for (source, decoded) in levels.iter().zip(&decoded) {
        assert_eq!(
            (source.width, source.height),
            (decoded.width, decoded.height)
        );
    }
    let srgb = crate::ktx2::with_transfer(encoded, true)?;
    assert_eq!(
        Reader::new(srgb.as_slice())?.header().format,
        Some(Format::BC7_SRGB_BLOCK)
    );
    assert_eq!(crate::texture::ktx2(&srgb)?, decoded);
    let pixel = |pixels: &Pixels, x: u32, y: u32| {
        pixels.rgba[((y * pixels.width + x) * 4) as usize..][..4].to_vec()
    };

    let mut padded = original.clone();
    padded.pad_to_blocks();
    assert_eq!((padded.width, padded.height), (8, 8));
    for (x, y) in (0..8).flat_map(|y| (0..8).map(move |x| (x, y))) {
        let edge = source(x.min(width - 1), y.min(height - 1));
        let outside = x >= width || y >= height;
        assert_eq!(pixel(&padded, x, y)[..3], edge[..3]);
        assert_eq!(pixel(&padded, x, y)[3], if outside { 0 } else { edge[3] });
    }

    // Width 6 masks with 5 (columns 0, 1, 4, 5); height 5 masks with 4 (rows 0
    // and 4), each over the next power of two. An axis that clamps is kept.
    let wrapped = crate::texture::console_wrapped(std::slice::from_ref(&original), [true, true]);
    assert_eq!((wrapped[0].width, wrapped[0].height), (8, 8));
    for (x, y) in (0..8).flat_map(|y| (0..8).map(move |x| (x, y))) {
        assert_eq!(pixel(&wrapped[0], x, y), source(x & 5, y & 4));
    }
    let kept = crate::texture::console_wrapped(std::slice::from_ref(&original), [true, false]);
    assert_eq!((kept[0].width, kept[0].height), (8, 5));
    assert!(
        is_native_compressed(&encode(&[padded])?)? && is_native_compressed(&encode(&wrapped)?)?
    );
    Ok(())
}
