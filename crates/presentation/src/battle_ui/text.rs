//! Fixed-cell feedback and proportional labels fitted to their available space.
use super::*;

/// Keep the authored cell spacing for short captions and fit longer translations
/// inside the same strip without letting adjacent glyphs overlap.
pub(super) fn fit_columns(label: &str, columns: usize) -> f32 {
    columns as f32 / label.chars().count().max(columns) as f32
}

/// HUD numerals use a fixed grid. Dialogue labels advance according to
/// authored glyph width and always reserve half a cell for a space.
#[derive(Clone, Copy)]
pub(super) enum Advance {
    Fixed(f32),
    Dialogue(f32),
    /// Truncate each scaled advance independently, including spaces.
    Atlas(u32, u32),
}
impl From<f32> for Advance {
    fn from(value: f32) -> Self {
        Self::Fixed(value)
    }
}

impl Batch {
    /// Four corners use the same order as the authored color data: TL, TR, BL, BR.
    pub(super) fn slanted(
        &mut self,
        rect: [f32; 4],
        uv: [f32; 4],
        skew: f32,
        colors: [[u8; 4]; 4],
    ) {
        let start = self.positions.len();
        self.quad(rect, uv, [1.; 4]);
        self.positions[start][0] += skew;
        self.positions[start + 1][0] += skew;
        for (vertex, color) in [0, 1, 3, 2].into_iter().zip(colors) {
            self.colors[start + vertex] = hud_color(color);
        }
    }

    /// A colored strip with separately feathered edges and optional slant.
    pub(super) fn backdrop(
        &mut self,
        [left, top, right, bottom]: [f32; 4],
        colors: [[u8; 4]; 4],
        edge: f32,
        skew: f32,
    ) {
        let clear = colors.map(|[r, g, b, _]| [r, g, b, 0]);
        for (rect, colors) in [
            ([left, top, right, bottom], colors),
            (
                [left + skew, top - edge, right + skew, top],
                [clear[0], clear[1], colors[0], colors[1]],
            ),
            (
                [left - skew, bottom, right - skew, bottom + edge],
                [colors[2], colors[3], clear[2], clear[3]],
            ),
            (
                [left - edge, top, left, bottom],
                [clear[0], colors[0], clear[2], colors[2]],
            ),
            (
                [right, top, right + edge, bottom],
                [colors[1], clear[1], colors[3], clear[3]],
            ),
        ] {
            self.strip(rect, skew, colors);
        }
    }

    pub(super) fn strip(&mut self, rect: [f32; 4], skew: f32, colors: [[u8; 4]; 4]) {
        self.slanted(rect, [0.5; 4], skew, colors);
    }

    /// Native-size atlas tile. Source and destination use the same extent.
    pub(super) fn tile(&mut self, [x, y]: [f32; 2], [u, v, w, h]: [f32; 4], tint: [f32; 4]) {
        self.quad([x, y, x + w, y + h], [u, v, u + w, v + h], tint);
    }

    pub(super) fn shadowed<A: Into<Advance> + Copy>(
        &mut self,
        font: &BitmapFont,
        label: &str,
        [x, y]: [f32; 2],
        metrics: ([f32; 2], A, f32),
        (offset, shadow): (f32, [u8; 4]),
        colors: [[u8; 4]; 2],
    ) -> Result<()> {
        self.caption(font, label, [x + offset, y + offset], metrics, [shadow; 2])?;
        self.caption(font, label, [x, y], metrics, colors)
    }

    /// A run uses one cell size, advance rule and horizontal shear.
    pub(super) fn caption<A: Into<Advance>>(
        &mut self,
        font: &BitmapFont,
        label: &str,
        [x, y]: [f32; 2],
        ([width, height], advance, skew): ([f32; 2], A, f32),
        colors: [[u8; 4]; 2],
    ) -> Result<()> {
        let advance = advance.into();
        let mut pen = x;
        for (column, character) in label.chars().enumerate() {
            if character == ' ' && !matches!(advance, Advance::Atlas(..)) {
                if let Advance::Dialogue(width) = advance {
                    pen += (width / 2.).trunc();
                }
                continue;
            }
            let glyph = font
                .glyphs
                .get(&character)
                .context("missing italic HUD glyph")?;
            let left = match advance {
                Advance::Fixed(width) => x + column as f32 * width,
                Advance::Dialogue(width) => {
                    let left = pen;
                    pen += if resonance_content::font::uses_proportional_advance(character) {
                        (glyph.advance as f32 * width / font.line_height as f32).trunc()
                    } else {
                        width
                    };
                    left
                }
                Advance::Atlas(width, grid) => {
                    let left = pen;
                    pen += (glyph.advance * width / grid) as f32;
                    left
                }
            };
            if character == ' ' {
                continue;
            }
            self.slanted(
                [left, y, left + width, y + height],
                glyph_uv(glyph.rect),
                skew,
                [colors[0], colors[0], colors[1], colors[1]],
            );
        }
        Ok(())
    }
}
pub(super) fn glyphs(
    batch: &mut Batch,
    font: &BitmapFont,
    text: &str,
    [mut x, y]: [f32; 2],
    [width, height]: [f32; 2],
    color: [u8; 4],
) -> Result<()> {
    for character in text.chars() {
        if character != ' ' {
            let glyph = font.glyphs.get(&character).context("missing HUD glyph")?;
            let [u, v, w, h] = glyph.rect.map(|v| v as f32);
            let scale = (width / w).min(height / h);
            let rect = [x, y, x + w * scale, y + h * scale];
            let uv = [u, v, u + w, v + h];
            batch.quad(rect, uv, hud_color(color));
        }
        x += width;
    }
    Ok(())
}

/// Preserve glyph proportions and shrink the whole line to fit its rectangle.
pub(super) fn fit(
    batch: &mut Batch,
    font: &BitmapFont,
    text: &str,
    [x, y, width, height]: [f32; 4],
    color: [u8; 4],
) -> Result<()> {
    fit_aspect(batch, font, text, [x, y, width, height], color, 1.)
}

/// Fit glyphs whose displayed cell width differs from the font's native aspect.
pub(super) fn fit_aspect(
    batch: &mut Batch,
    font: &BitmapFont,
    text: &str,
    [x, y, width, height]: [f32; 4],
    color: [u8; 4],
    aspect: f32,
) -> Result<()> {
    let glyphs = text
        .chars()
        .map(|ch| font.glyphs.get(&ch).context("missing HUD glyph"))
        .collect::<Result<Vec<_>>>()?;
    let mut bounds = [0_f32, font.line_height as f32];
    let mut advance = 0.;
    for glyph in &glyphs {
        bounds[0] = bounds[0].max(advance + glyph.rect[2] as f32);
        bounds[1] = bounds[1].max(glyph.rect[3] as f32);
        advance += glyph.advance as f32;
    }
    let scale = (width / (bounds[0] * aspect).max(1.)).min(height / bounds[1]);
    advance = 0.;
    for glyph in glyphs {
        let [u, v, w, h] = glyph.rect.map(|v| v as f32);
        batch.quad(
            [
                x + advance * scale * aspect,
                y,
                x + (advance + w) * scale * aspect,
                y + h * scale,
            ],
            [u, v, u + w, v + h],
            hud_color(color),
        );
        advance += glyph.advance as f32;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_cells_preserve_the_bitmap_glyph_aspect() {
        let font = fixtures::font("1", 32, 10, 20);
        let mut batch = Batch::default();
        glyphs(&mut batch, &font, "11", [0., 0.], [10., 10.], [128; 4]).unwrap();
        assert_eq!(batch.positions[1][0] - batch.positions[0][0], 5.);
        assert_eq!(batch.positions[0][1] - batch.positions[2][1], 10.);
        assert_eq!(batch.positions[4][0] - batch.positions[0][0], 10.);
    }
}
