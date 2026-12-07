//! Row packing for menu and casino artwork in native texels.
use super::{RgbaImage, Sprite};
use anyhow::{Context, Result};
use resonance_content::requirements;

pub(super) struct Sheet {
    pixels: RgbaImage,
    density: u32,
    x: u32,
    y: u32,
    row_height: u32,
}

impl Sheet {
    pub(super) fn new(side: u32, density: u32) -> Self {
        Self {
            pixels: RgbaImage::new(side, side),
            density,
            x: density,
            y: density,
            row_height: 0,
        }
    }

    pub(super) fn group<'a>(
        &mut self,
        group: Sprite,
        images: impl Iterator<Item = &'a RgbaImage>,
    ) -> Result<Vec<[u32; 4]>> {
        let cells = images
            .map(|image| self.add(image))
            .collect::<Result<Vec<_>>>()?;
        group.check_cells(&cells)?;
        Ok(cells)
    }

    pub(super) fn add(&mut self, image: &RgbaImage) -> Result<[u32; 4]> {
        let (width, height) = image.dimensions();
        let side = self.pixels.width();
        let pad = self.density;
        requirements! {
            "invalid menu sprite dimensions" =>
                width > 0, height > 0, width <= side, height <= side;
            "menu cell has fractional layout size" =>
                pad > 0, width.is_multiple_of(pad), height.is_multiple_of(pad);
        }
        if self.x + width + pad > side {
            self.x = pad;
            self.y += self.row_height + 2 * pad;
            self.row_height = 0;
        }
        requirements!("menu sprite atlas is full" =>
            self.x + width + pad <= side, self.y + height + pad <= side
        );
        // Extend each edge by one layout pixel so filtering clamps at cell boundaries.
        for y in 0..height + 2 * pad {
            let v = y.saturating_sub(pad).min(height - 1);
            for x in 0..width + 2 * pad {
                let u = x.saturating_sub(pad).min(width - 1);
                self.pixels
                    .put_pixel(self.x + x - pad, self.y + y - pad, *image.get_pixel(u, v));
            }
        }
        let rect = [self.x, self.y, width, height].map(|v| v / pad);
        self.x += width + 2 * pad;
        self.row_height = self.row_height.max(height);
        Ok(rect)
    }

    pub(super) fn finish(self, row_alignment: u32) -> Result<RgbaImage> {
        let height = (self.y + self.row_height + self.density).next_multiple_of(row_alignment);
        let width = self.pixels.width();
        let mut pixels = self.pixels.into_raw();
        pixels.truncate((height * width * 4) as usize);
        RgbaImage::from_raw(width, height, pixels).context("invalid menu atlas dimensions")
    }
}
