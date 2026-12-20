//! Shared GLB geometry I/O. Domain readers interpret mesh-object custom properties.
use crate::prelude::*;
use crate::{
    animation::{from_gltf, to_gltf},
    field::CollisionGroup,
};
use glam::{Mat4, Vec3};
use resonance_formats::gltf::Buffer;
use serde_json::{Value, json};

pub(crate) fn encode<'a>(
    groups: impl IntoIterator<Item = (&'a CollisionGroup, String, Value)>,
) -> Result<Vec<u8>> {
    let mut buffer = Buffer::default();
    let mut meshes = Vec::<Value>::new();
    let mut nodes = Vec::<Value>::new();
    for (order, (group, name, mut properties)) in groups.into_iter().enumerate() {
        group.validate()?;
        properties["order"] = json!(order);
        let mut node = json!({"name":name,"extras":properties});
        if !group.triangles.is_empty() {
            let positions: Vec<_> = group.vertices.iter().copied().map(to_gltf).collect();
            node["mesh"] = json!(meshes.len());
            meshes.push(buffer.collision(&name, &positions, &group.triangles));
        } else {
            group
                .vertices
                .is_empty()
                .require("collision group has vertices but no faces")?;
        }
        nodes.push(node);
    }
    let mut document = json!({"asset":{"version":"2.0"},"scene":0,
        "scenes":[{"nodes":(0..nodes.len()).collect::<Vec<_>>()}],"nodes":nodes});
    if !meshes.is_empty() {
        document["meshes"] = Value::Array(meshes);
    }
    buffer.pack(document)
}

pub(crate) fn decode(bytes: &[u8], property_key: &str) -> Result<Vec<(Value, CollisionGroup)>> {
    bytes
        .starts_with(b"glTF")
        .require("collision must be a GLB")?;
    let (glb, blob) = crate::media::gltf_document(bytes).context("decode collision GLB")?;
    glb.extensions_required()
        .next()
        .is_none()
        .require("unsupported required collision extension")?;
    (glb.animations().len() == 0 && glb.skins().len() == 0).require("collision must be static")?;
    (glb.buffers().len() <= 1
        && glb
            .buffers()
            .all(|b| matches!(b.source(), gltf::buffer::Source::Bin)))
    .require("collision needs an embedded GLB buffer")?;
    let binary = blob.unwrap_or_default();
    let scene = glb
        .default_scene()
        .or_else(|| glb.scenes().next())
        .context("collision has no scene")?;
    let mut groups = Vec::new();
    let mut visited = BTreeSet::new();
    for node in scene.nodes() {
        read_node(
            node,
            Mat4::IDENTITY,
            binary,
            property_key,
            &mut visited,
            &mut groups,
        )?;
    }
    // Imported order survives editor node sorting and arbitrary object renames.
    // Newly added meshes without an order follow existing groups in scene order.
    groups.sort_by_key(|(order, _, _)| *order);
    Ok(groups
        .into_iter()
        .map(|(_, properties, group)| (properties, group))
        .collect())
}

fn read_node(
    node: gltf::Node<'_>,
    parent: Mat4,
    binary: &[u8],
    property_key: &str,
    visited: &mut BTreeSet<usize>,
    groups: &mut Vec<(u32, Value, CollisionGroup)>,
) -> Result<()> {
    visited
        .insert(node.index())
        .require("collision node is repeated or cyclic")?;
    let transform = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    transform
        .is_finite()
        .require("nonfinite collision transform")?;
    let properties: Option<Value> = node
        .extras()
        .as_ref()
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()?;
    let properties = properties.filter(|value| value.get(property_key).is_some());
    let order = properties
        .as_ref()
        .and_then(|v| v.get("order"))
        .map(|v| serde_json::from_value::<u32>(v.clone()))
        .transpose()?
        .unwrap_or(u32::MAX);
    let mesh = node.mesh();
    (mesh.is_none() || properties.is_some())
        .require_with(|| format!("collision mesh needs a {property_key} custom property"))?;
    if let Some(properties) = properties {
        let mut group = CollisionGroup {
            surface: 0,
            vertices: Vec::new(),
            triangles: Vec::new(),
        };
        for primitive in mesh.iter().flat_map(|m| m.primitives()) {
            (primitive.mode() == gltf::mesh::Mode::Triangles)
                .require("collision primitives must be triangles")?;
            let reader = primitive.reader(|b| (b.index() == 0).then_some(binary));
            let positions: Vec<_> = reader
                .read_positions()
                .context("collision mesh lacks positions")?
                .collect();
            let indices: Vec<_> = match reader.read_indices() {
                Some(values) => values.into_u32().collect(),
                None => (0..u32::try_from(positions.len())?).collect(),
            };
            indices
                .len()
                .is_multiple_of(3)
                .require("incomplete collision triangle")?;
            let base = group.vertices.len();
            let reflected = transform.determinant() < 0.;
            for position in positions.iter().copied() {
                let position = if transform == Mat4::IDENTITY {
                    position
                } else {
                    transform.transform_point3(Vec3::from(position)).to_array()
                };
                group.vertices.push(from_gltf(position));
            }
            for triangle in indices.as_chunks::<3>().0 {
                let mut face = [0; 3];
                for (slot, &index) in triangle.iter().enumerate() {
                    ((index as usize) < positions.len()).require("collision index outside mesh")?;
                    face[slot] = u16::try_from(base + index as usize)
                        .context("collision group exceeds 65536 vertices")?;
                }
                // A reflected object transform reverses winding; preserve the
                // authored outward side for solid-volume and floor queries.
                if reflected {
                    face.swap(1, 2);
                }
                group.triangles.push(face);
            }
        }
        if mesh.is_some() {
            group.validate()?;
        }
        groups.push((order, properties, group));
    }
    for child in node.children() {
        read_node(child, transform, binary, property_key, visited, groups)?;
    }
    Ok(())
}
