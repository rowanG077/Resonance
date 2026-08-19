//! Reconstruct a missing character shell from the body in bind space.
use super::Mesh;
use glam::Vec3;
use std::collections::HashMap;

pub(super) fn positions(meshes: &[Mesh]) -> Vec<Vec<[f32; 3]>> {
    // The GC character shells are offset one unit along a smooth geometric
    // normal. UV seams, hard shading normals and material boundaries can all
    // split a body vertex. Expand their shared position in the same direction.
    let key = |mesh: &Mesh, position: [f32; 3]| {
        (
            mesh.node,
            position.map(|v| if v == 0. { 0 } else { v.to_bits() }),
        )
    };
    let mut normals = HashMap::new();
    for mesh in meshes.iter().filter(|mesh| mesh.joints.is_some()) {
        for triangle in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|i| Vec3::from_array(mesh.positions[i as usize]));
            let Some(normal) = (b - a).cross(c - a).try_normalize() else {
                continue;
            };
            for (point, next, previous) in [(a, b, c), (b, c, a), (c, a, b)] {
                let angle = (next - point).angle_between(previous - point);
                *normals
                    .entry(key(mesh, point.to_array()))
                    .or_insert(Vec3::ZERO) += normal * angle;
            }
        }
    }
    meshes
        .iter()
        .map(|mesh| {
            mesh.positions
                .iter()
                .zip(&mesh.normals)
                .map(|(&position, &normal)| {
                    let shading_normal = Vec3::from_array(normal).normalize_or_zero();
                    let displacement = if mesh.joints.is_some() {
                        normals
                            .get(&key(mesh, position))
                            .and_then(|n| n.try_normalize())
                            .unwrap_or(shading_normal)
                    } else {
                        shading_normal * 0.5
                    };
                    (Vec3::from_array(position) + displacement).to_array()
                })
                .collect()
        })
        .collect()
}
