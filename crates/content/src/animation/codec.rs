//! Ordinary glTF animation, with name binding independent of exported node order.
use super::*;
use anyhow::bail;
use gltf::animation::util::ReadOutputs;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

mod writer;
pub use writer::BankWriter;

fn validate_name(name: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty() && !name.contains('#') && !name.chars().any(char::is_control),
        "invalid animation name {name:?}"
    );
    Ok(())
}

impl Motion {
    /// Decode in the file's joint order. Model consumers use decode_for_bones.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        Bank::parse(bytes)?.motion(None)
    }

    pub fn decode_for_skeleton(bytes: &[u8], skeleton: &Skeleton) -> Result<Self> {
        Bank::parse(bytes)?.for_skeleton(None, skeleton)
    }

    pub fn decode_for_bones(bytes: &[u8], names: &[String]) -> Result<Self> {
        Bank::parse(bytes)?.nodes(None)?.select(Some(names), false)
    }

    /// Evaluate named nodes in scene space, including static nodes and every
    /// animated/static ancestor. Useful for cameras and other point trajectories.
    pub fn decode_world_nodes(bytes: &[u8], names: &[String]) -> Result<Self> {
        Bank::parse(bytes)?.world_nodes(None, names)
    }
}

/// A parsed GLB. The validated hierarchy and bind pose are shared by all clips.
/// Channel data is decoded only for the selected animation.
#[derive(Debug)]
pub struct Bank {
    glb: gltf::Gltf,
    names: BTreeMap<String, usize>,
    bind: Nodes,
}

impl Bank {
    #[cfg(feature = "media-export")]
    pub(crate) fn clip_names(&self) -> impl Iterator<Item = &str> {
        self.names.keys().map(String::as_str)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.starts_with(b"glTF"),
            "animation must be a glTF 2.0 GLB"
        );
        let glb = gltf::Gltf::from_slice(bytes).context("decode glTF animation")?;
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
        let count = glb.animations().len();
        ensure!(count > 0, "GLB has no animations");
        let mut names = BTreeMap::new();
        for animation in glb.animations() {
            let Some(name) = animation.name() else {
                ensure!(count == 1, "unnamed animation in multi-clip GLB");
                continue;
            };
            validate_name(name)?;
            ensure!(
                names.insert(name.to_owned(), animation.index()).is_none(),
                "duplicate animation name {name}"
            );
        }
        let bind = Nodes::bind_pose(&glb)?;
        Ok(Self { glb, names, bind })
    }

    fn nodes(&self, clip: Option<&str>) -> Result<Nodes> {
        let index = if let Some(name) = clip {
            *self
                .names
                .get(name)
                .with_context(|| format!("unknown animation {name}"))?
        } else {
            ensure!(
                self.glb.animations().len() == 1,
                "multi-clip GLB needs a clip name in its media collection"
            );
            0
        };
        let animation = self.glb.animations().nth(index).unwrap();
        let binary = self
            .glb
            .blob
            .as_deref()
            .context("animation GLB has no keyframe buffer")?;
        let mut nodes = self.bind.clone();
        nodes.animate(animation, binary)?;
        Ok(nodes)
    }

    /// Omit the clip name only when the GLB has a single animation.
    pub fn named(&self, clip: Option<&str>) -> Result<NamedMotion> {
        NamedMotion::from_nodes(&self.glb, self.nodes(clip)?)
    }

    pub fn motion(&self, clip: Option<&str>) -> Result<Motion> {
        self.nodes(clip)?.select(None, false)
    }

    pub fn for_skeleton(&self, clip: Option<&str>, skeleton: &Skeleton) -> Result<Motion> {
        let names = skeleton
            .bones
            .iter()
            .map(|bone| bone.name.clone())
            .collect::<Vec<_>>();
        self.nodes(clip)?.select(Some(&names), false)
    }

    pub fn world_nodes(&self, clip: Option<&str>, names: &[String]) -> Result<Motion> {
        self.nodes(clip)?.select(Some(names), true)
    }
}

#[derive(Debug)]
pub(super) struct Hierarchy {
    parents: Vec<Option<usize>>,
    by_name: BTreeMap<String, usize>,
    pub(super) default_selection: Vec<usize>,
}

/// A skin fixes the joint boundary even for a sparse model. Ordinary
/// scene nodes use the actual selection and camera paths go up to the root.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Boundary {
    Skin,
    Selected,
    World,
}

/// Validated node curves; selecting another joint boundary never rereads channels.
#[derive(Debug, Clone)]
pub(super) struct Nodes {
    pub(super) rig: Arc<Hierarchy>,
    transforms: Vec<Arc<NodeTrack>>,
    duration_frames: f32,
}

impl Nodes {
    fn bind_pose(glb: &gltf::Gltf) -> Result<Self> {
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
            ensure!(
                bind.represents(node.transform().matrix()),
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
            transforms.push(Arc::new(transform));
        }

        // Validate the complete graph once, including unselected editor nodes.
        walk_forest(
            parents.len(),
            "cyclic animation node hierarchy",
            |i| parents[i],
            |_| Ok(()),
            |_, _| {},
        )?;
        let default_selection = match glb.skins().next() {
            Some(skin) => skin.joints().map(|node| node.index()).collect(),
            None => glb.nodes().map(|node| node.index()).collect(),
        };
        let duration_frames = end * FRAME_HZ;
        ensure!(duration_frames.is_finite(), "invalid animation duration");
        Ok(Self {
            rig: Arc::new(Hierarchy {
                parents,
                by_name,
                default_selection,
            }),
            transforms,
            duration_frames,
        })
    }

    fn animate(&mut self, animation: gltf::Animation<'_>, binary: &[u8]) -> Result<()> {
        let mut end = 0_f32;
        for channel in animation.channels() {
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
            let node = Arc::make_mut(&mut self.transforms[target.node().index()]);
            macro_rules! keyframes {
                ($property:ident, $values:expr) => {{
                    ensure!(
                        node.$property.is_none(),
                        concat!("duplicate ", stringify!($property), " channel")
                    );
                    let curve = Channel {
                        interpolation,
                        times,
                        values: $values.collect(),
                    };
                    curve.validate(stringify!($property) == "rotation")?;
                    node.$property = Some(curve);
                }};
            }
            match reader.read_outputs().context("missing animation output")? {
                ReadOutputs::Translations(values) => keyframes!(translation, values),
                ReadOutputs::Scales(values) => keyframes!(scale, values),
                ReadOutputs::Rotations(values) => keyframes!(rotation, values.into_f32()),
                ReadOutputs::MorphTargetWeights(_) => {
                    bail!("skeletal clip cannot contain morph-weight channels")
                }
            }
        }
        self.duration_frames = self.duration_frames.max(end * FRAME_HZ);
        ensure!(
            self.duration_frames.is_finite(),
            "invalid animation duration"
        );
        Ok(())
    }

    fn select(&self, names: Option<&[String]>, world_space: bool) -> Result<Motion> {
        let selected = if let Some(names) = names {
            ensure!(
                names.iter().collect::<BTreeSet<_>>().len() == names.len(),
                "model has duplicate joint names"
            );
            names
                .iter()
                .map(|name| {
                    self.rig
                        .by_name
                        .get(name)
                        .copied()
                        .map(Some)
                        .with_context(|| format!("animation lacks model joint {name}"))
                })
                .collect::<Result<Vec<_>>>()?
        } else {
            self.rig
                .default_selection
                .iter()
                .copied()
                .map(Some)
                .collect()
        };
        self.project(
            &selected,
            if world_space {
                Boundary::World
            } else {
                Boundary::Selected
            },
        )
    }

    /// Build tracks directly at their model indices. Curves and the complete
    /// hierarchy were validated at decode, so only shared handles move here.
    pub(super) fn project(&self, selected: &[Option<usize>], boundary: Boundary) -> Result<Motion> {
        ensure!(
            selected.len() <= usize::from(u16::MAX),
            "too many animation joints"
        );
        let mut stops = vec![false; self.transforms.len()];
        match boundary {
            Boundary::Skin => self
                .rig
                .default_selection
                .iter()
                .for_each(|&i| stops[i] = true),
            Boundary::Selected => selected.iter().flatten().for_each(|&i| stops[i] = true),
            Boundary::World => {}
        }
        let mut tracks = Vec::new();
        for (bone, &target) in selected.iter().enumerate() {
            let Some(target) = target else { continue };
            // A skin track normally contains only the joint itself.
            let mut nodes = Vec::with_capacity(1);
            let mut animated = boundary == Boundary::World;
            let mut cursor = Some(target);
            while let Some(index) = cursor {
                let node = &self.transforms[index];
                let keyed = node.channels().any() || node.visibility.is_some();
                animated |= keyed;
                if index == target || keyed || node.bind != Transform::default() {
                    nodes.push(node.clone());
                }
                cursor = self.rig.parents[index].filter(|&parent| !stops[parent]);
            }
            if animated {
                nodes.reverse();
                tracks.push(Track {
                    bone: bone as u16,
                    nodes,
                });
            }
        }
        Ok(Motion {
            duration_frames: self.duration_frames,
            tracks,
        })
    }
}

#[cfg(test)]
mod tests;
