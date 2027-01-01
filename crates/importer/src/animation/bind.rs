use super::super::{coordinates, model::Rig};
use super::*;
use resonance_content::Required;
use resonance_content::animation::{Channel, FRAME_HZ, Motion, NodeTrack, Skeleton, Track};
use std::collections::BTreeMap;

/// TOANMB clocks in this port count sixty units per second. The shared game's
/// thirty-unit clock and glTF seconds are independent of the stream encoding.
const SOURCE_HZ: f32 = 60.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Binding {
    Reset,
    Matched,
    Unmatched,
}

impl Curve {
    fn channel<const N: usize>(&self, values: Vec<[f32; N]>) -> Channel<N> {
        Channel {
            interpolation: self.interpolation,
            times: self.times.iter().map(|t| t / SOURCE_HZ).collect(),
            values: values.into(),
        }
    }
}

impl Animation {
    pub(crate) fn binding(&self, rig: &Rig) -> Binding {
        if self.targets.is_empty() {
            Binding::Reset
        } else if self.targets.iter().any(|target| {
            rig.animation_bindings
                .contains(&(target.kind, target.binding))
        }) {
            Binding::Matched
        } else {
            Binding::Unmatched
        }
    }

    /// Bind motion to the common skeleton, including independent draw visibility.
    pub fn bind(&self, model: &Rig, skeleton: &Skeleton) -> Result<Motion> {
        self.bind_from(model, model, skeleton)
    }

    /// Authored deltas use the source rig's indices and rest pose. Unkeyed
    /// components reset to the destination model's own pose.
    pub(crate) fn bind_from(
        &self,
        source: &Rig,
        model: &Rig,
        skeleton: &Skeleton,
    ) -> Result<Motion> {
        self.bake(source, model, skeleton, false)
    }

    /// Scenery controllers share one pose reset. Each slot writes just its
    /// native channels, even when a key explicitly sets a component to rest.
    pub(crate) fn bind_scenery(&self, model: &Rig, skeleton: &Skeleton) -> Result<Motion> {
        self.bake(model, model, skeleton, true)
    }

    fn bake(&self, source: &Rig, model: &Rig, skeleton: &Skeleton, sparse: bool) -> Result<Motion> {
        (skeleton.bones.len() == model.nodes.len()).require("Steam animation rig count differs")?;
        native!(names = model.joint_names() =>
            skeleton.bones.iter().zip(&names).all(|(bone, name)| bone.name == *name),
            "Steam animation rig names differ");
        let bindings = source
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.binding, i))
            .collect::<BTreeMap<_, _>>();
        // Reset each declared channel before selecting curves.
        // Shared sparse playback can retain an outgoing pose, so make those
        // resets explicit standard channels in the cook, including absent bones.
        let mut tracks = map_rows(&model.nodes, |node| {
            let rest = coordinates::transform(node.rest);
            let mut track = NodeTrack::new(rest);
            if !sparse {
                track.translation = Some(Channel::constant(rest.translation));
                track.rotation = Some(Channel::constant(rest.rotation));
                track.scale = Some(Channel::constant(rest.scale));
            }
            track
        });
        let declared = &source.animation_bindings;
        for target in &self.targets {
            // A clip may contain channels for other costumes and model parts.
            // Bind only channels declared by this rig.
            if !declared.contains(&(target.kind, target.binding)) {
                continue;
            }
            let &bone = lookup!(bindings[&target.binding] => "declared animation channel has no skeleton node")?;
            let rest = coordinates::transform(source.nodes[bone].rest);
            let node = lookup!(mut tracks[bone] => "missing bound Steam node")?;
            let curve = &self.curves[target.curve];
            match target.kind {
                3 => {
                    node.scale = Some(curve.channel(map_rows(&curve.values, |v| {
                        std::array::from_fn(|i| rest.scale[i] + v[i])
                    })))
                }
                0x20003 => {
                    node.translation = Some(curve.channel(map_rows(&curve.values, |v| {
                        let delta = coordinates::vector([v[0], v[1], v[2]]);
                        std::array::from_fn(|i| rest.translation[i] + delta[i])
                    })))
                }
                0x10014 => {
                    let values = read_rows(&curve.values, |&value| {
                        let delta = glam::Quat::from_array(coordinates::rotation(value));
                        (delta.length_squared() > 1e-12)
                            .require("zero Steam animation quaternion")?;
                        Ok((glam::Quat::from_array(rest.rotation) * delta.normalize())
                            .normalize()
                            .to_array())
                    })?;
                    node.rotation = Some(curve.channel(values));
                }
                0x80001 => {
                    let visible = f32::from(u8::from(source.nodes[bone].visible));
                    let mut keys = curve.channel(map_rows(&curve.values, |v| [visible + v[0]]));
                    keys.interpolation = Interpolation::Step;
                    node.visibility = Some(Box::new(keys));
                }
                kind => anyhow::bail!("unsupported Steam animation channel {kind:#x}"),
            }
        }
        let motion = Motion {
            duration_frames: self.duration_frames * FRAME_HZ / SOURCE_HZ,
            tracks: map_rows(
                tracks
                    .into_iter()
                    .enumerate()
                    .filter(|(_, node)| node.channels().any() || node.visibility.is_some()),
                |(bone, node)| Track::single(bone as u16, node),
            ),
        };
        motion.validate(skeleton)?;
        Ok(motion)
    }
}
