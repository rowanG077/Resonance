//! Shared bitmap text layout for menus and host overlays.
use anyhow::{Context, Result};
use resonance_content::font::{BitmapFont, uses_proportional_advance};

/// Widescreen subtitles advance by whole pixels on a 1280×720 canvas, but
/// draw the full fractional glyph width. Fit narrow displays about the center.
pub(super) struct WidescreenText<'a> {
    pub font: &'a BitmapFont,
    pub widths: Option<&'a std::collections::BTreeMap<char, u16>>,
    pub scale_x: f32,
}

impl WidescreenText<'_> {
    fn texels(&self, c: char) -> u16 {
        match self.widths {
            Some(widths) => widths.get(&c).copied().unwrap_or(48).min(48),
            // Older libraries only provide advances on the 24-unit font grid.
            None => self
                .font
                .glyphs
                .get(&c)
                .map_or(48, |g| g.advance.min(24) as u16 * 2),
        }
    }

    pub fn width(&self, text: &str, height: f32) -> f32 {
        text.chars()
            .map(|c| (f32::from(self.texels(c)) * height / 48.).trunc())
            .sum()
    }

    pub fn draw(
        &self,
        batch: &mut super::Batch,
        text: &str,
        [mut x, y]: [f32; 2],
        height: f32,
        alpha: f32,
    ) -> Result<()> {
        for c in text.chars() {
            let glyph = self
                .font
                .glyphs
                .get(&c)
                .context("missing cinematic glyph")?;
            let source_width = self.texels(c);
            let w = f32::from(source_width) * height / 48.;
            let left = 320. + (x - 640.) * self.scale_x / 1.5;
            // The printer samples one texel down and two beyond the advance.
            let mut uv = super::dialogue_uv(glyph.rect, Some(source_width + 2));
            let offset = glyph.rect[3] as f32 / 48.;
            uv[1] += offset;
            uv[3] += offset;
            batch.quad(
                [
                    left,
                    y / 1.5,
                    left + w * self.scale_x / 1.5,
                    (y + height) / 1.5,
                ],
                uv,
                [1., 1., 1., alpha],
            );
            x += w.trunc();
        }
        Ok(())
    }
}

pub(super) const LINE_SPACING: f32 = 2.;

#[derive(Clone, Copy)]
pub(super) enum Spacing {
    /// Fixed half-cell spaces used by the menu artwork.
    Menu,
    /// Authored advances for every glyph, including spaces.
    Font,
}

fn advance(font: &BitmapFont, character: char, width: f32, spacing: Spacing) -> Result<f32> {
    if character == ' ' && matches!(spacing, Spacing::Menu) {
        return Ok((width / 2.).trunc());
    }
    let glyph = font
        .glyphs
        .get(&character)
        .with_context(|| format!("uncooked menu glyph {character:?}"))?;
    Ok(if uses_proportional_advance(character) {
        (glyph.advance as f32 * width / 24.).trunc()
    } else {
        width
    })
}

pub(super) fn width(font: &BitmapFont, text: &str, width: f32, spacing: Spacing) -> Result<f32> {
    text.split('\n').try_fold(0_f32, |widest, line| {
        let measured = line
            .chars()
            .map(|c| advance(font, c, width, spacing))
            .sum::<Result<f32>>()?;
        Ok(widest.max(measured))
    })
}

pub(super) fn draw(
    font: &BitmapFont,
    text: &str,
    [left, mut y]: [f32; 2],
    [width, height]: [f32; 2],
    spacing: Spacing,
    mut quad: impl FnMut([f32; 4], [f32; 4]),
) -> Result<()> {
    let mut x = left;
    for character in text.chars() {
        if character == '\n' {
            x = left;
            y += height + LINE_SPACING;
            continue;
        }
        let advance = advance(font, character, width, spacing)?;
        if character != ' ' || matches!(spacing, Spacing::Font) {
            let [u, v, w, h] = font.glyphs[&character].rect.map(|v| v as f32);
            quad([x, y, x + width, y + height], [u, v, u + w, v + h]);
        }
        x += advance;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::font::Glyph;

    #[test]
    fn measurement_and_drawing_share_proportional_and_full_width_spacing() -> Result<()> {
        let mut font = BitmapFont {
            texture: String::new(),
            width: 24,
            height: 24,
            line_height: 24,
            glyphs: [('A', 11), ('界', 3), ('ｱ', 7), (' ', 17)]
                .into_iter()
                .map(|(character, advance)| {
                    (
                        character,
                        Glyph {
                            rect: [0, 0, 24, 24],
                            advance,
                        },
                    )
                })
                .collect(),
        };
        assert_eq!(width(&font, "A 界ｱ\nA", 18., Spacing::Menu)?, 40.);
        assert_eq!(width(&font, "A\nA 界ｱ", 18., Spacing::Font)?, 43.);
        let mut quads = Vec::new();
        draw(
            &font,
            "A 界ｱ\nA",
            [10., 20.],
            [18., 24.],
            Spacing::Menu,
            |rect, _| quads.push(rect),
        )?;
        assert_eq!(
            quads,
            [
                [10., 20., 28., 44.],
                [27., 20., 45., 44.],
                [45., 20., 63., 44.],
                [10., 46., 28., 70.],
            ]
        );
        quads.clear();
        draw(
            &font,
            "A 界ｱ",
            [10., 20.],
            [18., 24.],
            Spacing::Font,
            |rect, _| quads.push(rect),
        )?;
        assert_eq!(
            quads,
            [
                [10., 20., 28., 44.],
                [18., 20., 36., 44.],
                [30., 20., 48., 44.],
                [48., 20., 66., 44.],
            ]
        );
        // A saved name may contain a character from another keyboard. Keep
        // its cell even on a font without a visible replacement glyph.
        let saved = "AЏ界";
        assert!(width(&font, saved, 18., Spacing::Menu).is_err());
        assert_eq!(font.player_text(saved), "A 界");
        font.glyphs.insert(
            '?',
            Glyph {
                rect: [1, 0, 8, 24],
                advance: 8,
            },
        );
        let shown = font.player_text(saved);
        assert_eq!(shown, "A?界");
        assert_eq!(width(&font, &shown, 18., Spacing::Menu)?, 32.);
        quads.clear();
        draw(
            &font,
            &shown,
            [0.; 2],
            [18., 24.],
            Spacing::Menu,
            |rect, _| quads.push(rect),
        )?;
        assert_eq!(quads[2][0], 14.);
        font.glyphs.insert('Џ', font.glyphs[&'A'].clone());
        assert_eq!(font.player_text(saved), saved);
        Ok(())
    }
}
