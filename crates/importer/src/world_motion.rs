//! Bind native skeletal curves to a model and bake them into glTF motion.
use crate::prelude::*;
use resonance_content::animation::{
    Bone, Channel, FRAME_HZ, Interpolation, Motion, NodeTrack, Skeleton, Track, Transform,
};

const MAGIC: u32 = 0x007b_7960;

/// Native actor packages may store a motion directly or in a compressed entry.
pub(crate) fn expand(native: &[u8]) -> Result<Vec<u8>> {
    if dol::u32(native, 0)? == MAGIC {
        Ok(native.to_vec())
    } else {
        crate::compression::decode(native)
    }
}

fn values<const N: usize>(bytes: &[u8], at: usize, width: usize, scale: f32) -> Result<[f32; N]> {
    read_array(|index| {
        let offset = at + index * width;
        let value = if width == 4 {
            f32::from_bits(dol::u32(bytes, offset)?)
        } else {
            f32::from(dol::signed(bytes, offset)?)
        } * scale;
        ensure!(value.is_finite(), "nonfinite motion value");
        Ok(value)
    })
}

#[derive(Default)]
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
    keys: Vec<(usize, usize)>,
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
            mode,
            ..Default::default()
        };
        let bytes = self.bytes;
        let size = N * width;
        for &(source, control_at) in &self.keys {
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
    duration: f32,
    times: Vec<f32>,
    scale: Option<Curve<3>>,
    rotation: Option<Curve<4>>,
    translation: Option<Curve<3>>,
}

/// Native curves and their source labels shared by the outputs for one motion.
pub(crate) struct Decoded {
    names: Vec<String>,
    pose_names: Vec<String>,
    duration: f32,
    tracks: Vec<SourceTrack>,
}

impl Decoded {
    // Retained Steam records reverse only the directories. All vertex values
    // and tangents still use the original big-endian curve format.
    pub fn retained(input: &[u8]) -> Result<Self> {
        let unpacked;
        let bytes =
            if input.starts_with(&MAGIC.to_le_bytes()) || input.starts_with(&MAGIC.to_be_bytes()) {
                input
            } else {
                unpacked = crate::compression::decode(input)?;
                &unpacked
            };
        Self::decode(bytes, bytes.starts_with(&MAGIC.to_le_bytes()))
    }

    pub fn read(bytes: &[u8]) -> Result<Self> {
        Self::decode(bytes, false)
    }

    fn decode(bytes: &[u8], retained: bool) -> Result<Self> {
        let word = if retained { le::word } else { dol::u32 };
        let half = if retained { le::half } else { dol::u16 };
        let track_count = usize::from(half(bytes, 12)?);
        let magic = word(bytes, 0)?;
        let header = word(bytes, 4)?;
        let kind = half(bytes, 10)?;
        requirements! {
            "unsupported animation header: magic={magic:#x}, header={header}, kind={kind}, tracks={track_count}" =>
                magic == MAGIC, header == 24, kind == 1, (1..=512).contains(&track_count);
            "unsupported animation descriptor" =>
                word(bytes, 28)? == 36, usize::from(half(bytes, 32)?) == track_count, half(bytes, 34)? == 0;
        }
        let first_key = 36 + track_count * 16;
        let rows = lookup!(bytes[36..first_key] => "truncated animation track table")?;
        let key_end = first_key + usize::from(half(bytes, 14)?) * 12;
        if retained {
            // Validate all key records, including unreferenced ones.
            let table =
                lookup!(bytes[first_key..key_end] => "retained motion tables exceed source")?;
            for row in table.as_chunks::<12>().0 {
                for at in [4, 8] {
                    let pointer = word(row, at)? as usize;
                    ensure!(
                        pointer == 0 || (key_end..bytes.len()).contains(&pointer),
                        "retained key overlaps tables or exceeds source"
                    );
                }
            }
        }

        // Invalid name directories select numeric IDs for the entire clip.
        // Curve matching uses the original escaped bytes. Pose labels are Shift JIS.
        let mut at = word(bytes, 20)? as usize;
        let mut labels = Vec::new();
        if at != 0 && word(bytes, 16)? != 0 {
            labels = read_rows(0..track_count, |_| {
                let tail = lookup!(bytes[at..] => "animation name table exceeds source")?;
                let name = terminated(tail, "unterminated animation joint name")?;
                at += name.len() + 1;
                Ok(name)
            })
            .unwrap_or_default();
        }
        let names = map_rows(&labels, |name| name.escape_ascii().to_string());
        let pose_names = labels
            .iter()
            .map(|name| {
                encoding_rs::SHIFT_JIS
                    .decode_without_bom_handling_and_without_replacement(name)
                    .map(|name| name.into_owned())
            })
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();

        let mut tracks = Vec::with_capacity(track_count);
        let mut duration = 0_f32;
        for (index, row) in rows.as_chunks::<16>().0.iter().enumerate() {
            let period = f32::from_bits(word(row, 0)?);
            let table = word(row, 4)? as usize;
            let count = usize::from(half(row, 8)?);
            let node = half(row, 10)?;
            let [format, flags, mode] = [row[12], row[13], row[14]];
            if retained {
                requirements!("retained track exceeds key table" =>
                    table >= first_key, (table - first_key).is_multiple_of(12),
                    table.checked_add(count * 12).is_some_and(|end| end <= key_end));
            }
            duration = duration.max(period);
            let has_rotation = flags & 8 != 0;
            let rotation_mode = mode >> 4;
            let scale_mode = (mode >> 2) & 3;
            let translation_mode = mode & 3;
            requirements!("unsupported animation track {index}" =>
                period.is_finite(), period > 0.,
                count >= 1,
                (if has_rotation {
                    matches!(rotation_mode, 0 | 4 | 5 | 6)
                } else {
                    rotation_mode == 0
                }),
                row[15] == 1,
                flags & !0x0b == 0, flags & 0x0b != 0,
                matches!(format >> 4, 3 | 4)
            );
            let width = if format >> 4 == 4 { 4 } else { 2 };
            let scale = if width == 4 {
                1.
            } else {
                2_f32.powi(-i32::from(format & 15))
            };
            // All three channels share these pointers. Decode each key once,
            // then advance the component offsets as channels are admitted.
            let (times, keys): (Vec<_>, Vec<_>) = read_table(0..count, |i| {
                let at = table + i * 12;
                let time = f32::from_bits(word(bytes, at)?);
                Ok((
                    time,
                    (word(bytes, at + 4)? as usize, word(bytes, at + 8)? as usize),
                ))
            })?;
            requirements!("invalid animation key times" =>
                times.first() == Some(&0.), times.last().is_some_and(|&last| last <= period),
                times.windows(2).all(|pair| pair[0] <= pair[1])
            );
            let mut reader = TrackKeys {
                bytes,
                keys,
                value_offset: 0,
                tangent_offset: 0,
            };
            tracks.push(SourceTrack {
                node,
                duration: period,
                times,
                scale: reader.curve(flags & 2 != 0, scale_mode, width, scale)?,
                rotation: reader.curve(has_rotation, rotation_mode, 2, 1. / 16384.)?,
                translation: reader.curve(flags & 1 != 0, translation_mode, width, scale)?,
            });
        }
        Ok(Self {
            names,
            pose_names,
            duration,
            tracks,
        })
    }

    fn targets<'a>(
        &'a self,
        bindings: &'a [(u16, String)],
        labels: &'a [String],
    ) -> impl Iterator<Item = (&'a SourceTrack, Option<usize>, Option<&'a String>)> {
        // A bank can advertise unrelated labels. Use names only when the
        // receiver recognizes one. Unmatched nodes remain editable in GLB.
        let by_name = labels
            .iter()
            .any(|name| bindings.iter().any(|(_, joint)| joint == name));
        self.tracks.iter().enumerate().map(move |(i, track)| {
            let name = if by_name { labels.get(i) } else { None };
            let target = bindings.iter().position(|(id, joint)| match name {
                Some(name) => name == joint,
                None => *id == track.node,
            });
            (track, target, name)
        })
    }

    pub fn pose_chains(
        &self,
        bindings: &[(u16, String)],
        friendly: &[String],
        dynamics: &resonance_content::secondary_motion::Definition,
    ) -> Vec<String> {
        let animated = self
            .targets(bindings, &self.pose_names)
            .filter(|(track, _, _)| track.times.len() > 2)
            .filter_map(|(_, index, _)| friendly.get(index?).map(String::as_str))
            .collect();
        let mut selected = dynamics.animated_chains(&animated);
        selected.sort();
        selected
    }

    pub fn first_target(&self) -> usize {
        usize::from(self.tracks[0].node)
    }

    pub fn bind_retained(
        &self,
        skeleton: &mut Skeleton,
        names: &[String],
        dynamics: &resonance_content::secondary_motion::Definition,
    ) -> Result<(Motion, Vec<String>)> {
        // Steam uppercases the rig labels while retained motions keep their
        // original case. A different skeleton order makes numeric fallback
        // unsafe on named clips (e.g. a Desian Mage wrist would drive an ear).
        // Restore only unambiguous spellings for both pose and curve binding.
        let labels = &self.names;
        let bindings = read_rows(names.iter().enumerate(), |(id, name)| {
            let mut matches = labels
                .iter()
                .filter(|label| name.eq_ignore_ascii_case(label));
            let source = match matches.next() {
                Some(label)
                    if matches.all(|other| other == label)
                        && names
                            .iter()
                            .filter(|n| n.eq_ignore_ascii_case(name))
                            .count()
                            == 1 =>
                {
                    label
                }
                _ => name,
            };
            Ok((u16::try_from(id)?, source.clone()))
        })?;

        let friendly = map_rows(&skeleton.bones, |b| b.name.clone());
        let chains = self.pose_chains(&bindings, &friendly, dynamics);
        Ok((self.bind(skeleton, &bindings)?, chains))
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

fn dot<const N: usize>(a: [f32; N], b: [f32; N]) -> f32 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}

fn spherical(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let dot = dot(a, b).clamp(-1., 1.);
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
    if N == 4 && dot(actual, predicted) < 0. {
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
            values: map_rows(0..times.len(), |age| sample_frame(age as f32 * 0.5)),
        });
    }
    let sample = |seconds: f32| sample_frame(seconds * FRAME_HZ);
    let mut keys = vec![(0., sample(0.))];
    // Native tracks may repeat a timestamp to author a discontinuity. glTF
    // cannot store duplicate input times, so preserve both sides at adjacent
    // representable times instead of dropping either key.
    let end = source.duration / FRAME_HZ;
    let mut boundaries = map_rows(&source.times, |time| time / FRAME_HZ);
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
    let motion = Decoded::read(bytes)?;
    let duration = motion.duration;
    requirements!("native motion rig differs from model" => bindings.len() == skeleton.bones.len());
    let final_age = lifetime.min((duration * 2.).ceil() as u32);
    let times = map_rows(0..=final_age, |age| age as f32 * 0.5 / FRAME_HZ);
    let tracks = read_rows(
        motion
            .targets(bindings, &motion.names)
            .filter_map(|(track, bone, _)| Some((track, bone?))),
        |(track, bone)| track.bake(skeleton, bone, Some(&times)),
    )?;
    let motion = Motion {
        duration_frames: duration,
        tracks,
    };
    read_rows(0..=final_age, |age| {
        let frame = (age as f32 * 0.5).min(duration);
        read_rows(bones, |&bone| {
            skeleton.sample_point(&motion, frame, bone, [0.; 3])
        })
    })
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

pub(crate) fn encode_bound(
    bytes: &[u8],
    model_glb: &[u8],
    bindings: &[(u16, String)],
) -> Result<Vec<u8>> {
    let mut skeleton = Skeleton::from_glb(model_glb)?;
    Decoded::read(bytes)?
        .bind(&mut skeleton, bindings)?
        .encode(&skeleton)
}

impl Decoded {
    /// Bind every native track. Joints absent from this body become additional
    /// named GLB nodes, so only clips with the same resulting rig can share a bank.
    pub fn bind(&self, skeleton: &mut Skeleton, bindings: &[(u16, String)]) -> Result<Motion> {
        requirements!("native model and GLB bone counts differ" =>
            bindings.len() == skeleton.bones.len()
        );
        let targets: Vec<_> = self.targets(bindings, &self.names).collect();
        let readable = crate::world_gpl::animation_target_bindings(
            targets
                .iter()
                .filter_map(|(track, _, name)| Some((track.node, name.cloned()?)))
                .collect(),
        );
        let mut used = skeleton
            .bones
            .iter()
            .map(|bone| bone.name.clone())
            .collect::<BTreeSet<_>>();
        let mut bound = BTreeSet::new();
        let mut tracks = Vec::with_capacity(targets.len());
        for (index, (track, bone, _)) in targets.into_iter().enumerate() {
            // The native receiver uses the first track for each actual target.
            // Keep later tracks as separate editable nodes without replacing it.
            if let Some(bone) = bone
                && bound.insert(skeleton.bones[bone].name.clone())
            {
                tracks.push(track.bake(skeleton, bone, None)?);
                continue;
            }
            let base = bone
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
            duration_frames: self.duration,
            tracks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::animation::Transform;
    use serde_json::json;
    #[test]
    fn mixed_records_keep_gc_values_and_bind_to_the_current_glb() -> Result<()> {
        let mut bytes = native_row!(88; 0 => 0x007b7960u32, 4 => 24u32,
            10 => 1u16, 12 => 1u16, 14 => 2u16, 28 => 36u32, 32 => 1u16,
            36 => 10f32, 40 => 52u32, 44 => 2u16, 56 => 76u32, 64 => 10f32, 68 => 76u32);
        bytes[48..52].copy_from_slice(&[0x40, 1, 1, 1]);
        for (at, value) in [(76, 3f32), (80, 4.), (84, 5.)] {
            bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
        let mesh = resonance_formats::gltf::pack_glb(
            &json!({"asset":{"version":"2.0"}, "nodes":[{"name":"root","extras":{"resonance_bone":0}}],"scene":0,"scenes":[{"nodes":[0]}]}),
            &[],
        )?;
        // The two native record layouts must bake the same motion and
        // share the big-endian payload unchanged.
        let mut disc = bytes;
        for at in [0, 4, 28, 36, 40, 56, 64, 68] {
            disc[at..at + 4].reverse();
        }
        for at in [10, 12, 14, 32, 44] {
            disc[at..at + 2].reverse();
        }
        let convert = |source: &[u8]| -> Result<Vec<u8>> {
            let mut skeleton = Skeleton::from_glb(&mesh)?;
            let (motion, _) = Decoded::retained(source)?.bind_retained(
                &mut skeleton,
                &["root".into()],
                &Default::default(),
            )?;
            motion.encode(&skeleton)
        };
        let encoded = convert(&bytes)?;
        observe!(&disc[76..] => &bytes[76..], convert(&disc)? => encoded);
        let motion = Motion::decode_for_skeleton(&encoded, &Skeleton::from_glb(&mesh)?)?;
        observe!(
            motion.duration_frames => 10.,
            motion.tracks[0].sample(5., Transform::default())?.translation => [3., 4., 5.],
            Decoded::retained(&bytes[..60]).is_err(),
        );
        bytes[56..60].copy_from_slice(&4u32.to_le_bytes());
        assert!(Decoded::retained(&bytes).is_err());
        Ok(())
    }
}
