//! Shared particle births. Presets describe appearance; particles own motion and expiry.
use super::{BillboardEffect, Fade};

pub(crate) fn sprite(image: u16, size: f32, lifetime: u32) -> BillboardEffect {
    BillboardEffect {
        recipe: image,
        size: [size; 2],
        lifetime,
        rgba: [super::NEUTRAL_TINT; 4],
        fade: Fade::tail(lifetime),
        ..Default::default()
    }
}

pub(crate) fn length(v: [f32; 3]) -> f32 {
    v.iter().map(|v| v * v).sum::<f32>().sqrt()
}

pub(crate) fn normalized(v: [f32; 3]) -> [f32; 3] {
    let length = length(v);
    v.map(|v| if length == 0. { 0. } else { v / length })
}

/// Every random effect advances the field stream, even if its output
/// won't fit in the draw pool. Sampling order is part of the scenario.
pub(crate) trait ParticleRandom {
    fn pick<T: Copy, const N: usize>(&mut self, choices: [T; N]) -> T;
    fn sample(&mut self, bound: u32) -> f32;
    fn spread(&mut self, range: u32) -> u32;
    fn palette(&mut self, color: i32) -> u16;
    fn signed(&mut self, magnitude: f32) -> f32;
    fn tumble(&mut self, direction: [f32; 3]) -> [f32; 3];
}
impl ParticleRandom for u32 {
    fn pick<T: Copy, const N: usize>(&mut self, choices: [T; N]) -> T {
        choices[crate::world::random(self) as usize % N]
    }
    fn sample(&mut self, bound: u32) -> f32 {
        (crate::world::random(self) % bound) as f32
    }
    fn spread(&mut self, range: u32) -> u32 {
        // Zero leaves the sample unbounded instead of suppressing its variation.
        let sample = crate::world::random(self);
        sample.checked_rem(range).unwrap_or(sample)
    }
    fn palette(&mut self, color: i32) -> u16 {
        const COLORS: [u16; 7] = [101, 85, 73, 89, 77, 97, 93];
        if color < 105 {
            color as u16
        } else {
            self.pick(COLORS) + (color - 105) as u16
        }
    }
    fn signed(&mut self, magnitude: f32) -> f32 {
        self.pick([-magnitude, magnitude])
    }
    fn tumble(&mut self, mut direction: [f32; 3]) -> [f32; 3] {
        for axis in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] {
            direction = rotated(direction, axis, self.sample(360));
        }
        direction
    }
}
pub(crate) fn rotated(v: [f32; 3], axis: [f32; 3], degrees: f32) -> [f32; 3] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let cross = [
        axis[1] * v[2] - axis[2] * v[1],
        axis[2] * v[0] - axis[0] * v[2],
        axis[0] * v[1] - axis[1] * v[0],
    ];
    let dot = axis.iter().zip(v).map(|(a, b)| a * b).sum::<f32>();
    std::array::from_fn(|i| v[i] * cos + cross[i] * sin + axis[i] * dot * (1. - cos))
}

pub(crate) fn spin(clock: u32) -> f32 {
    if clock & 1 == 0 { -3. } else { 3. }
}
/// Charged emitters and the ring share an electric core, a halo and a
/// flickering arc. Size is sampled before rotation on every visible layer.
pub(crate) fn electric(
    rng: &mut u32,
    recipe: u16,
    diameter: f32,
    life: u32,
    alpha: u8,
    spin: f32,
) -> BillboardEffect {
    let jitter = if recipe == super::ELECTRIC_ARC_SPRITE {
        32
    } else {
        16
    };
    let size = diameter + rng.sample(jitter);
    let mut p = sprite(recipe, size, life);
    p.rgba[3] = alpha;
    p.size_delta = -3.;
    p.rotation[2] = rng.sample(256);
    p.angular_velocity[2] = spin;
    p
}

/// A sampled parabola with equal outward and returning halves. The caller
/// supplies the bend from the unit travel direction because station fans
/// and scripted projectiles apply their speed in a different order.
#[derive(Debug, Clone)]
pub(crate) struct ArcPath {
    origin: [f32; 3],
    velocity: [f32; 3],
    bend: [f32; 3],
    pub duration: u32,
}

impl ArcPath {
    pub fn new(
        origin: [f32; 3],
        delta: [f32; 3],
        speed: f32,
        bend: impl Fn(usize, f32) -> f32,
    ) -> Self {
        let direction = normalized(delta);
        Self {
            origin,
            velocity: direction.map(|v| v * speed),
            bend: std::array::from_fn(|i| bend(i, direction[i])),
            duration: (length(delta) / (2. * speed)).max(1.) as u32 * 2,
        }
    }

    pub fn at(&self, age: u32) -> [f32; 3] {
        let t = age as f32;
        let curve = t * (1. - (t + 1.) / self.duration as f32);
        std::array::from_fn(|i| self.origin[i] + self.velocity[i] * t + self.bend[i] * curve)
    }

    pub fn impact_rotation(&self) -> f32 {
        if self.bend[..2].iter().any(|v| *v != 0.) {
            -(-self.bend[0]).atan2(-self.bend[1]).to_degrees()
        } else {
            0.
        }
    }
}
