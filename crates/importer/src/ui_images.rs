//! UI categories share the same DDS decoder and final KTX2 writer.
use crate::prelude::*;
use crate::texture;
use image::RgbaImage;
use resonance_content::font::UiTexture;

pub(crate) fn read(source: &Source, name: &str) -> Result<RgbaImage> {
    let pixels = texture::base(source, name)?;
    RgbaImage::from_raw(pixels.width, pixels.height, pixels.rgba)
        .context("invalid UI image dimensions")
}

pub(crate) fn write(output: &Path, path: &str, pixels: &RgbaImage) -> Result<UiTexture> {
    write_sized(output, path, pixels, pixels.dimensions())
}

/// The document measures layout and UVs in authored units. Store the full bitmap.
pub(crate) fn write_sized(
    output: &Path,
    path: &str,
    pixels: &RgbaImage,
    (width, height): (u32, u32),
) -> Result<UiTexture> {
    output.save_bytes(
        path,
        &resonance_formats::gpu::encode_rgba8(pixels.width(), pixels.height(), pixels.as_raw())?,
    )?;
    Ok(UiTexture {
        path: path.into(),
        width,
        height,
    })
}

pub(crate) fn cook(
    job: Import<'_>,
    name: &str,
    path: &str,
    double_density: bool,
) -> Result<UiTexture> {
    let pixels = read(job.source, name)?;
    let size = if double_density {
        ((pixels.width() / 2).max(1), (pixels.height() / 2).max(1))
    } else {
        pixels.dimensions()
    };
    write_sized(job.output, path, &pixels, size)
}
