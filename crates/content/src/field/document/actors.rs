//! Fields select shared models and animation banks. Only bindings
//! whose meaning belongs to one field are stored in that field's actor document.
use super::*;
use crate::SceneClip;
use symphonia_constants::FIRST_SHARED_FIELD_RESOURCE;

/// Script joint identifiers map to editable GLB node names once for the library.
pub const JOINT_MAPPINGS: &str = "bindings/field-model-joints.jsonc";

mod models;
pub use models::{MODEL_GROUPS, ModelGroup, ModelMappings};
mod animations;
pub use animations::{AnimationJoint, AnimationMappings, AnimationTarget};

pub const MODELS: &str = "bindings/field-models.jsonc";
pub const STANDALONE_MODELS: &str = "bindings/standalone-models.jsonc";
pub const ANIMATIONS: &str = "bindings/animations.jsonc";
pub const ANIMATION_BINDINGS: &str = "bindings/animation-targets.jsonc";

#[derive(Debug, Default, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Actors {
    /// Resolve script-computed IDs at an explicit preparation boundary.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dynamic_resources: bool,
    /// Field-owned IDs take precedence over the global standalone catalogue.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub local_resources: BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelBinding>,
    /// Native field selectors deliberately override shared roster routes.
    #[serde(
        default,
        skip_serializing_if = "crate::resources::NativeBindings::is_empty"
    )]
    pub native_models: ModelMappings,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub animations: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub local_animations: BTreeMap<u32, Vec<AnimationBinding>>,
}

/// A named shared model, a reusable roster, or a field-specific actor. One list
/// preserves actor order while letting fields override any shared model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum ModelBinding {
    Shared(ModelKey),
    Group { group: String },
    Local(Actor),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    pub model: ModelKey,
    /// Omit to use the model's default visibility. An empty override shows all nodes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_geometry: Option<Vec<String>>,
}

/// One GLB and gameplay slot can serve several actors and model parts. Keep
/// genuinely different rigs as separate bindings; never infer sharing from names.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct AnimationBinding {
    pub actors: Vec<ModelKey>,
    pub parts: Vec<u16>,
    #[asset_schema(as = "crate::media::links::Motion")]
    pub motion: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub joints: crate::JointMap,
    #[serde(default = "default_slot", skip_serializing_if = "is_default_slot")]
    pub resource_slot: u16,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pose_chains: Vec<String>,
}

/// Shared bank targets refer to one reusable joint map. Local field motions
/// keep their joint overrides directly in `AnimationBinding`.
#[derive(Debug, Default, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SharedBankBindings {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rigs: BTreeMap<String, Vec<AnimationJoint>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tracks: BTreeMap<u32, Vec<AnimationJoint>>,
    pub joint_maps: BTreeMap<String, crate::JointMap>,
    pub banks: BTreeMap<u32, Vec<SharedAnimationBinding>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SharedAnimationBinding {
    pub actors: Vec<ModelKey>,
    pub parts: Vec<u16>,
    #[asset_schema(as = "crate::media::links::Motion")]
    pub motion: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint_map: Option<String>,
    #[serde(default = "default_slot", skip_serializing_if = "is_default_slot")]
    pub resource_slot: u16,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pose_chains: Vec<String>,
}

const fn default_slot() -> u16 {
    12
}
fn is_default_slot(slot: &u16) -> bool {
    *slot == default_slot()
}

/// A selected resource already has a declared kind before preparation begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceSelection {
    Model {
        model: ModelKey,
        binding: Option<u32>,
    },
    NativeAnimation(u32),
    NativeCamera {
        resource: u32,
        path: String,
    },
}

impl Actors {
    /// Resolve original script selectors using only declared native adapters.
    pub fn select_native(
        namespace: &crate::library::Library,
        field: &Key,
        resource: u32,
    ) -> Result<ResourceSelection> {
        let definition = namespace.catalogue::<Definition>()?.get(field)?;
        let selected = namespace.document::<Self>(&definition.actors)?;
        let (_, routes) = Self::expand_models(
            selected.models.clone(),
            selected.native_models.clone(),
            namespace,
        )?;
        let local =
            resource < FIRST_SHARED_FIELD_RESOURCE && selected.local_resources.contains(&resource);
        if local {
            return Ok(ResourceSelection::Model {
                model: routes
                    .get(&resource)
                    .context("missing field-local model route")?
                    .clone(),
                binding: Some(resource),
            });
        }
        if namespace.contains_key(ANIMATIONS)
            && namespace
                .document::<AnimationMappings>(ANIMATIONS)?
                .0
                .contains_key(&resource)
        {
            return Ok(ResourceSelection::NativeAnimation(resource));
        }
        let standalone = resource < FIRST_SHARED_FIELD_RESOURCE;
        let path = if standalone {
            STANDALONE_MODELS
        } else {
            MODELS
        };
        let model =
            routes
                .get(&resource)
                .filter(|_| !standalone)
                .or(if namespace.contains_key(path) {
                    namespace.document::<ModelMappings>(path)?.find(resource)
                } else {
                    None
                });
        if let Some(model) = model {
            return Ok(ResourceSelection::Model {
                model: model.clone(),
                binding: Some(if standalone {
                    super::super::STANDALONE_MODEL_RESOURCE_BASE | resource
                } else {
                    resource
                }),
            });
        }
        let cameras = namespace.document::<CameraBindings>(CAMERAS)?;
        let path = cameras.0.target(resource)?.to_owned();
        validate_path(&path)?;
        Ok(ResourceSelection::NativeCamera { resource, path })
    }

    /// Prepare the declared model, camera, or animation selected by a suspended script.
    pub fn capture_resource(
        snapshot: &mut crate::library::Snapshot,
        assets: &mut FieldAssets,
        selection: &ResourceSelection,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<ActorAssets>> {
        let namespace = snapshot.library().clone();
        if let ResourceSelection::NativeCamera { resource, path } = selection {
            ensure!(!cancelled(), "resource preparation cancelled");
            let camera = crate::camera_motion::CameraMotion::decode(
                &snapshot.read(path, crate::preparation::ASSET_LIMIT)?,
            )?;
            assets.camera_tracks.insert(*resource, camera);
            return Ok(Vec::new());
        }
        let animations = if namespace.contains_key(ANIMATIONS) {
            Some(namespace.document::<AnimationMappings>(ANIMATIONS)?)
        } else {
            None
        };
        let animation = match selection {
            ResourceSelection::NativeAnimation(id) => Some(*id),
            _ => None,
        };
        let mut banks = assets
            .actors
            .iter()
            .flat_map(|actor| &actor.parts)
            .flat_map(|part| &part.clips)
            .filter_map(|clip| clip.animation_resource)
            .filter(|id| animations.is_some_and(|mappings| mappings.0.contains_key(id)))
            .collect::<BTreeSet<_>>();
        if let Some(id) = animation {
            banks = [id].into();
        }
        let selected = Self {
            models: match selection {
                ResourceSelection::Model { model, .. } => vec![ModelBinding::Shared(model.clone())],
                _ => Vec::new(),
            },
            animations: banks
                .into_iter()
                .map(|id| {
                    animations
                        .context("missing native animation declarations")?
                        .target(id)
                        .map(str::to_owned)
                })
                .collect::<Result<_>>()?,
            ..Default::default()
        };
        use crate::media::Reader as _;
        let mut read = snapshot.reader(cancelled);
        let (mut actors, routes) = if animation.is_some() {
            let mut actors = assets.actors.clone();
            Self::bind_animations(
                selected.animations,
                selected.local_animations,
                &mut actors,
                &namespace,
                &mut read,
            )?;
            (actors, BTreeMap::new())
        } else {
            let (actors, mut routes) = selected.assemble(&namespace, &mut read, None)?;
            routes.retain(|id, _| !assets.model_bindings.contains_key(id));
            if let ResourceSelection::Model {
                model,
                binding: Some(id),
            } = selection
            {
                routes.insert(
                    *id,
                    u32::try_from(namespace.catalogue::<Model>()?.resolve(model)?)?,
                );
            }
            (actors, routes)
        };
        super::prepare_clips(
            actors.iter_mut().flat_map(|actor| &mut actor.parts),
            &mut read,
            animation,
            None,
            &mut super::Motions::new(),
        )?;
        for part in actors.iter().flat_map(|actor| &actor.parts) {
            for path in std::iter::once(&part.mesh)
                .chain(&part.textures)
                .map(String::as_str)
                .chain(part.clips.iter().map(|clip| clip.motion.as_str()))
            {
                read.read(path)?;
            }
        }
        // A script can introduce the first save-point binding after field entry.
        // Resolve its notices before publishing any of the new bindings.
        if routes.contains_key(&SAVE_POINT_RESOURCE)
            && !assets.model_bindings.contains_key(&SAVE_POINT_RESOURCE)
        {
            let definition = namespace.catalogue::<Definition>()?.get(&assets.key)?;
            let scene: Scene = json(&mut read, &definition.scene)?;
            let shared = namespace.document::<settings::Settings>(&assets.effects)?;
            assets.set_save_point_text(shared.resolve_save_point(scene.save_point, &routes)?);
        }
        assets.model_bindings.extend(routes);
        Ok(actors)
    }

    pub(super) fn assemble(
        self,
        namespace: &crate::library::Library,
        read: &mut impl crate::media::Reader,
        common: Option<&Common>,
    ) -> Result<(Vec<ActorAssets>, BTreeMap<u32, u32>)> {
        if self
            .models
            .iter()
            .any(|row| matches!(row, ModelBinding::Group { .. }))
        {
            read.read(MODEL_GROUPS)?;
        }
        let (models, routes) = Self::expand_models(self.models, self.native_models, namespace)?;
        let catalogue = namespace.catalogue::<Model>()?;
        let mut actors = Vec::with_capacity(models.len());
        let mut selected = BTreeMap::new();
        for binding in models {
            read.read(&binding.model.entry_path())?;
            let mut model = catalogue.get(&binding.model)?.clone();
            let resource = u32::try_from(catalogue.resolve(&binding.model)?)?;
            selected.insert(binding.model.clone(), resource);
            for part in &mut model.parts {
                Common::prepare_geometry(part, read.read(&part.mesh)?, common)
                    .with_context(|| part.mesh.clone())?;
            }
            model
                .validate()
                .with_context(|| binding.model.to_string())?;
            let hidden_nodes = model
                .hidden_nodes(
                    binding
                        .hidden_geometry
                        .as_deref()
                        .unwrap_or(&model.hidden_geometry),
                )
                .with_context(|| binding.model.to_string())?;
            actors.push(ActorAssets {
                resource,
                character: model.character,
                native_resource: model.native_resource,
                parts: model.parts,
                collision: match &model.collision {
                    Some(path) => collision_mesh::decode_model(&read.read(path)?)
                        .with_context(|| format!("decode {path}"))?,
                    None => ModelCollision::default(),
                },
                hidden_nodes,
            });
        }
        let mut bindings = BTreeMap::new();
        for (path, encoded) in [
            (MODELS, 0),
            (
                STANDALONE_MODELS,
                super::super::STANDALONE_MODEL_RESOURCE_BASE,
            ),
        ] {
            if namespace.contains_key(path) {
                read.read(path)?;
                for (original, key) in namespace.document::<ModelMappings>(path)?.iter() {
                    if let Some(&handle) = selected.get(key) {
                        bindings.insert(encoded | original, handle);
                    }
                }
            }
        }
        for (original, key) in routes {
            bindings.insert(
                original,
                *selected.get(&key).with_context(|| {
                    format!("native model route {original} targets unselected model {key}")
                })?,
            );
        }
        Self::bind_animations(
            self.animations,
            self.local_animations,
            &mut actors,
            namespace,
            read,
        )?;
        Ok((actors, bindings))
    }

    pub(super) fn bind_animations(
        animations: BTreeSet<String>,
        local_animations: BTreeMap<u32, Vec<AnimationBinding>>,
        actors: &mut [ActorAssets],
        namespace: &crate::library::Library,
        read: &mut impl crate::media::Reader,
    ) -> Result<()> {
        let models = namespace.catalogue::<Model>()?;
        let indices = actors
            .iter()
            .enumerate()
            .map(|(index, actor)| (actor.resource, index))
            .collect::<BTreeMap<_, _>>();
        let mut banks = local_animations;
        if !animations.is_empty() {
            read.read(ANIMATIONS)?;
            read.read(ANIMATION_BINDINGS)?;
            let motions = namespace.document::<AnimationMappings>(ANIMATIONS)?;
            let definitions = namespace.document::<SharedBankBindings>(ANIMATION_BINDINGS)?;
            let mut bank_names = BTreeMap::new();
            for (id, name) in motions.iter() {
                ensure!(
                    bank_names.insert(name, id).is_none(),
                    "duplicate animation bank name {name}"
                );
            }
            for name in animations {
                let resource = *bank_names
                    .get(name.as_str())
                    .with_context(|| format!("unknown animation bank {name}"))?;
                ensure!(
                    !banks.contains_key(&resource),
                    "animation bank {resource} selected twice"
                );
                let bindings = definitions
                    .banks
                    .get(&resource)
                    .into_iter()
                    .flatten()
                    .map(|row| {
                        let joints = match &row.joint_map {
                            Some(name) => definitions
                                .joint_maps
                                .get(name)
                                .with_context(|| {
                                    format!(
                                        "animation bank {resource} has unknown joint map {name}"
                                    )
                                })?
                                .clone(),
                            None => Default::default(),
                        };
                        Ok(AnimationBinding {
                            actors: row.actors.clone(),
                            parts: row.parts.clone(),
                            motion: row.motion.clone(),
                            joints,
                            resource_slot: row.resource_slot,
                            pose_chains: row.pose_chains.clone(),
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                definitions.fallback(resource, motions, models, actors)?;
                banks.insert(resource, bindings);
            }
        }
        for (resource, bank) in banks {
            let mut targets = BTreeSet::new();
            for binding in bank {
                crate::animation::validate_reference(&binding.motion)?;
                for name in &binding.actors {
                    let actor = u32::try_from(models.resolve(name)?)?;
                    for part in &binding.parts {
                        ensure!(
                            targets.insert((actor, *part, binding.resource_slot)),
                            "duplicate animation target in bank {resource}: actor {actor}, part {part}, slot {}",
                            binding.resource_slot
                        );
                        // A shared bank can also serve characters absent from this field.
                        let Some(&index) = indices.get(&actor) else {
                            continue;
                        };
                        ensure!(
                            usize::from(*part) < actors[index].parts.len(),
                            "actor {actor} animation references missing part {part}"
                        );
                        let clip = SceneClip {
                            motion: binding.motion.clone(),
                            joints: binding.joints.clone(),
                            resource_slot: binding.resource_slot,
                            duration_seconds: 0.,
                            animation_resource: Some(resource),
                            pose_chains: binding.pose_chains.clone(),
                        };
                        let clips = &mut actors[index].parts[usize::from(*part)].clips;
                        if let Some(previous) = clips.iter_mut().find(|previous| {
                            previous.animation_resource == Some(resource)
                                && previous.resource_slot == binding.resource_slot
                        }) {
                            *previous = clip;
                        } else {
                            // Explicit bindings precede inherited defaults in
                            // this bank, preserving their own declaration order.
                            let at = clips
                                .iter()
                                .position(|existing| {
                                    existing.animation_resource == Some(resource)
                                        && !targets.contains(&(
                                            actor,
                                            *part,
                                            existing.resource_slot,
                                        ))
                                })
                                .unwrap_or(clips.len());
                            clips.insert(at, clip);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod installed_tests {
    use super::*;
    use std::path::Path;

    #[test]
    #[ignore = "requires the installed library; prepares representative shared-animation fields"]
    fn installed_shared_motions_prepare_representative_fields() -> Result<()> {
        let root =
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
        let library = crate::library::Library::open(Path::new(&root), &[])?;
        for id in [332, 340, 359, 475] {
            let started = std::time::Instant::now();
            let mut snapshot = library.snapshot();
            let key = library
                .document::<crate::resources::NativeBindings<Definition>>("bindings/fields.jsonc")?
                .target(id)?
                .clone();
            let path = key.entry_path();
            let definition = snapshot.capture_resource(&key)?;
            let mut reads = std::collections::BTreeMap::<_, usize>::new();
            let mut names = library.snapshot();
            let field = definition.assemble(
                &key,
                &library,
                crate::media::reader(
                    |path| {
                        *reads.entry(snapshot.resolve(path)?.source).or_default() += 1;
                        snapshot.read(path, 64 * 1024 * 1024)
                    },
                    |name| names.resolve(name),
                ),
            )?;
            let mut motions = std::collections::BTreeMap::new();
            let parts = field
                .parts
                .iter()
                .chain(field.actors.iter().flat_map(|actor| &actor.parts));
            let mut bindings = 0;
            let mut motion_files = std::collections::BTreeSet::new();
            for part in parts {
                for index in 0..part.clips.len() {
                    let (input, _) = part.retained_motion(index).context("missing motion")?;
                    let file = &input.reference.source;
                    motion_files.insert(file);
                    assert_eq!(reads[file], 1, "read each shared file once per field");
                    bindings += 1;
                }
                crate::field::attachments::read(part, &mut motions, &mut snapshot)?;
            }
            assert!(motion_files.len() < bindings, "expected shared motions");
            println!(
                "{path}: {bindings} bindings, {} shared files, assembly and attachments {:.3}s",
                motion_files.len(),
                started.elapsed().as_secs_f64()
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires the installed library; reads current field bindings and mesh headers"]
    fn installed_fields_assemble_current_model_and_animation_bindings() -> Result<()> {
        let root =
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
        let library = crate::library::Library::open(Path::new(&root), &[])?;
        let mut snapshot = library.snapshot();
        let mappings = library
            .document::<crate::resources::NativeBindings<Definition>>("bindings/fields.jsonc")?;
        let mut count = 0;
        for (_, key) in mappings.iter() {
            let path = key.entry_path();
            let definition: super::super::Definition = snapshot.json(&path, 1024 * 1024)?;
            let field = definition.assemble_documents(key, &library, &mut snapshot, None)?;
            for part in field
                .parts
                .iter()
                .chain(field.actors.iter().flat_map(|actor| &actor.parts))
            {
                part.validate(|_| true)?;
            }
            count += 1;
        }
        ensure!(count == 509, "expected all 509 Steam fields, read {count}");
        println!(
            "All {count} fields assemble current models, collisions, visibility and animation bindings."
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests;
