//! Soft sparks surround brighter motes whose paths wander as they fade.
use super::{Orbit, Source, Visit, normalized};
use crate::{
    effect::{BillboardController, Blend, Fade, GLOW_SPRITE},
    world::random,
};

const RISE_PER_TICK: f32 = 0.98;
const PALETTE_SHADE_STRIDE: u16 = 7;
const PALETTE_SHADES: u16 = 4;
const CONTIGUOUS_SHADES_START: u16 = 65;
pub(super) const MAX_PALETTE: i32 =
    resonance_content::effect::FIELD_PALETTE_COLORS as i32 - PALETTE_SHADES as i32;

/// A diffuse cloud uses fixed sizes, custom fades and owner cleanup. Both
/// presets release five expanding spokes without replacing live particles.
#[derive(Debug, Clone, Default)]
pub(super) struct Cloud {
    pub alpha: [u32; 2],
    pub fade: [f32; 2],
    pub cleanup: bool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Scatter {
    pub palette: u16,
    pub size: [f32; 2],
    pub variation: [u32; 2],
    pub lifetime: [u32; 2],
    pub cloud: Option<Cloud>,
    turn: f32,
}

impl Scatter {
    pub fn cloud() -> Self {
        Self {
            cloud: Some(Cloud::default()),
            ..Self::default()
        }
    }

    fn layer(
        &self,
        src: Source,
        phase: u8,
        slot: usize,
        color: u16,
        rng: &mut u32,
    ) -> crate::effect::BillboardEffect {
        let release = phase == 2;
        let alpha = if slot == 0 { 50 } else { 150 };
        let Some(c) = &self.cloud else {
            let mut p = src.particle(color, self.lifetime[slot]);
            p.size = [self.size[slot] + (random(rng) % self.variation[slot]) as f32; 2];
            p.rgba[3] = if slot == 0 && !release { 125 } else { alpha };
            return p;
        };
        // At release the native cloud reuses its alpha slots for duration.
        let duration = if release {
            c.alpha[slot]
        } else {
            self.lifetime[slot]
        };
        let mut p = src.particle(color, duration + 1);
        p.owner = (phase == 0).then_some(src.owner);
        p.field_fog = false;
        let size = match (release, slot) {
            (true, 0) => self.size[1],
            (true, _) => self.lifetime[0] as f32,
            _ => self.size[slot],
        };
        p.size = [size; 2];
        p.rgba[3] = if release {
            alpha
        } else {
            c.alpha[slot].min(255) as u8
        };
        p
    }

    pub fn emit(&mut self, visit: Visit<'_>, actor: &crate::Actor, phase: u8) {
        if phase > 2 {
            return;
        }
        let Visit { src, rng, out } = visit;
        let blend = actor.particle_blend();
        let cloud = self.cloud.is_some();
        let planar = phase == 1;
        let release = phase == 2;
        let periodic = src.clock.is_multiple_of(3);
        let speed = if planar { 0.8 } else { src.speed / 10. };
        let glows = if release {
            if periodic { 5 } else { 0 }
        } else {
            1
        };
        let sample = |rng: &mut u32| 90. - (random(rng) % 180) as f32;
        for spoke in 0..glows {
            let mut spark = self.layer(src, phase, 0, self.palette, rng);
            spark.recipe = GLOW_SPRITE;
            spark.blend = Some(blend.unwrap_or(Blend::Additive));
            if release {
                let mut orbit = Orbit::new(
                    src.center,
                    [0., 1., 0.],
                    1.,
                    1.,
                    1. - self.turn - spoke as f32 * 72.,
                    0.1,
                );
                orbit.radial = [1., 0., 0.];
                spark.position = orbit.position(0);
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
                spark.size_delta = super::signed(rng, 0.25);
                if cloud || planar {
                    spark.controller = Some(Drift::Fixed.controller(direction, speed, planar));
                }
                if let Some(c) = &self.cloud {
                    if c.fade[0] != 0. {
                        spark.fade = Fade::Linear(c.fade[0]);
                    }
                } else {
                    spark.velocity = normalized(direction).map(|v| v * speed);
                    spark.fade = Fade::Linear(-0.625);
                }
            }
            spark.rotation[2] = (random(rng) % 360) as f32;
            out.push(spark);
        }
        if !periodic {
            return;
        }
        if release {
            self.turn += 4.;
        }
        let color = if blend.is_some() {
            if cloud || phase == 0 {
                super::palette(108, rng)
            } else {
                36
            }
        } else {
            let stride = if !cloud && self.palette < CONTIGUOUS_SHADES_START {
                PALETTE_SHADE_STRIDE
            } else {
                1
            };
            self.palette + stride * (random(rng) % u32::from(PALETTE_SHADES)) as u16
        };
        let mut mote = self.layer(src, phase, 1, color, rng);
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
                    direction[axis] += super::signed(rng, 2.);
                }
            }
            Self::Horizontal | Self::Spatial => {
                let (axes, angle) = if matches!(self, Self::Horizontal) {
                    (2, 2.5)
                } else {
                    (3, 2.)
                };
                for v in &mut direction[..axes] {
                    *v += super::signed(rng, angle);
                }
            }
        }
    }
}
