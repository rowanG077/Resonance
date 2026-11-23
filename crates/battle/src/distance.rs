//! Vector operations shared by movement, contacts and targeting.
use glam::Vec3;

pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    Vec3::from_array(a).dot(Vec3::from_array(b))
}

pub(crate) fn length(vector: [f32; 3]) -> f32 {
    Vec3::from_array(vector).length()
}

pub(crate) fn normalize(vector: [f32; 3]) -> [f32; 3] {
    Vec3::from_array(vector).normalize_or_zero().to_array()
}

pub(crate) fn planar_delta(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], 0., a[2] - b[2]]
}
pub(crate) fn planar_gap(a: [f32; 3], b: [f32; 3]) -> f32 {
    length(planar_delta(a, b))
}

/// Target selection and capsule reach subtract positions at double precision.
pub(crate) fn planar_gap64(a: [f32; 3], b: [f32; 3]) -> f64 {
    (f64::from(a[0]) - f64::from(b[0])).hypot(f64::from(a[2]) - f64::from(b[2]))
}

/// Preserve the previous facing when two ground positions nearly coincide.
pub(crate) fn planar_direction(a: [f32; 3], b: [f32; 3], previous: [f32; 3]) -> [f32; 3] {
    let delta = Vec3::from_array(planar_delta(a, b));
    if delta.length() >= 0.5 {
        delta.normalize_or_zero().to_array()
    } else {
        previous
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_ignore_height_and_preserve_coincident_facing() {
        assert_eq!(
            planar_direction([0., 10., 0.], [0.; 3], [1., 0., 0.]),
            [1., 0., 0.]
        );
        assert_eq!(
            planar_direction([3., 100., 4.], [0.; 3], [0.; 3]),
            [0.6, 0., 0.8]
        );
        assert_eq!(normalize([0.; 3]), [0.; 3]);
        assert!((length([3., 0., 4.]) - 5.).abs() < 1e-6);
    }
}
