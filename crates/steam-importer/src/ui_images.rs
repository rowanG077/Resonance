//! UI categories share the same DDS decoder and final KTX2 writer.
use crate::{output, source::Source, texture};
use anyhow::{Context, Result};
use image::RgbaImage;
use resonance_content::font::UiTexture;
use std::path::Path;

pub(crate) fn read(source: &Source, name: &str) -> Result<RgbaImage> {
    let descriptor = texture::Descriptor::read(&source.require(name)?)
        .with_context(|| format!("UI image {name}"))?;
    let pixels = descriptor
        .decode(&source.require(&descriptor.payload)?)?
        .levels
        .remove(0);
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
    output::write(
        &output.join(path),
        &resonance_asset_writer::gpu::encode_rgba8(
            pixels.width(),
            pixels.height(),
            pixels.as_raw(),
        )?,
    )?;
    Ok(UiTexture {
        path: path.into(),
        width,
        height,
    })
}

pub(crate) fn cook(
    source: &Source,
    output: &Path,
    name: &str,
    path: &str,
    double_density: bool,
) -> Result<UiTexture> {
    let pixels = read(source, name)?;
    let size = if double_density {
        ((pixels.width() / 2).max(1), (pixels.height() / 2).max(1))
    } else {
        pixels.dimensions()
    };
    write_sized(output, path, &pixels, size)
}
