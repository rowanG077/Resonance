//! Bind the title's retained texture slots to one read-only paint pass.
use super::*;
use crate::{Art, HEIGHT, MeshMaterial2d, TitleImage, TitleQuad, TitleText, WIDTH};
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

struct Slot<'a> {
    quad: &'a TitleQuad,
    material: &'a MeshMaterial2d<TitleText>,
    transform: Mut<'a, Transform>,
    sprite: Option<(&'a TitleImage, [f32; 4])>,
    tint: Vec4,
}

struct Pass<'a> {
    slots: Vec<Slot<'a>>,
    images: &'a [TitleImage],
    next: Option<(&'a Frame, f32)>,
}

impl Artwork<'_, '_> {
    pub(crate) fn paint(&mut self, next: Option<(&Frame, f32)>) -> Result<()> {
        // Gameplay retires the selector and hides its retained entities.
        let Some(selector) = self.selector.as_deref() else {
            return Ok(());
        };
        let current = selector.frame();
        let mut pass = Pass {
            slots: self
                .quads
                .iter_mut()
                .map(|(quad, material, transform)| Slot {
                    quad,
                    material,
                    transform,
                    sprite: None,
                    tint: Vec4::X,
                })
                .collect(),
            images: &self.art.images,
            next,
        };
        if let Some(frame) = current.filter(|frame| frame.themed()) {
            // ECS iteration order can change when reloading a language.
            pass.slots.sort_unstable_by_key(|s| s.quad.index);
            frame.run_paint(&mut pass)?;
        }
        // Only publish the new frame if the entire paint program succeeded.
        for mut slot in pass.slots {
            let Some(mut material) = self.materials.get_mut(&slot.material.0) else {
                self.diagnostics
                    .0
                    .report("title layout", anyhow::anyhow!("missing title material"))?;
                continue;
            };
            let Some((image, [cx, cy, width, height])) = slot.sprite else {
                material.opacity_pulse = Vec4::ZERO;
                continue;
            };
            if !self.images.contains(&image.handle) {
                continue;
            }
            if material.source != image.handle || material.opacity_pulse != slot.tint {
                material.source = image.handle.clone();
                material.opacity_pulse = slot.tint;
            }
            slot.transform.translation.x = cx - WIDTH as f32 / 2.;
            slot.transform.translation.y = HEIGHT as f32 / 2. - cy;
            slot.transform.scale = Vec3::new(width, height, 1.);
        }
        Ok(())
    }
}

impl query::View for Pass<'_> {
    fn title_slot(&mut self, i: i32) -> Result<query::TitleSlot> {
        // Slot zero also supplies the count for an empty artwork list.
        if i == 0 && self.slots.is_empty() {
            return Ok(Default::default());
        }
        let Slot { quad, .. } = self.slots.get(i as usize).context("invalid title slot")?;
        let images = [quad.index, quad.selected_index.unwrap_or(quad.index)];
        let [normal, selected] =
            images.map(|id| self.images.get(id).context("invalid title image"));
        Ok(query::TitleSlot {
            count: self.slots.len() as i32,
            row: quad.row.map_or(-1, |row| row as i32),
            top: quad.top,
            images: images.map(|id| id as i32),
            sizes: [normal?, selected?].map(|image| image.size.map(|n| n as f32)),
        })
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
        ensure!(rect[2] > 0. && rect[3] > 0., "invalid title geometry");
        let slot = self
            .slots
            .get_mut(slot as usize)
            .context("invalid title slot")?;
        let image = self
            .images
            .get(image as usize)
            .context("invalid title image")?;
        slot.tint = Vec4::new(opacity, glow, 0., 0.);
        slot.sprite = Some((image, rect));
        Ok(())
    }
}
