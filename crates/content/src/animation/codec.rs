//! Ordinary glTF animation, with name binding independent of exported node order.
use super::*;
use anyhow::bail;
use gltf::animation::util::ReadOutputs;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

impl Motion {
    /// Decode in the file's joint order. Model consumers use `decode_for_bones`.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        decode(&parse(bytes)?, None, false)
    }

    pub fn decode_for_skeleton(bytes: &[u8], skeleton: &Skeleton) -> Result<Self> {
        let names = skeleton
            .bones
            .iter()
            .map(|bone| bone.name.clone())
            .collect::<Vec<_>>();
        Self::decode_for_bones(bytes, &names)
    }

    pub fn decode_for_bones(bytes: &[u8], names: &[String]) -> Result<Self> {
        decode(&parse(bytes)?, Some(names), false)
    }

    /// Evaluate named nodes in scene space, including static nodes and every
    /// animated/static ancestor. Useful for cameras and other point trajectories.
    pub fn decode_world_nodes(bytes: &[u8], names: &[String]) -> Result<Self> {
        decode(&parse(bytes)?, Some(names), true)
    }

    /// Write a standard rig and animation. No application extras are required.
    pub fn encode(&self, skeleton: &Skeleton) -> Result<Vec<u8>> {
        self.encode_rig(skeleton, true)
    }

    /// Standard animated scene nodes without an unused skin declaration.
    pub fn encode_nodes(&self, skeleton: &Skeleton) -> Result<Vec<u8>> {
        self.encode_rig(skeleton, false)
    }

    fn encode_rig(&self, skeleton: &Skeleton, skin: bool) -> Result<Vec<u8>> {
        self.validate(skeleton)?;
        skeleton.validate()?;
        let names: BTreeSet<_> = skeleton.bones.iter().map(|bone| &bone.name).collect();
        ensure!(
            names.len() == skeleton.bones.len(),
            "animation rig has duplicate joint names"
        );
        let mut writer = Writer::default();
        let mut nodes: Vec<_> = skeleton
            .bones
            .iter()
            .map(|bone| node(&bone.name, bone.bind))
            .collect();
        let mut roots = Vec::new();
        let mut edges = Vec::new();
        for (bone, spec) in skeleton.bones.iter().enumerate() {
            let track = self
                .tracks
                .iter()
                .find(|track| usize::from(track.bone) == bone);
            let mut chain = Vec::new();
            if let Some(track) = track {
                for (step, transform) in track.nodes.iter().enumerate() {
                    let index = if step + 1 == track.nodes.len() {
                        nodes[bone] = node(&spec.name, transform.bind);
                        bone
                    } else {
                        let index = nodes.len();
                        nodes.push(node(
                            &format!("{} transform {}", spec.name, step + 1),
                            transform.bind,
                        ));
                        index
                    };
                    if let Some(keys) = &transform.visibility {
                        nodes[index]["extras"]["resonance_visibility"] = json!(keys);
                    }
                    chain.push(index);
                    writer.channels(index, transform)?;
                }
            } else {
                chain.push(bone);
            }
            for pair in chain.windows(2) {
                edges.push((pair[0], pair[1]));
            }
            if let Some(parent) = spec.parent {
                edges.push((usize::from(parent), chain[0]));
            } else {
                roots.push(chain[0]);
            }
        }
        for (parent, child_index) in edges {
            child(&mut nodes, parent, child_index);
        }
        // A standard animated node carries a hold-only clip's duration, without
        // authoring a channel on a gameplay joint that was originally untouched.
        if writer.samplers.is_empty()
            || writer
                .timelines
                .iter()
                .map(|(t, _)| *t.last().unwrap())
                .fold(0., f32::max)
                < self.duration_frames / FRAME_HZ
        {
            let index = nodes.len();
            nodes.push(node("Clip timeline", Transform::default()));
            roots.push(index);
            writer.channel(
                index,
                "scale",
                &Channel {
                    interpolation: Interpolation::Step,
                    times: if self.duration_frames == 0. {
                        vec![0.]
                    } else {
                        vec![0., self.duration_frames / FRAME_HZ]
                    },
                    values: vec![[1.; 3]; if self.duration_frames == 0. { 1 } else { 2 }],
                },
            )?;
        }
        let mut document = json!({
            "asset": {"version":"2.0", "generator":"resonance-import"},
            "scene":0, "scenes":[{"nodes":roots}], "nodes":nodes,
            "animations":[{"name":"Performance", "channels":writer.channels, "samplers":writer.samplers}],
            "buffers":[{"byteLength":writer.binary.len()}],
            "bufferViews":writer.views, "accessors":writer.accessors
        });
        if skin {
            document["skins"] = json!([{"joints":(0..skeleton.bones.len()).collect::<Vec<_>>()}]);
        }
        resonance_asset_writer::gltf::pack_glb(&document, &writer.binary)
    }
}

pub(super) fn parse(bytes: &[u8]) -> Result<gltf::Gltf> {
    ensure!(
        bytes.starts_with(b"glTF"),
        "animation must be a glTF 2.0 GLB"
    );
    let glb = gltf::Gltf::from_slice(bytes).context("decode glTF animation")?;
    ensure!(
        glb.animations().len() == 1,
        "a clip GLB must contain exactly one animation"
    );
    ensure!(
        glb.buffers().len() == 1
            && glb
                .buffers()
                .all(|buffer| matches!(buffer.source(), gltf::buffer::Source::Bin)),
        "animation GLB needs one embedded buffer"
    );
    ensure!(
        glb.extensions_required().next().is_none(),
        "unsupported required glTF animation extension"
    );
    Ok(glb)
}

pub(super) fn decode(
    glb: &gltf::Gltf,
    names: Option<&[String]>,
    world_space: bool,
) -> Result<Motion> {
    Nodes::decode(glb)?.select(names, world_space)
}

/// Validated node curves; selecting another joint boundary never rereads channels.
#[derive(Debug)]
pub(super) struct Nodes {
    parents: Vec<Option<usize>>,
    by_name: BTreeMap<String, usize>,
    transforms: Vec<std::sync::Arc<NodeTrack>>,
    default_selection: Vec<usize>,
    duration_frames: f32,
}

impl Nodes {
    pub(super) fn decode(glb: &gltf::Gltf) -> Result<Self> {
        let binary = glb
            .blob
            .as_deref()
            .context("animation GLB has no keyframe buffer")?;
        let mut parents = vec![None; glb.nodes().len()];
        let mut by_name = BTreeMap::new();
        let mut transforms = Vec::new();
        let mut end = 0_f32;
        for node in glb.nodes() {
            if let Some(name) = node.name() {
                ensure!(
                    by_name.insert(name.to_owned(), node.index()).is_none(),
                    "duplicate animation node name: {name}"
                );
            }
            for child in node.children() {
                ensure!(
                    parents[child.index()].replace(node.index()).is_none(),
                    "animation node has multiple parents"
                );
            }
            let (translation, rotation, scale) = node.transform().decomposed();
            let bind = Transform {
                translation,
                rotation,
                scale,
            };
            bind.validate()?;
            // glTF matrices are required to be decomposable; reject malformed shear
            // instead of letting the reader's decomposition silently discard it.
            let expected = node.transform().matrix();
            let rebuilt = bind.matrix();
            ensure!(
                expected
                    .iter()
                    .flatten()
                    .zip(rebuilt.iter().flatten())
                    .all(|(a, b)| (a - b).abs() <= 0.0001 * (1. + a.abs())),
                "animation node matrix cannot be represented by glTF TRS"
            );
            let mut transform = NodeTrack::new(bind);
            if let Some(extras) = node.extras() {
                let extras: Value = serde_json::from_str(extras.get())?;
                if let Some(data) = extras.get("resonance_visibility") {
                    let keys: Channel<1> = serde_json::from_value(data.clone())?;
                    end = end.max(keys.times.last().copied().unwrap_or_default());
                    transform.visibility = Some(Box::new(keys));
                    transform.validate()?;
                }
            }
            transforms.push(transform);
        }

        for channel in glb.animations().next().unwrap().channels() {
            let target = channel.target();
            ensure!(
                !matches!(
                    target.node().transform(),
                    gltf::scene::Transform::Matrix { .. }
                ),
                "animated node must use TRS"
            );
            let reader = channel.reader(|buffer| (buffer.index() == 0).then_some(binary));
            let times: Vec<_> = reader
                .read_inputs()
                .context("missing animation input")?
                .collect();
            if let Some(&last) = times.last() {
                end = end.max(last);
            }
            let interpolation = match channel.sampler().interpolation() {
                gltf::animation::Interpolation::Step => Interpolation::Step,
                gltf::animation::Interpolation::Linear => Interpolation::Linear,
                gltf::animation::Interpolation::CubicSpline => Interpolation::CubicSpline,
            };
            let node = &mut transforms[target.node().index()];
            match reader.read_outputs().context("missing animation output")? {
                ReadOutputs::Translations(values) => {
                    ensure!(node.translation.is_none(), "duplicate translation channel");
                    let value = Channel {
                        interpolation,
                        times,
                        values: values.collect(),
                    };
                    value.validate(false)?;
                    node.translation = Some(value);
                }
                ReadOutputs::Scales(values) => {
                    ensure!(node.scale.is_none(), "duplicate scale channel");
                    let value = Channel {
                        interpolation,
                        times,
                        values: values.collect(),
                    };
                    value.validate(false)?;
                    node.scale = Some(value);
                }
                ReadOutputs::Rotations(values) => {
                    ensure!(node.rotation.is_none(), "duplicate rotation channel");
                    let value = Channel {
                        interpolation,
                        times,
                        values: values.into_f32().collect(),
                    };
                    value.validate(true)?;
                    node.rotation = Some(value);
                }
                ReadOutputs::MorphTargetWeights(_) => {
                    bail!("skeletal clip cannot contain morph-weight channels")
                }
            }
        }
        // Validate the complete graph once, including unselected editor nodes.
        let mut visited = vec![0_u8; parents.len()];
        for node in 0..parents.len() {
            let mut path = Vec::new();
            let mut cursor = Some(node);
            while let Some(index) = cursor {
                ensure!(visited[index] != 1, "cyclic animation node hierarchy");
                if visited[index] == 2 {
                    break;
                }
                visited[index] = 1;
                path.push(index);
                cursor = parents[index];
            }
            for index in path {
                visited[index] = 2;
            }
        }
        let default_selection = match glb.skins().next() {
            Some(skin) => skin.joints().map(|node| node.index()).collect(),
            None => glb.nodes().map(|node| node.index()).collect(),
        };
        let duration_frames = end * FRAME_HZ;
        ensure!(duration_frames.is_finite(), "invalid animation duration");
        Ok(Self {
            parents,
            by_name,
            transforms: transforms.into_iter().map(std::sync::Arc::new).collect(),
            default_selection,
            duration_frames,
        })
    }

    pub(super) fn select(&self, names: Option<&[String]>, world_space: bool) -> Result<Motion> {
        let parents = &self.parents;
        let transforms = &self.transforms;
        let selected: Vec<usize> = if let Some(names) = names {
            ensure!(
                names.iter().collect::<BTreeSet<_>>().len() == names.len(),
                "model has duplicate joint names"
            );
            names
                .iter()
                .map(|name| {
                    self.by_name
                        .get(name.as_str())
                        .copied()
                        .with_context(|| format!("animation lacks model joint {name}"))
                })
                .collect::<Result<_>>()?
        } else {
            self.default_selection.clone()
        };
        ensure!(
            selected.len() <= usize::from(u16::MAX),
            "too many animation joints"
        );
        let selected_set: BTreeSet<_> = selected.iter().copied().collect();
        let mut tracks = Vec::new();
        for (bone, &index) in selected.iter().enumerate() {
            let mut path = vec![index];
            let mut cursor = parents[index];
            while let Some(parent) = cursor {
                // Decode has already validated the complete hierarchy.
                debug_assert!(
                    path.len() <= parents.len(),
                    "cyclic animation node hierarchy"
                );
                if !world_space && selected_set.contains(&parent) {
                    break;
                }
                path.push(parent);
                cursor = parents[parent];
            }
            path.reverse();
            if world_space
                || path.iter().any(|&index| {
                    transforms[index].channels().any() || transforms[index].visibility.is_some()
                })
            {
                let nodes = path
                    .into_iter()
                    .filter(|&index| {
                        index == selected[bone]
                            || (transforms[index].channels().any()
                                || transforms[index].visibility.is_some())
                            || transforms[index].bind != Transform::default()
                    })
                    .map(|index| transforms[index].clone())
                    .collect();
                tracks.push(Track {
                    bone: bone as u16,
                    nodes,
                });
            }
        }
        let motion = Motion {
            duration_frames: self.duration_frames,
            tracks,
        };
        // Node curves and the complete hierarchy were validated during decode.
        // Selection only shares those curves under unique, checked bone indices.
        Ok(motion)
    }
}

fn node(name: &str, mut transform: Transform) -> Value {
    transform.rotation = glam::Quat::from_array(transform.rotation)
        .normalize()
        .to_array();
    json!({"name":name, "translation":transform.translation, "rotation":transform.rotation, "scale":transform.scale})
}
fn child(nodes: &mut [Value], parent: usize, child: usize) {
    if nodes[parent]["children"].is_null() {
        nodes[parent]["children"] = json!([]);
    }
    nodes[parent]["children"]
        .as_array_mut()
        .unwrap()
        .push(json!(child));
}

#[derive(Default)]
struct Writer {
    binary: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    channels: Vec<Value>,
    samplers: Vec<Value>,
    // Reuse ordinary arrays within this file; no digest or external registry.
    timelines: Vec<(Vec<f32>, usize)>,
    // One-key STEP samplers keyed by timeline, vector width and exact float bits.
    constant_samplers: BTreeMap<(usize, usize, [u32; 4]), usize>,
}
impl Writer {
    fn accessor<const N: usize>(&mut self, values: &[[f32; N]], kind: &str) -> usize {
        let offset = self.binary.len();
        self.binary
            .extend(values.iter().flatten().flat_map(|v| v.to_le_bytes()));
        let view = self.views.len();
        self.views
            .push(json!({"buffer":0, "byteOffset":offset, "byteLength":self.binary.len()-offset}));
        let accessor = self.accessors.len();
        self.accessors.push(
            json!({"bufferView":view, "componentType":5126, "count":values.len(), "type":kind}),
        );
        accessor
    }
    fn channel<const N: usize>(
        &mut self,
        node: usize,
        path: &str,
        curve: &Channel<N>,
    ) -> Result<()> {
        curve.validate(path == "rotation")?;
        let input = if let Some((_, accessor)) = self
            .timelines
            .iter()
            .find(|(times, _)| *times == curve.times)
        {
            *accessor
        } else {
            let input = self.accessor(
                &curve.times.iter().map(|&t| [t]).collect::<Vec<_>>(),
                "SCALAR",
            );
            self.accessors[input]["min"] = json!([curve.times[0]]);
            self.accessors[input]["max"] = json!([curve.times.last().unwrap()]);
            self.timelines.push((curve.times.clone(), input));
            input
        };
        let sampler = self.sampler(input, curve);
        self.channels
            .push(json!({"sampler":sampler, "target":{"node":node,"path":path}}));
        Ok(())
    }
    fn sampler<const N: usize>(&mut self, input: usize, curve: &Channel<N>) -> usize {
        // Keep every explicit rest-pose channel, even if many joints use the same value.
        let key = match (curve.interpolation, curve.values.as_slice()) {
            (Interpolation::Step, [value]) => {
                let bits = std::array::from_fn(|i| value.get(i).map_or(0, |v| v.to_bits()));
                Some((input, N, bits))
            }
            _ => None,
        };
        if let Some(&sampler) = key.and_then(|key| self.constant_samplers.get(&key)) {
            return sampler;
        }
        let output = self.accessor(&curve.values, if N == 3 { "VEC3" } else { "VEC4" });
        let sampler = self.samplers.len();
        self.samplers.push(json!({"input":input, "output":output, "interpolation": match curve.interpolation {
            Interpolation::Step => "STEP", Interpolation::Linear => "LINEAR", Interpolation::CubicSpline => "CUBICSPLINE"
        }}));
        if let Some(key) = key {
            self.constant_samplers.insert(key, sampler);
        }
        sampler
    }
    fn channels(&mut self, node: usize, track: &NodeTrack) -> Result<()> {
        if let Some(curve) = &track.translation {
            self.channel(node, "translation", curve)?;
        }
        if let Some(curve) = &track.rotation {
            self.channel(node, "rotation", curve)?;
        }
        if let Some(curve) = &track.scale {
            self.channel(node, "scale", curve)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
