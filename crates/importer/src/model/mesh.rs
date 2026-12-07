use super::*;
#[cfg(test)]
use resonance_content::observe;

#[derive(Default)]
pub struct Mesh {
    pub node: Option<u16>,
    pub draw_group: u32,
    pub flags: u16,
    pub material: u16,
    /// First UV stage recovered from a separate native draw.
    pub base_texture: Option<u16>,
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub texcoords: Vec<Vec<[f32; 2]>>,
    pub joints: Option<Vec<[u16; 4]>>,
    pub weights: Option<Vec<[f32; 4]>>,
    pub indices: Vec<u32>,
}

pub(super) fn read(
    source: &Reader<'_>,
    section: usize,
    payload: &[u8],
    nodes: &[Node],
    materials: usize,
) -> Result<Vec<Mesh>> {
    let rows = source.parallel(
        section,
        [(24, 28), (16, 16)],
        "Steam mesh draw group count mismatch",
    )?;
    let node_ids = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.binding, i as u16))
        .collect::<BTreeMap<_, _>>();
    let joints = read_rows(source.table(section + 32, 4)?, |at| {
        let id = source.word(at)?;
        node_ids
            .get(&id)
            .copied()
            .with_context(|| format!("Steam skin requires external node {id}"))
    })?;
    read_rows(rows, |[at, group]| {
        native! { reader source;
            node: i16 @ at + 6;
            check node == -1 || (node >= 0 && (node as usize) < nodes.len()),
                "unknown Steam draw node";
            u16 { flags: at + 8, material: at + 10 };
            check (material as usize) < materials, "Steam mesh has no material";
            check source.word(at + 12)? == 0, "unsupported Steam mesh mode";
        }
        let mut mesh = Mesh {
            node: (node >= 0).then_some(node as u16),
            draw_group: source.word(group)?,
            flags,
            material,
            name: source.name(at + 16)?,
            ..Default::default()
        };
        let data = source.slice(source.relative(at + 20)?, source.word(at + 24)? as usize)?;
        decode(&mut mesh, data, payload, &joints)
            .with_context(|| format!("Steam mesh {}", mesh.name))?;
        Ok(mesh)
    })
}

fn decode(mesh: &mut Mesh, bytes: &[u8], payload: &[u8], palette: &[u16]) -> Result<()> {
    let data = Reader(bytes);
    let payload = Reader(payload);
    native!(reader data; index { vertices: 0, index_count: 2 });
    let [attributes, indices] = data.words(4)?.map(|v| v as usize);
    let uv_count = usize::from(mesh.flags & 15);
    native!(kind = mesh.flags & !15 =>
        uv_count <= 8 && matches!(kind, 0 | 0x50),
        "unsupported Steam vertex layout {:#x}", mesh.flags);
    mesh.texcoords.resize_with(uv_count, Vec::new);
    let color_start;
    let stride;
    if kind == 0x50 {
        native!(counts = data.words::<4>(12)?.map(|v| v as usize) =>
            counts.iter().sum::<usize>() == vertices, "invalid Steam skin weight groups");
        stride = 4 + uv_count * 8;
        color_start = attributes;
        requirements!("inconsistent Steam skin attribute stride" =>
            attributes.checked_add(vertices * stride) == Some(indices)
        );
        let mut at = 28;
        let mut joints = Vec::new();
        let mut weights = Vec::new();
        for (extra, count) in counts.into_iter().enumerate() {
            for _ in 0..count {
                mesh.positions.push(data.floats(at)?);
                mesh.normals.push(data.floats(at + 12)?);
                let raw = data.slice(at + 24, 4)?;
                let mut joint = [0; 4];
                let mut weight = [0.; 4];
                for i in 0..=extra {
                    joint[i] = *palette
                        .get(usize::from(raw[i]))
                        .context("Steam skin index exceeds palette")?;
                    weight[i] = if i < extra {
                        data.floats::<1>(at + 28 + i * 4)?[0]
                    } else {
                        1. - weight[..i].iter().sum::<f32>()
                    };
                    ensure!((0. ..=1.).contains(&weight[i]), "invalid Steam skin weight");
                }
                joints.push(joint);
                weights.push(weight);
                at += 28 + extra * 4;
            }
        }
        ensure!(at == bytes.len(), "unexpected Steam skin data extent");
        mesh.joints = Some(joints);
        mesh.weights = Some(weights);
    } else {
        requirements!("unsupported Steam rigid vertex header" =>
            bytes.len() == 20, data.word(12)? == 0, data.word(16)? == 0
        );
        stride = 28 + uv_count * 8;
        color_start = attributes + 24;
        payload.slice(attributes, vertices * stride)?;
        for i in 0..vertices {
            mesh.positions
                .push(payload.floats(attributes + i * stride)?);
            mesh.normals
                .push(payload.floats(attributes + i * stride + 12)?);
        }
    }
    for i in 0..vertices {
        let at = color_start + i * stride;
        // Vertex colors are uploaded unchanged. UBYTE4N (8) stores
        // four normalized bytes in RGBA order. Applying the packed
        // D3DCOLOR layout here would swap red and blue.
        let rgba: [u8; 4] = payload.slice(at, 4)?.try_into()?;
        mesh.colors.push(rgba.map(|v| f32::from(v) / 255.));
        for (uv, values) in mesh.texcoords.iter_mut().enumerate() {
            values.push(payload.floats(at + 4 + uv * 8)?);
        }
    }
    let indices = payload
        .slice(indices, index_count * 2)?
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes(b.try_into().unwrap()));
    mesh.indices = triangles(indices, vertices)?;
    Ok(())
}

fn triangles(indices: impl IntoIterator<Item = u16>, vertices: usize) -> Result<Vec<u32>> {
    let mut previous = [0; 2];
    let mut count = 0;
    let mut result = Vec::new();
    for index in indices {
        if index == u16::MAX {
            count = 0;
            continue;
        }
        ensure!(
            usize::from(index) < vertices,
            "Steam triangle index exceeds vertices"
        );
        if count >= 2 && previous[0] != previous[1] && !previous.contains(&index) {
            let mut triangle = [previous[0], previous[1], index];
            if count % 2 == 1 {
                triangle.swap(1, 2);
            }
            result.extend(triangle.map(u32::from));
        }
        previous = [previous[1], index];
        count += 1;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh(flags: u16) -> Mesh {
        Mesh {
            flags,
            name: "fixture".into(),
            ..Default::default()
        }
    }

    fn floats(bytes: &mut Vec<u8>, values: &[f32]) {
        bytes.extend(values.iter().flat_map(|v| v.to_le_bytes()));
    }

    #[test]
    fn skin_groups_remap_palette_joints_and_preserve_two_uv_sets() -> Result<()> {
        let mut bytes = native_row!(28; 0 => 3u16, 2 => 3u16, 8 => 60u32,
            12 => 1u32, 16 => 1u32, 24 => 1u32)
        .to_vec();
        for extra in [0, 1, 3] {
            floats(&mut bytes, &[1., 2., 3., 0., 1., 0.]);
            bytes.extend([2, 1, 0, 3]);
            floats(&mut bytes, &[0.125, 0.25, 0.5][..extra]);
        }
        let mut payload = Vec::new();
        for i in 0..3 {
            payload.extend([10, 20, 30, 40]);
            floats(&mut payload, &[i as f32, 2., -3., 4.]);
        }
        payload.extend([0u16, 1, 2].into_iter().flat_map(u16::to_le_bytes));
        let mut decoded = mesh(0x52);
        decode(&mut decoded, &bytes, &payload, &[20, 4, 16, 8])?;
        observe!("skinned vertex attributes";
            decoded.joints.as_ref().unwrap() =>
                &[[16, 0, 0, 0], [16, 4, 0, 0], [16, 4, 20, 8]];
            decoded.weights.as_ref().unwrap() => &[
                [1., 0., 0., 0.],
                [0.125, 0.875, 0., 0.],
                [0.125, 0.25, 0.5, 0.125],
            ];
            decoded.texcoords[0] => [[0., 2.], [1., 2.], [2., 2.]];
            decoded.texcoords[1] => [[-3., 4.]; 3];
            decoded.colors => vec![[10., 20., 30., 40.].map(|v| v / 255.); 3];
            decoded.indices => [0, 1, 2];
        );
        let palette = &[20, 4, 16, 8];
        let short = &payload[..payload.len() - 1];
        assert!(decode(&mut mesh(0x52), &bytes, short, palette).is_err());
        assert!(decode(&mut mesh(0x52), &bytes, &payload, &[20, 4]).is_err());
        assert!(decode(&mut mesh(0x53), &bytes, &payload, palette).is_err());
        let parse = |bytes: &[u8]| decode(&mut mesh(0x52), bytes, &payload, palette);
        crate::tests::rejects_native!(bytes, parse, 0..bytes.len(); 84 => 2f32);
        Ok(())
    }

    #[test]
    fn rigid_vertices_keep_local_positions_normals_colors_and_uvs() -> Result<()> {
        let bytes = native_row!(20; 0 => 3u16, 2 => 3u16, 8 => 108u32);
        let mut payload = Vec::new();
        for i in 0..3 {
            floats(&mut payload, &[i as f32, 2., 3., 0., 0., 1.]);
            payload.extend([10, 20, 30, 0]);
            floats(&mut payload, &[0.5, 1.]);
        }
        payload.extend([0u16, 1, 2].into_iter().flat_map(u16::to_le_bytes));
        let mut decoded = mesh(1);
        decode(&mut decoded, &bytes, &payload, &[])?;
        observe!(
            decoded.positions => [[0., 2., 3.], [1., 2., 3.], [2., 2., 3.]],
            decoded.normals => [[0., 0., 1.]; 3],
            decoded.texcoords[0] => [[0.5, 1.]; 3],
            decoded.colors => vec![[10., 20., 30., 0.].map(|v| v / 255.); 3],
            decoded.joints.is_none(),
            decode(&mut mesh(0x71), &bytes, &payload, &[]).is_err(),
        );
        payload[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode(&mut mesh(1), &bytes, &payload, &[]).is_err());
        Ok(())
    }

    #[test]
    fn triangle_strips_reset_parity_at_restart_and_keep_degenerate_parity() -> Result<()> {
        assert_eq!(
            triangles([0, 1, 2, 3, 3, 4, 5, u16::MAX, 6, 7, 8, 9], 10)?,
            [0, 1, 2, 1, 3, 2, 3, 4, 5, 6, 7, 8, 7, 9, 8]
        );
        assert!(triangles([0, 1, 10], 10).is_err());
        Ok(())
    }
}
