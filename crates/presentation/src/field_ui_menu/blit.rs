//! Sprite drawing and canvas projection shared by menu paint programs.
use super::*;
use anyhow::{bail, ensure};
use paint_art::{Blit, SpriteStyle, size};

impl Drawing<'_> {
    /// Fit the completed layers to an aspect ratio without stretching on
    /// narrower displays. Vertices are already in centered overlay space.
    pub(super) fn fit(&mut self, args: &[i32]) -> Result<()> {
        let &[w, h, ax, ay] = args else {
            bail!("invalid canvas fit");
        };
        let [w, h] = size(w, h)?;
        ensure!(
            w >= 1. && h >= 1. && ax > 0 && ay > 0,
            "invalid canvas size"
        );
        let x = (w - resonance_content::WIDTH as f32) * 0.5;
        let y = (SCENE_HEIGHT as f32 - h) * 0.5 * (HEIGHT as f32 / SCENE_HEIGHT as f32);
        let width = HEIGHT as f32 * ax as f32 / ay as f32;
        let scale = ((self.screen[2] - self.screen[0]) / width).min(1.);
        let scale_y = SCENE_HEIGHT as f32 / h * scale;
        for v in self.batches.values_mut().flat_map(|b| &mut b.positions) {
            v[0] = (v[0] - x) * width / w * scale;
            v[1] = (v[1] - y) * scale_y;
            ensure!(
                v[0].is_finite() && v[1].is_finite(),
                "invalid canvas projection"
            );
        }
        Ok(())
    }

    pub(super) fn blit(&mut self, sprite: &Blit) -> Result<()> {
        let Some((cell, texture)) = self.spec.sprite_with_texture(sprite.group, sprite.id)? else {
            return Ok(());
        };
        let material = MaterialKey::Texture(texture);
        // Both corners are cell-relative. Reversed edges mirror the texture.
        let region = |local: [f32; 4]| -> Result<[f32; 4]> {
            ensure!(
                local
                    .iter()
                    .enumerate()
                    .all(|(k, &v)| (0.0..=cell[k % 2 + 2] as f32).contains(&v)),
                "sprite region outside cell"
            );
            Ok(std::array::from_fn(|k| local[k] + cell[k % 2] as f32))
        };
        let role = DrawRole::Content;
        match sprite.style {
            SpriteStyle::Whole(color) => {
                self.quad_role(role, material, sprite.bounds, glyph_uv(cell), color);
            }
            SpriteStyle::Region { crop, upper, lower } => {
                self.quad_role(role, material, sprite.bounds, region(crop)?, upper);
                let lower = self.alpha(lower);
                let colors = &mut self.batch_role(role, material).colors;
                let end = colors.len();
                colors[end - 2..].fill(lower);
            }
            SpriteStyle::Ellipse(crop) => self.ellipse(material, region(crop)?, sprite.bounds),
        }
        Ok(())
    }

    // Subdivide in projected space and preserve the original sampling bounds.
    fn ellipse(&mut self, material: MaterialKey, uv: [f32; 4], target: [f32; 4]) {
        for slice in 0..12 {
            self.quad_role(DrawRole::Content, material, target, uv, [1.; 4]);
            let batch = self.batch_role(DrawRole::Content, material);
            let first = batch.positions.len() - 4;
            let [l, t, _] = batch.positions[first];
            let [r, b, _] = batch.positions[first + 2];
            batch.clipped_bounds.insert(first, uv);
            for (i, end) in [slice, slice, slice + 1, slice + 1].into_iter().enumerate() {
                let (s, c) = (end as f32 * std::f32::consts::PI / 12.).sin_cos();
                let x = 0.5 + if i == 1 || i == 2 { s } else { -s } * 0.5;
                let y = (1. - c) * 0.5;
                batch.positions[first + i] = [l + x * (r - l), t + y * (b - t), 0.];
                batch.uv[first + i] = [uv[0] + x * (uv[2] - uv[0]), uv[1] + y * (uv[3] - uv[1])];
            }
        }
    }
}
