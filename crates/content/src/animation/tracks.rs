//! glTF's three interpolation modes; each property owns its own timeline.
use super::{Matrix, Skeleton, Transform, TransformChannels, multiply};
use crate::prelude::*;
use smallvec::SmallVec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Interpolation {
    Step,
    Linear,
    CubicSpline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Channel<const N: usize> {
    pub interpolation: Interpolation,
    /// Sampling units; the glTF decoder supplies seconds. Values clamp outside
    /// this range. Camera preparation converts these to its resource-frame clock.
    pub times: SmallVec<[f32; 1]>,
    #[serde(bound(
        serialize = "[f32; N]: Serialize",
        deserialize = "[f32; N]: Deserialize<'de>"
    ))]
    pub values: SmallVec<[[f32; N]; 1]>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeTrack {
    /// Discrete draw state, independent of TRS and skeletal attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Box<Channel<1>>>,
    pub bind: Transform,
    pub translation: Option<Channel<3>>,
    pub rotation: Option<Channel<4>>,
    pub scale: Option<Channel<3>>,
}

impl NodeTrack {
    pub fn new(bind: Transform) -> Self {
        Self {
            bind,
            ..Default::default()
        }
    }

    pub fn channels(&self) -> TransformChannels {
        TransformChannels(
            u8::from(self.scale.is_some())
                | (u8::from(self.rotation.is_some()) << 2)
                | (u8::from(self.translation.is_some()) << 3),
        )
    }

    pub fn sample(&self, seconds: f32, mut bind: Transform) -> Result<Transform> {
        if let Some(channel) = &self.translation {
            bind.translation = channel.sample(seconds, false)?;
        }
        if let Some(channel) = &self.rotation {
            bind.rotation = channel.sample(seconds, true)?;
        }
        if let Some(channel) = &self.scale {
            bind.scale = channel.sample(seconds, false)?;
        }
        Ok(bind)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.bind.validate()?;
        if let Some(keys) = &self.visibility {
            keys.validate(false)?;
            (keys.interpolation == Interpolation::Step
                && keys.values.iter().all(|v| matches!(v[0], 0. | 1.)))
            .require("invalid animated visibility")?;
        }
        for channel in [&self.translation, &self.scale].into_iter().flatten() {
            channel.validate(false)?;
        }
        if let Some(channel) = &self.rotation {
            channel.validate(true)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub bone: u16,
    /// Standard node transforms between the model's parent joint and this joint.
    /// Intermediate nodes allow ordinary glTF TRS animation to retain affine shear.
    pub nodes: SmallVec<[Arc<NodeTrack>; 1]>,
}

impl Track {
    pub fn single(bone: u16, node: NodeTrack) -> Self {
        Self {
            bone,
            nodes: [Arc::new(node)].into(),
        }
    }

    pub fn hidden(&self, frame: f32) -> bool {
        self.nodes
            .iter()
            .filter_map(|node| node.visibility.as_ref())
            .any(|keys| {
                let at = keys
                    .times
                    .partition_point(|time| *time <= frame / super::FRAME_HZ);
                keys.values[at.saturating_sub(1)][0] == 0.
            })
    }

    pub fn channels(&self) -> TransformChannels {
        if self.is_affine() {
            TransformChannels(16)
        } else {
            self.nodes[0].channels()
        }
    }

    pub fn is_affine(&self) -> bool {
        self.nodes.len() > 1
    }

    pub fn sample(&self, frame: f32, bind: Transform) -> Result<Transform> {
        (self.nodes.len() == 1).require("a transform chain requires affine sampling")?;
        self.nodes[0].sample(frame / super::FRAME_HZ, bind)
    }

    pub fn sample_matrix(&self, frame: f32, bind: Transform) -> Result<Matrix> {
        self.sample_matrix_at(frame / super::FRAME_HZ, bind)
    }

    /// Sample in the channels' units, including prepared frame-domain curves.
    pub fn sample_matrix_at(&self, time: f32, bind: Transform) -> Result<Matrix> {
        if !self.is_affine() {
            return Ok(self.nodes[0].sample(time, bind)?.matrix());
        }
        let mut matrix = Transform::default().matrix();
        for node in &self.nodes {
            matrix = multiply(matrix, node.sample(time, node.bind)?.matrix());
        }
        Ok(matrix)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    /// Game clock units; file timestamps and channel sampling use seconds.
    pub duration_frames: f32,
    pub tracks: Vec<Track>,
}

impl Motion {
    /// Restore explicitly declared flat TRS deltas against one sampled local pose.
    /// Translation and scale are additive; quaternion tangents rotate with keys.
    pub fn resolve_reference(
        &self,
        skeleton: &Skeleton,
        reference: &Motion,
        frame: f32,
    ) -> Result<Self> {
        skeleton.validate()?;
        let tracks = self.indexed(skeleton.bones.len())?;
        reference.validate(skeleton)?;
        let pose = skeleton.sample_trs(reference, frame)?;
        let tracks = pose
            .into_iter()
            .enumerate()
            .map(|(bone, reference)| {
                let mut node = if let Some(track) = tracks[bone] {
                    (track.nodes.len() == 1 && track.nodes[0].bind == Transform::default())
                        .require("relative motion must use flat identity nodes")?;
                    (*track.nodes[0]).clone()
                } else {
                    NodeTrack::new(Transform::default())
                };
                node.bind = reference;
                node.translation = Some(offset_channel(node.translation, reference.translation));
                node.scale = Some(offset_channel(node.scale, reference.scale));
                let rotation = glam::Quat::from_array(reference.rotation).normalize();
                node.rotation = Some(reference_channel(
                    node.rotation,
                    [0., 0., 0., 1.],
                    |delta, _| (rotation * glam::Quat::from_array(delta)).to_array(),
                ));
                Ok(Track::single(bone as u16, node))
            })
            .collect::<Result<_>>()?;
        let resolved = Self {
            duration_frames: self.duration_frames,
            tracks,
        };
        resolved.validate(skeleton)?;
        Ok(resolved)
    }

    pub fn validate(&self, skeleton: &Skeleton) -> Result<()> {
        self.validate_bones(skeleton.bones.len())
    }

    pub fn validate_bones(&self, count: usize) -> Result<()> {
        self.indexed(count).map(drop)
    }

    pub(super) fn check_frame(&self, frame: f32) -> Result<()> {
        (frame.is_finite() && frame >= 0. && frame <= self.duration_frames)
            .require("motion frame outside clip")
    }

    // Validation yields the actual joint lookup used for writing or rebasing.
    pub(super) fn indexed(&self, count: usize) -> Result<Vec<Option<&Track>>> {
        (self.duration_frames.is_finite() && self.duration_frames >= 0.)
            .require("invalid animation duration")?;
        let mut bones = vec![None; count.min(u16::MAX as usize + 1)];
        for track in &self.tracks {
            (usize::from(track.bone) < count
                && bones[usize::from(track.bone)].replace(track).is_none())
            .require("duplicate or missing animation joint")?;
            (!track.nodes.is_empty()).require("empty animation transform chain")?;
            for node in &track.nodes {
                node.validate()?;
            }
        }
        Ok(bones)
    }
}

fn offset_channel(channel: Option<Channel<3>>, reference: [f32; 3]) -> Channel<3> {
    reference_channel(channel, [0.; 3], |delta, tangent| {
        std::array::from_fn(|axis| delta[axis] + if tangent { 0. } else { reference[axis] })
    })
}

fn reference_channel<const N: usize>(
    channel: Option<Channel<N>>,
    identity: [f32; N],
    apply: impl Fn([f32; N], bool) -> [f32; N],
) -> Channel<N> {
    let mut channel = channel.unwrap_or_else(|| Channel::constant(identity));
    for (index, value) in channel.values.iter_mut().enumerate() {
        let tangent = channel.interpolation == Interpolation::CubicSpline && index % 3 != 1;
        *value = apply(*value, tangent);
    }
    channel
}

/// Single-key resets stay inline, as does a joint with no helper nodes.
/// Longer curves and affine chains use the same sampling code.
pub fn keys<const N: usize>(
    interpolation: Interpolation,
    times: impl IntoIterator<Item = f32>,
    values: impl IntoIterator<Item = [f32; N]>,
) -> Channel<N> {
    Channel {
        interpolation,
        times: times.into_iter().collect(),
        values: values.into_iter().collect(),
    }
}

impl<const N: usize> Channel<N> {
    pub fn constant(value: [f32; N]) -> Self {
        keys(Interpolation::Step, [0.], [value])
    }

    fn stride(&self) -> usize {
        if self.interpolation == Interpolation::CubicSpline {
            3
        } else {
            1
        }
    }

    pub fn validate(&self, rotation: bool) -> Result<()> {
        (!self.times.is_empty()
            && self.times.iter().all(|t| t.is_finite() && *t >= 0.)
            && self.times.windows(2).all(|t| t[0] < t[1]))
        .require("invalid glTF animation times")?;
        let stride = self.stride();
        (self.values.len() == self.times.len() * stride
            && self.values.iter().flatten().all(|v| v.is_finite()))
        .require("invalid glTF animation values")?;
        (stride == 1 || self.times.len() >= 2).require("cubic animation requires two keys")?;
        if rotation {
            (N == 4).require("rotation needs four components")?;
            for value in self.values.iter().skip(stride / 2).step_by(stride) {
                let length: f32 = value.iter().map(|v| v * v).sum();
                ((length - 1.).abs() < 0.001)
                    .require("animation quaternion must have unit length")?;
            }
        }
        Ok(())
    }

    pub fn sample(&self, seconds: f32, rotation: bool) -> Result<[f32; N]> {
        seconds.is_finite().require("invalid animation time")?;
        let last = self
            .times
            .len()
            .checked_sub(1)
            .context("empty animation channel")?;
        let a = self
            .times
            .partition_point(|&t| t <= seconds)
            .saturating_sub(1);
        let b = (a + 1).min(last);
        let stride = self.stride();
        let av = *self
            .values
            .get(a * stride + stride / 2)
            .context("missing animation key")?;
        if a == b || seconds <= self.times[0] || self.interpolation == Interpolation::Step {
            return Ok(av);
        }
        let bv = self.values[b * stride + stride / 2];
        let dt = self.times[b] - self.times[a];
        let t = (seconds - self.times[a]) / dt;
        if self.interpolation == Interpolation::Linear && rotation {
            (N == 4).require("rotation needs four components")?;
            let q = glam::Quat::from_xyzw(av[0], av[1], av[2], av[3])
                .slerp(glam::Quat::from_xyzw(bv[0], bv[1], bv[2], bv[3]), t)
                .normalize()
                .to_array();
            return Ok(std::array::from_fn(|i| q[i]));
        }
        let mut value = match self.interpolation {
            Interpolation::Step => av,
            Interpolation::Linear => std::array::from_fn(|i| av[i] + t * (bv[i] - av[i])),
            Interpolation::CubicSpline => {
                let outgoing = self.values[a * 3 + 2];
                let incoming = self.values[b * 3];
                let t2 = t * t;
                let t3 = t2 * t;
                std::array::from_fn(|i| {
                    (2. * t3 - 3. * t2 + 1.) * av[i]
                        + (t3 - 2. * t2 + t) * dt * outgoing[i]
                        + (-2. * t3 + 3. * t2) * bv[i]
                        + (t3 - t2) * dt * incoming[i]
                })
            }
        };
        if rotation {
            let length = value.iter().map(|v| v * v).sum::<f32>().sqrt();
            (length.is_finite() && length > 0.).require("invalid interpolated quaternion")?;
            value.iter_mut().for_each(|v| *v /= length);
        }
        Ok(value)
    }
}
