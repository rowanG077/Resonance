use super::*;

/// Back-to-front HUD order. Shared menu planes start in the Menus band.
#[derive(Clone, Copy)]
#[repr(u16)]
pub(super) enum Depth {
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

#[derive(Clone, Default, Deref, DerefMut)]
pub(super) struct HudLayer {
    #[deref]
    pub(super) batch: Batch,
    /// Optional artwork omitted from both GPU warmup and drawing.
    pub(super) omitted: bool,
    pub(super) material: Surface,
    pub(super) depth: f32,
}
impl Surface {
    pub(super) fn sprite(image: Handle<Image>, size: [u32; 2]) -> Self {
        Self {
            interpolation: UiInterpolation::Centroid,
            ..Self::new(image, size)
        }
    }

    pub(super) fn at(&self, depth: Depth, offset: f32) -> HudLayer {
        HudLayer {
            material: self.clone(),
            depth: depth.value() + offset,
            ..default()
        }
    }
}

impl HudLayer {
    pub(super) fn texture(
        image: Handle<Image>,
        texture: &resonance_content::font::UiTexture,
        depth: Depth,
    ) -> Self {
        Self {
            material: Surface::sprite(image, [texture.width, texture.height]),
            depth: depth.value(),
            ..default()
        }
    }
    pub(super) fn hud(
        image: Handle<Image>,
        region: &resonance_content::battle_ui::HudImage,
        depth: Depth,
    ) -> Self {
        let mut layer = Self::texture(image, &region.texture, depth);
        layer.material.offset = region.offset;
        layer
    }
    pub(super) fn offset_depth(mut self, offset: f32) -> Self {
        self.depth += offset;
        self
    }
    pub(super) fn nearest(mut self, palette: &Palette) -> Self {
        self.material.sampling = Some(palette.nearest.clone());
        self
    }
    pub(super) fn effect(mut self, effect: TextureEffect) -> Self {
        self.material.texture_effect = effect;
        self
    }
}

#[test]
fn hud_publication_translates_clipped_sprite_and_pattern_coordinates() -> Result<()> {
    let region = serde_json::from_value(serde_json::json!({
        "image": "ui/battle/hud.ktx2", "size": [512, 512], "offset": [-16, 32]
    }))?;
    let mut layer = HudLayer::hud(Handle::default(), &region, Depth::Notice);
    layer.quad([0., 0., 8., 8.], [64., 48., 72., 56.], [1.; 4]);
    layer[0].clip_axis::<1>(238., 232.);
    layer[0].pattern = Some([[96., 64.]; 4]);

    let mut world = World::new();
    let pass = DrawList::new(&mut world.commands(), default());
    // Reusing the prepared draw cannot apply the packed offset a second time.
    for _ in 0..2 {
        pass.paint(&mut world.commands(), |draw| {
            draw(layer.depth, &layer.material, &layer)
        });
    }
    assert_eq!(layer[0].uv[0], [64., 50.]);
    let mut frame = crate::materials::GeometryFrame::default();
    pass.data.draws()[0].append_to(&mut frame);
    frame.finish();
    let vertex = &frame.vertices[0];
    assert_eq!(vertex.uv, [48., 82.].map(|v| v / 512.));
    assert_eq!(vertex.pattern_uv, [80., 96.].map(|v| v / 512.));
    assert_eq!(vertex.bounds, [48., 80., 56., 88.].map(|v| v / 512.));
    Ok(())
}

pub(super) fn clear(layers: &mut [HudLayer]) {
    for layer in layers {
        layer.clear();
    }
}

/// The submitted cells stay in the layer that owns the texture. Failure
/// clears just this pass so a recoverable error cannot display a partial HUD.
pub(super) fn paint<T: AsMut<[HudLayer]>>(
    layers: &mut T,
    draw: impl FnOnce(&mut T) -> Result<()>,
) -> Result<()> {
    clear(layers.as_mut());
    draw(layers).inspect_err(|_| clear(layers.as_mut()))
}

/// All HUD groups request images from the same texture queue.
pub(super) struct Palette<'a> {
    pub(super) nearest: Handle<Image>,
    pub(super) solid: Surface,
    pub(super) font: Surface,
    pub(super) main_font: Surface,
    pub(super) prompt: Surface,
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
    scan: [HudLayer; items::SCAN_LAYERS],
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
                palette.prompt.at(Vitals, 0.),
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
