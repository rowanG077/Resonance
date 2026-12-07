//! Fields select shared models and animation banks. Only bindings
//! whose meaning belongs to one field are stored in that field's actor document.
use super::*;
use crate::SceneClip;

/// Script joint identifiers map to editable GLB node names once for the library.
pub const JOINT_MAPPINGS: &str = "bindings/field-model-joints.jsonc";

mod selection;
pub use selection::ResourceSelection;
mod models;
pub use models::{MODEL_GROUPS, ModelGroup, ModelMappings, model_selector};
mod animations;
pub use animations::{AnimationBank, AnimationJoint, AnimationMappings, AnimationTarget};

pub const MODELS: &str = "bindings/field-models.jsonc";
pub const ANIMATIONS: &str = "bindings/animations.jsonc";

#[symphonia_script::asset(sparse, strict, Default)]
pub struct Actors {
    /// Resolve script-computed IDs at an explicit preparation boundary.
    pub dynamic_resources: bool,
    /// Field-owned IDs take precedence over the global standalone catalogue.
    pub local_resources: BTreeSet<u32>,
    pub models: Vec<ModelBinding>,
    pub animations: BTreeSet<String>,
    pub local_animations: BTreeMap<u32, Vec<AnimationBinding>>,
}

/// A named shared model, a reusable roster, or a field-specific actor. One list
/// preserves actor order while letting fields override any shared model.
#[symphonia_script::asset(PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum ModelBinding {
    Shared(ModelKey),
    Group { group: String },
    Local(Actor),
}

#[symphonia_script::asset(omit_none, strict, PartialEq, Eq)]
pub struct Actor {
    /// Optional native route. Several selectors can refer to the same body.
    pub selector: Option<u32>,
    pub model: ModelKey,
    /// Omit to use the model's default visibility. An empty override shows all nodes.
    pub hidden_geometry: Option<Vec<String>>,
}

const DEFAULT_SLOT: u16 = 12;

/// Every field, global bank and authored script uses the same part targets.
/// Inline overrides stay with the row, while named maps can serve many rigs.
#[symphonia_script::asset(sparse(pose_chains), omit_none, strict, PartialEq, Eq, PartialOrd, Ord)]
pub struct AnimationBinding {
    pub actors: Vec<ModelKey>,
    pub parts: Vec<u16>,
    #[asset_schema(as = "crate::media::links::Motion")]
    pub motion: String,
    pub joints: Option<JointSelection>,
    #[initial(DEFAULT_SLOT)]
    pub resource_slot: u16,
    pub pose_chains: Vec<String>,
}

#[symphonia_script::asset(PartialEq, Eq, PartialOrd, Ord)]
#[serde(untagged)]
pub enum JointSelection {
    Inline(crate::JointMap),
    Named(String),
}

impl ScenePart {
    // Replace an existing slot in place. Explicit slots precede inherited
    // defaults within this bank and preserve declaration order.
    fn assign_clip(&mut self, clip: SceneClip, before: impl Fn(u16) -> bool) {
        let bank = clip.animation_resource;
        if let Some(old) = self
            .clips
            .iter_mut()
            .find(|c| c.animation_resource == bank && c.resource_slot == clip.resource_slot)
        {
            *old = clip;
        } else {
            let at = self
                .clips
                .iter()
                .position(|c| c.animation_resource == bank && before(c.resource_slot))
                .unwrap_or(self.clips.len());
            self.clips.insert(at, clip);
        }
    }
}

impl ActorAssets {
    /// Warm a single default body or prepare one row of a field roster.
    /// Both paths capture the current files and admit the same geometry.
    pub(super) fn prepare(
        catalogue: &crate::resources::Catalogue<Model>,
        key: &ModelKey,
        hidden: Option<&[String]>,
        read: &mut impl crate::media::Reader,
        common: Option<&Common>,
    ) -> Result<Self> {
        read.read(&key.entry_path())?;
        let (handle, model) = catalogue.lookup(key)?;
        let mut model = model.clone();
        let resource = u32::try_from(handle)?;
        for part in &mut model.parts {
            Common::prepare_geometry(part, read.read(&part.mesh)?, common)
                .with_context(|| part.mesh.clone())?;
        }
        model.validate().with_context(|| key.to_string())?;
        let hidden_nodes = model
            .hidden_nodes(hidden.unwrap_or(&model.hidden_geometry))
            .with_context(|| key.to_string())?;
        Ok(Self {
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
        })
    }
}

impl Actors {
    pub(super) fn assemble(
        &self,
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
        let (models, routes) = self.expand_models(namespace)?;
        let catalogue = namespace.catalogue::<Model>()?;
        let mut actors = Vec::with_capacity(models.len());
        let mut selected = BTreeMap::new();
        for (key, hidden) in models {
            let actor = ActorAssets::prepare(catalogue, key, hidden, read, common)?;
            selected.insert(key, actor.resource);
            actors.push(actor);
        }
        let mut bindings = BTreeMap::new();
        if let Some(global) = namespace.optional_document::<ModelMappings>(MODELS)? {
            read.read(MODELS)?;
            for (id, model) in global.iter() {
                if let Some(&handle) = selected.get(model) {
                    bindings.insert(id, handle);
                }
            }
        }
        // Each override belongs to a row admitted to this roster.
        bindings.extend(routes.into_iter().map(|(id, key)| (id, selected[&key])));
        Self::bind_animations(
            &self.animations,
            &self.local_animations,
            &mut actors,
            namespace,
            read,
        )?;
        Ok((actors, bindings))
    }

    pub(super) fn bind_animations(
        animations: &BTreeSet<String>,
        local_animations: &BTreeMap<u32, Vec<AnimationBinding>>,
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
        let mut banks = local_animations
            .iter()
            .map(|(&id, rows)| (id, rows))
            .collect::<BTreeMap<_, _>>();
        let mut joint_maps = None;
        if !animations.is_empty()
            || local_animations
                .values()
                .flatten()
                .any(|b| matches!(b.joints, Some(JointSelection::Named(_))))
        {
            read.read(ANIMATIONS)?;
            let definitions = namespace.document::<AnimationMappings>(ANIMATIONS)?;
            joint_maps = Some(&definitions.joint_maps);
            let by_name = definitions
                .banks
                .iter()
                .filter(|(_, bank)| animations.contains(&bank.name))
                .map(|(&id, bank)| (&bank.name, (id, bank)))
                .collect::<BTreeMap<_, _>>();
            for name in animations {
                let &(resource, bank) = by_name
                    .get(name)
                    .with_context(|| format!("unknown animation bank {name}"))?;
                ensure!(
                    banks.insert(resource, &bank.bindings).is_none(),
                    "animation bank {resource} selected twice"
                );
                definitions.fallback(resource, models, actors)?;
            }
        }
        for (resource, bank) in banks {
            let mut targets = BTreeSet::new();
            for binding in bank {
                crate::animation::validate_reference(&binding.motion)?;
                let joints = match &binding.joints {
                    None => Default::default(),
                    Some(JointSelection::Inline(map)) => map.clone(),
                    Some(JointSelection::Named(name)) => joint_maps
                        .and_then(|maps| maps.get(name))
                        .with_context(|| {
                            format!("animation bank {resource} has unknown joint map {name}")
                        })?
                        .clone(),
                };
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
                            joints: joints.clone(),
                            resource_slot: binding.resource_slot,
                            duration_seconds: 0.,
                            animation_resource: Some(resource),
                            pose_chains: binding.pose_chains.clone(),
                        };
                        actors[index].parts[usize::from(*part)]
                            .assign_clip(clip, |slot| !targets.contains(&(actor, *part, slot)));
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
    use crate::library::{Library, tests::installed_root};

    crate::scenarios! {
        setup { let library = Library::open(&installed_root()?, &[])?; }

        #[ignore = "requires the installed library; prepares representative shared-animation fields"]
        installed_shared_motions_prepare_representative_fields {
            for id in [332, 340, 359, 475] {
                let started = std::time::Instant::now();
                let mut snapshot = library.snapshot();
                let key = library.native_key::<Definition>(id)?;
                let path = key.entry_path();
                let definition = snapshot.capture_resource(&key)?;
                let mut reads = BTreeMap::<_, usize>::new();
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
                let mut motions = BTreeMap::new();
                let mut bindings = 0;
                let mut motion_files = BTreeSet::new();
                for part in field.all_parts() {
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
        }

        #[ignore = "requires the installed library; reads current field bindings and mesh headers"]
        installed_fields_assemble_current_model_and_animation_bindings {
            let mut snapshot = library.snapshot();
            let mappings = library
                .document::<crate::resources::NativeBindings<Definition>>("bindings/fields.jsonc")?;
            let mut count = 0;
            for (_, key) in mappings.iter() {
                let path = key.entry_path();
                let definition: Definition = snapshot.json(&path, 1024 * 1024)?;
                let field = definition.assemble_documents(key, &library, &mut snapshot, None)?;
                for part in field.all_parts() {
                    part.validate(|_| true)?;
                }
                count += 1;
            }
            ensure!(count == 509, "expected all 509 Steam fields, read {count}");
            println!(
                "All {count} fields assemble current models, collisions, visibility and animation bindings."
            );
        }
    }
}

#[cfg(test)]
mod tests;
