//! Decode GameCube GPL models used by the effects mod.
use crate::dol;
use anyhow::{Context, Result, ensure};
use resonance_asset_writer::gltf::{self, Attribute};
use resonance_content::{SceneImage, SceneMaterial, ScenePart, TextureBinding, TextureWrap};
use serde_json::{Value, json};
use std::{borrow::Cow, collections::BTreeSet};

pub(crate) fn is_model(bytes: &[u8]) -> bool {
    bytes.get(32..36).is_some_and(|word| {
        word == 0x005b_bc61_u32.to_be_bytes() || word == 0x00b7_49e0_u32.to_be_bytes()
    })
}

pub(crate) use resonance_asset_writer::gltf::glb_json;

pub(crate) fn opaque_untextured(part: &mut ScenePart) {
    for material in &mut part.materials {
        if material.color.is_none() && material.multiply.is_none() {
            material.blend = false;
        }
    }
}

pub(crate) fn outline(part: &mut ScenePart, order: u32) {
    part.outline_color = Some([0, 0, 0, 127]);
    for material in &mut part.materials {
        material.cull = resonance_content::CullFace::Front;
        material.blend = true;
        material.draw_order += order;
    }
}

fn joint_name(name: String) -> String {
    crate::catalogue::JOINTS.get(&name).cloned().unwrap_or(name)
}

fn shadow_bounds_includes(name: &str) -> bool {
    let prefix = name.as_bytes().get(..2).unwrap_or_default();
    if prefix.eq_ignore_ascii_case(b"mo") {
        let digits = name.as_bytes()[2..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        return name[2..2 + digits]
            .parse::<u8>()
            .is_ok_and(|radius| (1..=15).contains(&radius));
    }
    ![b"dm", b"at", b"kk", b"pa", b"ab", b"ef", b"ki", b"ns"]
        .iter()
        .any(|tag| prefix.eq_ignore_ascii_case(*tag))
        && ![
            "Bone_ude",
            "Bone_te",
            "Bone_yu",
            "Bone_ring",
            "obj_nuno01",
            "manto",
        ]
        .iter()
        .any(|part| name.contains(part))
        && !["arm-", "hand-", "wrist-", "finger-"]
            .iter()
            .any(|part| name.starts_with(part))
}

#[derive(Default)]
struct Mesh {
    source: usize,
    name: String,
    positions: Vec<[f32; 3]>,
    normals: Option<Vec<[f32; 3]>>,
    colors: Option<Vec<[f32; 4]>>,
    joints: Option<Vec<[u16; 4]>>,
    uvs: Vec<[f32; 2]>,
    second_uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    primitives: Vec<(u8, std::ops::Range<usize>)>,
    mode: u32,
    textures: Vec<u32>,
}

fn bytes(source: &[u8], at: usize, count: usize) -> Result<&[u8]> {
    source
        .get(at..at + count)
        .context("GPL geometry range exceeds source")
}

fn raw_label(source: &[u8], at: &mut usize) -> Result<String> {
    let remaining = source.get(*at..).context("GPL label exceeds source")?;
    let end = remaining
        .iter()
        .position(|&byte| byte == 0)
        .context("unterminated GPL label")?;
    *at += end + 1;
    let original = &remaining[..end];
    let (decoded, invalid) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(original);
    if invalid || encoding_rs::SHIFT_JIS.encode(&decoded).0.as_ref() != original {
        return Ok(original.escape_ascii().to_string());
    }
    let mut name = String::new();
    for character in decoded.chars() {
        if character.is_ascii() {
            name.extend([character as u8].escape_ascii().map(char::from));
        } else if character.is_control() {
            name.extend(character.escape_default());
        } else {
            name.push(character);
        }
    }
    Ok(name)
}

struct Array {
    start: usize,
    count: usize,
    format: u8,
    components: u8,
}

fn array(object: &[u8], at: usize) -> Result<Array> {
    let packed = dol::u32(object, at + 4)?;
    Ok(Array {
        start: dol::u32(object, at)? as usize,
        count: (packed >> 16) as usize,
        format: ((packed >> 8) & 255) as u8,
        components: packed as u8,
    })
}

fn vector<const N: usize>(
    object: &[u8],
    array: &Array,
    index: usize,
    normal: bool,
) -> Result<[f32; N]> {
    let format = array.format >> 4;
    ensure!(
        format <= 4 && usize::from(array.components) == N && index < array.count,
        "unsupported GPL vertex array: format {:#x}, components {}, expected {N}, index {index}/{}",
        array.format,
        array.components,
        array.count
    );
    let width = match format {
        0 | 1 => 1,
        2 | 3 => 2,
        _ => 4,
    };
    let row = bytes(object, array.start + index * N * width, N * width)?;
    let fraction = if format == 4 {
        0
    } else if normal {
        [7, 6, 15, 14][format as usize]
    } else {
        array.format & 15
    };
    let scale = 2.0_f32.powi(-i32::from(fraction));
    let mut result = [0.; N];
    for (axis, value) in result.iter_mut().enumerate() {
        *value = match format {
            0 => f32::from(row[axis]),
            1 => f32::from(row[axis] as i8),
            2 => f32::from(dol::u16(row, axis * 2)?),
            3 => f32::from(dol::u16(row, axis * 2)? as i16),
            _ => f32::from_bits(dol::u32(row, axis * 4)?),
        } * scale;
        ensure!(value.is_finite(), "non-finite GPL vertex");
    }
    Ok(result)
}

fn color(object: &[u8], array: &Array, index: usize) -> Result<[f32; 4]> {
    ensure!(index < array.count, "GPL color index exceeds array");
    let mut rgba = match array.format {
        0 => crate::world_texture::rgb565(dol::u16(object, array.start + index * 2)?),
        16 | 32 => {
            let stride = if array.format == 16 { 3 } else { 4 };
            let rgb = bytes(object, array.start + index * stride, stride)?;
            [rgb[0], rgb[1], rgb[2], 255]
        }
        48 => {
            let value = dol::u16(object, array.start + index * 2)?;
            [12, 8, 4, 0].map(|shift| ((value >> shift) & 15) as u8 * 17)
        }
        80 => bytes(object, array.start + index * 4, 4)?.try_into()?,
        _ => anyhow::bail!("unsupported GPL color format {}", array.format),
    };
    if array.count == 1 {
        // Native material constants retain the packed channel precision.
        let masks = match array.format {
            0 => [248, 252, 248, 255],
            48 => [240; 4],
            _ => [255; 4],
        };
        for (byte, mask) in rgba.iter_mut().zip(masks) {
            *byte &= mask;
        }
    }
    Ok(rgba.map(|value| f32::from(value) / 255.))
}

fn indexed(list: &[u8], cursor: &mut usize, kind: u8) -> Result<usize> {
    let width = match kind {
        0 => return Ok(0),
        2 => 1,
        3 => 2,
        _ => anyhow::bail!("unsupported GPL vertex index kind {kind}"),
    };
    let value = bytes(list, *cursor, width)?;
    *cursor += width;
    Ok(if width == 1 {
        usize::from(value[0])
    } else {
        usize::from(u16::from_be_bytes([value[0], value[1]]))
    })
}

struct Layout<'a> {
    object: &'a [u8],
    position: Array,
    normal: Option<Array>,
    color: Option<Array>,
    uvs: Vec<Array>,
}

impl Layout<'_> {
    fn display(&self, list: &[u8], vcd: u32, matrices: &[u32], mesh: &mut Mesh) -> Result<()> {
        let object = self.object;
        let kind = |shift: u32| ((vcd >> shift) & 3) as u8;
        ensure!(
            vcd & !0x3fff == 0
            && vcd & 2 == 0
            && matches!(kind(2), 2 | 3)
            && matches!(kind(4), 0 | 2 | 3)
            && matches!(kind(6), 0 | 2 | 3)
            && matches!(kind(10), 0 | 2 | 3)
            && matches!(kind(12), 0 | 2 | 3)
            // A GPL object may declare a UV array that this draw does not use.
            && (kind(10) == 0 || !self.uvs.is_empty())
            && (kind(12) == 0 || self.uvs.len() == 2),
            "unsupported GPL vertex layout 0x{vcd:08x}"
        );
        let constant = self.color.as_ref().is_some_and(|array| array.count == 1);
        let mut cursor = 0;
        while cursor < list.len() {
            let opcode = list[cursor];
            cursor += 1;
            if opcode == 0 {
                continue;
            }
            ensure!(
                matches!(opcode, 0x80 | 0x90 | 0x98 | 0xa0 | 0xa8 | 0xb0 | 0xb8),
                "unsupported GPL GX command 0x{opcode:02x}"
            );
            let count = u32::from(dol::u16(list, cursor)?);
            cursor += 2;
            let base = mesh.positions.len() as u32;
            for _ in 0..count {
                if let Some(joints) = &mut mesh.joints {
                    let slot = usize::from(bytes(list, cursor, 1)?[0]) / 3;
                    cursor += 1;
                    let joint = matrices
                        .iter()
                        .find(|value| (**value & 0xffff) as usize == slot)
                        .with_context(|| format!("unbound joint matrix slot {slot}"))?;
                    joints.push([(joint >> 16) as u16, 0, 0, 0]);
                }
                // An unindexed color constant or UV array uses element zero.
                let mut index = |shift| indexed(list, &mut cursor, kind(shift));
                mesh.positions
                    .push(vector(object, &self.position, index(2)?, false)?);
                if kind(4) != 0 {
                    let array = self.normal.as_ref().context("unbound GPL normal array")?;
                    let normal = vector(object, array, index(4)?, true)?;
                    mesh.normals.as_mut().unwrap().push(normal);
                }
                if kind(6) != 0 || constant {
                    let array = self.color.as_ref().context("unbound GPL color array")?;
                    let value = color(object, array, index(6)?)?;
                    mesh.colors.as_mut().unwrap().push(value);
                }
                mesh.uvs.push(match self.uvs.first() {
                    Some(array) => vector(object, array, index(10)?, false)?,
                    None => [0.; 2],
                });
                if kind(12) != 0 {
                    mesh.second_uvs
                        .push(vector(object, &self.uvs[1], index(12)?, false)?);
                }
            }
            let first = mesh.indices.len();
            let mut triangle = |a, b, c| mesh.indices.extend([base + a, base + c, base + b]);
            match opcode {
                0x80 | 0x90 => {
                    let size = if opcode == 0x80 { 4 } else { 3 };
                    for i in 0..count / size {
                        let a = i * size;
                        triangle(a, a + 1, a + 2);
                        if size == 4 {
                            triangle(a, a + 2, a + 3);
                        }
                    }
                }
                0x98 => {
                    for i in 2..count {
                        if i % 2 == 0 {
                            triangle(i - 2, i - 1, i);
                        } else {
                            triangle(i - 1, i - 2, i);
                        }
                    }
                }
                0xa0 => {
                    for i in 2..count {
                        triangle(0, i - 1, i);
                    }
                }
                0xa8 => mesh.indices.extend(base..base + count / 2 * 2),
                0xb0 => {
                    for i in 1..count {
                        mesh.indices.extend([base + i - 1, base + i]);
                    }
                }
                0xb8 => mesh.indices.extend(base..base + count),
                _ => unreachable!(),
            }
            let mode = match opcode {
                0xa8 | 0xb0 => 1,
                0xb8 => 0,
                _ => 4,
            };
            let end = mesh.indices.len();
            if end > first {
                if let Some((prior_mode, range)) = mesh.primitives.last_mut()
                    && *prior_mode == mode
                    && range.end == first
                {
                    range.end = end;
                } else {
                    mesh.primitives.push((mode, first..end));
                }
            }
        }
        Ok(())
    }
}

fn decode_meshes(resource: &[u8]) -> Result<Vec<Mesh>> {
    // Palette-free GPLs point straight from geometry to the model section.
    let palette = dol::u32(resource, 0)? as usize;
    let end = if palette == 0 {
        dol::u32(resource, 4)? as usize
    } else {
        palette
    };
    ensure!(end >= 0x20, "GPL begins before resource header");
    let gpl = bytes(resource, 0x20, end - 0x20)?;
    let revision = dol::u32(gpl, 0)?;
    ensure!(
        matches!(revision, 0x005b_bc61 | 0x00b7_49e0),
        "unsupported GPL"
    );
    let modern = revision == 0x005b_bc61;
    let count = dol::u32(gpl, 12)? as usize;
    let table = dol::u32(gpl, 16)? as usize;
    let mut meshes = Vec::new();
    for index in 0..count {
        let at = dol::u32(gpl, table + index * 8)? as usize;
        let next = if index + 1 == count {
            gpl.len()
        } else {
            dol::u32(gpl, table + (index + 1) * 8)? as usize
        };
        let object = bytes(gpl, at, next - at)?;
        let mut label = dol::u32(gpl, table + index * 8 + 4)? as usize;
        let name = joint_name(raw_label(gpl, &mut label)?);
        let optional_array = |at| -> Result<Option<Array>> {
            let offset = dol::u32(object, at)? as usize;
            (offset != 0).then(|| array(object, offset)).transpose()
        };
        let position = array(object, dol::u32(object, 0)? as usize)?;
        let color = optional_array(4)?;
        let normal = optional_array(12)?;
        let texture = dol::u32(object, 8)? as usize;
        let uvs = (0..usize::from(object[20]))
            .map(|slot| array(object, texture + slot * 16))
            .collect::<Result<Vec<_>>>()?;
        ensure!(uvs.len() <= 2, "unsupported GPL UV count");
        let layout = Layout {
            object,
            position,
            normal,
            color,
            uvs,
        };
        let material = dol::u32(object, 16)? as usize;
        let commands = dol::u32(object, material + 4)? as usize;
        let command_count = usize::from(dol::u16(object, material + 8)?);
        let mut vcd = None;
        let mut mode = None;
        let mut textures = Vec::<u32>::new();
        let mut matrices = Vec::<u32>::new();
        let mut draw = 0;
        for command in 0..command_count {
            let at = commands + command * 16;
            let kind = *object.get(at).context("truncated GPL render command")?;
            let value = dol::u32(object, at + 4)?;
            match (modern, kind) {
                (_, 1) => {
                    let stage = (value >> 13) & 7;
                    textures.retain(|old| (old >> 13) & 7 != stage);
                    textures.push(value);
                    textures.sort_by_key(|word| (word >> 13) & 7);
                }
                (true, 2) | (false, 3) => vcd = Some(value),
                (true, 3) => mode = Some(value),
                (false, 4) => {
                    mode = Some(match value {
                        0 | 1 | 3 => value + 1,
                        // Old vertex-color material has no implied translucency.
                        4 => 0x15,
                        _ => anyhow::bail!("unsupported old GPL material {value}"),
                    })
                }
                (true, 4) | (false, 5) => {
                    matrices.retain(|old| (old & 0xffff) != (value & 0xffff));
                    matrices.push(value);
                }
                _ if !modern => {}
                _ => anyhow::bail!("unknown GPL render command {kind}"),
            }
            let start = dol::u32(object, at + 8)? as usize;
            let size = dol::u32(object, at + 12)? as usize;
            if start == 0 || size == 0 {
                continue;
            }
            let draw_name = if draw == 0 {
                name.clone()
            } else {
                format!("{name}/draw{draw}")
            };
            let list = bytes(object, start, size)?;
            let vcd = vcd.context("GPL draw has no vertex layout")?;
            let mut mesh = Mesh {
                source: index,
                name: draw_name,
                normals: layout.normal.as_ref().map(|_| Vec::new()),
                colors: layout.color.as_ref().map(|_| Vec::new()),
                joints: (vcd & 1 != 0).then(Vec::new),
                mode: mode.context("GPL draw has no material mode")?,
                textures: textures.clone(),
                ..Mesh::default()
            };
            layout.display(list, vcd, &matrices, &mut mesh)?;
            meshes.push(mesh);
            draw += 1;
        }
    }
    Ok(meshes)
}

struct Node {
    name: String,
    source_name: String,
    object: u16,
    binding_id: u16,
    parent: Option<usize>,
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
    camera_facing: bool,
    priority: u8,
}

fn model(resource: &[u8]) -> Result<Vec<Node>> {
    let at = dol::u32(resource, 4)? as usize;
    let size = dol::u32(resource, 8)? as usize;
    if at == 0 && size == 0 {
        return Ok(Vec::new());
    }
    let model = bytes(resource, at, size)?;
    ensure!(dol::u32(model, 0)? == 0x007b_7960, "unsupported model");
    let count = usize::from(dol::u16(model, 6)?);
    let mut cursor = dol::u32(model, 28)? as usize;
    let mut names = (0..count)
        .map(|_| raw_label(model, &mut cursor))
        .collect::<Result<Vec<_>>>()?
        .into_iter();
    let mut nodes = Vec::new();
    let mut seen = BTreeSet::new();
    let mut pending = vec![(dol::u32(model, 12)? as usize, None)];
    while let Some((at, parent)) = pending.pop() {
        if at == 0 {
            continue;
        }
        ensure!(
            at >= 0x20 && (at - 0x20) % 0x1c == 0 && seen.insert(at),
            "invalid model hierarchy"
        );
        let row = bytes(model, at, 0x1c)?;
        let data_at = dol::u32(row, 0)? as usize;
        let flags = if data_at == 0 {
            0
        } else {
            dol::u32(model, data_at)? >> 24
        };
        let float = |word: usize| dol::u32(model, data_at + word * 4).map(f32::from_bits);
        let position = if flags & 8 != 0 {
            [float(8)?, float(9)?, float(10)?]
        } else {
            [0.; 3]
        };
        let rotation = if flags & 4 != 0 {
            [float(4)?, float(5)?, float(6)?, float(7)?]
        } else {
            [0., 0., 0., 1.]
        };
        let scale = if flags & 1 != 0 {
            [float(1)?, float(2)?, float(3)?]
        } else {
            [1.; 3]
        };
        let index = nodes.len();
        pending.push((dol::u32(row, 8)? as usize, parent));
        pending.push((dol::u32(row, 16)? as usize, Some(index)));
        let source_name = names
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format!("gpl_node_{index:03}"));
        nodes.push(Node {
            name: joint_name(source_name.clone()),
            source_name,
            object: dol::u16(row, 20)?,
            binding_id: dol::u16(row, 22)?,
            parent,
            position,
            rotation,
            scale,
            camera_facing: dol::u16(row, 26)? >> 8 != 0,
            priority: row[25],
        });
    }
    ensure!(nodes.len() == count, "incomplete model hierarchy");
    crate::character_models::unique_joint_names(nodes.iter_mut().map(|node| &mut node.name));
    Ok(nodes)
}

pub fn animation_bindings(resource: &[u8]) -> Result<Vec<(u16, String)>> {
    Ok(model(resource)?
        .into_iter()
        .map(|node| (node.binding_id, node.source_name))
        .collect())
}

/// Match native binding IDs to the editable joint labels emitted in the GLB.
pub(crate) fn animation_target_bindings(bindings: Vec<(u16, String)>) -> Vec<(u16, String)> {
    let mut names = bindings
        .into_iter()
        .map(|(id, source)| (id, joint_name(source)))
        .collect::<Vec<_>>();
    crate::character_models::unique_joint_names(names.iter_mut().map(|(_, name)| name));
    names
}

// Only material and attachment metadata survive geometry emission.
struct Instance {
    mode: u32,
    textures: Vec<u32>,
    vertex_blend: bool,
    skinned: bool,
    parent: Option<usize>,
    detached: bool,
}

type DecodedModel = (Vec<u8>, Vec<Instance>, Vec<Node>);

/// Motion diagnostics only need the model and its skeleton.
pub(crate) fn geometry(resource: &[u8]) -> Result<Vec<u8>> {
    Ok(decode_resource(resource)?.0)
}

fn decode_resource(resource: &[u8]) -> Result<DecodedModel> {
    let source_meshes = decode_meshes(resource)?;
    let model = model(resource)?;
    let mut buffer = Vec::new();
    let mut views = Vec::<Value>::new();
    let mut accessors = Vec::<Value>::new();
    let mut meshes = Vec::new();
    let mut nodes = model
        .iter()
        .enumerate()
        .map(|(index, node)| {
            let mut extras = json!({"resonance_bone":index});
            if node.camera_facing {
                extras["resonance_camera_facing"] = json!(true);
            }
            if !shadow_bounds_includes(&node.name) {
                extras["shadow_bounds"] = json!(false);
            }
            json!({"name":node.name,"translation":node.position,"rotation":node.rotation,"scale":node.scale,"children":[],"extras":extras})
        })
        .collect::<Vec<_>>();
    let mut roots = Vec::new();
    for (index, node) in model.iter().enumerate() {
        if let Some(parent) = node.parent {
            nodes[parent]["children"]
                .as_array_mut()
                .unwrap()
                .push(json!(index));
        } else {
            roots.push(index);
        }
    }
    let skins = if source_meshes.iter().any(|mesh| mesh.joints.is_some()) {
        let offset = buffer.len();
        // model() emits each parent before its children, so each global
        // transform is computed once in the original root-to-leaf order.
        let mut transforms = Vec::with_capacity(model.len());
        for node in &model {
            let parent = node.parent.map_or(glam::Mat4::IDENTITY, |i| transforms[i]);
            let matrix = parent
                * glam::Mat4::from_scale_rotation_translation(
                    glam::Vec3::from_array(node.scale),
                    glam::Quat::from_array(node.rotation),
                    glam::Vec3::from_array(node.position),
                );
            transforms.push(matrix);
            let inverse = matrix.inverse();
            ensure!(inverse.is_finite(), "singular model bind transform");
            gltf::append_floats(&mut buffer, inverse.to_cols_array());
        }
        views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":model.len()*64}));
        accessors
            .push(json!({"bufferView":0,"componentType":5126,"count":model.len(),"type":"MAT4"}));
        vec![json!({"joints":(0..model.len()).collect::<Vec<_>>(),"inverseBindMatrices":0})]
    } else {
        Vec::new()
    };
    let mut instances = Vec::new();
    for mesh in source_meshes {
        let skinned = mesh.joints.is_some();
        let root = skinned || model.is_empty();
        let vertex_blend = mesh
            .colors
            .as_ref()
            .is_some_and(|colors| colors.iter().any(|color| color[3] < 0.999));
        let mut extra = Vec::new();
        if !mesh.second_uvs.is_empty() {
            extra.push(("TEXCOORD_1".to_owned(), Attribute::Float2(&mesh.second_uvs)));
        }
        let weights;
        if let Some(joints) = &mesh.joints {
            weights = vec![[1., 0., 0., 0.]; joints.len()];
            ensure!(
                joints
                    .iter()
                    .all(|joint| usize::from(joint[0]) < model.len()),
                "joint index exceeds model hierarchy"
            );
            extra.push(("JOINTS_0".to_owned(), Attribute::UnsignedShort4(joints)));
            extra.push(("WEIGHTS_0".to_owned(), Attribute::Float4(&weights)));
        }
        let gltf_mesh = gltf::append_mesh(
            &mut buffer,
            &mut views,
            &mut accessors,
            gltf::Mesh {
                name: "GPL object",
                positions: &mesh.positions,
                texcoords: &mesh.uvs,
                colors: mesh.colors.as_deref(),
                normals: mesh.normals.as_deref(),
                attributes: &extra,
                indices: &mesh.indices,
                primitives: &mesh.primitives,
            },
        );
        let mut instance = |parent: Option<usize>| {
            let index = nodes.len();
            let mut node = json!({"name":mesh.name,"mesh":meshes.len()});
            if skinned {
                node["skin"] = json!(0);
            }
            nodes.push(node);
            if let Some(parent) = parent {
                nodes[parent]["children"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!(index));
            } else if root {
                roots.push(index);
            }
            meshes.push(gltf_mesh.clone());
            instances.push(Instance {
                mode: mesh.mode,
                textures: mesh.textures.clone(),
                vertex_blend,
                skinned,
                parent,
                detached: !root && parent.is_none(),
            });
        };
        let mut parents = model
            .iter()
            .enumerate()
            .filter(|(_, node)| usize::from(node.object) == mesh.source)
            .peekable();
        // Keep unused geometry editable in the GLB without attaching it to a root.
        if root || parents.peek().is_none() {
            instance(None);
        } else {
            for (index, _) in parents {
                instance(Some(index));
            }
        }
    }
    let gltf = json!({"asset":{"version":"2.0","generator":"resonance-importer"},"scene":0,"scenes":[{"nodes":roots}],"nodes":nodes,"buffers":[{"byteLength":buffer.len()}],"bufferViews":views,"accessors":accessors,"meshes":meshes,"skins":skins});
    Ok((gltf::pack_glb(&gltf, &buffer)?, instances, model))
}

fn binding(word: u32) -> Result<TextureBinding> {
    let wrap = |value| -> Result<TextureWrap> {
        Ok(match value {
            0 => TextureWrap::Clamp,
            1 => TextureWrap::Repeat,
            2 => TextureWrap::Mirror,
            _ => anyhow::bail!("unsupported GPL texture wrap {value}"),
        })
    };
    let min = (word >> 24) & 15;
    let mag = word >> 28;
    ensure!(
        matches!(min, 0 | 1 | 5) && matches!(mag, 0 | 1),
        "unsupported GPL texture filter min={min} mag={mag}"
    );
    Ok(TextureBinding {
        texture: (word & 0x1fff) as usize,
        wrap_u: wrap((word >> 16) & 15)?,
        wrap_v: wrap((word >> 20) & 15)?,
        nearest_min: min == 0,
        nearest_mag: mag == 0,
        mipmapped: min == 5,
        scale: TextureBinding::unscaled(),
    })
}

pub(crate) fn static_model(
    resource: &[u8],
    paths: Vec<String>,
    mut alpha: Vec<bool>,
) -> Result<(Vec<u8>, ScenePart)> {
    let (glb, meshes, nodes) = decode_resource(resource)?;
    ensure!(paths.len() == alpha.len(), "GPL texture metadata mismatch");
    for mesh in &meshes {
        if mesh.vertex_blend
            && let Some(image) = mesh.textures.first()
            && let Some(blend) = alpha.get_mut((image & 0x1fff) as usize)
        {
            *blend = true;
        }
    }
    let mut draw_order = vec![0; meshes.len()];
    let mut sorted: Vec<_> = (0..meshes.len()).collect();
    // Skin/root geometry is drawn before the model-node priority queue.
    sorted.sort_by_key(|&index| {
        if meshes[index].detached {
            (2, 0, 0)
        } else {
            meshes[index]
                .parent
                .map_or((0, 0, 0), |parent| (1, nodes[parent].priority, parent))
        }
    });
    for (rank, index) in sorted.into_iter().enumerate() {
        draw_order[index] = rank as u32;
    }
    let materials = meshes
        .iter()
        .enumerate()
        .map(|(index, mesh)| {
            let count = match mesh.mode {
                1 | 4 => 1,
                0x11 | 0x14 => 2,
                5 | 0x15 => 0,
                _ => anyhow::bail!("unsupported GPL material mode {}", mesh.mode),
            };
            let stage = |id| -> Result<TextureBinding> {
                let word = mesh
                    .textures
                    .iter()
                    .find(|word| ((**word >> 13) & 7) as usize == id)
                    .context("missing GPL texture stage")?;
                let binding = binding(*word)?;
                ensure!(binding.texture < paths.len(), "GPL texture exceeds TPL");
                Ok(binding)
            };
            let color = (count != 0).then(|| stage(0)).transpose()?;
            let multiply = (count == 2).then(|| stage(1)).transpose()?;
            let color_has_alpha = color.as_ref().is_some_and(|color| alpha[color.texture]);
            Ok(SceneMaterial {
                image: SceneImage::Palette,
                vertex_color: matches!(mesh.mode, 1 | 5 | 0x11 | 0x15),
                additive_light: false,
                additive: false,
                blend: color_has_alpha
                    || multiply.is_some()
                    || mesh.vertex_blend
                    // A color-only draw shares native material slot zero.
                    || (count == 0 && alpha.first().copied().unwrap_or(false)),
                depth_write: true,
                alpha_cutoff: 1,
                cull: Default::default(),
                color,
                multiply,
                draw_order: draw_order[index],
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((
        glb,
        ScenePart {
            resource: 0,
            mesh: String::new(),
            textures: paths,
            materials,
            appearance: None,
            translation: [0.; 3],
            clips: Vec::new(),
            autoplay: false,
            reset_pose: false,
            texture_animations: Vec::new(),
            prepared_motions: None,
            prepared_geometry: None,
            bone_names: nodes.into_iter().map(|node| node.name).collect(),
            material_nodes: if meshes.iter().all(|mesh| mesh.skinned) {
                Vec::new()
            } else {
                meshes
                    .iter()
                    .map(|mesh| mesh.parent.into_iter().map(|index| index as u16).collect())
                    .collect()
            },
            outline_color: None,
            secondary_motion: Default::default(),
        },
    ))
}

/// Resolve a layered GPL body and whether it supplies its own texture palette.
pub(crate) fn layered_model<'a>(primary: &[u8], layer: &'a [u8]) -> Result<(Cow<'a, [u8]>, bool)> {
    if dol::u32(layer, 0)? != 0 {
        Ok((Cow::Borrowed(layer), true))
    } else {
        Ok((Cow::Owned(with_primary_palette(primary, layer)?), false))
    }
}

pub(crate) fn with_primary_palette(primary: &[u8], secondary: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        dol::u32(secondary, 0)? == 0,
        "secondary model owns a palette"
    );
    let start = dol::u32(primary, 0)? as usize;
    let end = dol::u32(primary, 4)? as usize;
    let palette = primary
        .get(start..end)
        .context("primary palette exceeds model")?;
    let insert = dol::u32(secondary, 4)? as usize;
    ensure!(
        insert <= secondary.len(),
        "secondary model boundary exceeds source"
    );
    let mut combined = secondary[..insert].to_vec();
    combined.extend_from_slice(palette);
    combined.extend_from_slice(&secondary[insert..]);
    combined[..4].copy_from_slice(&(insert as u32).to_be_bytes());
    combined[4..8].copy_from_slice(&((insert + palette.len()) as u32).to_be_bytes());
    Ok(combined)
}
