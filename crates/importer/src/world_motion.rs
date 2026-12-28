//! Bind native skeletal curves to a model and bake them into glTF motion.
use crate::dol;
use anyhow::{Context, Result, ensure};
use resonance_content::animation::{
    Bone, Channel, FRAME_HZ, Interpolation, Motion, NodeTrack, Skeleton, Track, Transform,
};
use std::collections::BTreeSet;

/// Native actor packages may store a motion directly or in a compressed entry.
pub(crate) fn expand(native: &[u8]) -> Result<Vec<u8>> {
    if dol::u32(native, 0)? == 0x007b_7960 {
        Ok(native.to_vec())
    } else {
        crate::compression::decode(native)
    }
}

fn float(bytes: &[u8], at: usize) -> Result<f32> {
    Ok(f32::from_bits(dol::u32(bytes, at)?))
}

fn values<const N: usize>(bytes: &[u8], at: usize, width: usize, scale: f32) -> Result<[f32; N]> {
    let mut output = [0.; N];
    for (index, value) in output.iter_mut().enumerate() {
        *value = if width == 4 {
            float(bytes, at + index * width)?
        } else {
            f32::from(dol::signed(bytes, at + index * width)?)
        } * scale;
        ensure!(value.is_finite(), "nonfinite motion value");
    }
    Ok(output)
}

struct Curve<const N: usize> {
    value: Vec<[f32; N]>,
    incoming: Vec<[f32; N]>,
    outgoing: Vec<[f32; N]>,
    ease: Vec<[f32; 2]>,
    mode: u8,
}

// A key stores scale, rotation and translation consecutively, with a
// separate pointer to the controls. Absent channels take no space.
struct TrackKeys<'a> {
    bytes: &'a [u8],
    keys: &'a [usize],
    value_offset: usize,
    tangent_offset: usize,
}

impl TrackKeys<'_> {
    fn curve<const N: usize>(
        &mut self,
        present: bool,
        mode: u8,
        width: usize,
        scale: f32,
    ) -> Result<Option<Curve<N>>> {
        if !present {
            return Ok(None);
        }
        // Quaternion curves use modes 4/5 for controls and easing, vectors use 2/3.
        let (controls, eased) = if N == 4 {
            (matches!(mode, 4 | 5), mode == 5)
        } else {
            (mode >= 2, mode == 3)
        };
        let mut result = Curve {
            value: Vec::new(),
            incoming: Vec::new(),
            outgoing: Vec::new(),
            ease: Vec::new(),
            mode,
        };
        let bytes = self.bytes;
        let size = N * width;
        for &key in self.keys {
            let source = dol::u32(bytes, key + 4)? as usize;
            let control_at = dol::u32(bytes, key + 8)? as usize;
            ensure!(source != 0, "missing native motion key");
            result
                .value
                .push(values(bytes, source + self.value_offset, width, scale)?);
            if controls {
                ensure!(control_at != 0, "missing native motion controls");
                let at = control_at + self.tangent_offset;
                result.incoming.push(values(bytes, at, width, scale)?);
                result
                    .outgoing
                    .push(values(bytes, at + size, width, scale)?);
                if eased {
                    result
                        .ease
                        .push(values(bytes, at + 2 * size, 2, 1. / 16384.)?);
                }
            }
        }
        self.value_offset += size;
        if controls {
            self.tangent_offset += 2 * size + usize::from(eased) * 4;
        }
        Ok(Some(result))
    }
}

struct SourceTrack {
    node: u16,
    bone: Option<usize>,
    duration: f32,
    times: Vec<f32>,
    scale: Option<Curve<3>>,
    rotation: Option<Curve<4>>,
    translation: Option<Curve<3>>,
}

/// Native curves and their source labels shared by the outputs for one motion.
struct Decoded {
    names: Vec<String>,
    duration: f32,
    tracks: Vec<SourceTrack>,
}

impl Decoded {
    fn read(bytes: &[u8], bindings: &[(u16, String)]) -> Result<Self> {
        let track_count = usize::from(dol::u16(bytes, 12)?);
        ensure!(
            dol::u32(bytes, 0)? == 0x007b_7960
                && dol::u32(bytes, 4)? == 24
                && dol::u16(bytes, 10)? == 1
                && (1..=512).contains(&track_count),
            "unsupported animation header: magic={:#x}, header={}, kind={}, tracks={track_count}",
            dol::u32(bytes, 0)?,
            dol::u32(bytes, 4)?,
            dol::u16(bytes, 10)?
        );
        ensure!(
            dol::u32(bytes, 28)? == 36
                && usize::from(dol::u16(bytes, 32)?) == track_count
                && dol::u16(bytes, 34)? == 0,
            "unsupported animation descriptor"
        );
        let rows = bytes
            .get(36..36 + track_count * 16)
            .context("truncated animation track table")?;
        // Some banks advertise truncated or unrelated labels. In that case
        // the receiver falls back to numeric IDs for the entire motion.
        let mut names = source_names(bytes).unwrap_or_default();
        if !names
            .iter()
            .any(|name| bindings.iter().any(|(_, model)| model == name))
        {
            names.clear();
        }
        let mut tracks = Vec::with_capacity(track_count);
        let mut duration = 0_f32;
        for (index, row) in rows.as_chunks::<16>().0.iter().enumerate() {
            let count = usize::from(dol::u16(row, 8)?);
            let table = dol::u32(row, 4)? as usize;
            let format = row[12];
            let flags = row[13];
            let period = float(row, 0)?;
            duration = duration.max(period);
            let mode = row[14];
            let has_rotation = flags & 8 != 0;
            let rotation_mode = mode >> 4;
            let scale_mode = (mode >> 2) & 3;
            let translation_mode = mode & 3;
            ensure!(
                period.is_finite()
                    && period > 0.
                    && count >= 1
                    && (if has_rotation {
                        matches!(rotation_mode, 0 | 4 | 5 | 6)
                    } else {
                        rotation_mode == 0
                    })
                    && row[15] == 1
                    && flags & !0x0b == 0
                    && flags & 0x0b != 0
                    && matches!(format >> 4, 3 | 4),
                "unsupported animation track {index}"
            );
            let width = if format >> 4 == 4 { 4 } else { 2 };
            let scale = if width == 4 {
                1.
            } else {
                2_f32.powi(-i32::from(format & 15))
            };
            let keys = (0..count).map(|key| table + key * 12).collect::<Vec<_>>();
            let times = keys
                .iter()
                .map(|&key| float(bytes, key))
                .collect::<Result<Vec<_>>>()?;
            ensure!(
                times.first() == Some(&0.)
                    && times.last().is_some_and(|&last| last <= period)
                    && times.windows(2).all(|pair| pair[0] <= pair[1]),
                "invalid animation key times"
            );
            let mut reader = TrackKeys {
                bytes,
                keys: &keys,
                value_offset: 0,
                tangent_offset: 0,
            };
            let node = dol::u16(row, 10)?;
            let bone = bindings
                .iter()
                .position(|(id, model)| match names.get(index) {
                    Some(name) => model == name,
                    None => *id == node,
                });
            tracks.push(SourceTrack {
                node,
                bone,
                duration: period,
                times,
                scale: reader.curve(flags & 2 != 0, scale_mode, width, scale)?,
                rotation: reader.curve(has_rotation, rotation_mode, 2, 1. / 16384.)?,
                translation: reader.curve(flags & 1 != 0, translation_mode, width, scale)?,
            });
        }
        Ok(Self {
            names,
            duration,
            tracks,
        })
    }
}

fn vector(curve: &Curve<3>, a: usize, b: usize, t: f32) -> [f32; 3] {
    let t = eased_time(curve, a, b, t);
    if curve.mode == 0 {
        return curve.value[a];
    }
    if curve.mode == 1 {
        return interpolate(curve.value[a], curve.value[b], t);
    }
    if curve.mode == 3 {
        let t2 = t * t;
        let t3 = t2 * t;
        return std::array::from_fn(|axis| {
            curve.value[a][axis] * (2. * t3 - 3. * t2 + 1.)
                + curve.value[b][axis] * (3. * t2 - 2. * t3)
                + curve.outgoing[a][axis] * (t3 - 2. * t2 + t)
                + curve.incoming[b][axis] * (t3 - t2)
        });
    }
    let u = 1. - t;
    std::array::from_fn(|axis| {
        let av = curve.value[a][axis];
        let bv = curve.value[b][axis];
        av * (u * u * u)
            + (av + curve.outgoing[a][axis]) * (3. * u * u * t)
            + (bv + curve.incoming[b][axis]) * (3. * u * t * t)
            + bv * (t * t * t)
    })
}

fn spherical(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let dot = a
        .iter()
        .zip(b)
        .map(|(a, b)| a * b)
        .sum::<f32>()
        .clamp(-1., 1.);
    if 1. + dot <= 0.000001 {
        let other = [-b[1], b[0], -b[3], b[2]];
        let angle = std::f32::consts::FRAC_PI_2 * t;
        return std::array::from_fn(|i| a[i] * angle.cos() + other[i] * angle.sin());
    }
    if 1. - dot <= 0.000001 {
        return std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
    }
    let angle = dot.acos();
    std::array::from_fn(|i| {
        (a[i] * ((1. - t) * angle).sin() + b[i] * (t * angle).sin()) / angle.sin()
    })
}

fn eased_time<const N: usize>(curve: &Curve<N>, a: usize, b: usize, t: f32) -> f32 {
    if curve.ease.is_empty() || t == 0. || t == 1. {
        return t;
    }
    let mut first = curve.ease[a][1];
    let mut second = curve.ease[b][0];
    let total = first + second;
    if total == 0. {
        return t;
    }
    let inverse = 1. / total;
    if total > 1. {
        first *= inverse;
        second *= inverse;
    }
    let shape = 0.5 - inverse;
    if t < first {
        t * (t * (shape / first))
    } else if t < 1. - second {
        shape * (2. * t - first)
    } else {
        let rest = 1. - t;
        1. - rest * (rest * (shape / second))
    }
}

fn squad(curve: &Curve<4>, a: usize, b: usize, t: f32) -> [f32; 4] {
    let t = eased_time(curve, a, b, t).clamp(0., 1.);
    if curve.mode == 0 {
        return curve.value[a];
    }
    if curve.mode == 6 {
        return interpolate(curve.value[a], curve.value[b], t);
    }
    let q = spherical(
        spherical(curve.value[a], curve.value[b], t),
        spherical(curve.outgoing[a], curve.incoming[b], t),
        2. * t * (1. - t),
    );
    let length = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    q.map(|v| v / length)
}

fn interpolate<const N: usize>(a: [f32; N], b: [f32; N], t: f32) -> [f32; N] {
    if N == 4 {
        let a = glam::Quat::from_xyzw(a[0], a[1], a[2], a[3]);
        let b = glam::Quat::from_xyzw(b[0], b[1], b[2], b[3]);
        let q = a.slerp(b, t).normalize().to_array();
        std::array::from_fn(|i| q[i])
    } else {
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
    }
}

type Key<const N: usize> = (f32, [f32; N]);

fn error<const N: usize>((time, actual): Key<N>, (a, av): Key<N>, (b, bv): Key<N>) -> f32 {
    let mut predicted = interpolate(av, bv, (time - a) / (b - a));
    // Opposite signs describe the same rotation.
    if N == 4
        && actual
            .iter()
            .zip(predicted)
            .map(|(x, y)| x * y)
            .sum::<f32>()
            < 0.
    {
        predicted = predicted.map(|value| -value);
    }
    let tolerance = if N == 4 { 0.00001 } else { 0.0005 };
    actual
        .iter()
        .zip(predicted)
        .map(|(x, y)| (x - y).abs() / tolerance)
        .fold(0., f32::max)
}

fn subdivide<const N: usize>(
    a: Key<N>,
    b: Key<N>,
    sample: &impl Fn(f32) -> [f32; N],
    keys: &mut Vec<Key<N>>,
    depth: u8,
) -> Result<()> {
    ensure!(keys.len() < 100_000, "portal motion has too many keys");
    let span = b.0 - a.0;
    let mid = a.0 + span * 0.5;
    // Bound pathological native discontinuities while resolving each frame
    // sixteen times more finely than ordinary playback.
    let can_split = mid != a.0 && mid != b.0 && span > 1. / (FRAME_HZ * 16.);
    let needs_split = || {
        span > 1. / FRAME_HZ
            || [0.25, 0.5, 0.75].into_iter().any(|t| {
                let time = a.0 + span * t;
                error((time, sample(time)), a, b) > 0.5
            })
    };
    if can_split && needs_split() {
        ensure!(depth < 40, "portal curve exceeds float precision");
        let center = (mid, sample(mid));
        subdivide(a, center, sample, keys, depth + 1)?;
        subdivide(center, b, sample, keys, depth + 1)?;
    } else {
        keys.push(b);
    }
    Ok(())
}

// The first key is already present. Append each surviving endpoint in order.
fn reduce<const N: usize>(keys: &[Key<N>], channel: &mut Channel<N>) {
    let last = keys.len() - 1;
    if let Some((worst, distance)) = (1..last)
        .map(|i| (i, error(keys[i], keys[0], keys[last])))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        && distance > 0.5
    {
        reduce(&keys[..=worst], channel);
        reduce(&keys[worst..], channel);
    } else if last != 0 {
        channel.times.push(keys[last].0);
        channel.values.push(keys[last].1);
    }
}

fn sample_source<const N: usize>(
    source: &SourceTrack,
    frame: f32,
    value: impl Fn(usize, usize, f32) -> [f32; N],
) -> [f32; N] {
    let frame = frame.min(source.duration);
    let last = *source.times.last().unwrap();
    if frame >= last && last < source.duration {
        let t = ((frame - last) / (source.duration - last)).clamp(0., 1.);
        return value(source.times.len() - 1, 0, t);
    }
    let a = source
        .times
        .partition_point(|&time| time <= frame)
        .saturating_sub(1);
    let b = (a + 1).min(source.times.len() - 1);
    if a == b {
        return value(a, a, 0.);
    }
    let t = ((frame - source.times[a]) / (source.times[b] - source.times[a])).clamp(0., 1.);
    value(a, b, t)
}

fn bake<const N: usize>(
    source: &SourceTrack,
    half_frame_times: Option<&[f32]>,
    value: impl Fn(usize, usize, f32) -> [f32; N],
) -> Result<Channel<N>> {
    let sample_frame = |frame| sample_source(source, frame, &value);
    if let Some(times) = half_frame_times {
        return Ok(Channel {
            interpolation: Interpolation::Linear,
            times: times.to_vec(),
            values: (0..times.len())
                .map(|age| sample_frame(age as f32 * 0.5))
                .collect(),
        });
    }
    let sample = |seconds: f32| sample_frame(seconds * FRAME_HZ);
    let mut keys = vec![(0., sample(0.))];
    // Native tracks may repeat a timestamp to author a discontinuity. glTF
    // cannot store duplicate input times, so preserve both sides at adjacent
    // representable times instead of dropping either key.
    let end = source.duration / FRAME_HZ;
    let mut boundaries = source
        .times
        .iter()
        .map(|time| time / FRAME_HZ)
        .collect::<Vec<_>>();
    boundaries.push(end);
    for pair in source.times.windows(2).filter(|pair| pair[0] == pair[1]) {
        let at = pair[0] / FRAME_HZ;
        if at > 0. {
            boundaries.push(at.next_down());
        }
        if at < end {
            boundaries.push(at.next_up());
        }
    }
    boundaries.sort_by(f32::total_cmp);
    boundaries.dedup();
    for pair in boundaries.windows(2) {
        let a = (pair[0], keys.last().unwrap().1);
        let b = (pair[1], sample(pair[1]));
        subdivide(a, b, &sample, &mut keys, 0)?;
    }
    let mut channel = Channel {
        interpolation: Interpolation::Linear,
        times: vec![keys[0].0],
        values: vec![keys[0].1],
    };
    reduce(&keys, &mut channel);
    Ok(channel)
}

impl SourceTrack {
    fn bake(
        &self,
        skeleton: &Skeleton,
        bone: usize,
        half_frame_times: Option<&[f32]>,
    ) -> Result<Track> {
        let bind = skeleton
            .bones
            .get(bone)
            .context("motion joint exceeds model")?
            .bind;
        let mut node = NodeTrack::new(bind);
        let bake_vector = |curve| bake(self, half_frame_times, |a, b, t| vector(curve, a, b, t));
        node.scale = self.scale.as_ref().map(bake_vector).transpose()?;
        if let Some(curve) = &self.rotation {
            node.rotation = Some(bake(self, half_frame_times, |a, b, t| {
                squad(curve, a, b, t)
            })?);
        }
        node.translation = self.translation.as_ref().map(bake_vector).transpose()?;
        Ok(Track {
            bone: bone as u16,
            nodes: vec![node.into()],
        })
    }
}

/// Bake native half-frame attachment positions for collision. Visual glTF
/// motion is approximated within a bounded tolerance, but collision samples
/// can use the same source curves directly while the native member is here.
pub(crate) fn sample_bound_points(
    bytes: &[u8],
    skeleton: &Skeleton,
    bindings: &[(u16, String)],
    bones: &[u16],
    lifetime: u32,
) -> Result<Vec<Vec<[f32; 3]>>> {
    let motion = Decoded::read(bytes, bindings)?;
    let duration = motion.duration;
    ensure!(
        bindings.len() == skeleton.bones.len(),
        "native motion rig differs from model"
    );
    let final_age = lifetime.min((duration * 2.).ceil() as u32);
    let times = (0..=final_age)
        .map(|age| age as f32 * 0.5 / FRAME_HZ)
        .collect::<Vec<_>>();
    let tracks = motion
        .tracks
        .iter()
        .filter_map(|track| {
            track
                .bone
                .map(|bone| track.bake(skeleton, bone, Some(&times)))
        })
        .collect::<Result<Vec<_>>>()?;
    let motion = Motion {
        duration_frames: duration,
        tracks,
    };
    (0..=final_age)
        .map(|age| {
            let frame = (age as f32 * 0.5).min(duration);
            bones
                .iter()
                .map(|&bone| skeleton.sample_point(&motion, frame, bone, [0.; 3]))
                .collect()
        })
        .collect()
}

fn unbound_bone(name: String) -> Bone {
    Bone {
        name,
        shadow_bounds: false,
        parent: None,
        parent_transform: None,
        bind: Transform::default(),
    }
}

/// Original joint labels in track order, if the motion has a name table.
pub fn source_names(bytes: &[u8]) -> Result<Vec<String>> {
    track_names(bytes, |label| Ok(label.escape_ascii().to_string()))
}

pub(crate) fn track_names(
    bytes: &[u8],
    decode: impl Fn(&[u8]) -> Result<String>,
) -> Result<Vec<String>> {
    let count = usize::from(dol::u16(bytes, 12)?);
    let mut names = Vec::new();
    let mut cursor = dol::u32(bytes, 20)? as usize;
    if cursor != 0 && dol::u32(bytes, 16)? != 0 {
        for _ in 0..count {
            let tail = bytes
                .get(cursor..)
                .context("animation name table exceeds source")?;
            let end = tail
                .iter()
                .position(|&byte| byte == 0)
                .context("unterminated animation joint name")?;
            names.push(decode(&tail[..end])?);
            cursor += end + 1;
        }
    }
    Ok(names)
}

pub(crate) fn encode_bound(
    bytes: &[u8],
    model_glb: &[u8],
    bindings: &[(u16, String)],
) -> Result<Vec<u8>> {
    let mut skeleton = Skeleton::from_glb(model_glb)?;
    bind(bytes, &mut skeleton, bindings)?.encode(&skeleton)
}

/// Bind every native track. Joints absent from this body become additional
/// named GLB nodes, so only clips with the same resulting rig can share a bank.
pub fn bind(bytes: &[u8], skeleton: &mut Skeleton, bindings: &[(u16, String)]) -> Result<Motion> {
    ensure!(
        bindings.len() == skeleton.bones.len(),
        "native model and GLB bone counts differ"
    );
    let motion = Decoded::read(bytes, bindings)?;
    let readable = crate::world_gpl::animation_target_bindings(
        motion
            .tracks
            .iter()
            .zip(motion.names)
            .map(|(track, name)| (track.node, name))
            .collect(),
    );
    let mut used = skeleton
        .bones
        .iter()
        .map(|bone| bone.name.clone())
        .collect::<BTreeSet<_>>();
    let mut bound = BTreeSet::new();
    let mut tracks = Vec::with_capacity(motion.tracks.len());
    for (index, track) in motion.tracks.iter().enumerate() {
        // The native receiver uses the first track for each actual target.
        // Keep later tracks as separate editable nodes without replacing it.
        if let Some(bone) = track.bone
            && bound.insert(skeleton.bones[bone].name.clone())
        {
            tracks.push(track.bake(skeleton, bone, None)?);
            continue;
        }
        let base = track
            .bone
            .map(|bone| skeleton.bones[bone].name.clone())
            .or_else(|| readable.get(index).map(|(_, name)| name.clone()))
            .unwrap_or_else(|| format!("joint-{}", track.node));
        let mut name = base.clone();
        if !used.insert(name.clone()) {
            name = format!("{base}-source-{}", track.node);
            for suffix in 2.. {
                if used.insert(name.clone()) {
                    break;
                }
                name = format!("{base}-source-{}-{suffix}", track.node);
            }
        }
        let bone = skeleton.bones.len();
        skeleton.bones.push(unbound_bone(name));
        tracks.push(track.bake(skeleton, bone, None)?);
    }
    Ok(Motion {
        duration_frames: motion.duration,
        tracks,
    })
}
