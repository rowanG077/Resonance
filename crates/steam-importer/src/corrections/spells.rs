//! Recover empty additive sprites from the player's Steam battle sheets.
use crate::{source::Source, ui_images};
use anyhow::{Context, Result, ensure};
use image::{GenericImage, RgbaImage, imageops::crop_imm};
use resonance_asset_writer::{ktx2, texture};
use resonance_content::battle_effect::{EffectImage, document::Definition};
use resonance_importer::{
    authoring::{read_document, read_json},
    output,
};
use std::path::Path;

// Page numbers depend on which images the importer could share.
fn page<'a>(bank: &'a Definition, name: &str) -> Result<&'a EffectImage> {
    let index = bank
        .template_names
        .iter()
        .position(|key| key == name)
        .with_context(|| format!("missing particle {name}"))?;
    let particle = &bank.templates[index];
    let texture = particle.particle_visual()?.texture;
    let slot = texture.slot().context("missing particle texture")?;
    let atlas = bank
        .artwork
        .as_ref()
        .and_then(|art| art.textures.get(&slot)?.first())
        .context("missing spell artwork")?;
    let palette = particle.template()?.state.palettes[0];
    let image = atlas.palette_image(texture.palette_set(), palette)?;
    Ok(&atlas.images[image])
}

pub(super) fn cook(source: &Source, output: &Path) -> Result<()> {
    let fairy = ui_images::read(source, "BTLmagic_079_pic000_pic000.totexb_d")?;
    ensure!(
        fairy.dimensions() == (256, 256),
        "unexpected Fairy Circle sheet"
    );
    let crystals = ui_images::read(source, "BTLmagic_044_pic000_pic000.totexb_d")?;
    ensure!(
        crystals.dimensions() == (256, 288),
        "unexpected Anti-Magic sheet"
    );
    // Include each sprite's one-pixel filtering border.
    let flash = crop_imm(&fairy, 0, 128, 128, 128).to_image();
    let burst = starburst(source, flash.clone())?;
    for (scene, name, sprite) in [
        // Both rings share a page. Their strip lies 32 pixels to the left.
        (
            "fairy-circle-0279",
            "additive-billboard-ring",
            &crop_imm(&fairy, 0, 64, 8, 32).to_image(),
        ),
        // The same healing star used by Nurse lies one cell above the target.
        (
            "fairy-circle-0279",
            "additive-orbit-2",
            &crop_imm(&fairy, 192, 0, 64, 64).to_image(),
        ),
        // Time Stop's flash runs off its sheet. Fairy Circle and Sacred Light
        // use an identical flash at those coordinates in the same burst.
        ("time-stop-0266", "additive-billboard-quad-3", &flash),
        // Anti-Magic uses the same eight random cells, orbit and fade.
        // Keep Permaguard's own motion and selection of the blue crystals.
        (
            "permaguard-0250",
            "additive-orbit",
            &crop_imm(&crystals, 0, 32, 256, 32).to_image(),
        ),
        ("summon-fire-0284", "additive-billboard-quad-3", &burst),
        ("pow-blade-0301", "additive-billboard-quad-4", &burst),
        ("pow-devastation-0312", "additive-billboard-quad-4", &burst),
        ("pow-spear-0314", "additive-billboard-quad-4", &burst),
    ] {
        let bank = read_json(output, &format!("battle/scenes/{scene}/effects.jsonc"))?;
        let image = resonance_importer::media::read(output, &page(&bank, name)?.path)?;
        let mut levels = texture::ktx2(&read_document(output, image.source.as_str())?)?;
        let pixels = levels.remove(0);
        let region = image
            .region()
            .unwrap_or([0, 0, pixels.width, pixels.height]);
        let [x, y, w, h] = region;
        // Summon Fire has coverage but no RGB. The other pages lack alpha.
        if (w, h) == sprite.dimensions()
            && texture::rgba_region([pixels.width, pixels.height], &pixels.rgba, region)?
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| matches!(p, [_, _, _, 0] | [0, 0, 0, _]))
        {
            let mut sheet = RgbaImage::from_raw(pixels.width, pixels.height, pixels.rgba)
                .context("invalid sprite sheet")?;
            sheet.copy_from(sprite, x, y)?;
            output::write(
                &output.join(image.source.as_str()),
                &ktx2::encode_rgba8(sheet.width(), sheet.height(), sheet.as_raw())?,
            )?;
        }
    }
    Ok(())
}

// Summon Fire retains the exact mask of Fairy Circle's flash. The Pow
// attacks use the same emitter. Take the hue from that flash and recover
// the narrower rays from a second Steam sheet with the original silhouette.
fn starburst(source: &Source, mut flash: RgbaImage) -> Result<RgbaImage> {
    let rays = ui_images::read(source, "be16_pic002_pic000.totexb_d")?;
    ensure!(
        rays.dimensions() == (512, 272),
        "unexpected starburst sheet"
    );
    for (x, y, pixel) in flash.enumerate_pixels_mut() {
        // The coverage ramp starts at 48 and wraps in the bright core.
        // Approximate that small region with a smooth falloff from center.
        let dx = (2 * x + 1).abs_diff(128);
        let dy = (2 * y + 1).abs_diff(128);
        let core = 255u32.saturating_sub((dx * dx + dy * dy) / 8) as u8;
        let alpha = rays[(x, y + 64)][3].saturating_sub(48).max(core);
        let [r, g, b, _] = pixel.0;
        let peak = u16::from(r.max(g).max(b).max(1));
        let [r, g, b] = [r, g, b].map(|c| (u16::from(c) * u16::from(alpha) / peak) as u8);
        pixel.0 = [r, g, b, alpha];
    }
    Ok(flash)
}
