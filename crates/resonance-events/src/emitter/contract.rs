//! Four colored arms contract, wait, and release an expanding glow.
use super::particle;
use crate::{Actor, effect::Fade};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) enum Phase {
    #[default]
    Contracting,
    Waiting,
    Release,
    Done,
}

parameters! {
    Contract {
        0 => palette: u16 => PALETTE_INDEX,
        1 => radius: f32,
        2 => lifetime: u32 => NONNEGATIVE,
        3 => interval: u32 => POSITIVE,
        4 => angular_step: f32,
        [5, 6] => size: [f32; 2],
        7 => alpha: i32,
        8 => fade: f32 => SIGNED_SHORT,
        9 => growth: f32,
    }
    state {
        phase: Phase,
        angle: f32,
        batches: u32,
    }
}

impl Contract {
    pub fn emit(&mut self, visit: super::Visit<'_>, actor: &mut Actor) {
        let super::Visit { src, rng: _, out } = visit;
        match self.phase {
            Phase::Contracting if src.clock.is_multiple_of(self.interval) => {
                const CONTRACTION_PER_BATCH: f32 = 4.;
                const COLORS: [[u8; 3]; 4] =
                    [[64, 64, 64], [255, 64, 64], [64, 64, 255], [64, 255, 255]];
                let radius = (self.radius - self.batches as f32 * CONTRACTION_PER_BATCH).max(0.);
                for (arm, rgb) in COLORS.into_iter().enumerate() {
                    self.angle += self.angular_step;
                    let angle = (self.angle + arm as f32 * 90.).to_radians();
                    let mut p = particle(actor.position, src.born, 0, self.lifetime + 1);
                    p.palette = None;
                    p.position[0] += angle.cos() * radius;
                    p.position[1] += angle.sin() * radius;
                    p.size = self.size;
                    p.rgba = [rgb[0], rgb[1], rgb[2], self.alpha as u8];
                    p.fade = Fade::Linear(self.fade);
                    out.push(p);
                    actor.position[2] += actor.movement_speed();
                }
                self.batches += 1;
                if radius == 0. {
                    self.phase = Phase::Waiting;
                }
            }
            Phase::Release => {
                let mut sphere = src.particle(self.palette, self.lifetime + 1);
                sphere.recipe = crate::effect::STATION_GLOW_SPRITE;
                sphere.size_delta = self.growth;
                sphere.fade = Fade::Linear(-10.);
                out.push(sphere.clone());
                out.push(sphere);
                self.phase = Phase::Done;
            }
            _ => {}
        }
    }
}
