//! Restore the HUD's original palette-role coordinates from packed RGBA art.
use super::*;
use crate::effect_atlas::Table;
use resonance_content::battle_ui::{CommandArt, HudImage};
use sha2::{Digest, Sha256};

pub(super) struct Atlas<'a> {
    pixels: RgbaImage,
    table: Option<&'a Table>,
    hashes: BTreeMap<[u8; 32], HudImage>,
}

impl<'a> Atlas<'a> {
    pub(super) fn new(pixels: RgbaImage, table: Option<&'a Table>) -> Result<Self> {
        ensure!(
            pixels.dimensions() == (2048, 1024),
            "unsupported native HUD atlas dimensions"
        );
        Ok(Self {
            pixels,
            table,
            hashes: BTreeMap::new(),
        })
    }

    pub(super) fn page(&self, palette: u16) -> Result<RgbaImage> {
        let mut image = imageops::crop_imm(&self.pixels, 0, 0, 1024, 1024).to_image();
        if let Some(table) = self.table {
            let mut occupied = vec![0; 1024 * 1024];
            let conflict = format!("HUD palette {palette} has conflicting source cells");
            for row in table.rows.iter().filter(|row| row.palette == palette) {
                let [x1, y1, x2, y2] = row.source;
                if x1 == x2 || y1 == y2 {
                    continue;
                }
                let cell = crate::battle_effects::Cell::remap(self.table, palette, row.source)
                    .with_context(|| {
                        format!("HUD palette {palette} changes texel scale or source bounds")
                    })?;
                cell.restore(
                    &self.pixels,
                    &mut image,
                    2,
                    Some((&mut occupied, &conflict)),
                )?;
            }
        }
        Ok(image)
    }

    pub(super) fn sequence<const N: usize>(
        &mut self,
        library: &Path,
        first: u16,
    ) -> Result<[HudImage; N]> {
        self.palettes(library, std::array::from_fn(|i| first + i as u16))
    }

    pub(super) fn palettes<const N: usize>(
        &mut self,
        library: &Path,
        palettes: [u16; N],
    ) -> Result<[HudImage; N]> {
        Ok(palettes
            .into_iter()
            .map(|palette| self.publish(library, palette))
            .collect::<Result<Vec<_>>>()?
            .try_into()
            .expect("one HUD image per palette"))
    }

    pub(super) fn publish(&mut self, library: &Path, palette: u16) -> Result<HudImage> {
        let pixels = self.page(palette)?;
        let hash: [u8; 32] = Sha256::digest(pixels.as_raw()).into();
        if let Some(image) = self.hashes.get(&hash) {
            return Ok(image.clone());
        }
        let path = format!("ui/battle/pages/palette-{palette:02}.ktx2");
        let image = HudImage {
            texture: ui_images::write_sized(library, &path, &pixels, (512, 512))?,
            offset: [0, 0],
        };
        self.hashes.insert(hash, image.clone());
        Ok(image)
    }

    pub(super) fn notice_border(&self, library: &Path) -> Result<HudImage> {
        // The notice border uses 1.5 texels per HUD unit and has no palette
        // directory entries. Its frame and fill occupy disjoint HUD cells.
        let mut page = RgbaImage::new(768, 768);
        for ([x, y], [u, v, w, h]) in [
            ([864, 724], [416, 376, 96, 32]),
            ([848, 784], [416, 408, 40, 40]),
            ([928, 784], [456, 408, 56, 48]),
            ([928, 912], [408, 464, 40, 48]),
            ([848, 856], [448, 464, 24, 32]),
            ([848, 926], [480, 456, 32, 40]),
        ] {
            let [u, v, w, h] = [u, v, w, h].map(|n: u32| n * 3 / 2);
            let cell = imageops::crop_imm(&self.pixels, x, y, w, h);
            imageops::replace(&mut page, &*cell, u.into(), v.into());
        }
        Ok(HudImage {
            texture: ui_images::write_sized(
                library,
                "ui/battle/notices/border.ktx2",
                &page,
                (512, 512),
            )?,
            offset: [0; 2],
        })
    }

    pub(super) fn commands(&self, library: &Path, art: &mut CommandArt) -> Result<()> {
        let mut pixels = RgbaImage::new(1024, 2048);
        let mut tile = 0;
        let mut copy = |palette, rect: &mut [u16; 4]| -> Result<()> {
            let source = self.page(palette)?;
            let [u, v, width, height] = rect.map(u32::from);
            ensure!(
                u + width <= 512 && v + height <= 512 && width <= 124 && height <= 60,
                "invalid command atlas cell"
            );
            let x = tile % 4 * 128 + 2;
            let y = tile / 4 * 64 + 2;
            imageops::replace(
                &mut pixels,
                &*imageops::crop_imm(&source, u * 2, v * 2, width * 2, height * 2),
                i64::from(x * 2),
                i64::from(y * 2),
            );
            *rect = [x as u16, y as u16, width as u16, height as u16];
            tile += 1;
            Ok(())
        };
        for (icons, palettes) in art.icons.iter_mut().zip([
            &[3, 4, 5][..],
            &[75, 76, 77, 77, 77],
            &[6, 7, 8, 9],
            &[10, 11],
            &[12, 13, 14],
            &[15],
        ]) {
            for (rect, &palette) in icons.iter_mut().zip(palettes) {
                copy(palette, rect)?;
            }
        }
        for (palette, rect) in [
            (2, &mut art.background),
            (86, &mut art.shadow),
            (47, &mut art.disabled),
            (58, &mut art.plate),
            (21, &mut art.cursor),
            (0, &mut art.cursor_shadow),
        ] {
            copy(palette, rect)?;
        }
        for (index, rect) in art.faces.iter_mut().enumerate() {
            copy(32 + index as u16, rect)?;
        }
        ui_images::write(library, &art.texture.path, &pixels)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect_atlas::Remap;
    #[test]
    fn palette_cells_restore_their_original_coordinates_without_recoloring_other_roles()
    -> Result<()> {
        let mut pixels = RgbaImage::from_pixel(2048, 1024, image::Rgba([5, 7, 11, 255]));
        for y in 20..36 {
            for x in 1200..1216 {
                pixels.put_pixel(x, y, image::Rgba([40, 80, 120, 255]));
            }
        }
        let table = Table {
            rows: vec![Remap {
                palette: 17,
                source: [10., 10., 18., 18.],
                packed: [600., 10., 608., 18.],
            }],
        };
        let atlas = Atlas::new(pixels, Some(&table))?;
        assert_eq!(atlas.page(17)?.get_pixel(26, 26).0, [40, 80, 120, 255]);
        assert_eq!(atlas.page(16)?.get_pixel(26, 26).0, [5, 7, 11, 255]);
        assert_eq!(atlas.page(17)?.get_pixel(5, 5).0, [5, 7, 11, 255]);
        Ok(())
    }
}
