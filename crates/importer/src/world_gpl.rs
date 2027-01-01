//! Decode GameCube GPL models used by the effects mod.
use crate::model::glb::Scene;
use crate::prelude::*;
use resonance_content::animation::Transform;
use resonance_content::{SceneImage, SceneMaterial, ScenePart, TextureBinding};
use resonance_formats::gltf;
use serde_json::json;
use std::borrow::Cow;

pub(crate) fn is_model(bytes: &[u8]) -> bool {
    bytes.get(32..36).is_some_and(|word| {
        word == 0x005b_bc61_u32.to_be_bytes() || word == 0x00b7_49e0_u32.to_be_bytes()
    })
}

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
    textures: [Option<u32>; 8],
    vertex_blend: bool,
}

fn bytes(source: &[u8], at: usize, count: usize) -> Result<&[u8]> {
    lookup!(source[at..at + count] => "GPL geometry range exceeds source")
}

fn raw_label(source: &[u8], at: &mut usize) -> Result<String> {
    let remaining = lookup!(source[*at..] => "GPL label exceeds source")?;
    let original = terminated(remaining, "unterminated GPL label")?;
    *at += original.len() + 1;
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
    (format <= 4 && usize::from(array.components) == N && index < array.count).require_with(|| format!("unsupported GPL vertex array: format {:#x}, components {}, expected {N}, index {index}/{}", array.format, array.components, array.count))?;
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
    read_array(|axis| {
        let value = match format {
            0 => f32::from(row[axis]),
            1 => f32::from(row[axis] as i8),
            2 => f32::from(dol::u16(row, axis * 2)?),
            3 => f32::from(dol::signed(row, axis * 2)?),
            _ => f32::from_bits(dol::u32(row, axis * 4)?),
        } * scale;
        value.is_finite().require("non-finite GPL vertex")?;
        Ok(value)
    })
}

fn color(object: &[u8], array: &Array, index: usize) -> Result<[f32; 4]> {
    (index < array.count).require("GPL color index exceeds array")?;
    let mut rgba = match array.format {
        0 => resonance_formats::texture::block::rgb565(dol::u16(object, array.start + index * 2)?),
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
        _ => bail!("unsupported GPL color format {}", array.format),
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

/// Consume GX operands at their encoded widths. A missing index selects
/// the first element (constant color or unindexed UV).
fn index(list: &mut &[u8], kind: u8) -> Result<usize> {
    let short = "GPL geometry range exceeds source";
    Ok(match kind {
        0 => 0,
        2 => usize::from(*list.split_off_first().context(short)?),
        3 => usize::from(u16::from_be_bytes(
            list.split_off(..2).context(short)?.try_into()?,
        )),
        _ => bail!("unsupported GPL vertex index kind {kind}"),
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
    fn display(
        &self,
        mut list: &[u8],
        vcd: u32,
        matrices: &BTreeMap<usize, u16>,
        mesh: &mut Mesh,
    ) -> Result<()> {
        let object = self.object;
        let kind = |shift: u32| ((vcd >> shift) & 3) as u8;
        (vcd & !0x3fff == 0
            && vcd & 2 == 0
            && matches!(kind(2), 2 | 3)
            && [4, 6, 10, 12].into_iter().all(|shift| kind(shift) != 1)
            // A GPL object may declare a UV array that this draw does not use.
            && (kind(10) == 0 || !self.uvs.is_empty())
            && (kind(12) == 0 || self.uvs.len() == 2))
            .require_with(|| format!("unsupported GPL vertex layout 0x{vcd:08x}"))?;
        let constant = self.color.as_ref().is_some_and(|array| array.count == 1);
        while let Some(&opcode) = list.split_off_first() {
            if opcode == 0 {
                continue;
            }
            matches!(opcode, 0x80 | 0x90 | 0x98 | 0xa0 | 0xa8 | 0xb0 | 0xb8)
                .require_with(|| format!("unsupported GPL GX command 0x{opcode:02x}"))?;
            let count = u32::from(dol::u16(list, 0)?);
            list = &list[2..];
            let base = mesh.positions.len() as u32;
            for _ in 0..count {
                if let Some(joints) = &mut mesh.joints {
                    let slot = index(&mut list, 2)? / 3;
                    let joint = *lookup!(matrices[&slot] => "unbound joint matrix slot {slot}")?;
                    joints.push([joint, 0, 0, 0]);
                }
                let mut index = |shift| index(&mut list, kind(shift));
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
                    mesh.vertex_blend |= value[3] < 0.999;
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
            // glTF and GX front faces have opposite winding. A strip also
            // alternates its local winding, including degenerate triangles.
            let mut triangle = |a, b, c| mesh.indices.extend([base + a, base + c, base + b]);
            let mode = match opcode {
                0xa8 | 0xb0 => 1,
                0xb8 => 0,
                _ => 4,
            };
            match opcode {
                0x80 | 0x90 => {
                    let size = if opcode == 0x80 { 4 } else { 3 };
                    for a in (0..count / size).map(|i| i * size) {
                        triangle(a, a + 1, a + 2);
                        if size == 4 {
                            triangle(a, a + 2, a + 3);
                        }
                    }
                }
                0x98 => {
                    for i in 2..count {
                        let first = i - 2 + i % 2;
                        triangle(first, i - 1 - i % 2, i);
                    }
                }
                0xa0 => {
                    for i in 2..count {
                        triangle(0, i - 1, i);
                    }
                }
                0xa8 => mesh.indices.extend(base..base + count / 2 * 2),
                0xb0 => mesh
                    .indices
                    .extend((1..count).flat_map(|i| [base + i - 1, base + i])),
                0xb8 => mesh.indices.extend(base..base + count),
                _ => unreachable!(),
            }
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
    native!(be resource; offset { palette: 0, model: 4 });
    let end = if palette == 0 { model } else { palette };
    (end >= 0x20).require("GPL begins before resource header")?;
    let gpl = bytes(resource, 0x20, end - 0x20)?;
    native!(be gpl; revision: u32 @ 0 =>
        matches!(revision, 0x005b_bc61 | 0x00b7_49e0), "unsupported GPL");
    let modern = revision == 0x005b_bc61;
    native!(be gpl; offset { count: 12, table: 16 });
    let mut meshes = Vec::new();
    for index in 0..count {
        let at = dol::u32(gpl, table + index * 8)? as usize;
        let next = if index + 1 == count {
            gpl.len()
        } else {
            dol::u32(gpl, table + (index + 1) * 8)? as usize
        };
        let object = lookup!(gpl[at..next] => "GPL geometry range exceeds source")?;
        let mut label = dol::u32(gpl, table + index * 8 + 4)? as usize;
        let name = joint_name(raw_label(gpl, &mut label)?);
        native!(be object;
            offset { position: 0, color: 4, texture: 8, normal: 12, material: 16 };
            uv_count: size @ 20 => uv_count <= 2, "unsupported GPL UV count";
            commands: offset @ material + 4;
            command_count: index @ material + 8
        );
        let optional = |at| (at != 0).then(|| array(object, at)).transpose();
        let layout = Layout {
            object,
            position: array(object, position)?,
            color: optional(color)?,
            normal: optional(normal)?,
            uvs: read_rows(0..uv_count, |slot| array(object, texture + slot * 16))?,
        };
        let mut vcd = None;
        let mut mode = None;
        let mut textures = [None; 8];
        let mut matrices = BTreeMap::new();
        let mut draw = 0;
        for command in 0..command_count {
            let at = commands + command * 16;
            let kind = *lookup!(object[at] => "truncated GPL render command")?;
            let value = dol::u32(object, at + 4)?;
            match (modern, kind) {
                (_, 1) => textures[((value >> 13) & 7) as usize] = Some(value),
                (true, 2) | (false, 3) => vcd = Some(value),
                (true, 3) => mode = Some(value),
                (false, 4) => {
                    mode = Some(match value {
                        0 | 1 | 3 => value + 1,
                        // Old vertex-color material has no implied translucency.
                        4 => 0x15,
                        _ => bail!("unsupported old GPL material {value}"),
                    })
                }
                (true, 4) | (false, 5) => {
                    matrices.insert((value & 0xffff) as usize, (value >> 16) as u16);
                }
                _ if !modern => {}
                _ => bail!("unknown GPL render command {kind}"),
            }
            native!(be object; offset { start: at + 8, size: at + 12 });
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
                textures,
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
    rest: Transform,
    camera_facing: bool,
    priority: u8,
}

fn model(resource: &[u8]) -> Result<Vec<Node>> {
    native!(be resource; offset { at: 4, size: 8 });
    if at == 0 && size == 0 {
        return Ok(Vec::new());
    }
    let model = bytes(resource, at, size)?;
    native!(be model;
        check dol::u32(model, 0)? == 0x007b_7960, "unsupported model";
        count: index @ 6;
        offset { root: 12, labels: 28 }
    );
    let mut cursor = labels;
    let mut names = read_rows(0..count, |_| raw_label(model, &mut cursor))?.into_iter();
    let mut nodes = Vec::new();
    let mut seen = BTreeSet::new();
    let mut pending = vec![(root, None)];
    while let Some((at, parent)) = pending.pop() {
        if at == 0 {
            continue;
        }
        (at >= 0x20 && (at - 0x20) % 0x1c == 0 && seen.insert(at))
            .require("invalid model hierarchy")?;
        let row = bytes(model, at, 0x1c)?;
        native!(be row;
            offset { data_at: 0, sibling: 8, child: 16 };
            u16 { object: 20, binding_id: 22 }
        );
        let flags = if data_at == 0 {
            0
        } else {
            dol::u32(model, data_at)? >> 24
        };
        let float = |word: usize| dol::u32(model, data_at + word * 4).map(f32::from_bits);
        let mut rest = Transform::default();
        if flags & 8 != 0 {
            rest.translation = read_array(|i| float(8 + i))?;
        }
        if flags & 4 != 0 {
            rest.rotation = read_array(|i| float(4 + i))?;
        }
        if flags & 1 != 0 {
            rest.scale = read_array(|i| float(1 + i))?;
        }
        let index = nodes.len();
        pending.push((sibling, parent));
        pending.push((child, Some(index)));
        let source_name = names
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format!("gpl_node_{index:03}"));
        nodes.push(Node {
            name: joint_name(source_name.clone()),
            source_name,
            object,
            binding_id,
            parent,
            rest,
            camera_facing: row[26] != 0,
            priority: row[25],
        });
    }
    (nodes.len() == count).require("incomplete model hierarchy")?;
    crate::character_models::unique_joint_names(nodes.iter_mut().map(|node| &mut node.name));
    Ok(nodes)
}

pub fn animation_bindings(resource: &[u8]) -> Result<Vec<(u16, String)>> {
    Ok(map_rows(model(resource)?, |node| {
        (node.binding_id, node.source_name)
    }))
}

/// Match native binding IDs to the editable joint labels emitted in the GLB.
pub(crate) fn animation_target_bindings(bindings: Vec<(u16, String)>) -> Vec<(u16, String)> {
    let mut names = map_rows(bindings, |(id, source)| (id, joint_name(source)));
    crate::character_models::unique_joint_names(names.iter_mut().map(|(_, name)| name));
    names
}

fn binding(word: u32) -> Result<TextureBinding> {
    let wrap = |value| crate::world_texture::wrap(value, "unsupported GPL texture wrap");
    let min = (word >> 24) & 15;
    native!(mag = word >> 28 =>
        matches!(min, 0 | 1 | 5) && matches!(mag, 0 | 1),
        "unsupported GPL texture filter min={min} mag={mag}");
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

// Every draw using an image whose vertex colors blend must enable alpha,
// even if its own vertices are opaque. Resolve this before emitting draws.
fn material(mesh: &Mesh, alpha: &[bool]) -> Result<SceneMaterial> {
    let count = match mesh.mode {
        1 | 4 => 1,
        0x11 | 0x14 => 2,
        5 | 0x15 => 0,
        _ => bail!("unsupported GPL material mode {}", mesh.mode),
    };
    let stage = |id: usize| -> Result<TextureBinding> {
        let binding = binding(mesh.textures[id].context("missing GPL texture stage")?)?;
        (binding.texture < alpha.len()).require("GPL texture exceeds TPL")?;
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
        draw_order: 0,
    })
}

pub(crate) struct Model {
    pub geometry: Scene,
    pub scene: ScenePart,
    pub bindings: Vec<(u16, String)>,
}

impl Model {
    pub fn finish(self) -> Result<(Vec<u8>, ScenePart)> {
        Ok((
            self.geometry.finish("resonance-importer", false)?,
            self.scene,
        ))
    }
}

pub(crate) fn static_model(resource: &[u8], paths: Vec<String>, alpha: Vec<bool>) -> Result<Model> {
    (paths.len() == alpha.len()).require("GPL texture metadata mismatch")?;
    emit(resource, paths, Some(alpha))
}

/// Motion diagnostics only need the model and its skeleton.
pub(crate) fn geometry(resource: &[u8]) -> Result<Model> {
    emit(resource, Vec::new(), None)
}

fn emit(resource: &[u8], paths: Vec<String>, mut alpha: Option<Vec<bool>>) -> Result<Model> {
    let source_meshes = decode_meshes(resource)?;
    let model = model(resource)?;
    let mut scene = Scene::default();
    for (index, node) in model.iter().enumerate() {
        let bone = scene.bone(&node.name, node.rest, node.camera_facing);
        if !shadow_bounds_includes(&node.name) {
            bone["extras"]["shadow_bounds"] = json!(false);
        }
        scene.link(index, node.parent);
    }
    if source_meshes.iter().any(|mesh| mesh.joints.is_some()) {
        // model() emits each parent before its children, so each global
        // transform is computed once in the original root-to-leaf order.
        let mut transforms = Vec::with_capacity(model.len());
        let matrices = read_rows(&model, |node| {
            let parent = node.parent.map_or(glam::Mat4::IDENTITY, |i| transforms[i]);
            let matrix = parent
                * glam::Mat4::from_scale_rotation_translation(
                    glam::Vec3::from_array(node.rest.scale),
                    glam::Quat::from_array(node.rest.rotation),
                    glam::Vec3::from_array(node.rest.translation),
                );
            transforms.push(matrix);
            let inverse = matrix.inverse();
            inverse
                .is_finite()
                .require("singular model bind transform")?;
            Ok(inverse.to_cols_array())
        })?;
        scene.skin(matrices.into_iter());
    }
    let mut part = ScenePart {
        textures: paths,
        ..Default::default()
    };
    let mut priority = Vec::new();
    if let Some(alpha) = &mut alpha {
        for mesh in &source_meshes {
            if mesh.vertex_blend
                && let Some(image) = mesh.textures.iter().flatten().next()
                && let Some(blend) = alpha.get_mut((image & 0x1fff) as usize)
            {
                *blend = true;
            }
        }
    }
    let rigid = source_meshes.iter().any(|mesh| mesh.joints.is_none());
    for mesh in source_meshes {
        let skinned = mesh.joints.is_some();
        let root = skinned || model.is_empty();
        let surface = alpha
            .as_ref()
            .map(|alpha| material(&mesh, alpha))
            .transpose()?;
        let weights = mesh
            .joints
            .as_ref()
            .map(|joints| vec![[1., 0., 0., 0.]; joints.len()]);
        mesh.joints
            .iter()
            .flatten()
            .all(|joint| usize::from(joint[0]) < model.len())
            .require("joint index exceeds model hierarchy")?;
        let secondary = (!mesh.second_uvs.is_empty()).then_some(&mesh.second_uvs);
        let gltf_mesh = scene.buffer.mesh(gltf::Mesh {
            name: "GPL object",
            positions: &mesh.positions,
            texcoords: &mesh.uvs,
            colors: mesh.colors.as_deref(),
            normals: mesh.normals.as_deref(),
            extra_uvs: secondary.map_or(&[][..], std::slice::from_ref),
            skin: mesh.joints.as_deref().zip(weights.as_deref()),
            indices: &mesh.indices,
            primitives: &mesh.primitives,
        });
        let mut instance = |parent: Option<usize>| {
            let index = scene.nodes.len();
            scene.nodes.push(json!({"name":mesh.name}));
            scene.draw(index, gltf_mesh.clone(), skinned);
            if root || parent.is_some() {
                scene.link(index, parent);
            }
            if let Some(surface) = &surface {
                let key = match parent {
                    Some(i) => (1, model[i].priority, i),
                    None if root => (0, 0, 0),
                    None => (2, 0, 0),
                };
                priority.push((key, part.materials.len()));
                part.materials.push(surface.clone());
                if rigid {
                    part.material_nodes
                        .push(parent.map(|i| i as u16).into_iter().collect());
                }
            }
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
    // The node priority queue affects draw order, not the GLB and material slots.
    priority.sort_by_key(|&(key, _)| key);
    for (rank, (_, index)) in priority.into_iter().enumerate() {
        part.materials[index].draw_order = rank as u32;
    }
    let mut bindings = Vec::with_capacity(model.len());
    for node in model {
        part.bone_names.push(node.name);
        bindings.push((node.binding_id, node.source_name));
    }
    Ok(Model {
        geometry: scene,
        scene: part,
        bindings,
    })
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
    (dol::u32(secondary, 0)? == 0).require("secondary model owns a palette")?;
    native!(be primary; offset { start: 0, end: 4 });
    let palette = lookup!(primary[start..end] => "primary palette exceeds model")?;
    native!(be secondary; insert: offset @ 4 =>
        insert <= secondary.len(), "secondary model boundary exceeds source");
    let mut combined = secondary[..insert].to_vec();
    combined.extend_from_slice(palette);
    combined.extend_from_slice(&secondary[insert..]);
    combined[..4].copy_from_slice(&(insert as u32).to_be_bytes());
    combined[4..8].copy_from_slice(&((insert + palette.len()) as u32).to_be_bytes());
    Ok(combined)
}
