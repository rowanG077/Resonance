//! Seal layers finish independently after their source stops emitting.
use super::{ParticleRandom, Source, Visit};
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

const IDLE: u8 = 0;
const RELEASE: u8 = 1;
const PULSING: u8 = 2;
const COLLAPSE: u8 = 3;
pub(super) const DONE: u8 = 4;

impl super::Emitter {
    pub(super) fn seal(&mut self, Visit { src, rng, out }: Visit<'_, '_>) {
        let palette = self.args[0] as u16;
        let size = self.args[1] as f32;
        let (size, lifetime, alpha, growth, fade) = match self.phase {
            IDLE => {
                let flicker = size + rng.sample(16);
                out.push(src.glow(palette, 5, flicker, 143, 0.));
                let pulse = size + 30. + (src.clock as f32).to_radians().sin() * 20.;
                out.push(src.glow(palette + 3, 2, pulse, 32, 0.));
                // The recurring spark has its own birth sample before color and motion.
                random(rng);
                let (mut spark, direction) = self.spark(src, STAR_SPRITE, self.args[3] as u32, rng);
                spark.velocity = direction;
                spark.speed = self.args[4] as f32 / 100.;
                spark.normalize_velocity = true;
                out.push(spark);
                if src.clock.is_multiple_of(IDLE_BURST_INTERVAL) {
                    self.seal_burst(Visit { src, rng, out }, false);
                }
                return;
            }
            RELEASE => (size, 181, 200, GLOW_GROWTH, Fade::Linear(-2.)),
            PULSING if src.clock.is_multiple_of(PULSE_INTERVAL) => {
                (size, 31, 100, GLOW_GROWTH, Fade::tail(30))
            }
            COLLAPSE => (size * 5., 301, 150, -3., Fade::Linear(0.)),
            _ => return,
        };
        for color in [WHITE_PALETTE, palette] {
            let mut glow = src.particle(color, lifetime);
            glow.size = [size; 2];
            glow.rgba[3] = alpha;
            glow.size_delta = growth;
            glow.fade = fade;
            out.push(glow);
        }
        if self.phase == RELEASE {
            self.seal_burst(Visit { src, rng, out }, true);
            self.phase = PULSING;
        } else if self.phase == COLLAPSE {
            self.phase = DONE;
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
        let spin = rng.signed(3.);
        let direction = rng.tumble([1.; 3]);
        let mut p = src.light(sprite, color, lifetime + 1, self.args[2] as f32, 255);
        p.angular_velocity[2] = spin;
        (p, direction)
    }

    fn seal_burst(&self, Visit { src, rng, out }: Visit<'_, '_>, release: bool) {
        for _ in 0..if release { RELEASE_SPARKS } else { IDLE_SPARKS } {
            let sprite = rng.pick([SEAL_SPARK_SPRITE, STAR_SPRITE]);
            let (mut p, direction) = self.spark(
                src,
                sprite,
                if release { self.args[3] as u32 } else { 30 },
                rng,
            );
            let distance = rng.spread((self.args[1] as f32 / 2.) as u32) as f32;
            for (position, direction) in p.position.iter_mut().zip(direction) {
                *position += direction * distance;
            }
            if release {
                // The release scatters ten times faster than the travelling tail.
                // Periodic idle bursts only scatter their starting positions.
                p.velocity = direction;
                p.speed = self.args[4] as f32 / 10.;
                p.normalize_velocity = true;
            }
            out.push(p);
        }
    }
}
