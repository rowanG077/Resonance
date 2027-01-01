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
    let layer = |diameter, rise, lifetime, rgba| BillboardEffect {
        recipe: GLOW_SPRITE,
        uv: Some([0., 0.25, 0.25, 0.5]),
        born,
        lifetime,
        position: center,
        velocity: [0., 0., rise],
        size: [diameter; 2],
        rgba,
        fade: Fade::tail(lifetime),
        angular_velocity: [0., 0., -3.],
        blend: Some(if smoke { Blend::Alpha } else { Blend::Additive }),
        ..Default::default()
    };
    let tint = if smoke {
        [255, 255, 255, 127]
    } else {
        [255, 10, 10, 255]
    };
    let mut outer = layer(size + rng.sample(16), 2. + rng.sample(16) / 16., 61, tint);
    outer.velocity[0] = rng.sample(16) / 32.;
    outer.size_delta = if smoke { 1. } else { -1. };
    let (core, rise) = if smoke {
        (0., 0.)
    } else {
        (size / 2. + rng.sample(16), 2. + rng.sample(16) / 32.)
    };
    [outer, layer(core, rise, 31, [255, 255, 10, 255])]
}
