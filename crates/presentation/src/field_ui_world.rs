//! World prompts and skits share the field bitmap font and portrait renderer.
use super::*;
#[path = "field_ui_world_map.rs"]
mod map;

pub(crate) struct Artwork {
    pub(crate) common: super::Artwork,
    graphics: Graphics,
    camera_mode: Option<bool>,
    camera_notice: Option<u32>,
}
impl Artwork {
    pub(crate) fn set_prompt_device(&mut self, device: crate::input_icons::PromptDevice) {
        self.common.set_prompt_device(device);
    }
    pub fn load(
        files: &resonance_content::prepared::Files,
        server: &AssetServer,
        commands: &mut Commands,
        materials: &mut Assets<Surface>,
        images: &mut Assets<Image>,
        resident: &Resident,
    ) -> Result<Self> {
        let mut common = super::Artwork::load_shared(
            files,
            &BTreeMap::new(),
            server,
            materials,
            images,
            resident,
        )?;
        common.prepare(commands, materials);
        common.images.extend(common.menu.prepare_world_maps()?);
        let graphics = match resident.0.lock().unwrap().world.clone() {
            Some(graphics) => graphics,
            None => Graphics::prepare(&common.menu, &common.surfaces[FONT_ATLAS], commands)?,
        };
        Ok(Self {
            common,
            graphics,
            camera_mode: None,
            camera_notice: None,
        })
    }
    pub fn ready(&self, images: &Assets<Image>, server: &AssetServer) -> Result<bool> {
        Ok(self.common.essential_ready(images, server)? && self.common.ready(images))
    }
    pub fn despawn(mut self, world: &mut World) {
        self.graphics.map.despawn(world);
        resident::retire(world, self.graphics.layer.entity);
        self.common.despawn(world);
    }
    #[allow(clippy::too_many_arguments)] // Shared UI artwork and Bevy asset stores.
    pub fn render(
        &mut self,
        session: &resonance_game::overworld::Session,
        mut prediction: Option<&mut crate::field_view::Prediction>,
        text: &resonance_content::session::GameText,
        resolution: crate::Resolution,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        materials: &mut Assets<Surface>,
        server: &AssetServer,
    ) -> Result<()> {
        let mut batch = Batch::default();
        let camera_mode = session.travel.state().alternate_perspective;
        if self
            .camera_mode
            .is_some_and(|previous| previous != camera_mode)
        {
            self.camera_notice = Some(session.events.tick());
        }
        self.camera_mode = Some(camera_mode);
        if session.player_has_control()
            && self
                .camera_notice
                .is_some_and(|start| session.events.tick().saturating_sub(start) < 120)
        {
            skit::centered(
                &mut batch,
                &self.common.font,
                self.common.menu.label(if camera_mode {
                    "world_camera_far"
                } else {
                    "world_camera_near"
                })?,
                408.,
                18.,
                1.,
                false,
            )?;
        }
        self.graphics.map.render(
            &self.common.menu,
            session,
            prediction
                .as_ref()
                .and_then(|p| p.world().map(|w| (&w.session, p.alpha))),
            &mut batch,
            commands,
        )?;
        if let Some((line, alpha)) = session.cinematic.as_ref().and_then(|c| c.dialogue()) {
            let alpha = prediction
                .as_ref()
                .and_then(|p| {
                    let (next, b) = p.world()?.session.cinematic.as_ref()?.dialogue()?;
                    (next.text == line.text && next.speaker == line.speaker)
                        .then_some(alpha + (b - alpha) * p.alpha)
                })
                .unwrap_or(alpha);
            let name = session
                .events
                .world
                .party
                .as_ref()
                .and_then(|party| party.member(&line.speaker))
                .and_then(|member| member.saved_name(self.common.font.as_ref()))
                .or_else(|| {
                    text.characters
                        .get(&line.speaker)
                        .map(|name| name.as_str().into())
                });
            if self.common.spec.layout.widescreen {
                widescreen_subtitle(
                    &mut batch,
                    &self.common,
                    resolution,
                    &line.text,
                    name.as_deref(),
                    alpha,
                )?;
            } else {
                let font = &self.common.font;
                let lines = line.text.lines();
                let y = 424. - lines.clone().count() as f32 * 26.;
                batch.quad(
                    [0., y - 16., 640., 440.],
                    [0.5; 4],
                    [0., 0., 0., alpha * 0.5],
                );
                let width = lines
                    .clone()
                    .map(|line| cinematic_width(font, line, 24.))
                    .collect::<Result<Vec<_>>>()?
                    .into_iter()
                    .fold(0., f32::max);
                let x = ((640. - width) / 2.).trunc();
                for (index, line) in lines.enumerate() {
                    let position = [x, y + 8. + index as f32 * 26.];
                    cinematic_text(&mut batch, font, line, position, 24., alpha)?;
                }
                if let Some(name) = name.as_deref() {
                    let width = cinematic_width(font, name, 16.)?;
                    cinematic_text(&mut batch, font, name, [x - width, y - 8.], 16., alpha)?;
                }
            }
        }
        let menu = &self.common.menu;
        let prompt = match session.prompt() {
            Some(resonance_game::overworld::Prompt::ChangeWorld { destination }) => Some(
                if *destination == resonance_game::overworld::World::Sylvarant {
                    menu.world_label("world_to_sylvarant", "Go to Sylvarant?")
                } else {
                    menu.world_label("world_to_tethe_alla", "Go to Tethe'alla?")
                }
                .into(),
            ),
            Some(resonance_game::overworld::Prompt::Enter { name, .. }) => Some(name.clone()),
            Some(resonance_game::overworld::Prompt::Guidepost { name }) => Some(
                menu.world_label(
                    "world_guidepost",
                    "Long-range Mode is now available in\n%s.",
                )
                .replace("%s", name),
            ),
            Some(resonance_game::overworld::Prompt::Item { item, received }) => {
                let template = if *received {
                    menu.world_label("world_item", "Obtained %s.")
                } else {
                    menu.world_label(
                        "world_item_full",
                        "Found %s,\nbut you cannot carry any more.",
                    )
                };
                Some(template.replace(
                    "%s",
                    text.items.get(item).context("world item name missing")?,
                ))
            }
            None => None,
        };
        self.common
            .render_world_notifications(session, prediction.as_deref_mut(), commands)?;
        if !batch.indices.is_empty() {
            self.graphics.layer.update(
                batch.clone(),
                [self.common.font.width, self.common.font.height],
            );
        }
        self.graphics
            .layer
            .show(!batch.indices.is_empty(), commands);
        self.common.resolution = resolution;
        if !self.common.skits.render(
            session.active_skit.as_ref(),
            prediction.as_ref().and_then(|p| {
                p.world()?
                    .session
                    .active_skit
                    .as_ref()
                    .map(|s| (s, p.alpha))
            }),
            &self.common.font,
            resolution,
            commands,
            images,
            materials,
            server,
        )? {
            return Ok(());
        }
        let empty_dialogue = BTreeMap::new();
        let (world, dialogue) = session
            .active_skit
            .as_ref()
            .map_or((&session.events.world, &empty_dialogue), |skit| {
                (&skit.events.world, &skit.dialogue)
            });
        self.common.render_dialogue(
            world,
            dialogue,
            world,
            prediction.as_deref(),
            session
                .active_skit
                .as_ref()
                .map_or(session.events.tick(), |skit| skit.events.tick()),
            &BTreeMap::new(),
            commands,
            materials,
        )?;
        self.common.menu.render(
            menu::Source::World(session, prompt.as_deref()),
            &self.common.font,
            &self.common.spec,
            session
                .menu
                .as_ref()
                .map_or(session.events.tick(), |m| m.tick),
            resolution,
            prediction,
            commands,
        )
    }
}

// The widescreen cutscene uses a 1280×720 canvas. Its bar reserves 30 pixels
// per line, while the text printer advances by the glyph height plus three.
fn widescreen_subtitle(
    batch: &mut Batch,
    art: &super::Artwork,
    resolution: crate::Resolution,
    text: &str,
    name: Option<&str>,
    alpha: f32,
) -> Result<()> {
    let lines = text.lines();
    let top = 644. - lines.clone().count() as f32 * 30.;
    let [left, _, right, _] = resolution.ui_rect();
    batch.quad(
        [left, (top - 22.) / 1.5, right, 666. / 1.5],
        [0.5; 4],
        [0., 0., 0., alpha * 0.5],
    );

    let texels = |c| art.spec.glyph_widths.get(&c).copied().unwrap_or(48).min(48);
    let width = |s: &str, height: f32| {
        s.chars()
            .map(|c| (f32::from(texels(c)) * height / 48.).trunc())
            .sum::<f32>()
    };
    let mut draw = |s: &str, mut x: f32, y: f32, height: f32| -> Result<()> {
        for c in s.chars() {
            let glyph = art.font.glyphs.get(&c).context("missing cinematic glyph")?;
            let source_width = texels(c);
            let w = f32::from(source_width) * height / 48.;
            let left = 320. + (x - 640.) / 1.5;
            // The printer samples one texel down and two beyond the advance.
            let mut uv = dialogue_uv(glyph.rect, Some(source_width + 2));
            let offset = glyph.rect[3] as f32 / 48.;
            uv[1] += offset;
            uv[3] += offset;
            batch.quad(
                [left, y / 1.5, left + w / 1.5, (y + height) / 1.5],
                uv,
                [1., 1., 1., alpha],
            );
            x += w.trunc();
        }
        Ok(())
    };
    let widest = lines
        .clone()
        .map(|line| width(line, 28.))
        .fold(0., f32::max);
    let x = ((1280. - widest) / 2.).trunc();
    let y = top + 9.;
    for (index, line) in lines.enumerate() {
        draw(line, x, y + index as f32 * 31., 28.)?;
    }
    if let Some(name) = name {
        draw(name, x - width(name, 22.), y - 22., 22.)?;
    }
    Ok(())
}

fn cinematic_width(font: &BitmapFont, text: &str, height: f32) -> Result<f32> {
    let characters: Vec<_> = text.chars().collect();
    characters
        .iter()
        .enumerate()
        .map(|(index, &c)| {
            let narrow = resonance_content::font::is_single_byte(c);
            let measure = if narrow {
                characters.get(index + 1).copied().unwrap_or(' ')
            } else {
                c
            };
            let glyph = font
                .glyphs
                .get(&measure)
                .context("missing cinematic glyph")?;
            Ok((glyph.advance as f32 * height / if narrow { 34. } else { 25. }).trunc())
        })
        .sum()
}
fn cinematic_text(
    batch: &mut Batch,
    font: &BitmapFont,
    text: &str,
    [mut x, y]: [f32; 2],
    height: f32,
    alpha: f32,
) -> Result<()> {
    for c in text.chars() {
        let glyph = font.glyphs.get(&c).context("missing cinematic glyph")?;
        let narrow = resonance_content::font::is_single_byte(c);
        let width = height * if narrow { 0.5 } else { 1. };
        batch.quad(
            [x, y, x + width, y + height],
            glyph_uv(glyph.rect),
            [1., 1., 1., alpha],
        );
        x += (glyph.advance as f32 * height / if narrow { 34. } else { 25. }).trunc();
    }
    Ok(())
}

#[derive(Clone)]
pub(super) struct Graphics {
    layer: Layer,
    map: map::Artwork,
}
impl Graphics {
    pub(super) fn prepare(
        menu: &menu::MenuArtwork,
        font: &Handle<Surface>,
        commands: &mut Commands,
    ) -> Result<Self> {
        let map = map::Artwork::prepare(menu, commands)?;
        let layer = Layer::new(font.clone(), 3., commands);
        Ok(Self { layer, map })
    }
    pub(super) fn layers(&self) -> impl Iterator<Item = &Layer> {
        std::iter::once(&self.layer).chain(self.map.layers())
    }
}
