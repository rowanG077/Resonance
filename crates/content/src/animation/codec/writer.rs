//! One standard glTF animation per clip. Each file has a single rig.
use super::*;
use crate::Required;
use indexmap::IndexSet;
use serde_json::json;
use smallvec::SmallVec;
use std::collections::HashMap;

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
        let tracks = motion.indexed(skeleton.bones.len())?;
        skeleton.validate()?;
        let names: BTreeSet<_> = skeleton.names().collect();
        (names.len() == skeleton.bones.len()).require("animation rig has duplicate joint names")?;
        let mut targets = Vec::new();
        let mut roots = Vec::new();
        // Allocate joints first so any parent can receive children immediately.
        // Helper nodes follow, in the same order as their channels.
        let mut nodes: Vec<_> = skeleton
            .bones
            .iter()
            .zip(&tracks)
            .map(|(bone, track)| {
                let last = track.and_then(|track| track.nodes.last());
                node(&bone.name, last.map_or(bone.bind, |end| end.bind))
            })
            .collect();
        for (bone, spec) in skeleton.bones.iter().enumerate() {
            let mut parent = spec.parent.map(usize::from);
            let mut attach = |nodes: &mut [Value], joint| {
                if let Some(p) = parent.replace(joint) {
                    child(nodes, p, joint);
                } else {
                    roots.push(joint);
                }
            };
            let Some(track) = tracks[bone] else {
                attach(&mut nodes, bone);
                continue;
            };
            for (step, transform) in track.nodes.iter().enumerate() {
                let index = if step + 1 == track.nodes.len() {
                    bone
                } else {
                    let name = format!("{} transform {}", spec.name, step + 1);
                    nodes.push(node(&name, transform.bind));
                    nodes.len() - 1
                };
                if let Some(keys) = &transform.visibility {
                    nodes[index]["extras"]["resonance_visibility"] = json!(keys);
                }
                attach(&mut nodes, index);
                targets.push((index, transform.as_ref()));
            }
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
    buffer: resonance_formats::gltf::Buffer,
    animations: Vec<Value>,
    needs_timeline: bool,
    end: f32,
    channels: Vec<Value>,
    samplers: IndexSet<Sampler>,
    // Accessors are file-wide. Preserve component width and exact bits, including signed zero.
    arrays: HashMap<(usize, SmallVec<[u32; 4]>), usize>,
}

#[derive(Hash, PartialEq, Eq, serde::Serialize)]
struct Sampler {
    input: usize,
    output: usize,
    interpolation: &'static str,
}

impl Writer {
    fn clip(&mut self, name: &str, motion: &Motion, rig: &Rig, targets: Targets<'_>) -> Result<()> {
        (!self.animations.iter().any(|clip| clip["name"] == name))
            .require_with(|| format!("duplicate animation name {name}"))?;
        self.end = 0.;
        for (index, transform) in targets {
            self.channels(index, transform)?;
        }
        // Hold clips share one extra node, separate from the gameplay joints.
        if self.samplers.is_empty() || self.end < motion.duration_frames / FRAME_HZ {
            self.needs_timeline = true;
            let mut hold = Channel::constant([1.; 3]);
            if motion.duration_frames > 0. {
                hold.times.push(motion.duration_frames / FRAME_HZ);
                hold.values.push([1.; 3]);
            }
            self.channel(rig.nodes.len(), "scale", &hold)?;
        }
        let mut clip = json!({"name":name, "samplers":self.samplers});
        self.samplers.clear();
        clip["channels"] = Value::Array(std::mem::take(&mut self.channels));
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
        });
        document["nodes"] = Value::Array(rig.nodes);
        document["animations"] = Value::Array(self.animations);
        if skin {
            document["skins"] = json!([{"joints":(0..rig.joints).collect::<Vec<_>>()}]);
        }
        self.buffer.pack(document)
    }

    fn accessor<const N: usize>(&mut self, values: &[[f32; N]]) -> usize {
        let bits = values.as_flattened().iter().map(|x| x.to_bits()).collect();
        *self
            .arrays
            .entry((N, bits))
            .or_insert_with(|| self.buffer.keys(values))
    }

    fn channel<const N: usize>(
        &mut self,
        node: usize,
        path: &str,
        curve: &Channel<N>,
    ) -> Result<()> {
        curve.validate(path == "rotation")?;
        self.end = self.end.max(*curve.times.last().unwrap());
        let sampler = Sampler {
            input: self.accessor(curve.times.as_chunks::<1>().0),
            output: self.accessor(&curve.values),
            interpolation: match curve.interpolation {
                Interpolation::Step => "STEP",
                Interpolation::Linear => "LINEAR",
                Interpolation::CubicSpline => "CUBICSPLINE",
            },
        };
        // Samplers belong to one animation. Keep each explicit rest-pose channel.
        let (sampler, _) = self.samplers.insert_full(sampler);
        self.channels
            .push(json!({"sampler":sampler, "target":{"node":node,"path":path}}));
        Ok(())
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
