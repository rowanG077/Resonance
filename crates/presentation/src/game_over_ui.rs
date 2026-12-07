//! Game-over image and system-font text on ordinary UI surfaces.
use super::*;
use resonance_game::game_over::{Assets as Prepared, Screen};

#[derive(Clone)]
pub(crate) struct Artwork {
    pub(super) data: Prepared,
    images: [Handle<Image>; 3],
    surfaces: [Handle<Surface>; 3],
    pub(super) layers: Vec<Layer>,
}
impl Artwork {
    pub(super) fn background_image(&self) -> &Handle<Image> {
        &self.images[0]
    }

    pub(super) fn font_image(&self) -> &Handle<Image> {
        &self.images[1]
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
        materials: &mut Assets<Surface>,
        image_assets: &mut Assets<Image>,
        formats: CompressedImageFormats,
    ) -> Result<Self> {
        let font = image_assets.add(Self::font(data, formats)?);
        // The backdrop can change with the language, even after a black fallback.
        // Always give the fade layer its own image.
        let black = image_assets.add(Self::black());
        let background = image_assets.add(Self::background(data, formats)?);
        let images = [background, font, black];
        let surfaces = images
            .each_ref()
            .map(|image| materials.add(Surface::plain(image.clone())));
        Ok(Self {
            data: data.clone(),
            images,
            surfaces,
            layers: Vec::new(),
        })
    }
    pub fn load_menu(
        &self,
        server: &AssetServer,
        materials: &mut Assets<Surface>,
        resident: &Resident,
    ) -> Result<MenuOverlay> {
        MenuOverlay::load_with(
            |path| Ok(self.data.files.read(path)?.to_vec()),
            self.data
                .files
                .library()
                .context("game-over menu needs a captured library")?,
            server,
            materials,
            self.data.files.diagnostics(),
            resident,
        )
    }
    pub fn prepare(&mut self, commands: &mut Commands) {
        if self.layers.is_empty() {
            let depth = super::battle_ui::game_over_depth();
            let [background, text, fade] = self.surfaces.clone();
            self.layers.extend([
                Layer::with_batch(background, depth, Batch::screen(1.), [1; 2], commands),
                Layer::new(text, depth + 1., commands),
                Layer::new(fade, depth + 2., commands),
            ]);
        }
    }
    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.layers.iter().map(|l| l.entity)
    }
    pub fn ready(&self, images: &Assets<Image>) -> bool {
        self.layers.len() == 3 && self.images.iter().all(|i| images.contains(i))
    }
    pub fn render(
        &mut self,
        screen: &Screen,
        fraction: f32,
        commands: &mut Commands,
    ) -> Result<()> {
        anyhow::ensure!(self.layers.len() == 3, "game-over artwork was not prepared");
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
        self.layers[1].write(&text, [font.width, font.height]);
        self.layers[2].write(&Batch::screen(screen.fade_alpha(fraction) / 255.), [1, 1]);
        for layer in &mut self.layers {
            layer.show(true, commands);
        }
        Ok(())
    }
    pub fn hide(&mut self, commands: &mut Commands) {
        Layer::hide(&mut self.layers, commands);
    }
    pub fn despawn(self, world: &mut World) {
        for layer in self.layers {
            resident::retire(world, layer.entity);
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
