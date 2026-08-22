use super::super::coordinates;
use super::*;
use resonance_asset_writer::gltf::{self, Attribute};
use serde_json::{Value, json};

impl Model {
    pub(crate) fn outline_geometry(&self, include: impl Fn(usize) -> bool) -> Result<Vec<u8>> {
        self.encode_glb(
            &vec![[1.; 4]; self.materials.records.len()],
            Some(&super::outline::positions(&self.meshes)),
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
        let (mut nodes, roots) = self.gltf_nodes()?;
        let mut binary = Vec::new();
        let mut views = Vec::new();
        let mut accessors = Vec::new();
        let mut skins = Vec::new();
        if self.meshes.iter().any(|mesh| mesh.joints.is_some()) {
            let offset = gltf::append_floats(
                &mut binary,
                self.rig
                    .nodes
                    .iter()
                    .flat_map(|n| coordinates::matrix(n.inverse_bind)),
            );
            views
                .push(json!({"buffer":0,"byteOffset":offset,"byteLength":self.rig.nodes.len()*64}));
            accessors.push(
                json!({"bufferView":0,"componentType":5126,"count":self.rig.nodes.len(),"type":"MAT4"}),
            );
            skins.push(
                json!({"joints":(0..self.rig.nodes.len()).collect::<Vec<_>>(),"inverseBindMatrices":0}),
            );
        }
        let mut meshes = Vec::new();
        let mut untextured = Vec::new();
        for (index, mesh) in self.meshes.iter().enumerate() {
            let node = &mut nodes[self.rig.nodes.len() + index];
            if mesh.indices.is_empty() || !include(index) {
                continue;
            }
            node["mesh"] = json!(meshes.len());
            if mesh.joints.is_some() {
                node["skin"] = json!(0);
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
            meshes.push(gltf::append_mesh(
                &mut binary,
                &mut views,
                &mut accessors,
                gltf::Mesh {
                    name: &mesh.name,
                    positions: &vectors(positions),
                    texcoords: mesh.texcoords.first().unwrap_or(&untextured),
                    colors: Some(&colors),
                    normals: Some(&vectors(&mesh.normals)),
                    attributes: &attributes,
                    indices: &coordinates::triangles(&mesh.indices),
                    primitives: &[(4, 0..mesh.indices.len())],
                },
            ));
        }
        let mut document = json!({"asset":{"version":"2.0","generator":"resonance-import"},
            "scene":0,"scenes":[{"nodes":roots}],"nodes":nodes,"meshes":meshes,"skins":skins,
            "buffers":[{"byteLength":binary.len()}],"bufferViews":views,"accessors":accessors});
        if self.rig.nodes.iter().any(|node| !node.visible) {
            document["extensionsUsed"] = json!(["KHR_node_visibility"]);
        }
        gltf::pack_glb(&document, &binary)
    }

    // The equipment pose check needs the same indexed hierarchy but no geometry.
    pub(super) fn gltf_nodes(&self) -> Result<(Vec<Value>, Vec<usize>)> {
        let mut nodes = Vec::with_capacity(self.rig.nodes.len() + self.meshes.len());
        for (i, (node, name)) in self
            .rig
            .nodes
            .iter()
            .zip(self.rig.joint_names())
            .enumerate()
        {
            // Preserve authored rotations on collapsed axes and the signs of mirrored scales.
            let rest = coordinates::transform(node.rest);
            let mut value = json!({
                "name": name, "extras": {"resonance_bone": i}, "children": [],
                "translation": rest.translation, "rotation": rest.rotation, "scale": rest.scale
            });
            if node.name.starts_with("DOOR") {
                resonance_importer::field_scene::annotate_door(&mut value)?;
            }
            if node.camera_facing {
                value["extras"]["resonance_camera_facing"] = json!(true);
            }
            if !node.visible {
                value["extensions"] = json!({"KHR_node_visibility":{"visible":false}});
            }
            nodes.push(value);
        }
        nodes.extend(self.meshes.iter().map(|mesh| json!({"name":mesh.name})));
        let parents = self
            .rig
            .nodes
            .iter()
            .map(|node| node.parent)
            .chain(self.meshes.iter().map(|mesh| mesh.node));
        let mut roots = Vec::new();
        for (i, parent) in parents.enumerate() {
            if let Some(parent) = parent {
                nodes[usize::from(parent)]["children"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!(i));
            } else {
                roots.push(i);
            }
        }
        Ok((nodes, roots))
    }
}
