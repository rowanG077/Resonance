//! Dimension-preserving texture cooking, and RGBA decoding for GPUs without BC7.
use crate::ktx2::{BC7, RGBA, profile};
use anyhow::Result;
use ktx2::{Format, Reader};

#[cfg(feature = "encode")]
mod cache;
#[cfg(all(test, feature = "encode"))]
mod tests;

/// Whether a library texture stores BC7 blocks rather than RGBA8 pixels.
pub fn is_native_compressed(bytes: &[u8]) -> Result<bool> {
    let format = Reader::new(bytes)?.header().format;
    let Some((storage, _)) = profile(format) else {
        anyhow::bail!("textures must be BC7 or RGBA8, not {format:?}");
    };
    Ok(storage == BC7)
}

/// GPU format after accounting for the adapter's BC7 support and block alignment.
pub fn upload_format(bytes: &[u8], supports_bc7: bool) -> Result<Format> {
    let size = crate::texture::dimensions(bytes)?;
    let format = Reader::new(bytes)?.header().format;
    let Some((storage, transfer)) = profile(format) else {
        anyhow::bail!("unsupported library texture format {format:?}")
    };
    let aligned = size.iter().all(|n| n.is_multiple_of(4));
    let target = if supports_bc7 && aligned {
        storage
    } else {
        RGBA
    };
    Ok(target[transfer])
}

/// Encode directly from final RGBA pixels, without intermediate image files.
#[cfg(feature = "encode")]
pub fn encode_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    encode(&[crate::texture::Pixels::new(width, height, rgba.to_vec())])
}

/// Encode each authored mip as BC7, including partial blocks at the image edges.
#[cfg(feature = "encode")]
pub fn encode(levels: &[crate::texture::Pixels]) -> Result<Vec<u8>> {
    crate::texture::validate_levels(levels)?;
    // Encoded blocks plus container metadata; cached storage stays bounded.
    let bytes = levels
        .iter()
        .map(|level| {
            (level.width.div_ceil(4) * level.height.div_ceil(4)) as usize * crate::ktx2::BLOCK_BYTES
        })
        .sum::<usize>()
        + 1024;
    cache::get(crate::texture::fingerprint(levels), bytes, || {
        encode_uncached(levels)
    })
}

#[cfg(feature = "encode")]
fn encode_uncached(levels: &[crate::texture::Pixels]) -> Result<Vec<u8>> {
    use texture_compressor::{AlphaPolicy, Effort, Format, ImageView, Settings};
    let mut blocks = Vec::with_capacity(levels.len());
    for level in levels {
        let mut settings = Settings::new(Format::Bc7, Effort::Quality);
        if level.rgba.chunks_exact(4).any(|pixel| pixel[3] == 0) {
            settings = settings.with_alpha(AlphaPolicy::PreserveZeroAlpha);
        }
        let (w, h) = (level.width, level.height);
        // The encoder repeats edge pixels for partial mip blocks.
        let image = ImageView::rgba8(&level.rgba, w, h, w as usize * 4)?;
        blocks.push(texture_compressor::encode(image, &settings)?);
    }
    let refs = blocks.iter().map(Vec::as_slice).collect::<Vec<_>>();
    Ok(crate::ktx2::encode_bc7(
        levels[0].width,
        levels[0].height,
        &refs,
    )?)
}

/// Expand for an adapter without BC7, preserving the stored transfer function.
pub fn rgba8(bytes: &[u8]) -> Result<Vec<u8>> {
    let (levels, format) = crate::texture::decoded(bytes)?;
    let [width, height] = levels[0].size();
    let pixels = crate::texture::payloads(&levels);
    Ok(crate::ktx2::encode(width, height, &pixels, format, None)?)
}
