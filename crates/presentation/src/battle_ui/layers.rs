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
    /// An unavailable optional image still warms a valid binding but cannot draw.
    pub(super) omitted: bool,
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
            omitted: false,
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
        inventory: &resident::Inventory,
    ) {
        // Canvases need distinct slots, but identical layers may share a material.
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
        self.rendered
            .get_or_insert_with(|| Layer::new(self.material.clone(), self.depth, commands));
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
        if self.omitted {
            batch.clear();
        }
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
    fn position(&self, commands: &mut Commands) {
        if let Some(layer) = &self.rendered {
            // Battle publication follows transform propagation.
            let pose = Transform::from_xyz(0., 0., self.depth);
            commands
                .entity(layer.entity)
                .insert((pose, GlobalTransform::from(pose)));
        }
    }

    pub(super) fn restore(&mut self, rendered: &Layer, commands: &mut Commands) {
        let mut layer = rendered.clone();
        #[cfg(test)]
        {
            layer.uploaded = None;
        }
        layer.visible = false;
        self.material.clone_from(&layer.material);
        self.rendered = Some(layer);
        self.position(commands);
    }

    pub(super) fn set_depth(&mut self, depth: f32, commands: &mut Commands) {
        if self.depth != depth {
            self.depth = depth;
            self.position(commands);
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
    batch[0].clip_axis::<1>(238., 232.);
    batch[0].pattern = Some([[96., 64.]; 4]);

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

/// Allocation, binding and warmup must walk the same layers in the same order.
macro_rules! hud_layers {
    ($($group:ident: $ty:ty,)*) => {
        pub(super) struct UiLayers {
            $(pub(super) $group: $ty,)*
            pub(super) transition: HudLayer,
        }
        impl UiLayers {
            pub(super) fn iter(&self) -> impl Iterator<Item = &HudLayer> {
                [$(self.$group.as_slice(),)*].into_iter().flatten().chain([&self.transition])
            }
            pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = &mut HudLayer> {
                [$(self.$group.as_mut_slice(),)*].into_iter().flatten().chain([&mut self.transition])
            }
        }
    };
}

hud_layers! {
    portraits: [HudLayer; 9],
    petrified_portraits: [HudLayer; 9],
    stat_icons: [HudLayer; 10],
    unison: Vec<HudLayer>,
    commands: [HudLayer; 4],
    ribbons: [HudLayer; 3],
    results: [HudLayer; 5],
    notice: Vec<HudLayer>,
    labels: [HudLayer; 2],
    scan: Vec<HudLayer>,
    vitals: [HudLayer; 5],
    numbers: [HudLayer; 2],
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
            vitals: [
                palette.prompt.clone(),
                solid(Vitals),
                text(Vitals),
                palette
                    .font
                    .at(Vitals, 2.)
                    .effect(TextureEffect::GlyphPattern),
                // Command labels cover both ordinary and patterned vitals.
                palette.font.at(Vitals, 3.),
            ],
            // Above the unison frame and escape art at Meters + 1.
            numbers: [palette.font.at(Meters, 1.5), text(Recovery)],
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
        }
    }
}
