//! glTF buffer/accessor construction and binary container encoding.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::ops::Range;

const FLOAT: u32 = 5126;
const VERTEX_BUFFER: u32 = 34962;
const INDEX_BUFFER: u32 = 34963;

/// The embedded GLB buffer and the two tables indexing its contents. All
/// indices are local to this file, including those shared by animations.
#[derive(Default)]
pub struct Buffer {
    binary: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

pub type Skin<'a> = (&'a [[u16; 4]], &'a [[f32; 4]]);

pub struct Mesh<'a> {
    pub name: &'a str,
    pub positions: &'a [[f32; 3]],
    pub texcoords: &'a [[f32; 2]],
    pub extra_uvs: &'a [Vec<[f32; 2]>],
    pub colors: Option<&'a [[f32; 4]]>,
    pub normals: Option<&'a [[f32; 3]]>,
    pub skin: Option<Skin<'a>>,
    pub indices: &'a [u32],
    /// glTF primitive mode and its range within `indices`.
    pub primitives: &'a [(u8, Range<usize>)],
}

impl Buffer {
    fn append(&mut self, data: impl Iterator<Item = u8>) -> Range<usize> {
        align4(&mut self.binary);
        let start = self.binary.len();
        self.binary.extend(data);
        start..self.binary.len()
    }

    fn floats<const N: usize>(&mut self, data: &[[f32; N]]) -> Range<usize> {
        self.append(data.as_flattened().iter().flat_map(|x| x.to_le_bytes()))
    }

    fn shorts(&mut self, data: &[u16]) -> Range<usize> {
        self.append(data.iter().flat_map(|x| x.to_le_bytes()))
    }

    fn view(&mut self, range: Range<usize>, target: Option<u32>) -> usize {
        let mut view = json!({"buffer":0, "byteOffset":range.start, "byteLength":range.len()});
        if let Some(target) = target {
            view["target"] = target.into();
        }
        self.views.push(view);
        self.views.len() - 1
    }

    fn accessor(&mut self, view: usize, component: u32, kind: &str, count: usize) -> usize {
        self.accessors
            .push(json!({"bufferView":view,"componentType":component,"count":count,"type":kind}));
        self.accessors.len() - 1
    }

    pub fn keys<const N: usize>(&mut self, data: &[[f32; N]]) -> usize {
        let range = self.floats(data);
        let view = self.view(range, None);
        let kind = if N == 1 { "SCALAR" } else { &format!("VEC{N}") };
        let index = self.accessor(view, FLOAT, kind, data.len());
        // The only scalar arrays are validated, strictly increasing key times.
        if N == 1
            && let Some((first, last)) = data.first().zip(data.last())
        {
            self.accessors[index]["min"] = json!([first[0]]);
            self.accessors[index]["max"] = json!([last[0]]);
        }
        index
    }

    pub fn matrices(&mut self, matrices: impl ExactSizeIterator<Item = [f32; 16]>) -> usize {
        let count = matrices.len();
        let data = self.append(matrices.flatten().flat_map(f32::to_le_bytes));
        let view = self.view(data, None);
        self.accessor(view, FLOAT, "MAT4", count)
    }

    fn attribute(&mut self, range: Range<usize>, kind: &str, count: usize) -> usize {
        let view = self.view(range, Some(VERTEX_BUFFER));
        self.accessor(view, FLOAT, kind, count)
    }

    fn positions(&mut self, range: Range<usize>, points: &[[f32; 3]]) -> usize {
        let index = self.attribute(range, "VEC3", points.len());
        let (min, max) = bounds(points);
        self.accessors[index]["min"] = json!(min);
        self.accessors[index]["max"] = json!(max);
        index
    }

    pub fn collision(
        &mut self,
        name: &str,
        positions: &[[f32; 3]],
        triangles: &[[u16; 3]],
    ) -> Value {
        let range = self.floats(positions);
        let position = self.positions(range, positions);
        let range = self.shorts(triangles.as_flattened());
        let view = self.view(range, Some(INDEX_BUFFER));
        let indices = self.accessor(view, 5123, "SCALAR", triangles.len() * 3);
        json!({"name":name,"primitives":[{"attributes":{"POSITION":position},"indices":indices,"mode":4}]})
    }

    pub fn mesh(&mut self, mesh: Mesh<'_>) -> Value {
        let positions = self.floats(mesh.positions);
        let uv = self.floats(mesh.texcoords);
        let mut attributes = json!({});
        if let Some(colors) = mesh.colors {
            let data = self.floats(colors);
            attributes["COLOR_0"] = self.attribute(data, "VEC4", colors.len()).into();
        }
        if let Some(normals) = mesh.normals {
            let data = self.floats(normals);
            attributes["NORMAL"] = self.attribute(data, "VEC3", normals.len()).into();
        }
        attributes["POSITION"] = self.positions(positions, mesh.positions).into();
        attributes["TEXCOORD_0"] = self.attribute(uv, "VEC2", mesh.texcoords.len()).into();
        let data = self.append(mesh.indices.iter().flat_map(|i| i.to_le_bytes()));
        let view = self.view(data, Some(INDEX_BUFFER));
        for (i, uv) in mesh.extra_uvs.iter().enumerate() {
            let data = self.floats(uv);
            attributes[format!("TEXCOORD_{}", i + 1)] =
                self.attribute(data, "VEC2", uv.len()).into();
        }
        if let Some((joints, weights)) = mesh.skin {
            let data = self.shorts(joints.as_flattened());
            let joints_view = self.view(data, Some(VERTEX_BUFFER));
            attributes["JOINTS_0"] = self
                .accessor(joints_view, 5123, "VEC4", joints.len())
                .into();
            let data = self.floats(weights);
            attributes["WEIGHTS_0"] = self.attribute(data, "VEC4", weights.len()).into();
        }
        let primitives = mesh
            .primitives
            .iter()
            .map(|(mode, range)| {
                let indices = self.accessor(view, 5125, "SCALAR", range.len());
                self.accessors[indices]["byteOffset"] = (range.start * 4).into();
                json!({"mode":mode,"attributes":attributes,"indices":indices})
            })
            .collect::<Vec<_>>();
        json!({"name":mesh.name,"primitives":primitives})
    }

    pub fn pack(self, mut doc: Value) -> Result<Vec<u8>> {
        if !self.views.is_empty() {
            doc["buffers"] = json!([{"byteLength":self.binary.len()}]);
            doc["bufferViews"] = Value::Array(self.views);
            doc["accessors"] = Value::Array(self.accessors);
        }
        pack_glb(&doc, &self.binary)
    }
}

/// Axis-aligned bounds for positions. Empty meshes have zero extent at the origin.
pub fn bounds(points: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for point in points {
        for axis in 0..3 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    if points.is_empty() {
        ([0.; 3], [0.; 3])
    } else {
        (min, max)
    }
}

fn json_chunk(bytes: &[u8]) -> Result<(&[u8], &[u8])> {
    let (header, chunks) = bytes
        .split_first_chunk::<12>()
        .context("truncated GLB header")?;
    ensure!(&header[..8] == b"glTF\x02\0\0\0", "unsupported GLB header");
    let length = u32::from_le_bytes(header[8..].try_into()?) as usize;
    ensure!(length == bytes.len(), "invalid GLB length");
    chunk(chunks, b"JSON")
}

/// Validate both GLB chunks without copying an embedded buffer.
pub fn glb_chunks(bytes: &[u8]) -> Result<(&[u8], Option<&[u8]>)> {
    let (json, rest) = json_chunk(bytes)?;
    let bin = if rest.is_empty() {
        None
    } else {
        Some(chunk(rest, b"BIN\0")?.0)
    };
    Ok((json, bin))
}

fn chunk<'a>(bytes: &'a [u8], kind: &[u8; 4]) -> Result<(&'a [u8], &'a [u8])> {
    let (header, bytes) = bytes
        .split_first_chunk::<8>()
        .context("truncated GLB chunk")?;
    ensure!(&header[4..] == kind, "unexpected GLB chunk type");
    let size = u32::from_le_bytes(header[..4].try_into()?) as usize;
    bytes.split_at_checked(size).context("truncated GLB chunk")
}

/// Skeleton queries need only the leading JSON chunk.
pub fn glb_json(bytes: &[u8]) -> Result<Value> {
    Ok(serde_json::from_slice(json_chunk(bytes)?.0)?)
}

pub fn pack_glb(gltf: &Value, binary: &[u8]) -> Result<Vec<u8>> {
    let mut json = serde_json::to_vec(gltf)?;
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let binary_length = binary.len().next_multiple_of(4);
    let length = 12 + 8 + json.len() + 8 + binary_length;
    ensure!(
        length <= u32::MAX as usize,
        "GLB exceeds its 32-bit size limit"
    );
    let mut glb = Vec::with_capacity(length);
    for value in [0x46546c67, 2, length as u32, json.len() as u32, 0x4e4f534a] {
        glb.extend(value.to_le_bytes());
    }
    glb.extend(json);
    for value in [binary_length as u32, 0x004e4942] {
        glb.extend(value.to_le_bytes());
    }
    glb.extend_from_slice(binary);
    glb.resize(length, 0);
    Ok(glb)
}

pub fn align4(data: &mut Vec<u8>) {
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
}
