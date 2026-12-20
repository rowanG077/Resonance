//! A named bank owns its motion and per-rig overrides. Aliases inherit only
//! the source motion and tracks, retaining their requested selector and rows.
use super::*;
use crate::Required;

#[symphonia_script::asset(sparse(rigs, joint_maps), strict, Default)]
pub struct AnimationMappings {
    #[asset_schema(as = "BTreeMap<u32, AnimationBank>")]
    #[serde(deserialize_with = "banks")]
    pub banks: BTreeMap<u32, AnimationBank>,
    pub rigs: BTreeMap<String, Vec<AnimationJoint>>,
    pub joint_maps: BTreeMap<String, crate::JointMap>,
}

#[symphonia_script::asset(sparse(bindings), strict)]
pub struct AnimationBank {
    pub name: String,
    pub source: AnimationTarget,
    pub bindings: Vec<AnimationBinding>,
}

#[symphonia_script::asset]
#[serde(untagged, deny_unknown_fields)]
pub enum AnimationTarget {
    Shared {
        #[asset_schema(as = "crate::media::links::Motion")]
        motion: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tracks: Vec<AnimationJoint>,
    },
    Alias {
        resource: u32,
    },
}

#[symphonia_script::asset(sparse(animated), omit_none, strict)]
pub struct AnimationJoint {
    pub id: u16,
    pub name: String,
    pub source: Option<String>,
    pub animated: bool,
}

type Banks = BTreeMap<u32, AnimationBank>;

fn banks<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Banks, D::Error> {
    use serde::de::Error;
    let banks: Banks = symphonia_script::schema::id_table(input)?;
    let mut resolved = BTreeMap::new();
    let mut names = BTreeSet::new();
    for (&id, bank) in &banks {
        if !names.insert(&bank.name) {
            return Err(D::Error::custom(format!(
                "duplicate animation bank name {}",
                bank.name
            )));
        }
        if matches!(bank.source, AnimationTarget::Alias { .. }) {
            resolve(&banks, id, &mut resolved).map_err(D::Error::custom)?;
        }
    }
    Ok(banks)
}

// Avoid repeated walks through shared alias chains during admission.
fn resolve(banks: &Banks, mut id: u32, resolved: &mut BTreeMap<u32, u32>) -> Result<u32> {
    let mut visited = BTreeSet::new();
    let source = loop {
        if let Some(&known) = resolved.get(&id) {
            break known;
        }
        let bank = banks
            .get(&id)
            .with_context(|| format!("unmapped animation resource {id}"))?;
        match bank.source {
            AnimationTarget::Shared { .. } => break id,
            AnimationTarget::Alias { resource } => {
                visited
                    .insert(id)
                    .require_with(|| format!("animation alias cycle at {id}"))?;
                id = resource;
            }
        }
    };
    resolved.extend(visited.into_iter().map(|alias| (alias, source)));
    Ok(source)
}

impl AnimationMappings {
    pub fn target(&self, id: u32) -> Result<&str> {
        Ok(&self
            .banks
            .get(&id)
            .context("unmapped animation resource")?
            .name)
    }

    pub fn resource(&self, id: u32) -> Result<u32> {
        resolve(&self.banks, id, &mut BTreeMap::new())
    }

    fn source(&self, id: u32) -> Result<(&str, &[AnimationJoint])> {
        let target = &self.banks[&self.resource(id)?].source;
        let AnimationTarget::Shared { motion, tracks } = target else {
            unreachable!()
        };
        crate::animation::validate_reference(motion)?;
        Ok((motion, tracks))
    }

    pub fn motion(&self, id: u32) -> Result<&str> {
        Ok(self.source(id)?.0)
    }

    /// Dynamic banks bind by original name when possible, otherwise by
    /// numeric ID. Explicit overrides always take precedence for their parts.
    pub(super) fn fallback(
        &self,
        resource: u32,
        models: &crate::resources::Catalogue<Model>,
        actors: &mut [Arc<ActorAssets>],
    ) -> Result<()> {
        let (motion, tracks) = self.source(resource)?;
        if tracks.is_empty() {
            return Ok(());
        }
        let overrides = &self.banks[&resource].bindings;
        // First track wins duplicate names and IDs, as in a sequential scan.
        let mut names = BTreeMap::new();
        let mut ids = BTreeMap::new();
        for track in tracks {
            if let Some(name) = &track.source {
                names.entry(name).or_insert(track);
            }
            ids.entry(track.id).or_insert(track);
        }
        for actor in actors {
            let model = models.key(usize::try_from(actor.resource)?)?;
            for part_index in 0..actor.parts.len() {
                let target = &actor.parts[part_index];
                let Some(rig) = self.rigs.get(&target.mesh) else {
                    continue;
                };
                if overrides.iter().any(|row| {
                    row.actors.contains(model) && row.parts.contains(&(part_index as u16))
                }) {
                    continue;
                }
                let by_name = rig
                    .iter()
                    .filter_map(|j| j.source.as_ref())
                    .any(|name| names.contains_key(name));
                let mut animated = BTreeSet::new();
                let mut joints = BTreeMap::new();
                for joint in rig {
                    let track = if by_name {
                        joint.source.as_ref().and_then(|name| names.get(name))
                    } else {
                        ids.get(&joint.id)
                    };
                    if track.is_some_and(|t| t.animated) {
                        animated.insert(joint.name.as_str());
                    }
                    joints.insert(joint.name.clone(), track.map(|t| t.name.clone()));
                }
                let pose_chains = target.secondary_motion.animated_chains(&animated);
                let clip = SceneClip {
                    motion: motion.to_owned(),
                    joints: joints.into(),
                    resource_slot: DEFAULT_SLOT,
                    pose_chains,
                    animation_resource: Some(resource),
                    ..Default::default()
                };
                Arc::make_mut(actor).parts[part_index].assign_clip(clip, |_| false);
            }
        }
        Ok(())
    }
}
