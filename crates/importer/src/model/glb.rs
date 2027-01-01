use super::super::coordinates;
use super::*;
use resonance_content::Required;
use resonance_content::animation::{Skeleton, Transform};
use resonance_formats::gltf;
use serde_json::{Value, json};

/// Both native formats emit bones first, an optional shared skin, then mesh
/// nodes in draw order. A mesh may be instanced, hidden, or intentionally
/// detached from the roots while retaining its original node slot.
#[derive(Default)]
pub(crate) struct Scene {
    pub nodes: Vec<Value>,
    roots: Vec<usize>,
    pub buffer: gltf::Buffer,
    meshes: Vec<Value>,
    skins: Vec<Value>,
}

impl Scene {
    /// Animation and chain authoring consume these exact glTF nodes while
    /// the scene is still in memory. Encoding the GLB is the final step.
    pub fn skeleton(&self) -> Result<Skeleton> {
        Skeleton::from_gltf_nodes(&self.nodes)
    }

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
        let bind = self.buffer.matrices(matrices);
        self.skins
            .push(json!({"joints":(0..count).collect::<Vec<_>>(), "inverseBindMatrices":bind}));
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
            "skins":self.skins,
        });
        document["nodes"] = Value::Array(self.nodes);
        document["meshes"] = Value::Array(self.meshes);
        if visibility {
            document["extensionsUsed"] = json!(["KHR_node_visibility"]);
        }
        self.buffer.pack(document)
    }
}

impl Model {
    pub(crate) fn outline_geometry(&self, include: impl Fn(usize) -> bool) -> Result<Vec<u8>> {
        self.encode_glb(
            self.gltf_nodes()?,
            &vec![[1.; 4]; self.materials.records.len()],
            Some(&super::outline::positions(self)),
            include,
        )
    }

    pub(crate) fn glb(&self, tints: &[[f32; 4]]) -> Result<Vec<u8>> {
        self.encode_glb(self.gltf_nodes()?, tints, None, |_| true)
    }

    pub(super) fn encode_glb(
        &self,
        mut scene: Scene,
        tints: &[[f32; 4]],
        outline: Option<&[Vec<[f32; 3]>]>,
        include: impl Fn(usize) -> bool,
    ) -> Result<Vec<u8>> {
        (tints.len() == self.materials.records.len()).require("missing material tint")?;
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
            let colors = map_rows(&mesh.colors, |color| {
                std::array::from_fn(|i| color[i] * tint[i])
            });
            let positions = outline.map_or(&mesh.positions, |positions| &positions[index]);
            let vectors =
                |values: &[[f32; 3]]| map_rows(values.iter().copied(), coordinates::vector);
            if mesh.texcoords.is_empty() {
                untextured.resize(mesh.positions.len(), [0.; 2]);
            }
            let geometry = scene.buffer.mesh(gltf::Mesh {
                name: &mesh.name,
                positions: &vectors(positions),
                texcoords: mesh.texcoords.first().unwrap_or(&untextured),
                colors: Some(&colors),
                normals: Some(&vectors(&mesh.normals)),
                extra_uvs: mesh.texcoords.get(1..).unwrap_or_default(),
                skin: mesh.joints.as_deref().zip(mesh.weights.as_deref()),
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

    // Link the indexed nodes first. This also supplies the equipment pose check.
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
