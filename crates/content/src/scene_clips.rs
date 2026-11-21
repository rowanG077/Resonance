//! A performance can serve several slots and banks without repeating its path.
//! Prepared clips remain individual requests for gameplay and rendering.
use crate::SceneClip;
#[cfg(test)]
use serde::Serialize;
use serde::{Deserialize, Deserializer, Serializer, de::Error};
use std::collections::{BTreeMap, BTreeSet};

#[symphonia_script::asset(strict, sparse(banks, duration_seconds, pose_chains))]
pub(crate) struct Binding {
    #[asset_schema(as = "crate::media::links::Motion")]
    motion: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    joints: crate::JointMap,
    slots: Vec<u16>,
    /// An omitted bank list binds to the model itself.
    banks: Vec<u32>,
    duration_seconds: f32,
    pose_chains: Vec<String>,
}
impl SceneClip {
    fn same_performance(&self, clip: &Self) -> bool {
        self.motion == clip.motion
            && self.joints == clip.joints
            && self.duration_seconds == clip.duration_seconds
            && self.pose_chains == clip.pose_chains
    }
}

pub fn serialize<S: Serializer>(clips: &[SceneClip], serializer: S) -> Result<S::Ok, S::Error> {
    let mut groups = Vec::<(&SceneClip, Vec<u16>)>::new();
    let mut first_slot = BTreeMap::<u16, usize>::new();
    for clip in clips {
        // A consumer picking the first slot without a bank must still find
        // the same performance after grouping non-consecutive aliases.
        let first = first_slot.get(&clip.resource_slot).copied().unwrap_or(0);
        let index = groups[first..].iter().position(|(other, _)| {
            clip.animation_resource == other.animation_resource && clip.same_performance(other)
        });
        let index = match index {
            Some(distance) => first + distance,
            None => {
                groups.push((clip, Vec::new()));
                groups.len() - 1
            }
        };
        first_slot.entry(clip.resource_slot).or_insert(index);
        groups[index].1.push(clip.resource_slot);
    }
    // Only equal slot lists share banks: never invent a Cartesian-product target.
    let mut result = Vec::<(&SceneClip, Vec<u16>, Vec<u32>)>::new();
    for (clip, slots) in groups {
        if let Some(bank) = clip.animation_resource
            && let Some((_, _, banks)) = result.iter_mut().find(|(other, targets, banks)| {
                !banks.is_empty() && *targets == slots && clip.same_performance(other)
            })
        {
            banks.push(bank);
        } else {
            result.push((clip, slots, clip.animation_resource.into_iter().collect()));
        }
    }
    serializer.collect_seq(result.into_iter().map(|(clip, slots, banks)| Binding {
        motion: clip.motion.clone(),
        joints: clip.joints.clone(),
        slots,
        banks,
        duration_seconds: clip.duration_seconds,
        pose_chains: clip.pose_chains.clone(),
    }))
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<SceneClip>, D::Error> {
    let groups = Wire::deserialize(deserializer)?;
    let mut clips = Vec::new();
    let mut requests = BTreeSet::new();
    for group in groups {
        if group.slots.is_empty() {
            return Err(D::Error::custom("animation binding has no slots"));
        }
        crate::animation::validate_reference(&group.motion).map_err(D::Error::custom)?;
        let default = group.banks.is_empty().then_some(None);
        for bank in default.into_iter().chain(group.banks.into_iter().map(Some)) {
            for &slot in &group.slots {
                if !requests.insert((bank, slot)) {
                    return Err(D::Error::custom(format!(
                        "duplicate animation request {bank:?}/{slot}"
                    )));
                }
                clips.push(SceneClip {
                    motion: group.motion.clone(),
                    joints: group.joints.clone(),
                    resource_slot: slot,
                    animation_resource: bank,
                    duration_seconds: group.duration_seconds,
                    pose_chains: group.pose_chains.clone(),
                });
            }
        }
    }
    Ok(clips)
}

pub(crate) type Wire = Vec<Binding>;

#[cfg(test)]
mod tests;
