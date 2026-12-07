//! Orbiting particles retain their destination and can be released together.
use super::{ParticleRandom, normalized, rotated};
use crate::{
    Actor,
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
    travelling: bool,
}
impl Guided {
    pub fn release(&mut self) {
        self.released = true;
    }

    pub fn step(&mut self, position: &mut [f32; 3]) -> Option<([f32; 3], u32)> {
        if self.travelling {
            return None;
        }
        let ready = self.gate.is_none_or(|gate| {
            (0..2).all(|i| {
                position[i] > (gate[i] - 50.).trunc() && position[i] < (gate[i] + 50.).trunc()
            })
        });
        if self.released && ready {
            let delta = std::array::from_fn(|i| self.target[i] - position[i]);
            let (velocity, ticks) = super::travel(delta, self.speed);
            let lifetime = ticks + if self.gate.is_some() { 6 } else { 0 };
            self.travelling = true;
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

parameters! {
    Orbiting {
        0 => radius: f32,
        1 => count: u32 => COUNT,
        2 => size: f32,
        3 => variation: u32 => NONNEGATIVE,
        [4, 5, 6] => direction_target: [f32; 3],
        [7, 8, 9] => target: [f32; 3],
    }
    state {
        expanding: bool,
    }
}
impl Orbiting {
    pub fn emit(
        &mut self,
        visit: super::Visit<'_, '_>,
        actor: &Actor,
        phase: &mut u8,
    ) -> Result<(), String> {
        let super::Visit { src, rng, out } = visit;
        let center = src.center;
        if *phase == 2 {
            for p in out.owned(src.owner) {
                if let Some(BillboardController::Guided(motion)) = &mut p.controller {
                    motion.release();
                }
            }
            *phase = 3;
        }
        if *phase != 0 || self.expanding && src.clock.is_multiple_of(2) {
            return Ok(());
        }
        let count = if self.expanding {
            self.count.min(1)
        } else {
            self.count
        };
        for _ in 0..count {
            let star = !random(rng).is_multiple_of(2);
            let mut p = src.particle(rng.palette(108), u32::MAX);
            p.owner = Some(src.owner);
            p.recipe = if star { STAR_SPRITE } else { SEAL_SPARK_SPRITE };
            p.size = [self.size + rng.spread(self.variation) as f32; 2];
            p.rgba[3] = 150;
            p.fade = Fade::Linear(0.);
            if star {
                p.rotation[2] = 45.;
            }
            p.angular_velocity[2] = rng.signed(2.);
            let (expansion, gate, speed) = if self.expanding {
                let direction = normalized(std::array::from_fn(|i| {
                    self.direction_target[i] - center[i]
                }));
                p.position = std::array::from_fn(|i| center[i] + direction[i]);
                let limit = (215 - random(rng) % 30) as f32;
                let vertical = 15 - (random(rng) % 30) as i32;
                let speed = (actor.movement_speed() + rng.sample(5)).trunc();
                if speed <= 0. {
                    return Err("orbit release needs positive speed".into());
                }
                (Some((1., limit, vertical)), None, speed)
            } else {
                p.position[2] += 25. - rng.sample(50);
                let (sin, cos) = rng.sample(360).to_radians().sin_cos();
                p.position[0] += cos * (self.radius + rng.sample(50));
                p.position[1] += sin * (self.radius + rng.sample(50));
                let (sin, cos) = 135f32.to_radians().sin_cos();
                (
                    None,
                    Some([center[0] + cos * self.radius, center[1] + sin * self.radius]),
                    3.,
                )
            };
            let mut guided = Guided {
                center,
                target: self.target,
                expansion,
                gate,
                speed,
                turn: if random(rng).is_multiple_of(2) {
                    2.
                } else {
                    -2.
                },
                released: false,
                travelling: false,
            };
            // The first visible pose already includes one orbit update.
            guided.step(&mut p.position);
            p.step();
            p.controller = Some(BillboardController::Guided(guided));
            out.push(p);
        }
        if self.expanding {
            self.count -= count;
        } else {
            *phase = 1;
        }
        Ok(())
    }
}
