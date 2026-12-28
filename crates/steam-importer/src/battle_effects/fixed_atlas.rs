//! Fixed GC atlas cells used by equipment trails and wing sparkles, outside programs.
use super::*;
use resonance_content::battle_effect::EffectTexture;

pub(super) fn append(
    source: &Source,
    library: &Path,
    resource: &str,
    table: Option<&effect_atlas::Table>,
    owner: &str,
    texture: &mut EffectTexture,
) -> Result<()> {
    let pixels = crate::ui_images::read(source, resource)?;
    ensure!(
        pixels.width() >= 512 && pixels.height() >= 512,
        "resident fixed atlas is smaller than GC UV space"
    );
    trails(library, &pixels, table, owner, texture)?;
    for selector in 27..=31u8 {
        let mut quad = [[[193., 385.], [255., 385.], [193., 447.], [255., 447.]]];
        if let Some(table) = table {
            table.remap(u16::from(selector), &mut quad);
        }
        let mapped = quad[0];
        ensure!(
            mapped
                .iter()
                .flatten()
                .all(|value| value.is_finite() && value.fract() == 0.)
                && mapped[3][0] - mapped[0][0] == 62.
                && mapped[3][1] - mapped[0][1] == 62.,
            "wing sparkle remapping changes texel scale"
        );
        let mut image = image::RgbaImage::new(512, 512);
        for y in -1..=62i32 {
            for x in -1..=62i32 {
                let sx = (mapped[0][0] as i32 + x).clamp(0, pixels.width() as i32 - 1) as u32;
                let sy = (mapped[0][1] as i32 + y).clamp(0, pixels.height() as i32 - 1) as u32;
                image.put_pixel(
                    (193 + x) as u32,
                    (385 + y) as u32,
                    *pixels.get_pixel(sx, sy),
                );
            }
        }
        let page = texture.images.len();
        texture.images.push(
            crate::ui_images::write(
                library,
                &format!("{owner}/textures/wing-sparkle-{selector}.ktx2"),
                &image,
            )?
            .into(),
        );
        texture.palette_sets[0][usize::from(selector)] = Some(page);
    }
    Ok(())
}

fn trails(
    library: &Path,
    pixels: &image::RgbaImage,
    table: Option<&effect_atlas::Table>,
    owner: &str,
    texture: &mut EffectTexture,
) -> Result<()> {
    let table = table.context("missing native weapon trail remaps")?;
    // Both blade shapes use selector 1 for an arte, then the active weapon's
    // one-based element plus 6 if present.
    for selector in [0, 1].into_iter().chain(7..=14) {
        let name = match selector {
            0 => "weapon-trails".to_owned(),
            1 => "weapon-trails-highlight".to_owned(),
            _ => format!("weapon-trails-element-{}", selector - 6),
        };
        let image = trail_page(pixels, table, selector)?;
        texture.palette_sets[0][usize::from(selector)] = Some(texture.images.len());
        texture.images.push(
            crate::ui_images::write(library, &format!("{owner}/textures/{name}.ktx2"), &image)?
                .into(),
        );
    }
    Ok(())
}

fn trail_page(
    pixels: &image::RgbaImage,
    table: &effect_atlas::Table,
    selector: u16,
) -> Result<image::RgbaImage> {
    let mut image = image::imageops::crop_imm(pixels, 0, 0, 512, 512).to_image();
    if selector == 0 {
        return Ok(image);
    }
    // Native blade history remaps four-pixel strips of these fixed 64² cells.
    // All strips of a cell have one translation. Restore its full GC rectangle,
    // including the final unused native strip and the filtering margin.
    for [x, y, width, height] in [[448, 0, 64, 64], [448, 128, 64, 64]] {
        let mut offset = None;
        for row in table.rows.iter().filter(|row| row.palette == selector) {
            let [x1, y1, x2, y2] = row.source;
            if x1 == x2
                || y1 == y2
                || x1.min(x2) < x as f32
                || x1.max(x2) > (x + width) as f32
                || y1.min(y2) < y as f32
                || y1.max(y2) > (y + height) as f32
            {
                continue;
            }
            let mut quad = [[[x1, y1], [x2, y1], [x1, y2], [x2, y2]]];
            table.remap(selector, &mut quad);
            let mapped = quad[0];
            let shift = [mapped[0][0] - x1, mapped[0][1] - y1];
            ensure!(
                shift.iter().all(|n| n.is_finite() && n.fract() == 0.)
                    && mapped[3][0] - x2 == shift[0]
                    && mapped[3][1] - y2 == shift[1],
                "weapon trail remap changes texel scale"
            );
            let shift = shift.map(|value| value as i32);
            ensure!(
                offset.is_none_or(|previous| previous == shift),
                "weapon trail strips disagree"
            );
            offset = Some(shift);
        }
        let [dx, dy] = offset.context("missing blade trail cell")?;
        let w = pixels.width() as i32;
        let h = pixels.height() as i32;
        ensure!(
            x + dx >= 0 && y + dy >= 0 && x + dx + width <= w && y + dy + height <= h,
            "weapon trail cell exceeds packed atlas"
        );
        for ty in y - 1..=y + height {
            for tx in x - 1..=x + width {
                if !(0..512).contains(&tx) || !(0..512).contains(&ty) {
                    continue;
                }
                // Water's tapered cell starts at the left edge of the packed atlas.
                let sx = (tx + dx).clamp(0, w - 1) as u32;
                let sy = (ty + dy).clamp(0, h - 1) as u32;
                image.put_pixel(tx as u32, ty as u32, *pixels.get_pixel(sx, sy));
            }
        }
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlighted_fixed_cells_restore_native_palette_without_tinting_the_page() -> Result<()> {
        let mut pixels = image::RgbaImage::from_pixel(1024, 1024, image::Rgba([90, 90, 90, 255]));
        for y in 448..512 {
            for x in 896..1024 {
                pixels.put_pixel(x, y, image::Rgba([30, 80, 180, 200]));
            }
        }
        let table = effect_atlas::Table {
            rows: vec![
                effect_atlas::Remap {
                    palette: 1,
                    source: [448., 64., 452., 0.],
                    packed: [896., 512., 900., 448.],
                },
                effect_atlas::Remap {
                    palette: 1,
                    source: [448., 192., 452., 128.],
                    packed: [960., 512., 964., 448.],
                },
            ],
        };
        let image = trail_page(&pixels, &table, 1)?;
        ensure!(
            image.get_pixel(470, 32).0 == [30, 80, 180, 200]
                && image.get_pixel(500, 160).0 == [30, 80, 180, 200],
            "missing highlighted cells"
        );
        ensure!(
            image.get_pixel(50, 50).0 == [90, 90, 90, 255],
            "unrelated atlas region changed"
        );
        Ok(())
    }
}
