//! Game-over image and system-font text on ordinary UI surfaces.
use super::*;
use resonance_game::game_over::{Assets as Prepared, Screen};

#[derive(Clone)]
pub(crate) struct Artwork {
    pub(super) data: Prepared,
    pub(super) surfaces: [Surface; 3],
    canvas: Option<DrawList>,
}
impl Artwork {
    pub(super) fn background_image(&self) -> &Handle<Image> {
        &self.surfaces[0].source
    }

    pub(super) fn font_image(&self) -> &Handle<Image> {
        &self.surfaces[1].source
    }

    fn black() -> Image {
        pixel([0, 0, 0, 255])
    }
    pub(super) fn font(data: &Prepared, formats: CompressedImageFormats) -> Result<Image> {
        let font = &data.font;
        ui_image(
            &font.texture,
            [font.width, font.height],
            false,
            formats,
            &|path| Ok(data.files.read(path)?.to_vec()),
        )
    }

    pub(super) fn background(data: &Prepared, formats: CompressedImageFormats) -> Result<Image> {
        let background = &data.art.background;
        Ok(data
            .files
            .diagnostics()
            .attempt(
                "game-over background",
                ui_image(
                    &background.path,
                    [background.width, background.height],
                    false,
                    formats,
                    &|path| Ok(data.files.read(path)?.to_vec()),
                ),
            )?
            .unwrap_or_else(Self::black))
    }

    pub fn load(
        data: &Prepared,
        image_assets: &mut Assets<Image>,
        formats: CompressedImageFormats,
    ) -> Result<Self> {
        let font = image_assets.add(Self::font(data, formats)?);
        // The backdrop can change with the language, even after a black fallback.
        // Always give the fade layer its own image.
        let black = image_assets.add(Self::black());
        let background = image_assets.add(Self::background(data, formats)?);
        Ok(Self {
            data: data.clone(),
            surfaces: [
                Surface::plain(background),
                Surface::new(font, [data.font.width, data.font.height]),
                Surface::plain(black),
            ],
            canvas: None,
        })
    }
    pub fn load_menu(&self, server: &AssetServer, resident: &Resident) -> Result<MenuOverlay> {
        MenuOverlay::load_with(
            |path| Ok(self.data.files.read(path)?.to_vec()),
            self.data
                .files
                .library()
                .context("game-over menu needs a captured library")?,
            server,
            self.data.files.diagnostics(),
            resident,
        )
    }
    pub fn prepare(&mut self, commands: &mut Commands) {
        self.canvas
            .get_or_insert_with(|| DrawList::new(commands, default()));
    }
    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.canvas.iter().map(|pass| pass.entity)
    }
    pub fn ready(&self, images: &Assets<Image>) -> bool {
        self.canvas.is_some()
            && self
                .surfaces
                .iter()
                .all(|surface| surface.images_ready(images))
    }
    pub fn render(
        &mut self,
        screen: &Screen,
        fraction: f32,
        commands: &mut Commands,
    ) -> Result<()> {
        let canvas = self
            .canvas
            .as_ref()
            .context("game-over artwork was not prepared")?;
        let font = &self.data.font;
        let mut text = Batch::default();
        centered(&mut text, font, &self.data.art.caption, 13., 416., 255)?;
        for (i, caption) in self.data.art.choices.iter().enumerate() {
            centered(
                &mut text,
                font,
                caption,
                17.,
                240. + i as f32 * 50.,
                if screen.selected == i { 255 } else { 64 },
            )?;
        }
        let [background, letters, fade] = &self.surfaces;
        let depth = super::battle_ui::game_over_depth();
        canvas.paint(commands, |draw| {
            draw(depth, background, &Batch::screen(1.));
            draw(depth + 1., letters, &text);
            draw(
                depth + 2.,
                fade,
                &Batch::screen(screen.fade_alpha(fraction) / 255.),
            );
        });
        Ok(())
    }
    pub fn hide(&mut self, commands: &mut Commands) {
        if let Some(pass) = &self.canvas {
            pass.clear(commands);
        }
    }
    pub fn despawn(self, world: &mut World) {
        for entity in self.entities() {
            resident::retire(world, entity);
        }
    }
}

fn centered(
    batch: &mut Batch,
    font: &BitmapFont,
    text: &str,
    single_width: f32,
    y: f32,
    intensity: u8,
) -> Result<()> {
    let start = batch.len();
    let mut x = 0.;
    let rgb = f32::from(intensity) / 255.;
    let color = [rgb, rgb, rgb, 1.];
    for character in text.chars() {
        let glyph = font
            .glyphs
            .get(&character)
            .context("uncooked game-over glyph")?;
        let single = resonance_content::font::is_single_byte(character);
        let drawn = if single { single_width } else { 25. };
        batch.quad(bounds([x, y, drawn, 25.]), glyph_uv(glyph.rect), color);
        x += (if single { single_width / 17. } else { 1. }) * glyph.advance as f32;
    }
    let glyphs = &mut batch[start..];
    if !glyphs.is_empty() {
        let (left, right) = horizontal_extent(glyphs);
        for vertex in positions_mut(glyphs) {
            vertex[0] -= (left + right) / 2.;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn centered_text_uses_the_bounds_of_its_rendered_glyphs() -> Result<()> {
        let font = fixture::font(64, [1, 1, 24, 24], [('A', 20), ('B', 10), (' ', 6)]);
        for text in ["A", "AB", "BA", ""] {
            let mut batch = Batch::default();
            centered(&mut batch, &font, text, 17., 240., 64)?;
            assert_eq!(batch.len(), text.len());
            if !text.is_empty() {
                let (left, right) = horizontal_extent(&batch);
                assert!((left + right).abs() < 0.001, "{text} was not centered");
                assert!(
                    batch
                        .iter()
                        .all(|q| (q.positions[1][0] - q.positions[0][0] - 17.).abs() < 0.001)
                );
                assert_eq!(batch[0].colors[0], [64. / 255., 64. / 255., 64. / 255., 1.]);
            }
        }
        Ok(())
    }
}
