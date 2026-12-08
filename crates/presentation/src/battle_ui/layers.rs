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
pub(super) struct LayerDefinition {
    pub(super) image: Handle<Image>,
    pub(super) size: [u32; 2],
    offset: [i16; 2],
    pub(super) depth: f32,
    pub(super) nearest: bool,
    pub(super) interpolation: UiInterpolation,
    pub(super) texture_effect: TextureEffect,
}
impl LayerDefinition {
    pub(super) fn new(image: Handle<Image>, size: [u32; 2], depth: Depth) -> Self {
        Self {
            image,
            size,
            offset: [0; 2],
            depth: depth.value(),
            nearest: false,
            interpolation: UiInterpolation::Centroid,
            texture_effect: TextureEffect::Plain,
        }
    }
    pub(super) fn hud(
        image: Handle<Image>,
        region: &resonance_content::battle_ui::HudImage,
        depth: Depth,
    ) -> Self {
        Self {
            offset: region.offset,
            ..Self::new(image, [region.texture.width, region.texture.height], depth)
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
    pub(super) fn at(mut self, depth: Depth) -> Self {
        self.depth = depth.value();
        self
    }
    pub(super) fn effect(mut self, effect: TextureEffect) -> Self {
        self.texture_effect = effect;
        self
    }
}

pub(super) struct HudLayer {
    pub(super) definition: LayerDefinition,
    pub(super) material: Handle<Surface>,
    pub(super) rendered: Option<Layer>,
}
impl HudLayer {
    pub(super) fn load(
        definition: LayerDefinition,
        nearest: &Handle<Image>,
        materials: &mut Assets<Surface>,
        resident: &Resident,
    ) -> Self {
        // Canvases need distinct slots, but identical layers can borrow an
        // existing material before preparation assigns their resident canvas.
        let material = resident
            .0
            .lock()
            .unwrap()
            .hud
            .get(&GraphicsKey::of(&definition))
            .and_then(|layers| layers.first())
            .map(|layer| layer.material.clone())
            .unwrap_or_else(|| {
                let image = &definition.image;
                materials.add(Surface {
                    source: image.clone(),
                    sampling: if definition.nearest {
                        nearest.clone()
                    } else {
                        image.clone()
                    },
                    frame_mask: image.clone(),
                    color_mask: image.clone(),
                    coverage: Coverage::default(),
                    interpolation: definition.interpolation,
                    additive: false,
                    texture_effect: definition.texture_effect,
                    opaque: false,
                })
            });
        Self {
            definition,
            material,
            rendered: None,
        }
    }

    pub(super) fn prepare(&mut self, commands: &mut Commands) {
        if self.rendered.is_some() {
            return;
        }
        self.rendered = Some(Layer::new(
            self.material.clone(),
            self.definition.depth,
            commands,
        ));
    }
    pub(super) fn upload(&mut self, mut batch: Batch, commands: &mut Commands) -> Result<()> {
        let visible = !batch.indices.is_empty();
        let layer = self
            .rendered
            .as_mut()
            .context("battle HUD layer was not prepared")?;
        batch.translate_uv(self.definition.offset);
        layer.update(batch, self.definition.size);
        layer.show(visible, commands);
        Ok(())
    }
    pub(super) fn show(&mut self, visible: bool, commands: &mut Commands) {
        if let Some(layer) = &mut self.rendered {
            layer.show(visible, commands);
        }
    }
    pub(super) fn set_depth(&mut self, depth: f32, commands: &mut Commands) {
        if self.definition.depth != depth {
            self.definition.depth = depth;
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
    let mut layer = HudLayer {
        definition: LayerDefinition::hud(Handle::default(), &region, Depth::Notice),
        material: Handle::default(),
        rendered: None,
    };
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

pub(super) struct Palette {
    pub(super) solid: LayerDefinition,
    pub(super) font: LayerDefinition,
    pub(super) main_font: LayerDefinition,
    pub(super) nearest: Handle<Image>,
    pub(super) resident: Resident,
}
impl Palette {
    pub(super) fn layer(
        &self,
        definition: LayerDefinition,
        materials: &mut Assets<Surface>,
    ) -> HudLayer {
        HudLayer::load(definition, &self.nearest, materials, &self.resident)
    }
    pub(super) fn layers(
        &self,
        definitions: Vec<LayerDefinition>,
        materials: &mut Assets<Surface>,
    ) -> Vec<HudLayer> {
        definitions
            .into_iter()
            .map(|definition| self.layer(definition, materials))
            .collect()
    }
}

pub(super) struct UiLayers {
    pub(super) portraits: Vec<HudLayer>,
    pub(super) petrified_portraits: Vec<HudLayer>,
    pub(super) stat_icons: Vec<HudLayer>,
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
