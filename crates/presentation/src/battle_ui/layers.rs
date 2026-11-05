use super::*;

/// Back-to-front HUD order. Shared menu planes start in the Menus band.
#[derive(Clone, Copy)]
#[repr(u16)]
pub(super) enum Depth {
    Background = 0,
    Labels = 10,
    Combo = 20,
    Meters = 30,
    Party = 40,
    Vitals = 50,
    Cutin = 60,
    Notice = 70,
    Recovery = 80,
    Enemies = 90,
    Scan = 232,
    Unison = 140,
    Commands = 190,
    Menus = 200,
    Results = 310,
    VictoryFade = 315,
    TechnicalSmash = 320,
    GameOver = 800,
    Transition = 900,
}
impl Depth {
    pub(super) fn value(self) -> f32 {
        self as u16 as f32
    }
}

#[derive(Clone)]
pub(super) struct HudLayer {
    scratch: Batch,
    pub(super) material: Handle<Surface>,
    pub(super) rendered: Option<Layer>,
    pub(super) image: Handle<Image>,
    pub(super) size: [u32; 2],
    offset: [i16; 2],
    pub(super) depth: f32,
    pub(super) nearest: bool,
    pub(super) interpolation: UiInterpolation,
    pub(super) texture_effect: TextureEffect,
}
impl HudLayer {
    pub(super) fn new(image: Handle<Image>, size: [u32; 2], depth: Depth) -> Self {
        Self {
            image,
            scratch: default(),
            material: default(),
            rendered: None,
            size,
            offset: [0; 2],
            depth: depth.value(),
            nearest: false,
            interpolation: UiInterpolation::Centroid,
            texture_effect: TextureEffect::Plain,
        }
    }
    pub(super) fn texture(
        image: Handle<Image>,
        texture: &resonance_content::font::UiTexture,
        depth: Depth,
    ) -> Self {
        Self::new(image, [texture.width, texture.height], depth)
    }
    pub(super) fn hud(
        image: Handle<Image>,
        region: &resonance_content::battle_ui::HudImage,
        depth: Depth,
    ) -> Self {
        Self {
            offset: region.offset,
            ..Self::texture(image, &region.texture, depth)
        }
    }
    pub(super) fn offset_depth(mut self, offset: f32) -> Self {
        self.depth += offset;
        self
    }
    pub(super) fn nearest(mut self) -> Self {
        self.nearest = true;
        self
    }
    /// Bitmap glyphs retain their original pixel-center lookup under MSAA.
    pub(super) fn pixel_center(mut self) -> Self {
        self.interpolation = UiInterpolation::Center;
        self
    }
    pub(super) fn at(&self, depth: Depth, offset: f32) -> Self {
        Self {
            depth: depth.value() + offset,
            ..self.clone()
        }
    }
    pub(super) fn effect(mut self, effect: TextureEffect) -> Self {
        self.texture_effect = effect;
        self
    }

    pub(super) fn bind(
        &mut self,
        nearest: &Handle<Image>,
        materials: &mut Assets<Surface>,
        resident: &Resident,
    ) {
        // Canvases need distinct slots, but identical layers may share a material.
        let inventory = resident.0.lock().unwrap();
        self.material = match inventory
            .hud
            .get(&GraphicsKey::of(self))
            .and_then(|layers| layers.first())
        {
            Some(layer) => layer.material.clone(),
            None => {
                let mut surface = Surface::plain(self.image.clone());
                if self.nearest {
                    surface.sampling = nearest.clone();
                }
                surface.interpolation = self.interpolation;
                surface.texture_effect = self.texture_effect;
                materials.add(surface)
            }
        };
    }

    pub(super) fn prepare(&mut self, commands: &mut Commands) {
        if self.rendered.is_some() {
            return;
        }
        self.rendered = Some(Layer::new(self.material.clone(), self.depth, commands));
    }
    /// Return the empty buffers retained after the last successful publication.
    /// Draws own the batch until completion, so a failed draw leaves the GPU unchanged.
    pub(super) fn begin(&mut self) -> Batch {
        std::mem::take(&mut self.scratch)
    }

    pub(super) fn upload(&mut self, mut batch: Batch, commands: &mut Commands) -> Result<()> {
        let layer = self
            .rendered
            .as_mut()
            .context("battle HUD layer was not prepared")?;
        batch.translate_uv(self.offset);
        layer.publish_ref(&batch, self.size, commands);
        batch.clear();
        self.scratch = batch;
        Ok(())
    }
    pub(super) fn show(&mut self, visible: bool, commands: &mut Commands) {
        if let Some(layer) = &mut self.rendered {
            layer.show(visible, commands);
        }
    }
    pub(super) fn set_depth(&mut self, depth: f32, commands: &mut Commands) {
        if self.depth != depth {
            self.depth = depth;
            if let Some(layer) = &self.rendered {
                // Battle publication follows transform propagation.
                let transform = Transform::from_xyz(0., 0., depth);
                commands
                    .entity(layer.entity)
                    .insert((transform, GlobalTransform::from(transform)));
            }
        }
    }
}

#[test]
fn hud_upload_translates_clipped_sprite_and_pattern_coordinates() -> Result<()> {
    let region = serde_json::from_value(serde_json::json!({
        "image": "ui/battle/hud.ktx2", "size": [512, 512], "offset": [-16, 32]
    }))?;
    let mut layer = HudLayer::hud(Handle::default(), &region, Depth::Notice);
    let mut batch = Batch::default();
    batch.quad([0., 0., 8., 8.], [64., 48., 72., 56.], [1.; 4]);
    batch.clip_vertical(0, 238., 232.);
    batch.pattern_uv = vec![[96., 64.]; 4];

    let mut world = World::new();
    layer.prepare(&mut world.commands());
    layer.upload(batch, &mut world.commands())?;
    let mut frame = crate::materials::GeometryFrame::default();
    layer.rendered.unwrap().geometry.append_to(&mut frame);
    frame.finish();
    let vertex = &frame.vertices[0];
    assert_eq!(vertex.uv, [48., 82.].map(|v| v / 512.));
    assert_eq!(vertex.pattern_uv, [80., 96.].map(|v| v / 512.));
    assert_eq!(vertex.bounds, [48., 80., 56., 88.].map(|v| v / 512.));
    Ok(())
}

pub(super) fn begin(layers: &mut [HudLayer]) -> Vec<Batch> {
    layers.iter_mut().map(HudLayer::begin).collect()
}

pub(super) fn upload(
    layers: &mut [HudLayer],
    batches: impl IntoIterator<Item = Batch>,
    commands: &mut Commands,
) -> Result<()> {
    for (layer, batch) in layers.iter_mut().zip(batches) {
        layer.upload(batch, commands)?;
    }
    Ok(())
}

/// All HUD groups request images from the same texture queue.
pub(super) struct Palette<'a> {
    pub(super) solid: HudLayer,
    pub(super) font: HudLayer,
    pub(super) main_font: HudLayer,
    pub(super) prompt: HudLayer,
    pub(super) load: &'a mut dyn FnMut(String, bool, bool) -> Handle<Image>,
}
impl Palette<'_> {
    pub(super) fn hud(
        &mut self,
        region: &resonance_content::battle_ui::HudImage,
        depth: Depth,
        required: bool,
    ) -> HudLayer {
        let image = (self.load)(region.texture.path.clone(), false, required);
        HudLayer::hud(image, region, depth)
    }
    pub(super) fn texture(
        &mut self,
        texture: &resonance_content::font::UiTexture,
        depth: Depth,
        repeat: bool,
        required: bool,
    ) -> HudLayer {
        let image = (self.load)(texture.path.clone(), repeat, required);
        HudLayer::texture(image, texture, depth)
    }
}

pub(super) struct UiLayers {
    pub(super) portraits: [HudLayer; 9],
    pub(super) petrified_portraits: [HudLayer; 9],
    pub(super) stat_icons: [HudLayer; 10],
    pub(super) rhythm_prompt: HudLayer,
    pub(super) unison: Vec<HudLayer>,
    pub(super) gauges: HudLayer,
    pub(super) font: HudLayer,
    pub(super) patterned_vitals: HudLayer,
    pub(super) reserved_commands: HudLayer,
    pub(super) commands: [HudLayer; 4],
    pub(super) ribbons: [HudLayer; 3],
    pub(super) results: [HudLayer; 5],
    pub(super) notice: Vec<HudLayer>,
    pub(super) labels: [HudLayer; 2],
    pub(super) floating: HudLayer,
    pub(super) recovery: HudLayer,
    pub(super) scan: Vec<HudLayer>,
    pub(super) transition: HudLayer,
}
impl UiLayers {
    pub(super) fn load(palette: &mut Palette, art: &Art, enemies: &[EnemyHud]) -> Self {
        use Depth::*;
        let portraits = art.portraits.each_ref().map(|portrait| match portrait {
            Some(texture) => palette
                .texture(texture, Party, true, false)
                .offset_depth(1.),
            None => palette.solid.at(Party, 0.),
        });
        let stat_icons = std::array::from_fn(|index| {
            use party::StatusIcon::{DownArrow, UpArrow};
            let layer = palette.hud(&art.stat_icons[index], Vitals, true);
            if [UpArrow as usize, DownArrow as usize].contains(&index) {
                layer.offset_depth(1.)
            } else {
                layer
            }
        });
        let notice = notice::layers(art, enemies, palette);
        let unison = unison::layers(palette, &notice);
        let scan = items::layers(art, palette);
        let commands = palette.texture(&art.commands.texture, Commands, false, true);
        let solid = |depth| palette.solid.at(depth, 0.);
        let text = |depth| palette.font.at(depth, 1.);
        let main_text = |depth| palette.main_font.at(depth, 1.);
        Self {
            notice,
            unison,
            scan,
            labels: [solid(Labels), text(Labels)],
            gauges: solid(Vitals),
            font: text(Vitals),
            patterned_vitals: palette
                .font
                .at(Vitals, 2.)
                .effect(TextureEffect::GlyphPattern),
            reserved_commands: palette.font.at(Vitals, 3.),
            // Above the unison frame and escape art at Meters + 1.
            floating: palette.font.at(Meters, 1.5),
            recovery: text(Recovery),
            transition: solid(Transition),
            commands: [
                solid(Commands),
                commands.offset_depth(1.),
                palette.main_font.at(Commands, 2.),
                palette.font.at(Commands, 2.),
            ],
            ribbons: [solid(Commands), main_text(Commands), text(Commands)],
            results: [
                solid(Results),
                main_text(Results),
                text(Results),
                palette.prompt.at(Results, 2.),
                palette.solid.at(Results, 2.),
            ],
            petrified_portraits: portraits
                .clone()
                .map(|layer| layer.effect(TextureEffect::RedChannel)),
            portraits,
            stat_icons,
            rhythm_prompt: palette.prompt.clone(),
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &HudLayer> {
        self.portraits
            .iter()
            .chain(&self.petrified_portraits)
            .chain(&self.stat_icons)
            .chain(&self.unison)
            .chain(&self.commands)
            .chain(&self.ribbons)
            .chain(&self.results)
            .chain(&self.notice)
            .chain(&self.labels)
            .chain(&self.scan)
            .chain([
                &self.rhythm_prompt,
                &self.gauges,
                &self.font,
                &self.patterned_vitals,
                &self.reserved_commands,
                &self.floating,
                &self.recovery,
                &self.transition,
            ])
    }
    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = &mut HudLayer> {
        self.portraits
            .iter_mut()
            .chain(&mut self.petrified_portraits)
            .chain(&mut self.stat_icons)
            .chain(&mut self.unison)
            .chain(&mut self.commands)
            .chain(&mut self.ribbons)
            .chain(&mut self.results)
            .chain(&mut self.notice)
            .chain(&mut self.labels)
            .chain(&mut self.scan)
            .chain([
                &mut self.rhythm_prompt,
                &mut self.gauges,
                &mut self.font,
                &mut self.patterned_vitals,
                &mut self.reserved_commands,
                &mut self.floating,
                &mut self.recovery,
                &mut self.transition,
            ])
    }
}
