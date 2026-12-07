use super::*;
use crate::texture::{Pixels, ktx2 as decode, payloads};

/// Author every level independently so accidental mip regeneration is visible.
fn chain(
    width: u32,
    height: u32,
    count: usize,
    pixel: impl Fn(u32, u32, u32, u32) -> [u8; 4],
) -> Vec<Pixels> {
    (0..count)
        .map(|level| {
            let w = (width >> level).max(1);
            let h = (height >> level).max(1);
            let bytes = (0..w * h)
                .flat_map(|i| pixel(w, h, level as u32, i))
                .collect();
            Pixels::new(w, h, bytes)
        })
        .collect()
}

fn color(i: u32, alpha: u8) -> [u8; 4] {
    [
        (i * 37) as u8,
        (i * 71 + 19) as u8,
        (i * 13 + 23) as u8,
        alpha,
    ]
}

fn verify_pixels(source: &[Pixels], decoded: &[Pixels], check: impl Fn([u8; 4], [u8; 4]) -> bool) {
    assert_eq!(source.len(), decoded.len());
    for (level, (input, output)) in source.iter().zip(decoded).enumerate() {
        assert_eq!(input.size(), output.size());
        fn pixels(image: &Pixels) -> &[[u8; 4]] {
            image.rgba.as_chunks::<4>().0
        }
        for (index, (&expected, &actual)) in pixels(input).iter().zip(pixels(output)).enumerate() {
            assert!(
                check(expected, actual),
                "mip {level} pixel {index}: {actual:?} != {expected:?}"
            );
        }
    }
}

fn header(bytes: &[u8], format: Format, size: [u32; 3]) -> Result<()> {
    let h = Reader::new(bytes)?.header();
    assert_eq!(h.format, Some(format));
    assert_eq!([h.pixel_width, h.pixel_height, h.level_count], size);
    Ok(())
}

#[test]
fn mips_without_zero_alpha_keep_the_ordinary_encoding() -> Result<()> {
    use texture_compressor::{Effort, Format as BcFormat, ImageView, Settings};
    let mut levels = chain(128, 64, 3, |w, h, _, i| {
        color(
            i,
            if i / w < h / 2 {
                255
            } else {
                (i % 254 + 1) as u8
            },
        )
    });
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
    // Invisible RGB still affects the encoder's shared endpoints.
    // Include flat transparent blocks, cutouts, and soft edges.
    let mut levels = chain(64, 64, 7, |_, _, _, i| {
        let alpha = match (i / 16) % 3 {
            0 => 0,
            1 => u8::from(i % 3 != 0) * 255,
            _ => [0, 1, 4, 31, 100, 170, 254, 255][i as usize % 8],
        };
        color(i, alpha)
    });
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
        verify_pixels(&levels, &decode(&encoded)?, |source, actual| {
            (!opaque && source[3] != 0) || source[3] == actual[3]
        });
    }
    Ok(())
}

#[test]
fn native_bc7_keeps_authored_mips_and_rgba_fallback() -> Result<()> {
    // Distinct quadrants per level expose a swapped axis or a wrong crop.
    let levels = chain(12, 8, 4, |w, h, level, i| {
        let right = u8::from(i % w * 2 >= w);
        let lower = u8::from(i / w * 2 >= h);
        [
            right * 200,
            lower * 200,
            level as u8 * 60,
            255 - lower * 255,
        ]
    });
    let bytes = encode(&levels)?;
    header(&bytes, Format::BC7_UNORM_BLOCK, [12, 8, 4])?;
    let decoded = decode(&bytes)?;
    verify_pixels(&levels, &decoded, |expected, actual| {
        // Hidden RGB does not contribute to the visible color error bound.
        (0..4).all(|c| (c != 3 && expected[3] == 0) || actual[c].abs_diff(expected[c]) <= 8)
    });
    let rgba = rgba8(&bytes)?;
    assert_eq!(
        rgba,
        crate::ktx2::encode_raw_levels(12, 8, &payloads(&decoded))?
    );
    assert_eq!(decode(&rgba)?, decoded);
    let srgb = crate::ktx2::with_transfer(bytes, true)?;
    header(&srgb, Format::BC7_SRGB_BLOCK, [12, 8, 4])?;
    let rgba = rgba8(&srgb)?;
    header(&rgba, Format::R8G8B8A8_SRGB, [12, 8, 4])?;
    assert_eq!(decode(&rgba)?, decoded);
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
    let original = Pixels::new(width, height, rgba.clone());
    let encoded = encode_rgba8(width, height, &rgba)?;
    assert!(is_native_compressed(&encoded)?);
    assert_eq!(decode(&encoded)?[0].rgba[3], 0);
    let levels = vec![
        original.clone(),
        Pixels::new(
            3,
            2,
            [12, 34, 56, 0, 78, 90, 123, 255, 45, 67, 89, 127].repeat(2),
        ),
        Pixels::new(1, 1, vec![245, 123, 17, 1]),
    ];
    let encoded = encode(&levels)?;
    header(&encoded, Format::BC7_UNORM_BLOCK, [6, 5, 3])?;
    let decoded = decode(&encoded)?;
    assert_eq!(
        levels.iter().map(Pixels::size).collect::<Vec<_>>(),
        decoded.iter().map(Pixels::size).collect::<Vec<_>>()
    );
    let srgb = crate::ktx2::with_transfer(encoded, true)?;
    header(&srgb, Format::BC7_SRGB_BLOCK, [6, 5, 3])?;
    assert_eq!(decode(&srgb)?, decoded);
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
