//! Steam TOANMB curves. Native targets remain source identities until a model
//! selects them; no channel is silently discarded while decoding a resource.
use crate::model::Rig;
use crate::prelude::*;
pub(crate) use output::Clips;
use resonance_content::{
    SceneClip,
    animation::{Interpolation, MotionRef, Skeleton},
    media,
    secondary_motion::Definition,
};

mod bind;
pub(crate) use bind::Binding;
mod dct;
mod stream;

/// Inspect a model produced by an earlier import pass, including its private
/// clip selector when several motions share a GLB.
pub(crate) fn resolve(library: &std::path::Path, motion: &str) -> Result<MotionRef> {
    let binding = if motion.contains('#') {
        crate::media::read(library, motion)?
    } else {
        media::Binding::file(motion)
    };
    binding.motion()
}

/// Bind every clip against the same source rig, cooked skeleton and active
/// secondary-motion chains. Retained curves alone can add missing joints.
pub(crate) struct ActorRig<'a> {
    pub rig: &'a Rig,
    pub skeleton: &'a Skeleton,
    pub dynamics: &'a Definition,
}

impl<'a> ActorRig<'a> {
    pub fn new(rig: &'a Rig, skeleton: &'a Skeleton, dynamics: &'a Definition) -> Self {
        Self {
            rig,
            skeleton,
            dynamics,
        }
    }

    pub fn animation(
        &self,
        clips: &mut Clips,
        member: &str,
        slot: u16,
        animation: &Animation,
    ) -> Result<SceneClip> {
        let motion = animation.bind(self.rig, self.skeleton)?;
        let path = clips.push(member, &motion, self.skeleton)?;
        Ok(SceneClip {
            pose_chains: crate::character_dynamics::pose_chains(animation, self.rig, self.dynamics),
            ..output::clip(path, slot, None)
        })
    }

    pub fn member(
        &self,
        clips: &mut Clips,
        member: &str,
        slot: u16,
        toanmb: bool,
        bytes: &[u8],
    ) -> Result<SceneClip> {
        if toanmb {
            return self.animation(clips, member, slot, &Animation::read(bytes)?);
        }
        let mut skeleton = self.skeleton.clone();
        let names = map_rows(&self.rig.nodes, |n| n.name.clone());
        let (motion, pose_chains) = crate::world_motion::Decoded::retained(bytes)?.bind_retained(
            &mut skeleton,
            &names,
            self.dynamics,
        )?;
        let path = clips.push(member, &motion, &skeleton)?;
        Ok(SceneClip {
            pose_chains,
            ..output::clip(path, slot, None)
        })
    }
}

const MAX_KEYS: usize = 65536;
const MAX_VALUES: usize = 4_000_000;

pub struct Animation {
    pub duration_frames: f32,
    pub targets: Vec<Target>,
    pub curves: Vec<Curve>,
}

#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub kind: u32,
    pub binding: u32,
    pub curve: usize,
}

pub struct Curve {
    pub dimensions: usize,
    pub interpolation: Interpolation,
    pub times: Vec<f32>,
    /// Unused components are zero. Quaternion sign and scalar state are retained.
    pub values: Vec<[f32; 4]>,
}

impl Animation {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut header = Cursor::new(bytes);
        native! {
            check header.word()? == 1, "unsupported Steam animation version";
            let duration_frames = header.float()?;
            check duration_frames >= 0., "negative Steam animation duration";
            check header.float()? == 0., "unsupported Steam animation time origin";
            let targets = header.relative()?;
            let count = header.word()? as usize;
            let directory = header.relative()?;
            let streams = header.word()? as usize;
            check header.word()? == 0, "unsupported Steam animation header flags";
            check count <= MAX_KEYS && count == streams, "invalid Steam animation channel count";
        }
        if count == 0 {
            requirements!("invalid empty Steam animation" =>
                targets == 12, directory == 20, bytes.len() == 32
            );
            return Ok(Self {
                duration_frames,
                targets: Vec::new(),
                curves: Vec::new(),
            });
        }
        native! {
            check targets == 32 && directory == targets + count * 16,
                "unsupported Steam animation directory layout";
            let stream_start = directory + streams * 8;
            check stream_start <= bytes.len(), "truncated Steam animation directories";
        }
        let mut unique = BTreeSet::new();
        let targets = read_rows(bytes[targets..directory].as_chunks::<16>().0, |row| {
            native! { le row;
                u32 { kind: 0, binding: 4 };
                curve: offset @ 8;
                check word(row, 12)? == 0 && curve < streams, "invalid Steam animation target";
                check unique.insert((kind, binding)), "duplicate Steam animation target";
            }
            Ok(Target {
                kind,
                binding,
                curve,
            })
        })?;
        let mut values = 0usize;
        let curves = read_rows(0..streams, |i| {
            let at = directory + i * 8;
            native! { le bytes;
                offset { delta: at, length: at + 4 };
                let start = at.checked_add(delta).context("animation pointer overflow")?;
                check start >= stream_start && start % 4 == 0,
                    "animation stream overlaps directory or is unaligned";
            }
            let data = bytes
                .get(start..)
                .and_then(|b| b.get(..length))
                .context("animation stream exceeds resource")?;
            let curve = stream::read(data).with_context(|| format!("Steam animation curve {i}"))?;
            values = values
                .checked_add(curve.values.len() * curve.dimensions)
                .context("animation size overflow")?;
            native! {
                check values <= MAX_VALUES, "Steam animation exceeds decoded value budget";
                check curve.times.last().is_some_and(|t| *t <= duration_frames),
                    "animation key exceeds duration";
            }
            Ok(curve)
        })?;
        for target in &targets {
            requirements!("animation target and vector width differ" =>
                target.kind & 15 == curves[target.curve].dimensions as u32
            );
        }
        Ok(Self {
            duration_frames,
            targets,
            curves,
        })
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(length)
            .context("animation offset overflow")?;
        let data = self
            .bytes
            .get(self.at..end)
            .context("truncated Steam animation")?;
        self.at = end;
        Ok(data)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn half(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    fn word(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn float(&mut self) -> Result<f32> {
        let value = f32::from_bits(self.word()?);
        ensure!(value.is_finite(), "non-finite Steam animation value");
        Ok(value)
    }
    fn relative(&mut self) -> Result<usize> {
        let at = self.at;
        at.checked_add(self.word()? as usize)
            .context("animation pointer overflow")
    }
    fn align(&mut self) -> Result<()> {
        self.take((4 - self.at % 4) % 4)?;
        Ok(())
    }
    fn vector(&mut self, dimensions: usize, normalized: bool) -> Result<[f32; 4]> {
        let mut value = [0.; 4];
        for v in &mut value[..dimensions] {
            *v = if normalized {
                (self.half()? as i16) as f32 / 32767.
            } else {
                self.float()?
            };
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        coordinates,
        model::{Node, Rig},
    };
    use resonance_content::animation::{Motion, Skeleton, Transform};

    #[test]
    fn native_motion_uses_shared_clock_rest_pose_and_coordinates() -> Result<()> {
        // One native linear XYZ stream with byte-sized source frame times.
        let stream = native_row!(40; 0 => 0x3300u32, 4 => 2u32, 8 => 1f32, 13 => 60u8,
            28 => 12f32, 32 => 6f32, 36 => 18f32);
        let mut bytes = native_row!(56; 0 => 1u32, 4 => 60f32, 12 => 20u32, 16 => 1u32,
            20 => 28u32, 24 => 1u32, 32 => 0x20003u32, 36 => 7u32,
            48 => 8u32, 52 => stream.len() as u32)
        .to_vec();
        bytes.extend(stream);
        let rest = Transform {
            translation: [2., 3., 4.],
            scale: [-2., 0., 3.],
            rotation: glam::Quat::from_rotation_y(0.7).to_array(),
        };
        let native = Rig {
            nodes: vec![Node {
                flags: 0,
                rest,
                ..Node::root(7, "root")
            }],
            animation_bindings: [(3, 7), (0x10014, 7), (0x20003, 7)].into(),
        };
        let mut skeleton = Skeleton::single("root");
        skeleton.bones[0].bind = coordinates::transform(rest);
        let motion = Animation::read(&bytes)?.bind(&native, &skeleton)?;
        let decoded = Motion::decode_for_skeleton(&motion.encode(&skeleton)?, &skeleton)?;
        assert_eq!(decoded.duration_frames, 30.);
        let pose = decoded.tracks[0].sample(15., skeleton.bones[0].bind)?;
        observe!(pose.translation => [8., 6., -13.], pose.scale => rest.scale);
        for (a, b) in pose
            .rotation
            .into_iter()
            .zip(coordinates::rotation(rest.rotation))
        {
            assert!((a - b).abs() < 0.00001);
        }
        assert!(Animation::read(&bytes[..bytes.len() - 1]).is_err());

        let mut native = native;
        native.animation_bindings.insert((0x80001, 7));
        let clip = Animation {
            duration_frames: 60.,
            targets: vec![Target {
                kind: 0x80001,
                binding: 7,
                curve: 0,
            }],
            curves: vec![Curve {
                dimensions: 1,
                interpolation: Interpolation::Step,
                times: vec![0., 8., 9., 12.],
                values: [0., -1., 0., -1.].map(|v| [v, 0., 0., 0.]).to_vec(),
            }],
        };
        let bound = clip.bind(&native, &skeleton)?;
        let decoded = Motion::decode_for_skeleton(&bound.encode(&skeleton)?, &skeleton)?;
        let track = &decoded.tracks[0];
        observe!(
            [0., 3.99, 4., 4.5, 6.].map(|f| track.hidden(f)) => [false, false, true, false, true],
            track.sample(4., skeleton.bones[0].bind)? => track.sample(0., skeleton.bones[0].bind)?,
            !motion.tracks[0].hidden(4.),
        );
        Ok(())
    }
}
