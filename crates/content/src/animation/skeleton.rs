//! Read the indexed skeleton already carried by cooked GLB nodes. Attachment
//! sampling and rendering therefore use the same rest transforms and hierarchy.
use super::*;
use resonance_formats::gltf::glb_json;
use serde_json::Value;

/// Read gameplay-indexed node labels without decoding mesh buffers or building
/// a pose. Static geometry may have no indexed nodes.
pub fn joint_names_from_glb(bytes: &[u8]) -> Result<Vec<String>> {
    let json = glb_json(bytes)?;
    let nodes = json["nodes"].as_array().context("GLB lacks nodes")?;
    joint_names(nodes, &indexed_nodes(nodes)?)
}

fn joint_names(nodes: &[Value], indices: &BTreeMap<u16, usize>) -> Result<Vec<String>> {
    indices
        .values()
        .map(|&node| {
            let name = nodes[node]["name"]
                .as_str()
                .context("unnamed cooked bone")?;
            (!name.is_empty()).require("empty cooked bone name")?;
            Ok(name.into())
        })
        .collect()
}

/// Indexed labels, material visibility and rest transforms belong to the same GLB.
#[derive(Debug, Default, Clone)]
pub struct Geometry {
    bytes: Arc<[u8]>,
    pub bone_names: Vec<String>,
    /// Nearest indexed GLB ancestors of each mesh, for geometry toggles.
    pub material_nodes: Vec<Vec<u16>>,
    rig: Option<(Skeleton, Bounds)>,
}
type Bounds = Option<[[f32; 3]; 2]>;

impl Geometry {
    pub fn for_skeleton(skeleton: &Skeleton) -> Arc<Self> {
        Arc::new(Self {
            bone_names: skeleton.names().cloned().collect(),
            ..Default::default()
        })
    }

    pub(crate) fn matches(&self, bytes: &Arc<[u8]>) -> bool {
        crate::same_bytes(&self.bytes, bytes)
    }

    pub(crate) fn decode(bytes: Arc<[u8]>) -> Result<Self> {
        let json = glb_json(&bytes)?;
        Self::from_json(bytes, &json)
    }

    pub(crate) fn from_json(bytes: Arc<[u8]>, json: &Value) -> Result<Self> {
        let nodes = json["nodes"].as_array().context("GLB lacks nodes")?;
        let indices = indexed_nodes(nodes)?;
        let names = joint_names(nodes, &indices)?;
        let parents = node_parents(nodes)?;
        let mut bindings = vec![Vec::new(); json["meshes"].as_array().map_or(0, Vec::len)];
        for (index, node) in nodes.iter().enumerate() {
            let Some(mesh) = node.get("mesh") else {
                continue;
            };
            let mesh = usize::try_from(mesh.as_u64().context("invalid GLB mesh")?)?;
            let binding = bindings.get_mut(mesh).context("GLB mesh is missing")?;
            if let Some(joint) = nearest_joint(nodes, &parents, Some(index), |_| Ok(()))?
                && !binding.contains(&joint)
            {
                binding.push(joint);
            }
        }

        // An unrigged scene can still supply visibility or textures. Leave
        // diagnostics to the consumer that actually requires a pose or bounds.
        let rig = (!names.is_empty())
            .then(|| {
                let skeleton = Skeleton::indexed(nodes, &parents, &indices).ok()?;
                let bounds = skeleton.bounds(json, nodes).ok()?;
                Some((skeleton, bounds))
            })
            .flatten();
        Ok(Self {
            bytes,
            bone_names: names,
            material_nodes: bindings,
            rig,
        })
    }

    pub(crate) fn attachments(&self, bytes: &Arc<[u8]>) -> Result<(Skeleton, Bounds)> {
        if self.matches(bytes)
            && let Some(rig) = &self.rig
        {
            return Ok(rig.clone());
        }
        let json = glb_json(bytes)?;
        let nodes = json["nodes"].as_array().context("GLB lacks nodes")?;
        let skeleton = Skeleton::from_gltf_nodes(nodes)?;
        let bounds = skeleton.bounds(&json, nodes)?;
        Ok((skeleton, bounds))
    }

    pub fn skeleton(&self, bytes: &Arc<[u8]>) -> Result<Skeleton> {
        if self.matches(bytes)
            && let Some((skeleton, _)) = &self.rig
        {
            return Ok(skeleton.clone());
        }
        Skeleton::from_glb(bytes)
    }

    pub(crate) fn captured_skeleton(&self) -> Result<Skeleton> {
        self.skeleton(&self.bytes)
    }
}

pub(crate) fn node_parents(nodes: &[Value]) -> Result<Vec<Option<usize>>> {
    let mut parents = vec![None; nodes.len()];
    for (parent, node) in nodes.iter().enumerate() {
        if let Some(children) = node["children"].as_array() {
            for child in children {
                let child = usize::try_from(child.as_u64().context("invalid GLB child")?)?;
                let target = parents.get_mut(child).context("GLB child is missing")?;
                target
                    .replace(parent)
                    .is_none()
                    .require("GLB node has multiple parents")?;
            }
        }
    }
    Ok(parents)
}

fn indexed_nodes(nodes: &[Value]) -> Result<BTreeMap<u16, usize>> {
    let mut indices = BTreeMap::new();
    for (node, value) in nodes.iter().enumerate() {
        if let Some(index) = value["extras"]["resonance_bone"].as_u64() {
            indices
                .insert(u16::try_from(index)?, node)
                .is_none()
                .require("duplicate cooked bone index")?;
        }
    }
    indices
        .keys()
        .copied()
        .eq(0..u16::try_from(indices.len())?)
        .require("cooked bone indices are not contiguous")?;
    Ok(indices)
}

/// Both draws and bones attach at the first indexed ancestor. Only bones
/// compose the intervening editor nodes into their parent transform.
fn nearest_joint(
    nodes: &[Value],
    parents: &[Option<usize>],
    mut cursor: Option<usize>,
    mut visit: impl FnMut(&Value) -> Result<()>,
) -> Result<Option<u16>> {
    let mut depth = 0;
    while let Some(node) = cursor {
        (depth < nodes.len()).require("cyclic GLB hierarchy")?;
        if let Some(joint) = nodes[node]["extras"]["resonance_bone"].as_u64() {
            return Ok(Some(u16::try_from(joint)?));
        }
        visit(&nodes[node])?;
        cursor = parents[node];
        depth += 1;
    }
    Ok(None)
}

impl Skeleton {
    pub fn from_glb(bytes: &[u8]) -> Result<Self> {
        let json = glb_json(bytes)?;
        Self::from_gltf_nodes(json["nodes"].as_array().context("GLB lacks nodes")?)
    }

    fn bounds(&self, json: &Value, nodes: &[Value]) -> Result<Bounds> {
        let pose = self.bind_pose()?;
        let mut bounds: Option<[[f32; 3]; 2]> = None;
        for node in nodes {
            let Some(bone) = node["extras"]["resonance_bone"].as_u64() else {
                continue;
            };
            let matrix = *pose
                .global
                .get(bone as usize)
                .context("missing mesh bone")?;
            for child in node["children"].as_array().into_iter().flatten() {
                let child = nodes
                    .get(usize::try_from(
                        child.as_u64().context("invalid mesh node")?,
                    )?)
                    .context("missing mesh node")?;
                let Some(mesh) = child["mesh"].as_u64().filter(|_| child["skin"].is_null()) else {
                    continue;
                };
                for primitive in json["meshes"][mesh as usize]["primitives"]
                    .as_array()
                    .context("missing mesh primitives")?
                {
                    let index = primitive["attributes"]["POSITION"]
                        .as_u64()
                        .context("missing mesh positions")?
                        as usize;
                    let accessor = &json["accessors"][index];
                    let low: [f32; 3] = <[f32; 3]>::deserialize(&accessor["min"])?;
                    let high: [f32; 3] = <[f32; 3]>::deserialize(&accessor["max"])?;
                    (0..3)
                        .all(|axis| {
                            low[axis].is_finite()
                                && high[axis].is_finite()
                                && low[axis] <= high[axis]
                        })
                        .require("invalid rigid mesh bounds")?;
                    for corner in 0usize..8 {
                        let corner =
                            std::array::from_fn(|axis| [low, high][(corner >> axis) & 1][axis]);
                        let point = transform_point(matrix, corner);
                        let bounds = bounds.get_or_insert([point; 2]);
                        for axis in 0..3 {
                            bounds[0][axis] = bounds[0][axis].min(point[axis]);
                            bounds[1][axis] = bounds[1][axis].max(point[axis]);
                        }
                    }
                }
            }
        }
        Ok(bounds)
    }

    pub fn from_gltf_nodes(nodes: &[Value]) -> Result<Self> {
        Self::indexed(nodes, &node_parents(nodes)?, &indexed_nodes(nodes)?)
    }

    fn indexed(
        nodes: &[Value],
        parents: &[Option<usize>],
        indices: &BTreeMap<u16, usize>,
    ) -> Result<Self> {
        let mut bones = Vec::with_capacity(indices.len());
        for &node in indices.values() {
            let node = &nodes[node];
            let bone = Bone {
                name: node["name"].as_str().context("unnamed cooked bone")?.into(),
                shadow_bounds: node["extras"]
                    .get("shadow_bounds")
                    .map(|value| value.as_bool().context("shadow_bounds must be a boolean"))
                    .transpose()?
                    .unwrap_or(true),
                parent: None,
                parent_transform: None,
                bind: rest_transform(node)?,
            };
            bones.push(bone);
        }
        let identity = Transform::default().matrix();
        // Keep hierarchy diagnostics in GLB node order even when cook indices differ.
        for (index, node) in nodes.iter().enumerate() {
            let Some(joint) = node["extras"]["resonance_bone"].as_u64() else {
                continue;
            };
            let bone = &mut bones[joint as usize];
            let mut transform = identity;
            bone.parent = nearest_joint(nodes, parents, parents[index], |node| {
                transform = multiply(rest_transform(node)?.matrix(), transform);
                Ok(())
            })?;
            bone.parent_transform = (transform != identity).then_some(transform);
        }
        let skeleton = Self {
            bones: Arc::new(bones),
        };
        skeleton.validate()?;
        Ok(skeleton)
    }
}

pub(crate) fn rest_transform(node: &Value) -> Result<Transform> {
    let Some(matrix) = node.get("matrix") else {
        // glTF omits identity TRS fields routinely, including on imported rigs.
        let transform: Transform = Transform::deserialize(node)?;
        transform.validate()?;
        return Ok(transform);
    };
    ["translation", "rotation", "scale"]
        .iter()
        .all(|key| node.get(key).is_none())
        .require("GLB node combines matrix and TRS transforms")?;
    let columns: [f32; 16] = <[f32; 16]>::deserialize(matrix)?;
    let matrix = glam::Mat4::from_cols_array(&columns);
    let (scale, rotation, translation) = matrix.to_scale_rotation_translation();
    let transform = Transform {
        scale: scale.to_array(),
        rotation: rotation.to_array(),
        translation: translation.to_array(),
    };
    transform.validate()?;
    transform
        .represents(matrix.to_cols_array_2d())
        .require("GLB gameplay node matrix is not a TRS transform")?;
    Ok(transform)
}
