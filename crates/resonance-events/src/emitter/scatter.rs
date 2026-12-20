//! Soft sparks surround brighter motes whose paths wander as they fade.
use super::{Orbit, ParticleRandom, Source, Visit, normalized};
use crate::{
    effect::{BillboardController, Blend, Fade, GLOW_SPRITE, ORB_SPRITE},
    world::random,
};

const RISE_PER_TICK: f32 = 0.98;
const PALETTE_SHADE_STRIDE: u16 = 7;
const PALETTE_SHADES: u16 = 4;
const CONTIGUOUS_SHADES_START: u16 = 65;

impl super::Emitter {
    // A diffuse cloud uses fixed sizes, custom fades and owner cleanup. At
    // release the native cloud reuses its alpha slots for duration.
    fn layer(
        &self,
        src: Source,
        slot: usize,
        color: u16,
        rng: &mut u32,
    ) -> crate::effect::BillboardEffect {
        let released = self.phase == 2;
        let image = [GLOW_SPRITE, ORB_SPRITE][slot];
        let alpha = if slot == 0 { 50 } else { 150 };
        if self.recipe == super::EmitterRecipe::Scatter {
            let size = self.vary(1 + 2 * slot, rng);
            let alpha = if slot == 0 && !released { 125 } else { alpha };
            let life = self.args[5 + slot] as u32 + 1;
            return src.light(image, color, life, size, alpha);
        }
        let life = self.args[if released { 5 + slot } else { 3 + slot }] as u32 + 1;
        let size = self.args[1 + slot + usize::from(released)] as f32;
        let alpha = if released {
            alpha
        } else {
            self.args[5 + slot].min(255) as u8
        };
        let mut p = src.light(image, color, life, size, alpha);
        p.owner = (self.phase == 0).then_some(src.owner);
        p.field_fog = false;
        p
    }

    pub(super) fn scatter(&mut self, visit: Visit<'_, '_>, actor: &crate::Actor) {
        let phase = self.phase;
        let palette = self.args[0] as u16;
        if phase > 2 {
            return;
        }
        let Visit { src, rng, out } = visit;
        let blend = actor.particle_blend();
        let cloud = self.recipe == super::EmitterRecipe::Cloud;
        let planar = phase == 1;
        let release = phase == 2;
        let periodic = src.clock.is_multiple_of(3);
        let speed = if planar { 0.8 } else { src.speed / 10. };
        let glows = if release {
            if periodic { 5 } else { 0 }
        } else {
            1
        };
        let sample = |rng: &mut u32| 90. - rng.sample(180);
        for spoke in 0..glows {
            let mut spark = self.layer(src, 0, palette, rng);
            spark.blend = Some(blend.unwrap_or(Blend::Additive));
            if release {
                let mut orbit = Orbit::new(
                    src.center,
                    [0., 1., 0.],
                    1.,
                    1.,
                    1. - self.angle - spoke as f32 * 72.,
                    0.1,
                );
                orbit.radial = [1., 0., 0.];
                spark.controller = Some(BillboardController::Orbit(orbit));
                spark.size_delta = 0.25;
            } else {
                // Clouds always draw three axes. Planar sparks draw only X and Z.
                let mut direction = [
                    sample(rng),
                    sample(rng),
                    if cloud || !planar { sample(rng) } else { 0. },
                ];
                if !cloud || !planar {
                    direction.swap(1, 2);
                }
                random(rng);
                spark.size_delta = rng.signed(0.25);
                if cloud || planar {
                    spark.controller = Some(Drift::Fixed.controller(direction, speed, planar));
                }
                if cloud {
                    let fade = self.args[7] as f32 / 16.;
                    if fade != 0. {
                        spark.fade = Fade::Linear(fade);
                    }
                } else {
                    spark.velocity = normalized(direction).map(|v| v * speed);
                    spark.fade = Fade::Linear(-0.625);
                }
            }
            spark.rotation[2] = rng.sample(360);
            out.push(spark);
        }
        if !periodic {
            return;
        }
        if release {
            self.angle += 4.;
        }
        let color = if blend.is_some() {
            if cloud || phase == 0 {
                rng.palette(108)
            } else {
                36
            }
        } else {
            let stride = if !cloud && palette < CONTIGUOUS_SHADES_START {
                PALETTE_SHADE_STRIDE
            } else {
                1
            };
            palette + stride * (random(rng) % u32::from(PALETTE_SHADES)) as u16
        };
        let mut mote = self.layer(src, 1, color, rng);
        mote.blend = blend.map(|_| Blend::Subtractive);
        let direction = std::array::from_fn(|axis| {
            if !cloud && phase != 0 && axis == 1 {
                0.
            } else {
                sample(rng)
            }
        });
        let speed_sample = random(rng);
        if release {
            random(rng);
        }
        let motion = match (cloud, phase) {
            (true, 0) => Drift::Spatial,
            (true, 1) => Drift::Fixed,
            _ => Drift::Wander,
        };
        let speed = if planar {
            speed + f32::from(speed_sample % 12 >= 10)
        } else {
            speed
        };
        mote.controller = Some(motion.controller(direction, speed, planar));
        out.push(mote);
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Drift {
    Fixed,
    Wander,
    Horizontal,
    Spatial,
}

impl Drift {
    pub(super) fn controller(
        self,
        direction: [f32; 3],
        speed: f32,
        planar: bool,
    ) -> BillboardController {
        BillboardController::Drift {
            direction,
            speed,
            rise: if planar { RISE_PER_TICK } else { 0. },
            motion: self,
        }
    }

    pub(crate) fn turn(self, direction: &mut [f32; 3], rng: &mut u32) {
        match self {
            Self::Fixed => {}
            Self::Wander => {
                let axis = if random(rng).is_multiple_of(2) { 2 } else { 0 };
                if direction[2 - axis] != 0. {
                    direction[axis] += rng.signed(2.);
                }
            }
            Self::Horizontal | Self::Spatial => {
                let (axes, angle) = if matches!(self, Self::Horizontal) {
                    (2, 2.5)
                } else {
                    (3, 2.)
                };
                for v in &mut direction[..axes] {
                    *v += rng.signed(angle);
                }
            }
        }
    }
}
