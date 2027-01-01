//! Bind the title's retained texture slots to one read-only paint pass.
use super::*;
use crate::{Art, HEIGHT, MeshMaterial2d, TitleQuad, TitleText, WIDTH};
use resonance_content::Required;
use resonance_game::menu::script::paint::art::Texture;
use resonance_game::menu::script::paint::query;
use resonance_game::menu::script::{
    Draw, Frame,
    paint::{Canvas, Interpolation},
};

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Artwork<'w, 's> {
    selector: Option<Res<'w, Selector>>,
    art: Res<'w, Art>,
    images: Res<'w, Assets<Image>>,
    quads: Query<
        'w,
        's,
        (
            &'static TitleQuad,
            &'static MeshMaterial2d<TitleText>,
            &'static mut Transform,
        ),
    >,
    materials: ResMut<'w, Assets<TitleText>>,
    diagnostics: Res<'w, crate::diagnostics::Diagnostics>,
}

struct Pass<'a> {
    art: &'a Art,
    sprites: Vec<Option<(&'a Handle<Image>, [f32; 4], Vec4)>>,
    next: Option<(&'a Frame, f32)>,
}

impl Artwork<'_, '_> {
    pub(crate) fn paint(&mut self, next: Option<(&Frame, f32)>) -> Result<()> {
        // Gameplay retires the selector and hides its retained entities.
        let Some(selector) = self.selector.as_deref() else {
            return Ok(());
        };
        let mut pass = Pass {
            art: &self.art,
            sprites: vec![None; self.art.slots.len()],
            next,
        };
        if let Some(frame) = selector.frame().filter(|frame| frame.themed()) {
            frame.run_paint(&mut pass)?;
        }
        // Only publish the new frame if the entire paint program succeeded.
        for (quad, handle, mut transform) in &mut self.quads {
            let Some(mut material) = self.materials.get_mut(&handle.0) else {
                self.diagnostics
                    .0
                    .report("title layout", anyhow::anyhow!("missing title material"))?;
                continue;
            };
            let Some((image, [cx, cy, width, height], tint)) = pass.sprites[quad.0] else {
                material.opacity_pulse = Vec4::ZERO;
                continue;
            };
            if !self.images.contains(image) {
                continue;
            }
            if material.source != *image || material.opacity_pulse != tint {
                material.source = image.clone();
                material.opacity_pulse = tint;
            }
            transform.translation.x = cx - WIDTH as f32 / 2.;
            transform.translation.y = HEIGHT as f32 / 2. - cy;
            transform.scale = Vec3::new(width, height, 1.);
        }
        Ok(())
    }
}

impl query::View for Pass<'_> {
    fn title_slot(&mut self, i: i32) -> Result<query::TitleSlot> {
        // Slot zero also supplies the count for an empty artwork list.
        if i == 0 && self.art.slots.is_empty() {
            return Ok(Default::default());
        }
        let slot = *self
            .art
            .slots
            .get(i as usize)
            .context("invalid title slot")?;
        ((slot.images[1] as usize) < self.art.images.len()).require("invalid title image")?;
        Ok(slot)
    }
}
impl Canvas for Pass<'_> {
    fn prediction(&self) -> Option<Interpolation<'_>> {
        self.next.map(|(frame, alpha)| Interpolation {
            other: &frame.ui,
            alpha,
            reverse: false,
        })
    }

    fn draw(&mut self, command: Draw) -> Result<()> {
        let Draw::Texture(
            Texture::Layer {
                slot,
                image,
                opacity,
                glow,
            },
            rect,
        ) = command
        else {
            anyhow::bail!("invalid title texture")
        };
        (rect[2] > 0. && rect[3] > 0.).require("invalid title geometry")?;
        let sprite = self
            .sprites
            .get_mut(slot as usize)
            .context("invalid title slot")?;
        let image = self
            .art
            .images
            .get(image as usize)
            .context("invalid title image")?;
        *sprite = Some((image, rect, Vec4::new(opacity, glow, 0., 0.)));
        Ok(())
    }
}
