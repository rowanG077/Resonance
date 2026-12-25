//! Restore the missing scenery masks while keeping Steam geometry and materials.
use crate::{compression, field_core, output, world_texture};
use anyhow::{Context, Result};
use resonance_asset_writer::{ktx2, texture};
use std::path::Path;

pub(super) fn install(source: &mut super::Disc, assets: &Path, output: &Path) -> Result<usize> {
    let mut count = 0;
    // Steam exchanges the two stages and their UVs together. The original
    // second mask fits the first stage directly, with the same repeat mode.
    // The four Tower variants have byte-identical mask data.
    for (map, section, part, slot, fields) in [
        ("MAP/ela_d02.bin", 0, 0, 0, &[149, 150, 535, 536][..]),
        ("MAP/elc_d16.bin", 0, 0, 0, &[184]),
        ("MAP/iwa_d00.bin", 0, 0, 7, &[347]),
        ("MAP/exd_d00.bin", 10, 1, 0, &[524]),
    ] {
        let archive = compression::cabinet(&source.read(map)?)?;
        let model = field_core::optional_section(&archive, section)?.context("missing scenery")?;
        let bytes = super::lossless_texture(world_texture::model_palette(model)?, slot)?;
        for &id in fields {
            let name = field_core::field_name(id);
            let path = format!("fields/{name}/textures/part-{part}-texture-{slot}.ktx2");
            let steam = texture::ktx2(&output::read(&assets.join(&path))?)?;
            if steam[0].rgba.iter().all(|&byte| byte == 255) {
                output::write(&output.join(path), &bytes)?;
                count += 1;
            }
        }
    }
    restore_bridge_alpha(source, assets, output)?;
    Ok(count + 1)
}

// Steam's higher-resolution Tethe'alla Bridge backdrop lost the cutouts
// above the trees and mountains. Its three mip levels align at 4×, 2× and
// 1× the original binary mask. Preserve every RGB sample at every level.
fn restore_bridge_alpha(source: &mut super::Disc, assets: &Path, output: &Path) -> Result<()> {
    let archive = compression::cabinet(&source.read("MAP/bri_d01.bin")?)?;
    let model = field_core::optional_section(&archive, 0)?.context("missing bridge scenery")?;
    let mask = world_texture::tpl_base_image(world_texture::model_palette(model)?, 8)?;
    let name = field_core::field_name(76);
    let path = format!("fields/{name}/textures/part-0-texture-8.ktx2");
    let mut levels = texture::ktx2(&output::read(&assets.join(&path))?)?;
    for level in &mut levels {
        let width = level.width as usize;
        let height = level.height as usize;
        for (index, pixel) in level.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = index % width * mask.width as usize / width;
            let y = index / width * mask.height as usize / height;
            pixel[3] = mask.rgba[(y * mask.width as usize + x) * 4 + 3];
        }
    }
    let pixels = levels
        .iter()
        .map(|level| level.rgba.as_slice())
        .collect::<Vec<_>>();
    let bytes = ktx2::encode_levels(levels[0].width, levels[0].height, &pixels)?;
    output::write(&output.join(path), &bytes)
}
