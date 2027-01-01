//! Editable camera position, orientation and aim in ordinary glTF animations.
//! GLB uses Y-up and seconds; gameplay uses Z-up and 30-Hz resource frames.
use crate::prelude::*;
use crate::{
    CameraKey,
    animation::{
        Channel, FRAME_HZ, Interpolation, Motion, NodeTrack, Skeleton, Track, from_gltf, to_gltf,
    },
};

const NAMES: [&str; 2] = ["Camera position", "Camera target"];

/// Camera curves use resource frames after preparation. GLBs use seconds.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CameraMotion(Motion);

fn basis() -> glam::Quat {
    glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)
}

// Resource-frame boundaries must survive float32 glTF timestamps. Snap only
// errors within float32 conversion precision; fractional editor times remain.
fn seconds_to_frames(seconds: f32) -> f32 {
    let frames = seconds * FRAME_HZ;
    let rounded = frames.round();
    if (rounded - frames).abs() <= 4. * f32::EPSILON * frames.max(1.) {
        rounded
    } else {
        frames
    }
}
// Only spline tangents are derivatives. A clock conversion changes their
// scale as well as key timestamps, while leaving ordinary XYZ values alone.
fn retime(tracks: &mut [Track], clock: fn(f32) -> f32, tangent: fn(f32) -> f32) {
    fn channel<const N: usize>(
        channel: &mut Option<Channel<N>>,
        clock: fn(f32) -> f32,
        tangent: fn(f32) -> f32,
    ) {
        let Some(channel) = channel else { return };
        for time in &mut channel.times {
            *time = clock(*time);
        }
        if channel.interpolation == Interpolation::CubicSpline {
            for [incoming, _, outgoing] in channel.values.as_chunks_mut::<3>().0 {
                *incoming = incoming.map(tangent);
                *outgoing = outgoing.map(tangent);
            }
        }
    }
    for node in tracks.iter_mut().flat_map(|t| &mut t.nodes) {
        let node = std::sync::Arc::make_mut(node);
        channel(&mut node.translation, clock, tangent);
        channel(&mut node.rotation, clock, tangent);
        channel(&mut node.scale, clock, tangent);
    }
}

fn linear<const N: usize>(
    keys: &[CameraKey],
    value: impl Fn(&CameraKey) -> [f32; N],
) -> Channel<N> {
    Channel {
        interpolation: Interpolation::Linear,
        times: keys.iter().map(|key| key.time).collect(),
        values: keys.iter().map(value).collect(),
    }
}

impl CameraMotion {
    pub fn from_keys(keys: &[CameraKey]) -> Result<Self> {
        (!keys.is_empty()
            && keys.len() <= 100_000
            && keys.iter().all(|key| {
                key.time.is_finite()
                    && key.time >= 0.
                    && key
                        .position
                        .iter()
                        .chain(&key.target)
                        .chain(&key.orientation)
                        .all(|v| v.is_finite())
                    && (glam::Quat::from_array(key.orientation).length_squared() - 1.).abs() < 0.001
            })
            && keys.windows(2).all(|pair| pair[0].time < pair[1].time))
        .require("invalid source camera trajectory")?;
        let orientation = |key: &CameraKey| {
            (basis() * glam::Quat::from_array(key.orientation))
                .normalize()
                .to_array()
        };
        let track = |bone, translation, rotation| {
            let node = NodeTrack {
                translation: Some(translation),
                rotation,
                ..Default::default()
            };
            Track::single(bone, node)
        };
        let eye = track(
            0,
            linear(keys, |k| to_gltf(k.position)),
            Some(linear(keys, orientation)),
        );
        let target = track(1, linear(keys, |k| to_gltf(k.target)), None);
        Self::checked(Motion {
            duration_frames: keys.last().unwrap().time,
            tracks: vec![eye, target],
        })
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut motion = self.0.clone();
        retime(&mut motion.tracks, |time| time / FRAME_HZ, |d| d * FRAME_HZ);
        motion.encode_nodes(&Skeleton::roots(NAMES))
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut motion = Motion::decode_world_nodes(bytes, &NAMES.map(String::from))?;
        motion.duration_frames = seconds_to_frames(motion.duration_frames / FRAME_HZ);
        retime(&mut motion.tracks, seconds_to_frames, |d| d / FRAME_HZ);
        Self::checked(motion)
    }

    fn checked(motion: Motion) -> Result<Self> {
        let camera = Self(motion);
        camera.validate()?;
        Ok(camera)
    }

    pub fn duration_frames(&self) -> f32 {
        self.0.duration_frames
    }

    pub fn validate(&self) -> Result<()> {
        (self.duration_frames().is_finite() && self.duration_frames() >= 0.)
            .require("invalid camera duration")?;
        self.0
            .tracks
            .iter()
            .map(|track| track.bone)
            .eq(0..2)
            .require("camera needs position and target trajectories")?;
        for track in &self.0.tracks {
            (!track.nodes.is_empty()).require("empty camera transform chain")?;
            for node in &track.nodes {
                node.validate()?;
            }
        }
        Ok(())
    }

    pub fn sample(&self, frame: f32) -> Result<CameraKey> {
        frame.is_finite().require("invalid camera time")?;
        let matrix = |track: &Track| -> Result<glam::Mat4> {
            let matrix = track
                .sample_matrix_at(frame.clamp(0., self.duration_frames()), track.nodes[0].bind)?;
            Ok(glam::Mat4::from_cols_array_2d(&matrix))
        };
        let point = |matrix: glam::Mat4| -> Result<[f32; 3]> {
            let result = from_gltf(matrix.w_axis.truncate().to_array());
            result
                .iter()
                .all(|v| v.is_finite())
                .require("invalid camera position")?;
            Ok(result)
        };
        let eye = matrix(&self.0.tracks[0])?;
        let (_, rotation, _) = eye.to_scale_rotation_translation();
        let orientation = (basis().conjugate() * rotation).normalize();
        orientation
            .is_finite()
            .require("invalid camera orientation")?;
        Ok(CameraKey {
            time: frame,
            position: point(eye)?,
            target: point(matrix(&self.0.tracks[1])?)?,
            orientation: orientation.to_array(),
        })
    }
}

#[cfg(test)]
mod tests;
