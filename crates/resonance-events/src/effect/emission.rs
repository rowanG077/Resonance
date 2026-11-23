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
    let size = diameter + (crate::world::random(rng) % jitter) as f32;
    let mut p = sprite(recipe, size, life);
    p.rgba[3] = alpha;
    p.size_delta = -3.;
    p.rotation[2] = (crate::world::random(rng) % 256) as f32;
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
