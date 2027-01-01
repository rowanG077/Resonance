use super::*;
use std::sync::Arc;

fn definition() -> Arc<ProjectileDefinition> {
    Arc::new(ProjectileDefinition {
        lifetime: Some(20),
        velocity: [0., 8., 16.],
        offset: [0., 32., 90.],
        motion: ProjectileMotion {
            velocity_jitter: [4., 4., 2.],
            ..Default::default()
        },
        ..Default::default()
    })
}

#[test]
fn jitter_is_quantized_without_activating_subunit_axes() {
    let mut definition = definition();
    let value = Arc::get_mut(&mut definition).unwrap();
    value.velocity = [0., 0., 7.];
    value.motion.velocity_jitter = [0.25, -1.5, 1.];
    let mut samples = vec![];
    for seed in [1, 7, 31] {
        let mut first = Projectile::fixture(definition.clone(), [0.; 3], 0., 2);
        first.initialize_seeded(seed).unwrap();
        assert_eq!(first.velocity[0], 0.);
        for (axis, base, maximum) in [(1, 0., 1.4), (2, 7., 0.9)] {
            let delta = first.velocity[axis] - base;
            assert!(delta.abs() <= maximum + 0.00001);
            let tenths = delta * 10.;
            assert!((tenths - tenths.round()).abs() < 0.00001);
        }
        samples.push(first.velocity);
    }
    assert!(samples.windows(2).any(|pair| pair[0] != pair[1]));
}

#[test]
fn jitter_rotates_with_the_projectile() {
    let mut local = Projectile::fixture(definition(), [0.; 3], 0., 2);
    let mut rotated = Projectile::fixture(definition(), [0.; 3], 90., 2);
    for instance in [&mut local, &mut rotated] {
        instance.initialize_seeded(7).unwrap();
    }
    crate::tests::assert_vector_close(rotated.velocity, rotate(local.velocity, 90.), 0.0001);
}
