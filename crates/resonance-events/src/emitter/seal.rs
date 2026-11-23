//! Seal layers finish independently after their source stops emitting.
use super::{Source, Visit};
use crate::{
    effect::{BillboardEffect, Fade, SEAL_SPARK_SPRITE, STAR_SPRITE},
    world::random,
};

const RELEASE_SPARKS: usize = 250;
const IDLE_SPARKS: usize = 15;
const IDLE_BURST_INTERVAL: u32 = 30;
const PULSE_INTERVAL: u32 = 5;
const GLOW_GROWTH: f32 = 10.;
const WHITE_PALETTE: u16 = 33;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Release,
    Pulsing,
    Collapse,
    Done,
}

parameters! {
    Seal {
        0 => palette: u16 => PALETTE_GROUP,
        1 => size: f32,
        2 => spark_size: f32,
        3 => spark_lifetime: u32 => NONNEGATIVE,
        4 => spark_speed: f32,
    }
    state {
        phase: Phase,
    }
}

impl Seal {
    pub fn emit(&mut self, Visit { src, rng, out }: Visit<'_>) {
        use Phase::*;
        let (size, lifetime, alpha, growth, fade) = match self.phase {
            Idle => {
                let size = self.size + (random(rng) & 15) as f32;
                out.push(src.glow(self.palette, 5, size, 143, 0.));
                let pulse = self.size + 30. + (src.clock as f32).to_radians().sin() * 20.;
                out.push(src.glow(self.palette + 3, 2, pulse, 32, 0.));
                // The recurring spark has its own birth sample before color and motion.
                random(rng);
                let (mut spark, direction) = self.spark(src, STAR_SPRITE, self.spark_lifetime, rng);
                spark.velocity = direction;
                spark.speed = self.spark_speed / 100.;
                spark.normalize_velocity = true;
                out.push(spark);
                if src.clock.is_multiple_of(IDLE_BURST_INTERVAL) {
                    self.burst(Visit { src, rng, out }, false);
                }
                return;
            }
            Release => (self.size, 181, 200, GLOW_GROWTH, Fade::Linear(-2.)),
            Pulsing if src.clock.is_multiple_of(PULSE_INTERVAL) => {
                (self.size, 31, 100, GLOW_GROWTH, Fade::tail(30))
            }
            Collapse => (self.size * 5., 301, 150, -3., Fade::Linear(0.)),
            _ => return,
        };
        for color in [WHITE_PALETTE, self.palette] {
            let mut glow = src.particle(color, lifetime);
            glow.size = [size; 2];
            glow.rgba[3] = alpha;
            glow.size_delta = growth;
            glow.fade = fade;
            out.push(glow);
        }
        if matches!(self.phase, Release) {
            self.burst(Visit { src, rng, out }, true);
            self.phase = Pulsing;
        } else if matches!(self.phase, Collapse) {
            self.phase = Done;
        }
    }

    fn spark(
        &self,
        src: Source,
        sprite: u16,
        lifetime: u32,
        rng: &mut u32,
    ) -> (BillboardEffect, [f32; 3]) {
        let color = 65 + (random(rng) & 31) as u16;
        let spin = super::signed(rng, 3.);
        let direction = super::random_rotation([1.; 3], rng);
        let mut p = src.particle(color, lifetime + 1);
        p.recipe = sprite;
        p.size = [self.spark_size; 2];
        p.rotation[2] = if sprite == STAR_SPRITE { 45. } else { 0. };
        p.angular_velocity[2] = spin;
        (p, direction)
    }

    fn burst(&self, Visit { src, rng, out }: Visit<'_>, release: bool) {
        for _ in 0..if release { RELEASE_SPARKS } else { IDLE_SPARKS } {
            let sprite = if random(rng).is_multiple_of(2) {
                SEAL_SPARK_SPRITE
            } else {
                STAR_SPRITE
            };
            let (mut p, direction) = self.spark(
                src,
                sprite,
                if release { self.spark_lifetime } else { 30 },
                rng,
            );
            let distance = super::stream::spread(rng, (self.size / 2.) as u32) as f32;
            for (position, direction) in p.position.iter_mut().zip(direction) {
                *position += direction * distance;
            }
            if release {
                // The release scatters ten times faster than the travelling tail.
                // Periodic idle bursts only scatter their starting positions.
                p.velocity = direction;
                p.speed = self.spark_speed / 10.;
                p.normalize_velocity = true;
            }
            out.push(p);
        }
    }
}
