//! Ordinary glTF animation, with name binding independent of exported node order.
use super::*;
use anyhow::bail;
use gltf::animation::util::ReadOutputs;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

mod writer;
pub use writer::BankWriter;

fn validate_name(name: &str) -> Result<()> {
    (!name.trim().is_empty() && !name.contains('#') && !name.chars().any(char::is_control))
        .require_with(|| format!("invalid animation name {name:?}"))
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
        Bank::parse(bytes)?
            .nodes(None)?
            .select(names.iter(), Boundary::Selected)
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
pub struct Bank<B = Arc<[u8]>> {
    glb: gltf::Document,
    bytes: B,
    binary: Option<std::range::Range<usize>>,
    clips: Vec<Option<Arc<NamedMotion>>>,
    names: BTreeMap<String, usize>,
    bind: Nodes,
}

impl Bank {
    pub fn capture<'a>(
        sources: &'a mut crate::MotionSources,
        reference: &MotionRef,
        bytes: &Arc<[u8]>,
    ) -> Result<&'a mut Self> {
        use std::collections::btree_map::Entry;
        Ok(match sources.entry(reference.source.clone()) {
            Entry::Occupied(e) if crate::same_bytes(&e.get().bytes, bytes) => e.into_mut(),
            other => other.insert_entry(Self::parse(bytes.clone())?).into_mut(),
        })
    }
}

impl<B: AsRef<[u8]>> Bank<B> {
    #[cfg(feature = "media-export")]
    pub(crate) fn clip_names(&self) -> impl Iterator<Item = &str> {
        self.names.keys().map(String::as_str)
    }

    pub fn parse(bytes: B) -> Result<Self> {
        let data = bytes.as_ref();
        data.starts_with(b"glTF")
            .require("animation must be a glTF 2.0 GLB")?;
        // The container reader borrows its chunks. Keep the range in the
        // captured input so validation need not copy the keyframe buffer.
        let (glb, blob) = crate::media::gltf_document(data).context("decode glTF animation")?;
        let binary = blob.and_then(|bin| data.subslice_range(bin));
        (glb.buffers().len() == 1
            && glb
                .buffers()
                .all(|buffer| matches!(buffer.source(), gltf::buffer::Source::Bin)))
        .require("animation GLB needs one embedded buffer")?;
        glb.extensions_required()
            .next()
            .is_none()
            .require("unsupported required glTF animation extension")?;
        let count = glb.animations().len();
        (count > 0).require("GLB has no animations")?;
        let mut names = BTreeMap::new();
        for animation in glb.animations() {
            let Some(name) = animation.name() else {
                (count == 1).require("unnamed animation in multi-clip GLB")?;
                continue;
            };
            validate_name(name)?;
            names
                .insert(name.to_owned(), animation.index())
                .is_none()
                .require_with(|| format!("duplicate animation name {name}"))?;
        }
        let bind = Nodes::bind_pose(&glb)?;
        Ok(Self {
            glb,
            names,
            bind,
            binary,
            bytes,
            clips: vec![None; count],
        })
    }

    fn index(&self, clip: Option<&str>) -> Result<usize> {
        if let Some(name) = clip {
            return self
                .names
                .get(name)
                .copied()
                .with_context(|| format!("unknown animation {name}"));
        }
        (self.clips.len() == 1)
            .require("multi-clip GLB needs a clip name in its media collection")?;
        Ok(0)
    }

    fn nodes(&self, clip: Option<&str>) -> Result<Nodes> {
        self.decode(self.index(clip)?)
    }

    fn decode(&self, index: usize) -> Result<Nodes> {
        let animation = self.glb.animations().nth(index).unwrap();
        let binary = self
            .binary
            .context("animation GLB has no keyframe buffer")?;
        let mut nodes = self.bind.clone();
        nodes.animate(animation, &self.bytes.as_ref()[binary])?;
        Ok(nodes)
    }

    /// Omit the clip name only when the GLB has a single animation.
    pub fn named(&mut self, clip: Option<&str>) -> Result<Arc<NamedMotion>> {
        let index = self.index(clip)?;
        if let Some(value) = &self.clips[index] {
            return Ok(value.clone());
        }
        let value = Arc::new(NamedMotion::from_nodes(&self.glb, self.decode(index)?)?);
        self.clips[index] = Some(value.clone());
        Ok(value)
    }

    pub fn motion(&self, clip: Option<&str>) -> Result<Motion> {
        let nodes = self.nodes(clip)?;
        nodes.project(
            nodes.rig.default_selection.iter().copied().map(Some),
            Boundary::Selected,
        )
    }

    pub fn for_skeleton(&self, clip: Option<&str>, skeleton: &Skeleton) -> Result<Motion> {
        self.nodes(clip)?
            .select(skeleton.names(), Boundary::Selected)
    }

    pub fn world_nodes(&self, clip: Option<&str>, names: &[String]) -> Result<Motion> {
        self.nodes(clip)?.select(names.iter(), Boundary::World)
    }
}

#[derive(Debug)]
pub(super) struct Hierarchy {
    parents: Vec<Option<usize>>,
    by_name: BTreeMap<String, usize>,
    /// Skin membership is shared by every clip in the GLB. Scene exports
    /// have no skin and use the model's selected joints as boundaries.
    pub(super) skin: Option<Vec<bool>>,
    pub(super) default_selection: Vec<usize>,
}

impl Hierarchy {
    pub(super) fn joint(&self, name: &str) -> Option<usize> {
        self.by_name
            .get(name)
            .copied()
            .filter(|&i| self.skin.as_ref().is_none_or(|skin| skin[i]))
    }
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
    fn bind_pose(glb: &gltf::Document) -> Result<Self> {
        let mut parents = vec![None; glb.nodes().len()];
        let mut by_name = BTreeMap::new();
        let mut transforms = Vec::new();
        let mut end = 0_f32;
        for node in glb.nodes() {
            if let Some(name) = node.name() {
                by_name
                    .insert(name.to_owned(), node.index())
                    .is_none()
                    .require_with(|| format!("duplicate animation node name: {name}"))?;
            }
            for child in node.children() {
                parents[child.index()]
                    .replace(node.index())
                    .is_none()
                    .require("animation node has multiple parents")?;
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
            bind.represents(node.transform().matrix())
                .require("animation node matrix cannot be represented by glTF TRS")?;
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
        let skin = glb.skins().next();
        let default_selection: Vec<_> = match &skin {
            Some(skin) => skin.joints().map(|node| node.index()).collect(),
            None => (0..parents.len()).collect(),
        };
        let skin = skin.map(|_| {
            let mut mask = vec![false; parents.len()];
            for &i in &default_selection {
                mask[i] = true;
            }
            mask
        });
        let duration_frames = end * FRAME_HZ;
        duration_frames
            .is_finite()
            .require("invalid animation duration")?;
        Ok(Self {
            rig: Arc::new(Hierarchy {
                parents,
                by_name,
                skin,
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
            (!matches!(
                target.node().transform(),
                gltf::scene::Transform::Matrix { .. }
            ))
            .require("animated node must use TRS")?;
            let reader = channel.reader(|buffer| (buffer.index() == 0).then_some(binary));
            let times = reader.read_inputs().context("missing animation input")?;
            let interpolation = match channel.sampler().interpolation() {
                gltf::animation::Interpolation::Step => Interpolation::Step,
                gltf::animation::Interpolation::Linear => Interpolation::Linear,
                gltf::animation::Interpolation::CubicSpline => Interpolation::CubicSpline,
            };
            let node = Arc::make_mut(&mut self.transforms[target.node().index()]);
            macro_rules! keyframes {
                ($property:ident, $values:expr) => {{
                    anyhow::ensure!(
                        node.$property.is_none(),
                        concat!("duplicate ", stringify!($property), " channel")
                    );
                    let curve = keys(interpolation, times, $values);
                    curve.validate(stringify!($property) == "rotation")?;
                    end = end.max(*curve.times.last().unwrap());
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
        self.duration_frames
            .is_finite()
            .require("invalid animation duration")
    }

    /// Exact model bindings require every named joint. Resolve against the
    /// already indexed hierarchy without copying any names out of the model.
    fn select<'a>(
        &self,
        names: impl Clone + ExactSizeIterator<Item = &'a String>,
        boundary: Boundary,
    ) -> Result<Motion> {
        (names.clone().collect::<BTreeSet<_>>().len() == names.len())
            .require("model has duplicate joint names")?;
        let selected = names
            .map(|name| {
                self.rig
                    .by_name
                    .get(name)
                    .copied()
                    .with_context(|| format!("animation lacks model joint {name}"))
            })
            .collect::<Result<Vec<_>>>()?;
        self.project(selected.iter().copied().map(Some), boundary)
    }

    /// Build tracks directly at their model indices. Curves and the complete
    /// hierarchy were validated at decode, so only shared handles move here.
    pub(super) fn project(
        &self,
        selected: impl Clone + ExactSizeIterator<Item = Option<usize>>,
        boundary: Boundary,
    ) -> Result<Motion> {
        (selected.len() <= usize::from(u16::MAX)).require("too many animation joints")?;
        let mut mask;
        let stops = match boundary {
            Boundary::Skin => self.rig.skin.as_deref(),
            Boundary::Selected => {
                mask = vec![false; self.transforms.len()];
                selected.clone().flatten().for_each(|i| mask[i] = true);
                Some(mask.as_slice())
            }
            Boundary::World => None,
        };
        let mut tracks = Vec::new();
        for (bone, target) in selected.enumerate() {
            let Some(target) = target else { continue };
            // A skin track normally contains only the joint itself.
            let mut nodes = smallvec::SmallVec::new();
            let mut animated = boundary == Boundary::World;
            let mut cursor = Some(target);
            while let Some(index) = cursor {
                let node = &self.transforms[index];
                let keyed = node.channels().any() || node.visibility.is_some();
                animated |= keyed;
                if index == target || keyed || node.bind != Transform::default() {
                    nodes.push(node.clone());
                }
                cursor = self.rig.parents[index]
                    .filter(|&parent| stops.is_none_or(|mask| !mask[parent]));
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
