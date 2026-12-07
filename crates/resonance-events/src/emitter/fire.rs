//! Rising fire and smoke share a drifting outer sprite; fire adds a yellow core.
use super::ParticleRandom;
use crate::effect::{BillboardEffect, Blend, Fade, GLOW_SPRITE};

/// Shared fire layers for scripted emitters and continuous field scenery.
pub fn sprites(
    center: [f32; 3],
    born: u32,
    size: f32,
    smoke: bool,
    rng: &mut u32,
) -> [BillboardEffect; 2] {
    let red_size = size + rng.sample(16);
    let red_rise = 2. + rng.sample(16) / 16.;
    let drift = rng.sample(16) / 32.;
    let (yellow_size, yellow_rise) = if smoke {
        (0., 0.)
    } else {
        (size / 2. + rng.sample(16), 2. + rng.sample(16) / 32.)
    };
    [
        (
            red_size,
            [drift, 0., red_rise],
            if smoke {
                [255, 255, 255, 127]
            } else {
                [255, 10, 10, 255]
            },
            61,
            if smoke { 1. } else { -1. },
        ),
        (
            yellow_size,
            [0., 0., yellow_rise],
            [255, 255, 10, 255],
            31,
            0.,
        ),
    ]
    .map(
        |(diameter, velocity, rgba, lifetime, growth)| BillboardEffect {
            recipe: GLOW_SPRITE,
            uv: Some([0., 0.25, 0.25, 0.5]),
            born,
            lifetime,
            position: center,
            velocity,
            size: [diameter; 2],
            size_delta: growth,
            rgba,
            fade: Fade::tail(lifetime),
            angular_velocity: [0., 0., -3.],
            blend: Some(if smoke { Blend::Alpha } else { Blend::Additive }),
            ..Default::default()
        },
    )
}
