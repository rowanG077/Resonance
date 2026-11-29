//! Text formatting and bitmap glyph operations shared by menu paint programs.
use super::*;

impl Drawing<'_> {
    pub(super) fn heading_mark(&mut self, [x, y]: [f32; 2], width: f32) -> Result<f32> {
        if let Some(index) = self.window().heading {
            self.spec.texture(index)?;
            let rect = bounds([x, y, 32., 32.]);
            self.quad_role(Frame(0), Texture(index), rect, [0., 0., 32., 32.], [1.; 4]);
            Ok(32.)
        } else {
            self.quad(
                FONT,
                [x - 9., y + 24., x + 9. + width, y + 33.],
                [0.5; 4],
                rgba([0, 0, 0, 128]),
            );
            self.quad(
                FONT,
                [x - 8., y + 25., x + 8. + width, y + 32.],
                [0.5; 4],
                rgba(self.menu_color()),
            );
            Ok(0.)
        }
    }

    pub(super) fn wrap_notice(&self, text: &str, cell: f32, maximum: f32) -> Result<Vec<String>> {
        wrap_lines(self.font, text, cell, maximum)
    }
}

fn wrap_lines(font: &BitmapFont, text: &str, cell: f32, maximum: f32) -> Result<Vec<String>> {
    // Keep the advance of the current line. Rebuilding and measuring each
    // prefix would make long script-provided words quadratic to wrap.
    let advance = |c| font.advance(c, cell, Spacing::Menu);
    let space = advance(' ')?;
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        let mut width = 0.;
        for word in paragraph.split_whitespace() {
            let start = if line.is_empty() { 0. } else { width + space };
            let candidate = word
                .chars()
                .try_fold(start, |x, c| advance(c).map(|w| x + w))?;
            if candidate + cell <= maximum {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
                width = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            width = 0.;
            for c in word.chars() {
                let step = advance(c)?;
                if !line.is_empty() && width + step + cell > maximum {
                    lines.push(std::mem::take(&mut line));
                    width = 0.;
                }
                line.push(c);
                width += step;
            }
        }
        lines.push(line);
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::font::Glyph;

    #[test]
    fn wrapping_preserves_paragraphs_and_breaks_oversized_words_on_glyphs() -> Result<()> {
        let font = BitmapFont {
            texture: String::new(),
            width: 24,
            height: 24,
            line_height: 24,
            glyphs: [('A', 11), ('界', 3)]
                .into_iter()
                .map(|(c, advance)| {
                    (
                        c,
                        Glyph {
                            rect: [0, 0, 24, 24],
                            advance,
                        },
                    )
                })
                .collect(),
        };
        // Two Latin advances (8 each), a space (9), and a trailing cell (18)
        // fill 43 pixels. A full-width character takes 18 pixels on its own.
        assert_eq!(
            wrap_lines(&font, " A  \tA A界\n\n界界 A\n", 18., 43.)?,
            ["A A", "A", "界", "", "界", "界", "A"]
        );
        assert_eq!(wrap_lines(&font, "界A", 18., 1.)?, ["界", "A"]);
        assert!(wrap_lines(&font, "A?", 18., 43.).is_err());
        Ok(())
    }
}
