use super::*;
use crate::effect_atlas::Table;
use resonance_asset_writer::texture::{MAX_BYTES, MAX_DIMENSION, Pixels};

fn texel(source: &Pixels, x: i32, y: i32) -> [u8; 4] {
    let x = x.clamp(0, source.width as i32 - 1) as usize;
    let y = y.clamp(0, source.height as i32 - 1) as usize;
    source.rgba.as_chunks::<4>().0[y * source.width as usize + x]
}

// Some palette remaps move only RGB. For an in-bounds translation, keep
// the original mask if the entire new cell lacks alpha and the original
// mask covers some of the new color. Even one covered texel rules this out.
fn uses_original_mask(source: &Pixels, [x, y, w, h]: [i32; 4], mapped: &[[f32; 2]; 4]) -> bool {
    let [u, v] = mapped[0];
    if u.fract() != 0. || v.fract() != 0. || mapped[3] != [u + w as f32, v + h as f32] {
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
        ensure!(
            source.width > 0
                && source.height > 0
                && source.rgba.len() == source.width as usize * source.height as usize * 4,
            "invalid source sprite pixels"
        );
        let mut patches = Vec::new();
        let mut density = [1_i32; 2];
        for &rect in &self.rectangles {
            let target = self.rectangle(rect)?;
            let shift = [
                i32::from(target[0]) - i32::from(rect[0]),
                i32::from(target[1]) - i32::from(rect[1]),
            ];
            for [x, y, w, h] in self.quads(rect)? {
                let mut quad = [[
                    [x as f32, y as f32],
                    [(x + w) as f32, y as f32],
                    [x as f32, (y + h) as f32],
                    [(x + w) as f32, (y + h) as f32],
                ]];
                let mut original_mask = false;
                if let Some(table) = table {
                    let original = quad;
                    table.remap(palette, &mut quad);
                    // Some tables still point at an extra page absent from
                    // the shipped DDS. Use the original cell if it exists,
                    // before clamping turns the draw into a strip of edge pixels.
                    let fits = |corners: &[[f32; 2]; 4]| {
                        corners.iter().all(|&[u, v]| {
                            (0.0..=source.width as f32).contains(&u)
                                && (0.0..=source.height as f32).contains(&v)
                        })
                    };
                    if quad != original && fits(&original[0]) {
                        if !fits(&quad[0]) {
                            quad = original;
                        } else if self.separate_mask {
                            original_mask = uses_original_mask(source, [x, y, w, h], &quad[0]);
                        }
                    }
                }
                let mapped = quad[0];
                ensure!(
                    mapped.iter().flatten().all(|v| v.is_finite())
                        && (w != 0 || mapped[3][0] == mapped[0][0])
                        && (h != 0 || mapped[3][1] == mapped[0][1]),
                    "sprite mapping expands a zero-size UV axis"
                );
                let scale = [
                    if w == 0 {
                        1.
                    } else {
                        (mapped[3][0] - mapped[0][0]) / w as f32
                    },
                    if h == 0 {
                        1.
                    } else {
                        (mapped[3][1] - mapped[0][1]) / h as f32
                    },
                ];
                for axis in 0..2 {
                    density[axis] = density[axis].max(scale[axis].abs().ceil() as i32);
                }
                patches.push(([x, y, w, h], shift, mapped[0], scale, original_mask));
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
        ensure!(
            width <= MAX_DIMENSION
                && height <= MAX_DIMENSION
                && u64::from(width) * u64::from(height) * 4 <= MAX_BYTES as u64,
            "native sprite atlas exceeds texture limits"
        );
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
                    ensure!(
                        (0..width as i32).contains(&tx) && (0..height as i32).contains(&ty),
                        "sprite patch exceeds its frame cell"
                    );
                    let sx = origin[0] + ((px - x0) as f32 + 0.5) * scale[0] / dx as f32;
                    let sy = origin[1] + ((py - y0) as f32 + 0.5) * scale[1] / dy as f32;
                    let mut color = texel(source, sx.floor() as i32, sy.floor() as i32);
                    if original_mask {
                        color[3] = texel(source, px.div_euclid(dx), py.div_euclid(dy))[3];
                    }
                    let index = ty as usize * width as usize + tx as usize;
                    let output = &mut rgba[index * 4..][..4];
                    let priority = if interior { 2 } else { 1 };
                    ensure!(
                        occupied[index] != 2 || priority != 2 || output == color,
                        "sprite palette {palette} has incompatible panel interiors at ({px},{py})"
                    );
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
