use super::*;
use crate::effect_atlas::Table;
use resonance_content::Required;
use resonance_formats::texture::{MAX_BYTES, MAX_DIMENSION, Pixels};

fn texel(source: &Pixels, x: i32, y: i32) -> [u8; 4] {
    let x = x.clamp(0, source.width as i32 - 1) as usize;
    let y = y.clamp(0, source.height as i32 - 1) as usize;
    source.rgba.as_chunks::<4>().0[y * source.width as usize + x]
}

// Some palette remaps move only RGB. For an in-bounds translation, keep
// the original mask if the entire new cell lacks alpha and the original
// mask covers some of the new color. Even one covered texel rules this out.
fn uses_original_mask(
    source: &Pixels,
    [x, y, w, h]: [i32; 4],
    [u, v, right, bottom]: [f32; 4],
) -> bool {
    if u.fract() != 0. || v.fract() != 0. || [right, bottom] != [u + w as f32, v + h as f32] {
        return false;
    }
    let mut visible = false;
    for row in y.min(y + h)..y.max(y + h) {
        for col in x.min(x + w)..x.max(x + w) {
            let [r, g, b, a] = texel(source, col - x + u as i32, row - y + v as i32);
            if a != 0 {
                return false;
            }
            visible |= [r, g, b] != [0; 3] && texel(source, col, row)[3] != 0;
        }
    }
    visible
}

impl Plan {
    pub(crate) fn image(
        &self,
        source: &Pixels,
        table: Option<&Table>,
        palette: u16,
    ) -> Result<Pixels> {
        (source.width > 0
            && source.height > 0
            && source.rgba.len() == source.width as usize * source.height as usize * 4)
            .require("invalid source sprite pixels")?;
        let mut patches = Vec::new();
        let mut density = [1_i32; 2];
        for (&rect, quads) in &self.cells {
            let target = self.rectangle(rect)?;
            let shift = [
                i32::from(target[0]) - i32::from(rect[0]),
                i32::from(target[1]) - i32::from(rect[1]),
            ];
            for &quad @ [_, _, w, h] in quads {
                let original = corners(quad);
                let mut mapped = table.map_or(original, |t| t.remap(palette, original));
                // Some tables still point at an extra page absent from the
                // shipped DDS. Prefer the original cell to a strip of edge pixels.
                let fits = |[x, y, right, bottom]: [f32; 4]| {
                    [x, right]
                        .into_iter()
                        .all(|u| (0.0..=source.width as f32).contains(&u))
                        && [y, bottom]
                            .into_iter()
                            .all(|v| (0.0..=source.height as f32).contains(&v))
                };
                let mut original_mask = false;
                if mapped != original && fits(original) {
                    if !fits(mapped) {
                        mapped = original;
                    } else if self.separate_mask {
                        original_mask = uses_original_mask(source, quad, mapped);
                    }
                }
                let mut scale = [1.; 2];
                for (axis, extent) in [w, h].into_iter().enumerate() {
                    let start = mapped[axis];
                    let end = mapped[axis + 2];
                    (start.is_finite() && end.is_finite() && (extent != 0 || start == end))
                        .require("sprite mapping expands a zero-size UV axis")?;
                    if extent != 0 {
                        scale[axis] = (end - start) / extent as f32;
                    }
                    density[axis] = density[axis].max(scale[axis].abs().ceil() as i32);
                }
                patches.push((quad, shift, mapped, scale, original_mask));
            }
        }
        // The template and its UV animation stay in authored layout units.
        // Allocate enough physical texels for the densest panel on each axis.
        let [dx, dy] = density;
        let width = self.size[0]
            .checked_mul(dx as u32)
            .context("sprite atlas width overflow")?;
        let height = self.size[1]
            .checked_mul(dy as u32)
            .context("sprite atlas height overflow")?;
        (width <= MAX_DIMENSION
            && height <= MAX_DIMENSION
            && u64::from(width) * u64::from(height) * 4 <= MAX_BYTES as u64)
            .require("native sprite atlas exceeds texture limits")?;
        let mut rgba = vec![0; width as usize * height as usize * 4];
        // Neighbouring remapped panels can have incompatible outer margins.
        // A panel's interior always takes priority at a shared seam.
        let mut occupied = vec![0u8; width as usize * height as usize];
        for ([x, y, w, h], shift, origin, scale, original_mask) in patches {
            let x0 = x * dx;
            let y0 = y * dy;
            let x1 = (x + w) * dx;
            let y1 = (y + h) * dy;
            for py in y0.min(y1) - dy..y0.max(y1) + dy {
                for px in x0.min(x1) - dx..x0.max(x1) + dx {
                    let tx = px + shift[0] * dx;
                    let ty = py + shift[1] * dy;
                    let interior = (x0.min(x1)..x0.max(x1)).contains(&px)
                        && (y0.min(y1)..y0.max(y1)).contains(&py);
                    if !interior
                        && (!(0..width as i32).contains(&tx) || !(0..height as i32).contains(&ty))
                    {
                        continue;
                    }
                    ((0..width as i32).contains(&tx) && (0..height as i32).contains(&ty))
                        .require("sprite patch exceeds its frame cell")?;
                    let sx = origin[0] + ((px - x0) as f32 + 0.5) * scale[0] / dx as f32;
                    let sy = origin[1] + ((py - y0) as f32 + 0.5) * scale[1] / dy as f32;
                    let mut color = texel(source, sx.floor() as i32, sy.floor() as i32);
                    if original_mask {
                        color[3] = texel(source, px.div_euclid(dx), py.div_euclid(dy))[3];
                    }
                    let index = ty as usize * width as usize + tx as usize;
                    let output = &mut rgba[index * 4..][..4];
                    let priority = if interior { 2 } else { 1 };
                    (occupied[index] != 2 || priority != 2 || output == color).require_with(|| format!("sprite palette {palette} has incompatible panel interiors at ({px},{py})"))?;
                    if priority > occupied[index] {
                        output.copy_from_slice(&color);
                        occupied[index] = priority;
                    }
                }
            }
        }
        Ok(Pixels {
            width,
            height,
            rgba,
        })
    }
}
