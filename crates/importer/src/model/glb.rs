use super::super::coordinates;
use super::*;
use resonance_content::animation::Transform;
use resonance_formats::gltf::{self, Attribute};
use serde_json::{Value, json};

/// Both native formats emit bones first, an optional shared skin, then mesh
/// nodes in draw order. A mesh may be instanced, hidden, or intentionally
/// detached from the roots while retaining its original node slot.
#[derive(Default)]
pub(crate) struct Scene {
    pub nodes: Vec<Value>,
    roots: Vec<usize>,
    binary: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    meshes: Vec<Value>,
    skins: Vec<Value>,
}

impl Scene {
    pub fn bone(&mut self, name: &str, rest: Transform, camera_facing: bool) -> &mut Value {
        let index = self.nodes.len();
        let mut node = json!({
            "name": name, "extras": {"resonance_bone": index}, "children": [],
            "translation": rest.translation, "rotation": rest.rotation, "scale": rest.scale,
        });
        if camera_facing {
            node["extras"]["resonance_camera_facing"] = json!(true);
        }
        self.nodes.push_mut(node)
    }

    pub fn link(&mut self, index: usize, parent: Option<usize>) {
        if let Some(parent) = parent {
            self.nodes[parent]["children"]
                .as_array_mut()
                .unwrap()
                .push(json!(index));
        } else {
            self.roots.push(index);
        }
    }

    pub fn skin(&mut self, matrices: impl ExactSizeIterator<Item = [f32; 16]>) {
        let count = matrices.len();
        let offset = gltf::append_floats(&mut self.binary, matrices.flatten());
        self.views
            .push(json!({"buffer":0, "byteOffset":offset, "byteLength":count*64}));
        self.accessors
            .push(json!({"bufferView":0, "componentType":5126, "count":count, "type":"MAT4"}));
        self.skins
            .push(json!({"joints":(0..count).collect::<Vec<_>>(), "inverseBindMatrices":0}));
    }

    pub fn mesh(&mut self, mesh: gltf::Mesh<'_>) -> Value {
        gltf::append_mesh(&mut self.binary, &mut self.views, &mut self.accessors, mesh)
    }

    pub fn draw(&mut self, node: usize, mesh: Value, skinned: bool) {
        self.nodes[node]["mesh"] = json!(self.meshes.len());
        if skinned {
            self.nodes[node]["skin"] = json!(0);
        }
        self.meshes.push(mesh);
    }

    pub fn finish(self, generator: &str, visibility: bool) -> Result<Vec<u8>> {
        let mut document = json!({
            "asset":{"version":"2.0","generator":generator},"scene":0,"scenes":[{"nodes":self.roots}],
            "nodes":self.nodes, "meshes":self.meshes, "skins":self.skins,
            "buffers":[{"byteLength":self.binary.len()}],"bufferViews":self.views,"accessors":self.accessors,
        });
        if visibility {
            document["extensionsUsed"] = json!(["KHR_node_visibility"]);
        }
        gltf::pack_glb(&document, &self.binary)
    }
}

impl Model {
    pub(crate) fn outline_geometry(&self, include: impl Fn(usize) -> bool) -> Result<Vec<u8>> {
        self.encode_glb(
            &vec![[1.; 4]; self.materials.records.len()],
            Some(&super::outline::positions(self)),
            include,
        )
    }

    pub(crate) fn glb(&self, tints: &[[f32; 4]]) -> Result<Vec<u8>> {
        self.encode_glb(tints, None, |_| true)
    }

    fn encode_glb(
        &self,
        tints: &[[f32; 4]],
        outline: Option<&[Vec<[f32; 3]>]>,
        include: impl Fn(usize) -> bool,
    ) -> Result<Vec<u8>> {
        ensure!(
            tints.len() == self.materials.records.len(),
            "missing material tint"
        );
        let mut scene = self.gltf_nodes()?;
        if self.meshes.iter().any(|mesh| mesh.joints.is_some()) {
            scene.skin(
                self.rig
                    .nodes
                    .iter()
                    .map(|n| coordinates::matrix(n.inverse_bind)),
            );
        }
        let mut untextured = Vec::new();
        for (index, mesh) in self.meshes.iter().enumerate() {
            if mesh.indices.is_empty() || !include(index) {
                continue;
            }
            let tint = tints[usize::from(mesh.material)];
            let colors = mesh
                .colors
                .iter()
                .map(|color| std::array::from_fn(|i| color[i] * tint[i]))
                .collect::<Vec<_>>();
            let positions = outline.map_or(&mesh.positions, |positions| &positions[index]);
            let vectors = |values: &[[f32; 3]]| {
                values
                    .iter()
                    .copied()
                    .map(coordinates::vector)
                    .collect::<Vec<_>>()
            };
            let mut attributes = mesh
                .texcoords
                .iter()
                .enumerate()
                .skip(1)
                .map(|(i, uv)| (format!("TEXCOORD_{i}"), Attribute::Float2(uv)))
                .collect::<Vec<_>>();
            if let (Some(joints), Some(weights)) = (&mesh.joints, &mesh.weights) {
                attributes.push(("JOINTS_0".into(), Attribute::UnsignedShort4(joints)));
                attributes.push(("WEIGHTS_0".into(), Attribute::Float4(weights)));
            }
            if mesh.texcoords.is_empty() {
                untextured.resize(mesh.positions.len(), [0.; 2]);
            }
            let geometry = scene.mesh(gltf::Mesh {
                name: &mesh.name,
                positions: &vectors(positions),
                texcoords: mesh.texcoords.first().unwrap_or(&untextured),
                colors: Some(&colors),
                normals: Some(&vectors(&mesh.normals)),
                attributes: &attributes,
                indices: &coordinates::triangles(&mesh.indices),
                primitives: &[(4, 0..mesh.indices.len())],
            });
            scene.draw(
                self.rig.nodes.len() + index,
                geometry,
                mesh.joints.is_some(),
            );
        }
        scene.finish(
            "resonance-import",
            self.rig.nodes.iter().any(|node| !node.visible),
        )
    }

    // The equipment pose check needs the same indexed hierarchy but no geometry.
    pub(super) fn gltf_nodes(&self) -> Result<Scene> {
        let mut scene = Scene::default();
        for (node, name) in self.rig.nodes.iter().zip(self.rig.joint_names()) {
            // Preserve authored rotations on collapsed axes and the signs of mirrored scales.
            let value = scene.bone(&name, coordinates::transform(node.rest), node.camera_facing);
            if node.name.starts_with("DOOR") {
                crate::field_scene::annotate_door(value)?;
            }
            if !node.visible {
                value["extensions"] = json!({"KHR_node_visibility":{"visible":false}});
            }
        }
        scene
            .nodes
            .extend(self.meshes.iter().map(|mesh| json!({"name":mesh.name})));
        let parents = self
            .rig
            .nodes
            .iter()
            .map(|node| node.parent)
            .chain(self.meshes.iter().map(|mesh| mesh.node));
        for (i, parent) in parents.enumerate() {
            scene.link(i, parent.map(usize::from));
        }
        Ok(scene)
    }
}
