//! Text formatting and bitmap glyph operations shared by menu paint programs.
use super::shapes::{at, dimension};
use super::*;
use resonance_content::input::Keymap;
use resonance_game::menu::script::paint::Operation;

impl Canvas<'_, '_> {
    pub(super) fn lettering(&mut self, op: Operation) -> Result<i32> {
        use Operation::*;
        let text = |id| self.strings.text(id).map_err(anyhow::Error::msg);
        let rich = |id: i32| {
            self.rich
                .get(!id as usize)
                .context("unknown rich text handle")
        };
        let line = |id, row: i32| {
            rich(id)?
                .lines
                .get(usize::try_from(row)?)
                .context("invalid rich text row")
        };
        match op {
            HalfCells([id]) => return Ok(paint_art::half_cells(text(id)?)),
            Measure([id, w]) => {
                return Ok(self.draw.text_width(text(id)?, dimension(w)?)?.to_bits() as i32);
            }
            Wrapped([id, w, max]) => {
                let lines = self
                    .draw
                    .wrap_notice(text(id)?, dimension(w)?, dimension(max)?)?;
                return self.string(lines.join("\n"));
            }
            RichLines([id]) => return Ok(i32::try_from(rich(id)?.lines.len())?),
            RichWidth([id, row, w]) => {
                return Ok(self
                    .draw
                    .menu_line_width(line(id, row)?, dimension(w)?)?
                    .to_bits() as i32);
            }
            HeadingMark([x, y, w]) => {
                return Ok(self.draw.heading_mark(at(x, y)?, dimension(w)?)?.to_bits() as i32);
            }
            RichLine([id, row, x, y, w]) => {
                self.draw
                    .menu_line(line(id, row)?, at(x, y)?, dimension(w)?)?;
            }
            Prompt([tag, x, y, size, default_keys]) => {
                let action = paint_art::button(tag)?;
                let position = at(x, y)?;
                let size = dimension(size)?;
                let map = if default_keys != 0 {
                    &Keymap::default()
                } else if let Some(settings) = self.draw.preferences {
                    &settings.keymap
                } else {
                    &self.party()?.settings.preferences.keymap
                };
                if let Some(input) =
                    crate::input_icons::action_input(map, action, self.draw.prompt_device)
                {
                    self.draw.physical_icon(input, position, size)?;
                }
            }
            Button([id, x, y]) => self.draw.button(usize::try_from(id)?, at(x, y)?)?,
            _ => return self.shape(op),
        }
        Ok(0)
    }
}

impl Drawing<'_> {
    pub(super) fn heading_mark(&mut self, [x, y]: [f32; 2], width: f32) -> Result<f32> {
        if let Some(index) = self.window().heading {
            self.spec.texture(index)?;
            self.quad_role(
                DrawRole::Frame(0),
                MaterialKey::Texture(index),
                [x, y, x + 32., y + 32.],
                [0., 0., 32., 32.],
                [1.; 4],
            );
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
