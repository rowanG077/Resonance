//! Orbiting particles retain their destination and can be released together.
use super::{ParticleRandom, normalized, rotated};
use crate::{
    effect::{BillboardController, Fade, SEAL_SPARK_SPRITE, STAR_SPRITE},
    world::random,
};

#[derive(Debug, Clone)]
pub(crate) struct Guided {
    center: [f32; 3],
    target: [f32; 3],
    turn: f32,
    expansion: Option<(f32, f32, i32)>,
    gate: Option<[f32; 2]>,
    speed: f32,
    released: bool,
}
impl Guided {
    pub fn release(&mut self) {
        self.released = true;
    }

    pub fn step(&mut self, position: &mut [f32; 3]) -> Option<([f32; 3], u32)> {
        let ready = self.gate.is_none_or(|gate| {
            (0..2).all(|i| {
                position[i] > (gate[i] - 50.).trunc() && position[i] < (gate[i] + 50.).trunc()
            })
        });
        if self.released && ready {
            let delta = std::array::from_fn(|i| self.target[i] - position[i]);
            let (velocity, ticks) = super::travel(delta, self.speed);
            let lifetime = ticks + if self.gate.is_some() { 6 } else { 0 };
            return Some((velocity, lifetime));
        }
        let mut radial = std::array::from_fn(|i| position[i] - self.center[i]);
        if let Some((radius, limit, vertical)) = &mut self.expansion {
            if *radius <= *limit {
                *radius += 2.;
            }
            let rise = vertical.signum();
            *vertical -= rise;
            position[2] += rise as f32;
            radial[2] = position[2] - self.center[2];
            radial = normalized(radial).map(|v| v * *radius);
        }
        radial = rotated(radial, [0., 0., 1.], self.turn);
        for i in 0..2 {
            position[i] = self.center[i] + radial[i];
        }
        None
    }
}
impl super::Emitter {
    pub(super) fn orbiting(&mut self, visit: super::Visit<'_, '_>) -> Result<(), String> {
        let expanding = self.recipe == super::EmitterRecipe::ExpandingOrbit;
        let radius = self.args[0] as f32;
        let target = self.vector(7);
        let direction_target = self.vector(4);
        let super::Visit { src, rng, out } = visit;
        let center = src.center;
        if self.phase == 2 {
            for p in out.owned(src.owner) {
                if let Some(BillboardController::Guided(motion)) = &mut p.controller {
                    motion.release();
                }
            }
            self.phase = 3;
        }
        if self.phase != 0 || expanding && src.clock.is_multiple_of(2) {
            return Ok(());
        }
        let count = if expanding {
            self.args[1].min(1)
        } else {
            self.args[1]
        };
        for _ in 0..count {
            let image = rng.pick([SEAL_SPARK_SPRITE, STAR_SPRITE]);
            let color = rng.palette(108);
            let mut p = src.light(image, color, u32::MAX, self.vary(2, rng), 150);
            p.owner = Some(src.owner);
            p.fade = Fade::Linear(0.);
            p.angular_velocity[2] = rng.signed(2.);
            let (expansion, gate, speed) = if expanding {
                let direction =
                    normalized(std::array::from_fn(|i| direction_target[i] - center[i]));
                p.position = std::array::from_fn(|i| center[i] + direction[i]);
                let limit = (215 - random(rng) % 30) as f32;
                let vertical = 15 - (random(rng) % 30) as i32;
                let speed = (src.speed + rng.sample(5)).trunc();
                if speed <= 0. {
                    return Err("orbit release needs positive speed".into());
                }
                (Some((1., limit, vertical)), None, speed)
            } else {
                p.position[2] += 25. - rng.sample(50);
                let (sin, cos) = rng.sample(360).to_radians().sin_cos();
                p.position[0] += cos * (radius + rng.sample(50));
                p.position[1] += sin * (radius + rng.sample(50));
                let (sin, cos) = 135f32.to_radians().sin_cos();
                (
                    None,
                    Some([center[0] + cos * radius, center[1] + sin * radius]),
                    3.,
                )
            };
            p.controller = Some(BillboardController::Guided(Guided {
                center,
                target,
                expansion,
                gate,
                speed,
                turn: rng.pick([2., -2.]),
                released: false,
            }));
            out.push(p);
        }
        if expanding {
            self.args[1] -= count;
        } else {
            self.phase = 1;
        }
        Ok(())
    }
}
