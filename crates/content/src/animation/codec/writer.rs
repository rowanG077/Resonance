//! One standard glTF animation per clip. Each file has a single rig.
use super::*;
use serde_json::json;

impl Motion {
    /// Write a standard rig and animation. No application extras are required.
    pub fn encode(&self, skeleton: &Skeleton) -> Result<Vec<u8>> {
        self.encode_rig(skeleton, true)
    }

    /// Standard animated scene nodes without an unused skin declaration.
    pub fn encode_nodes(&self, skeleton: &Skeleton) -> Result<Vec<u8>> {
        self.encode_rig(skeleton, false)
    }

    fn encode_rig(&self, skeleton: &Skeleton, skin: bool) -> Result<Vec<u8>> {
        let (rig, targets) = Rig::build(self, skeleton)?;
        let mut writer = Writer::default();
        writer.clip("Performance", self, &rig, targets)?;
        writer.finish(rig, skin)
    }
}

/// Groups an owner's motions by their actual exported nodes. In particular,
/// bind poses, helper transforms and any node visibility must match exactly.
#[derive(Default)]
pub struct BankWriter {
    groups: Vec<(Rig, Writer)>,
}

impl BankWriter {
    /// Returns the index of the GLB that will contain this named animation.
    pub fn push(&mut self, name: &str, motion: &Motion, skeleton: &Skeleton) -> Result<usize> {
        validate_name(name)?;
        let (rig, targets) = Rig::build(motion, skeleton)?;
        let index = match self
            .groups
            .iter()
            .position(|(existing, _)| existing == &rig)
        {
            Some(index) => index,
            None => {
                self.groups.push((rig, Writer::default()));
                self.groups.len() - 1
            }
        };
        let (rig, writer) = &mut self.groups[index];
        writer.clip(name, motion, rig, targets)?;
        Ok(index)
    }

    pub fn finish(self) -> Result<Vec<Vec<u8>>> {
        self.groups
            .into_iter()
            .map(|(rig, writer)| writer.finish(rig, true))
            .collect()
    }
}

#[derive(PartialEq)]
struct Rig {
    nodes: Vec<Value>,
    roots: Vec<usize>,
    joints: usize,
}

type Targets<'a> = Vec<(usize, &'a NodeTrack)>;

impl Rig {
    fn build<'a>(motion: &'a Motion, skeleton: &Skeleton) -> Result<(Self, Targets<'a>)> {
        motion.validate(skeleton)?;
        skeleton.validate()?;
        let names: BTreeSet<_> = skeleton.bones.iter().map(|bone| &bone.name).collect();
        ensure!(
            names.len() == skeleton.bones.len(),
            "animation rig has duplicate joint names"
        );
        let mut targets = Vec::new();
        let mut nodes: Vec<_> = skeleton
            .bones
            .iter()
            .map(|bone| node(&bone.name, bone.bind))
            .collect();
        let mut roots = Vec::new();
        let mut edges = Vec::new();
        for (bone, spec) in skeleton.bones.iter().enumerate() {
            let track = motion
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
                    targets.push((index, transform.as_ref()));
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
        Ok((
            Self {
                nodes,
                roots,
                joints: skeleton.bones.len(),
            },
            targets,
        ))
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
    animations: Vec<Value>,
    needs_timeline: bool,
    end: f32,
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
    fn clip(&mut self, name: &str, motion: &Motion, rig: &Rig, targets: Targets<'_>) -> Result<()> {
        ensure!(
            !self.animations.iter().any(|clip| clip["name"] == name),
            "duplicate animation name {name}"
        );
        // Sampler indices are local to this animation. Accessors are file-wide.
        self.constant_samplers.clear();
        self.end = 0.;
        for (index, transform) in targets {
            self.channels(index, transform)?;
        }
        // Hold clips share one extra node, separate from the gameplay joints.
        if self.samplers.is_empty() || self.end < motion.duration_frames / FRAME_HZ {
            self.needs_timeline = true;
            self.channel(
                rig.nodes.len(),
                "scale",
                &Channel {
                    interpolation: Interpolation::Step,
                    times: if motion.duration_frames == 0. {
                        vec![0.]
                    } else {
                        vec![0., motion.duration_frames / FRAME_HZ]
                    },
                    values: vec![[1.; 3]; if motion.duration_frames == 0. { 1 } else { 2 }],
                },
            )?;
        }
        let mut clip = json!({"name":name});
        clip["channels"] = Value::Array(std::mem::take(&mut self.channels));
        clip["samplers"] = Value::Array(std::mem::take(&mut self.samplers));
        self.animations.push(clip);
        Ok(())
    }

    fn finish(self, mut rig: Rig, skin: bool) -> Result<Vec<u8>> {
        if self.needs_timeline {
            rig.roots.push(rig.nodes.len());
            rig.nodes.push(node("Clip timeline", Transform::default()));
        }
        let mut document = json!({
            "asset": {"version":"2.0", "generator":"resonance-import"},
            "scene":0, "scenes":[{"nodes":rig.roots}],
            "buffers":[{"byteLength":self.binary.len()}]
        });
        document["nodes"] = Value::Array(rig.nodes);
        document["animations"] = Value::Array(self.animations);
        document["bufferViews"] = Value::Array(self.views);
        document["accessors"] = Value::Array(self.accessors);
        if skin {
            document["skins"] = json!([{"joints":(0..rig.joints).collect::<Vec<_>>()}]);
        }
        resonance_asset_writer::gltf::pack_glb(&document, &self.binary)
    }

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
        self.end = self.end.max(*curve.times.last().unwrap());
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
