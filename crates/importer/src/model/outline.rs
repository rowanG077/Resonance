//! Reconstruct a missing character shell from the body in bind space.
use super::{Mesh, Model};
use glam::Vec3;
use std::collections::HashMap;

pub(super) fn positions(model: &Model) -> Vec<Vec<[f32; 3]>> {
    let meshes = &model.meshes;
    // Rigid clothing and sheathed weapons on a skinned character use the
    // body's shell width. Standalone props retain their thinner outlines.
    let skinned = meshes.iter().any(|mesh| mesh.joints.is_some());
    let body_surface = |mesh: &Mesh| {
        mesh.joints.is_some()
            || (skinned
                && model.materials.records[usize::from(mesh.material)].uses_character_technique())
    };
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
    for mesh in meshes.iter().filter(|mesh| body_surface(mesh)) {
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
            // The untextured attachment triangles mark sockets in both layers.
            if mesh.positions.len() == 3
                && mesh.texcoords.is_empty()
                && mesh.node.is_some_and(|node| {
                    super::attachment_marker(&model.rig.nodes[usize::from(node)].name)
                })
            {
                return mesh.positions.clone();
            }
            let smooth = body_surface(mesh);
            mesh.positions
                .iter()
                .zip(&mesh.normals)
                .map(|(&position, &normal)| {
                    let shading_normal = Vec3::from_array(normal).normalize_or_zero();
                    let displacement = if smooth {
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
