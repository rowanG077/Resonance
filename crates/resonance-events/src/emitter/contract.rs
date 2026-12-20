//! Four colored arms contract, wait, and release an expanding glow.
use super::particle;
use crate::{Actor, effect::Fade};

const CONTRACTING: u8 = 0;
const WAITING: u8 = 1;
const RELEASE: u8 = 2;
pub(super) const DONE: u8 = 3;

impl super::Emitter {
    pub(super) fn contract(&mut self, visit: super::Visit<'_, '_>, actor: &mut Actor) {
        let [palette, _, lifetime, interval, _, _, _, alpha, fade, ..] = self.args;
        let [_, radius, _, _, step, x, y, _, _, growth] = self.floats();
        let super::Visit { src, rng: _, out } = visit;
        match self.phase {
            CONTRACTING if src.clock.is_multiple_of(interval as u32) => {
                const CONTRACTION_PER_BATCH: f32 = 4.;
                const COLORS: [[u8; 3]; 4] =
                    [[64, 64, 64], [255, 64, 64], [64, 64, 255], [64, 255, 255]];
                let radius = (radius - self.emitted as f32 * CONTRACTION_PER_BATCH).max(0.);
                for (arm, rgb) in COLORS.into_iter().enumerate() {
                    self.angle += step;
                    let angle = (self.angle + arm as f32 * 90.).to_radians();
                    let mut p = particle(actor.position, 0, lifetime as u32 + 1);
                    p.palette = None;
                    p.position[0] += angle.cos() * radius;
                    p.position[1] += angle.sin() * radius;
                    p.size = [x, y];
                    p.rgba = [rgb[0], rgb[1], rgb[2], alpha as u8];
                    p.fade = Fade::Linear(fade as f32);
                    out.push(p);
                    actor.position[2] += src.speed;
                }
                self.emitted += 1;
                if radius == 0. {
                    self.phase = WAITING;
                }
            }
            RELEASE => {
                let mut sphere = src.particle(palette as u16, lifetime as u32 + 1);
                sphere.recipe = crate::effect::STATION_GLOW_SPRITE;
                sphere.size_delta = growth;
                sphere.fade = Fade::Linear(-10.);
                out.push(sphere.clone());
                out.push(sphere);
                self.phase = DONE;
            }
            _ => {}
        }
    }
}
