//! Reassemble paired Steam texture passes on a shared surface.
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Pass {
    #[default]
    Single,
    Base {
        alpha_blend: bool,
    },
    Overlay {
        alpha_blend: bool,
    },
}

impl Pass {
    pub(super) fn read(material: &Reader<'_>) -> Result<Self> {
        // MXD describes the two sides of a split texture stage independently.
        // The base selects two inputs (optionally with the upper flag set).
        let alpha_blend = material.words(0)? == [1, 11, 13];
        Ok(
            match (
                material.word(0x7c)?,
                material.word(0x90)?,
                material.word(0xac)?,
            ) {
                (0, 2 | 0x102, 1) => Self::Base { alpha_blend },
                (1, 0, 0) => Self::Overlay { alpha_blend },
                _ => Self::Single,
            },
        )
    }
}

pub(super) fn combine(model: &mut Model, scenery: bool) {
    let material = |mesh: &Mesh| &model.materials.records[usize::from(mesh.material)];
    let single_color = |mesh: &Mesh| match material(mesh).textures.as_slice() {
        [slot] if slot.kind == 0 && mesh.texcoords.len() == 1 => Some(slot.texture),
        _ => None,
    };
    for i in 0..model.meshes.len() {
        let (head, tail) = model.meshes.split_at_mut(i + 1);
        let base = &mut head[i];
        let Pass::Base { alpha_blend } = material(base).texture_pass else {
            continue;
        };
        let Some(first) = single_color(base) else {
            continue;
        };
        if base.indices.is_empty() {
            continue;
        }
        let count = tail
            .iter()
            .take_while(|m| {
                matches!(material(m).texture_pass, Pass::Overlay { .. })
                    && m.name == base.name
                    && m.node == base.node
                    && m.flags == base.flags
            })
            .count();
        let overlays = &mut tail[..count];
        if overlays.iter().map(|m| m.indices.len()).sum::<usize>() != base.indices.len()
            || overlays.iter().any(|m| single_color(m).is_none())
        {
            continue;
        }
        // Steam draws water twice with independent UVs and source alpha.
        // Multiplying those samples darkens the sea and loses the second fade.
        if scenery
            && alpha_blend
            && overlays.iter().all(|m| {
                matches!(
                    material(m).texture_pass,
                    Pass::Overlay { alpha_blend: true }
                ) && single_color(m) == Some(first)
            })
        {
            let texture = &model.materials.textures[usize::from(first)];
            if texture.size == [128, 128] && !texture.alpha[0] && !texture.alpha[255] {
                continue;
            }
        }
        if combine_uvs(base, overlays) {
            for overlay in overlays {
                overlay.base_texture = Some(first);
            }
            base.indices.clear();
        }
    }
}

fn combine_uvs(base: &Mesh, overlays: &mut [Mesh]) -> bool {
    if let [overlay] = overlays
        && base.indices == overlay.indices
        && base.positions == overlay.positions
        && base.normals == overlay.normals
        && base.colors == overlay.colors
        && base.joints == overlay.joints
        && base.weights == overlay.weights
    {
        overlay.texcoords.insert(0, base.texcoords[0].clone());
        return true;
    }
    // The port can split the second pass at different UV seams or into several
    // skinned draws. Validate the entire surface before changing any draw.
    let mut faces = BTreeMap::new();
    for tri in base.indices.chunks_exact(3) {
        let (key, corners) = face(&base.positions, tri);
        if faces.insert(key, corners).is_some() {
            return false;
        }
    }
    let mut remaps = Vec::with_capacity(overlays.len());
    for overlay in overlays.iter() {
        let mut vertices = Vec::with_capacity(overlay.indices.len());
        let mut uvs = Vec::with_capacity(overlay.indices.len());
        for tri in overlay.indices.chunks_exact(3) {
            let (key, corners) = face(&overlay.positions, tri);
            let Some(other) = faces.remove(&key) else {
                return false;
            };
            for (a, b) in other.into_iter().zip(corners) {
                if base.normals[a] != overlay.normals[b]
                    || base.colors[a] != overlay.colors[b]
                    || base.joints.as_ref().map(|v| v[a]) != overlay.joints.as_ref().map(|v| v[b])
                    || base.weights.as_ref().map(|v| v[a]) != overlay.weights.as_ref().map(|v| v[b])
                {
                    return false;
                }
                vertices.push(b);
                uvs.push(base.texcoords[0][a]);
            }
        }
        remaps.push((vertices, uvs));
    }
    for (mesh, (vertices, uvs)) in overlays.iter_mut().zip(remaps) {
        mesh.positions = gather(&mesh.positions, &vertices);
        mesh.normals = gather(&mesh.normals, &vertices);
        mesh.colors = gather(&mesh.colors, &vertices);
        mesh.joints = mesh.joints.as_ref().map(|v| gather(v, &vertices));
        mesh.weights = mesh.weights.as_ref().map(|v| gather(v, &vertices));
        mesh.texcoords = vec![uvs, gather(&mesh.texcoords[0], &vertices)];
        // A Steam strip has a 16-bit index count before expansion.
        mesh.indices = (0..vertices.len() as u32).collect();
    }
    true
}

fn gather<T: Copy>(values: &[T], indices: &[usize]) -> Vec<T> {
    indices.iter().map(|&i| values[i]).collect()
}

fn face(positions: &[[f32; 3]], tri: &[u32]) -> ([[u32; 3]; 3], [usize; 3]) {
    let mut corners = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
    let mut key = corners.map(|i| positions[i].map(f32::to_bits));
    let start = (0..3)
        .min_by_key(|&i| [key[i], key[(i + 1) % 3], key[(i + 2) % 3]])
        .unwrap();
    corners.rotate_left(start);
    key.rotate_left(start);
    (key, corners)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::material::{Material, Slot};

    #[test]
    fn mxd_stages_join_only_the_same_animated_surface() -> Result<()> {
        fn mesh(material: u16, indices: &[u32]) -> Mesh {
            let positions = vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]];
            Mesh {
                node: Some(2),
                draw_group: 0,
                flags: 0x51,
                material,
                base_texture: None,
                name: "surface".into(),
                texcoords: vec![
                    positions
                        .iter()
                        .map(|p| [p[0] + f32::from(material), p[1]])
                        .collect(),
                ],
                positions,
                normals: vec![[0., 0., 1.]; 4],
                colors: vec![[1.; 4]; 4],
                joints: Some(vec![[0; 4]; 4]),
                weights: Some(vec![[1., 0., 0., 0.]; 4]),
                indices: indices.to_vec(),
            }
        }
        let mut model = Model {
            rig: Rig {
                nodes: vec![],
                animation_bindings: Default::default(),
            },
            meshes: vec![
                mesh(0, &[0, 1, 2, 1, 3, 2]),
                mesh(1, &[1, 2, 0]),
                mesh(2, &[2, 1, 3]),
            ],
            materials: Materials {
                records: (0..3)
                    .map(|texture| Material {
                        outline: true,
                        opacity: 1.,
                        alpha_test: [4, 0],
                        textures: vec![Slot { kind: 0, texture }],
                        ..Default::default()
                    })
                    .collect(),
                textures: vec![],
            },
        };
        let mut parameters = [0u8; 192];
        parameters[0x90..0x94].copy_from_slice(&0x102u32.to_le_bytes());
        parameters[0xac] = 1;
        let base = Pass::read(&Reader(&parameters))?;
        parameters.fill(0);
        parameters[0x7c] = 1;
        let overlay = Pass::read(&Reader(&parameters))?;
        model.materials.records[1].texture_pass = overlay;
        model.materials.records[2].texture_pass = overlay;
        combine(&mut model, false);
        assert_eq!(model.meshes[0].indices.len(), 6);
        model.meshes[2].joints.as_mut().unwrap()[3][0] = 1;
        model.materials.records[0].texture_pass = base;
        combine(&mut model, false);
        assert!(
            model
                .meshes
                .iter()
                .all(|m| m.texcoords.len() == 1 && !m.indices.is_empty())
        );
        model.meshes[2].joints.as_mut().unwrap()[3][0] = 0;
        combine(&mut model, false);
        assert!(model.meshes[0].indices.is_empty());
        for mesh in &model.meshes[1..] {
            for (i, p) in mesh.positions.iter().enumerate() {
                assert_eq!(mesh.texcoords[0][i], [p[0], p[1]]);
                assert_eq!(
                    mesh.texcoords[1][i],
                    [p[0] + f32::from(mesh.material), p[1]]
                );
            }
            let material = &model.materials.records[usize::from(mesh.material)];
            assert_eq!(
                material.draw_textures(mesh).collect::<Vec<_>>(),
                [0, usize::from(mesh.material)]
            );
            assert_eq!(material.textures.len(), 1);
        }
        Ok(())
    }
}
