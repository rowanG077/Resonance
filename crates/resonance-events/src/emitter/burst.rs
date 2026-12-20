//! A ring of inward rays followed by an expanding ring and an outward spray.
use super::{ParticleRandom, normalized, rotated};
use crate::{
    effect::{RING_SPRITE, STREAK_SPRITE, SpriteOrientation},
    world::random,
};
use resonance_content::effect::VerticalAnchor;

impl super::Emitter {
    pub(super) fn burst(&mut self, visit: super::Visit<'_, '_>) {
        let tilt = self.args[5] as f32;
        let target: [f32; 3] = self.vector(7);
        let super::Visit { src, rng, out } = visit;
        const RAYS: usize = 500;
        const INWARD_ORBS: usize = 100;
        const OUTWARD_ORBS: usize = 250;
        const INWARD_SPEED: f32 = 15.;
        match self.phase {
            0 => {
                let axis = normalized(std::array::from_fn(|i| target[i] - src.center[i]));
                for index in 0..RAYS + INWARD_ORBS {
                    let ray = index < RAYS;
                    let mut p = src.particle((61 + random(rng) % 2) as u16, 1);
                    p.rgba[3] = (if ray { 50 } else { 100 } + random(rng) % 50) as u8;
                    if ray {
                        p.recipe = STREAK_SPRITE;
                        let height = 5. + rng.sample(5);
                        p.size = [100. + rng.sample(100), height];
                        p.orientation = SpriteOrientation::World;
                        p.anchor = VerticalAnchor::Bottom;
                    } else {
                        p.size = [25. + rng.sample(50); 2];
                    }
                    let angle = rng.sample(360);
                    let distance = self.vary(3, rng);
                    let offset = rotated([distance, 0., 0.], axis, angle);
                    p.position = std::array::from_fn(|i| src.center[i] + offset[i]);
                    p.velocity = normalized(offset).map(|v| -v * INWARD_SPEED);
                    p.lifetime = (distance.abs() / INWARD_SPEED + 10.) as u32 + 1;
                    p.fade = crate::effect::Fade::Linear(0.);
                    if ray {
                        p.rotation = [90., -angle, tilt];
                    }
                    out.push(p);
                }
                self.phase = 1;
            }
            2 => {
                let mut ring = src.glow(33, 301, 0., 100, 0.);
                ring.recipe = RING_SPRITE;
                ring.orientation = SpriteOrientation::World;
                ring.size_delta = 50.;
                out.push(ring);
                for _ in 0..OUTWARD_ORBS {
                    let color = (61 + random(rng) % 4) as u16;
                    let alpha = (100 + random(rng) % 50) as u8;
                    let mut p = src.glow(color, 301, 15. + rng.sample(50), alpha, 0.);
                    let speed = 10. + rng.sample(10);
                    let yaw = rng.sample(360);
                    let tilt = 35. - rng.sample(70);
                    p.velocity = rotated(
                        rotated([speed, 0., 0.], [0., 0., 1.], yaw),
                        [0., 1., 0.],
                        tilt,
                    );
                    out.push(p);
                }
                self.phase = 3;
            }
            _ => {}
        }
    }
}
