//! World prompts and skits share the field bitmap font and portrait renderer.
use super::*;
use resonance_game::overworld::Session;
#[path = "field_ui_world_map.rs"]
mod map;

pub(crate) struct Artwork {
    pub(crate) common: super::Artwork,
    graphics: DrawList,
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
        images: &mut Assets<Image>,
        resident: &Resident,
    ) -> Result<Self> {
        let mut common = super::Artwork::load_shared(files, server, images, resident)?;
        // Validate before allocating canvases. A language switch may replace these images later.
        let _ = common.menu.world_images()?;
        common.prepare(commands);
        let graphics = match resident.0.lock().unwrap().world.clone() {
            Some(graphics) => graphics,
            None => DrawList::new(commands, default()),
        };
        Ok(Self {
            common,
            graphics,
            camera_mode: None,
            camera_notice: None,
        })
    }
    pub fn ready(&self, images: &Assets<Image>, server: &AssetServer) -> Result<bool> {
        let mut ready = self.common.essential_ready(images, server)?;
        for image in self.common.menu.world_images()? {
            ready &= crate::field_view::image_ready(server, images, image)?;
        }
        Ok(ready && self.common.ready(images))
    }
    pub fn despawn(mut self, world: &mut World) {
        resident::retire(world, self.graphics.entity);
        self.common.despawn(world);
    }
    #[allow(clippy::too_many_arguments)] // Shared UI artwork and Bevy asset stores.
    pub fn render(
        &mut self,
        session: &Session,
        viewer: Option<&crate::menu_scene::Viewer>,
        mut prediction: Option<&mut crate::field_view::Prediction>,
        resolution: crate::Resolution,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        server: &AssetServer,
    ) -> Result<()> {
        let mut batch = Batch::default();
        let menu = &self.common.menu;
        let font = self.common.font().as_ref();
        let tick = session.events.tick();
        let camera_mode = session.travel.state().alternate_perspective;
        if self
            .camera_mode
            .replace(camera_mode)
            .is_some_and(|old| old != camera_mode)
        {
            self.camera_notice = Some(tick);
        }
        if session.player_has_control()
            && self
                .camera_notice
                .is_some_and(|start| tick.saturating_sub(start) < 120)
        {
            skit::centered(
                &mut batch,
                font,
                menu.label(if camera_mode {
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
        let future = prediction
            .as_ref()
            .and_then(|p| Some((&p.world()?.session, p.alpha)));
        let map = menu.world_map_art(session.travel.state().world.index())?;
        let (atlas, sprites) = menu.world_hud_art()?;
        let (background, compass) = map::draw(session, future, &mut batch, map.size, sprites);
        if let Some((line, alpha)) = session.cinematic.as_ref().and_then(|c| c.dialogue()) {
            let alpha = future
                .and_then(|(session, t)| {
                    let (next, b) = session.cinematic.as_ref()?.dialogue()?;
                    (next.text == line.text && next.speaker == line.speaker)
                        .then_some(alpha + (b - alpha) * t)
                })
                .unwrap_or(alpha);
            let name = session
                .events
                .world
                .party
                .as_ref()
                .and_then(|party| party.member(&line.speaker))
                .and_then(|member| member.saved_name(font))
                .or_else(|| {
                    session
                        .events
                        .resources()
                        .character_name(&line.speaker)
                        .map(Into::into)
                });
            let spec = &menu.skin().dialogue;
            let wide = spec.layout.widescreen.then_some(&spec.glyph_widths);
            subtitle(
                &mut batch,
                font,
                wide,
                resolution,
                &line.text,
                name.as_deref(),
                alpha,
            )?;
        }
        let prompt = menu.world_prompt(session)?;
        let source = Source::World(session, prompt.as_deref());
        self.graphics.paint(commands, |draw| {
            draw(2., map, &background);
            draw(3., self.common.dialogue.font(), &batch);
            draw(3.1, atlas, &compass);
        });
        let art = &mut self.common;
        art.resolution = resolution;
        art.render_prompt(source, prediction.as_deref_mut(), commands)?;
        let next = prediction.as_deref();
        if art.render_skit(source, next, commands, images, server)? {
            art.render_dialogue(source, next, &BTreeMap::new(), commands)?;
            let tick = source.menu().map_or(tick, |m| m.tick);
            art.menu
                .render_scene(source, tick, resolution, viewer, prediction, commands)?;
        }
        Ok(())
    }
}

// The widescreen cutscene uses a 1280×720 canvas. Its bar reserves 30 pixels
// per line, while the text printer advances by the glyph height plus three.
fn subtitle(
    batch: &mut Batch,
    font: &BitmapFont,
    widths: Option<&BTreeMap<char, u16>>,
    resolution: crate::Resolution,
    text: &str,
    name: Option<&str>,
    alpha: f32,
) -> Result<()> {
    use bitmap_text::{Caption, WidescreenText};
    let lines = text.lines();
    let count = lines.clone().count() as f32;
    let wide = WidescreenText {
        font,
        widths,
        scale_x: 1.,
    };
    let (printer, bar, [width, y, height, pitch, name_size]) = if widths.is_some() {
        let top = 644. - count * 30.;
        let [left, _, right, _] = resolution.ui_rect();
        (
            Caption::Wide(&wide),
            [left, (top - 22.) / 1.5, right, 666. / 1.5],
            [1280., top + 9., 28., 31., 22.],
        )
    } else {
        let top = 424. - count * 26.;
        (
            Caption::Cinema(font),
            [0., top - 16., 640., 440.],
            [640., top + 8., 24., 26., 16.],
        )
    };
    batch.quad(bar, [0.5; 4], [0., 0., 0., alpha * 0.5]);
    let mut widest = 0f32;
    for line in lines.clone() {
        widest = widest.max(printer.width(line, height)?);
    }
    let x = ((width - widest) / 2.).trunc();
    for (i, line) in lines.enumerate() {
        printer.draw(batch, line, [x, y + i as f32 * pitch], height, alpha)?;
    }
    if let Some(name) = name {
        let at = [x - printer.width(name, name_size)?, y - name_size];
        printer.draw(batch, name, at, name_size, alpha)?;
    }
    Ok(())
}
