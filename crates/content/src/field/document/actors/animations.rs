//! Field animation banks declare a motion or alias another bank by ID.
use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum AnimationTarget {
    Shared {
        name: String,
        #[asset_schema(as = "crate::media::links::Motion")]
        motion: String,
    },
    Alias {
        name: String,
        resource: u32,
    },
}

impl AnimationTarget {
    pub fn name(&self) -> &str {
        match self {
            Self::Shared { name, .. } | Self::Alias { name, .. } => name,
        }
    }
}

#[derive(Debug, Clone, Serialize, symphonia_script::AssetSchema)]
#[serde(transparent)]
pub struct AnimationMappings(pub BTreeMap<u32, AnimationTarget>);

impl<'de> Deserialize<'de> for AnimationMappings {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let mappings =
            Self(crate::library::MappingValues::<AnimationTarget>::deserialize(deserializer)?.0);
        let mut resolved = BTreeMap::new();
        for (&id, target) in &mappings.0 {
            if matches!(target, AnimationTarget::Alias { .. }) {
                mappings
                    .resolve(id, &mut resolved)
                    .map_err(serde::de::Error::custom)?;
            }
        }
        Ok(mappings)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct AnimationJoint {
    pub id: u16,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub animated: bool,
}

impl AnimationMappings {
    pub fn iter(&self) -> impl Iterator<Item = (u32, &str)> {
        self.0.iter().map(|(&id, target)| (id, target.name()))
    }

    pub fn target(&self, id: u32) -> Result<&str> {
        self.0
            .get(&id)
            .map(AnimationTarget::name)
            .context("unmapped animation resource")
    }

    pub fn motion(&self, id: u32) -> Result<String> {
        let (_, motion) = self.resolve(id, &mut BTreeMap::new())?;
        crate::animation::validate_reference(motion)?;
        Ok(motion.to_owned())
    }

    pub fn resource(&self, id: u32) -> Result<u32> {
        Ok(self.resolve(id, &mut BTreeMap::new())?.0)
    }

    // Reuse resolved chains when checking every bank at admission.
    fn resolve<'a>(
        &'a self,
        mut id: u32,
        resolved: &mut BTreeMap<u32, (u32, &'a str)>,
    ) -> Result<(u32, &'a str)> {
        let mut visited = BTreeSet::new();
        let source = loop {
            if let Some(&source) = resolved.get(&id) {
                break source;
            }
            match self
                .0
                .get(&id)
                .with_context(|| format!("unmapped animation resource {id}"))?
            {
                AnimationTarget::Shared { motion, .. } => break (id, motion.as_str()),
                AnimationTarget::Alias { resource, .. } => {
                    ensure!(visited.insert(id), "animation alias cycle at {id}");
                    id = *resource;
                }
            }
        };
        resolved.extend(visited.into_iter().map(|alias| (alias, source)));
        Ok(source)
    }
}

impl SharedBankBindings {
    /// Dynamic banks use the same name-first, ID-fallback rule as the native
    /// loader. Store each rig and bank once rather than their cross product.
    pub(super) fn fallback(
        &self,
        resource: u32,
        motions: &AnimationMappings,
        models: &crate::resources::Catalogue<Model>,
        actors: &mut [ActorAssets],
    ) -> Result<()> {
        let (source, motion) = motions.resolve(resource, &mut BTreeMap::new())?;
        let Some(tracks) = self.tracks.get(&source) else {
            return Ok(());
        };
        crate::animation::validate_reference(motion)?;
        for actor in actors {
            let model = models.key(usize::try_from(actor.resource)?)?;
            for (part_index, target) in actor.parts.iter_mut().enumerate() {
                let Some(rig) = self.rigs.get(&target.mesh) else {
                    continue;
                };
                if self.banks.get(&resource).is_some_and(|rows| {
                    rows.iter().any(|row| {
                        row.actors.contains(model) && row.parts.contains(&(part_index as u16))
                    })
                }) {
                    continue;
                }
                let by_name =
                    tracks
                        .iter()
                        .filter_map(|track| track.source.as_ref())
                        .any(|source| {
                            rig.iter()
                                .any(|joint| joint.source.as_ref() == Some(source))
                        });
                let selected = rig
                    .iter()
                    .map(|joint| {
                        tracks.iter().find(|track| {
                            if by_name {
                                track.source.is_some() && track.source == joint.source
                            } else {
                                track.id == joint.id
                            }
                        })
                    })
                    .collect::<Vec<_>>();
                let joints = rig
                    .iter()
                    .zip(&selected)
                    .map(|(joint, track)| {
                        (joint.name.clone(), track.map(|track| track.name.clone()))
                    })
                    .collect::<BTreeMap<_, _>>()
                    .into();
                let animated = rig
                    .iter()
                    .zip(&selected)
                    .filter(|(_, track)| track.is_some_and(|track| track.animated))
                    .map(|(joint, _)| joint.name.as_str())
                    .collect::<BTreeSet<_>>();
                let pose_chains = target
                    .secondary_motion
                    .chains
                    .iter()
                    .filter(|chain| {
                        chain
                            .joints
                            .first()
                            .is_some_and(|joint| animated.contains(joint.as_str()))
                    })
                    .map(|chain| chain.name.clone())
                    .collect();
                let clip = SceneClip {
                    motion: motion.to_owned(),
                    joints,
                    resource_slot: 12,
                    pose_chains,
                    animation_resource: Some(resource),
                    duration_seconds: 0.,
                };
                if let Some(previous) = target.clips.iter_mut().find(|clip| {
                    clip.animation_resource == Some(resource) && clip.resource_slot == 12
                }) {
                    *previous = clip;
                } else {
                    target.clips.push(clip);
                }
            }
        }
        Ok(())
    }
}
