//! Editable field files. Original IDs belong to mappings and actor bindings;
//! prepared gameplay objects are assembled from the current named resources.
use super::*;
use crate::{
    ScenePart,
    animation::{MotionRef, NamedMotion},
    library::validate_path,
};
use crate::{library::Documents, media::Reader};

mod actors;
mod common;
pub mod script;
pub use actors::{
    ANIMATIONS, Actor, Actors, AnimationBank, AnimationBinding, AnimationJoint, AnimationMappings,
    AnimationTarget, JOINT_MAPPINGS, JointSelection, MODEL_GROUPS, MODELS, ModelBinding,
    ModelGroup, ModelMappings, ResourceSelection, model_selector,
};
pub use common::Common;

/// Capture the declared scene, including artwork only reached through effects
/// and overlay banks. Audio is prepared separately and movies load on request.
/// Every lookup uses the same effective content view and captured input bytes.
pub fn capture_scene(snapshot: &mut Snapshot, key: &Key) -> Result<(Definition, FieldAssets)> {
    let definition = Definition::read(snapshot, key)?;
    crate::scenario::capture_inputs(snapshot, &definition.script)?;
    let field = definition.capture_scene(snapshot, key, None, &mut |_, _| Ok(()))?;
    Ok((definition, field))
}

#[symphonia_script::asset(sparse(entry, interactions, collision, movies, battle_music), strict)]
pub struct Definition {
    #[asset_schema(as = "crate::media::links::ScriptFile")]
    pub script: String,
    pub entry: Option<EntryTask>,
    pub interactions: Vec<Interaction>,
    #[asset_schema(as = "crate::media::links::FieldSceneFile")]
    pub scene: String,
    #[asset_schema(as = "Option<crate::media::links::MeshFile>")]
    pub collision: Option<String>,
    #[asset_schema(as = "crate::media::links::FieldActorsFile")]
    pub actors: String,
    #[serde(
        default,
        skip_serializing_if = "crate::field_audio::document::Definition::is_empty"
    )]
    pub audio: crate::field_audio::document::Definition,
    /// Movie inventory for tools. Playback follows the active script and bindings.
    pub movies: BTreeSet<crate::movie::Key>,
    #[serde(default, skip_serializing_if = "RingScenery::is_none")]
    pub ring_scenery: RingScenery,
    pub battle_music: Option<crate::music::Key>,
}

/// The first actor present in the scenario runs this task when addressed.
/// Other actors keep their ordinary interactions. The task can delegate to
/// the original scenario with `await actors::interact(actor)`.
#[symphonia_script::asset(strict)]
pub struct Interaction {
    pub actors: Vec<i32>,
    pub task: String,
}

/// A field-local task compiled from the same captured script modules as its services.
#[symphonia_script::asset(sparse(arguments, on), strict)]
pub struct EntryTask {
    pub task: String,
    pub arguments: Vec<symphonia_script::authored::ScriptValue>,
    pub on: EntryWhen,
}

#[symphonia_script::asset(snake_case, Default, Copy, PartialEq, Eq)]
pub enum EntryWhen {
    #[default]
    Arrival,
    Entry,
}

pub type Key = crate::resources::Key<Definition>;
pub type Catalogue = crate::resources::Catalogue<Definition>;
pub type ModelKey = crate::resources::Key<Model>;

pub(crate) const CAMERAS: &str = "bindings/cameras.jsonc";

#[derive(Deserialize, symphonia_script::AssetSchema)]
#[serde(transparent)]
#[asset_schema(as = "BTreeMap<u32, crate::media::links::CameraFile>")]
pub(crate) struct CameraBindings(crate::library::Mappings);

impl crate::resources::Resource for Definition {
    resource_paths!("field", "fields");

    fn validate(&self) -> Result<()> {
        self.script
            .ends_with(".sym")
            .require("field script must be SymphoniaScript source")?;
        for path in self.references() {
            validate_path(path)?;
        }
        if let Some(entry) = &self.entry {
            crate::script_module(&entry.task).context("invalid field entry task")?;
        }
        let mut actors = BTreeSet::new();
        for binding in &self.interactions {
            crate::script_module(&binding.task).context("invalid field interaction task")?;
            (!binding.actors.is_empty()).require("field interaction requires an actor")?;
            for &actor in &binding.actors {
                (0..=i32::from(i16::MAX))
                    .contains(&actor)
                    .require_with(|| format!("invalid interaction actor {actor}"))?;
                actors
                    .insert(actor)
                    .require_with(|| format!("duplicate interaction actor {actor}"))?;
            }
        }
        Ok(())
    }

    fn validate_links(&self, _owner: &Key, library: &crate::library::Library) -> Result<()> {
        self.audio.validate_speech()?;
        if let Some(entry) = &self.entry {
            for (index, argument) in entry.arguments.iter().enumerate() {
                if let Some(asset) = argument.asset_ref() {
                    crate::resources::property(
                        format!("$[\"entry\"][\"arguments\"][{index}]"),
                        library.validate_asset(asset),
                    )?;
                }
            }
        }
        Ok(())
    }
}

impl crate::resources::Resource for Model {
    resource_paths!("field_model", "models/field", "model.jsonc");

    fn validate(&self) -> Result<()> {
        Model::validate_definition(self)
    }
}

impl Definition {
    pub fn read(snapshot: &mut Snapshot, key: &Key) -> Result<Self> {
        snapshot.capture_resource(key)
    }

    /// Capture scene dependencies from a definition read from this snapshot.
    /// `captured` publishes graphics before motion preparation, as in the
    /// checkpoint; every clip is still validated before gameplay admission.
    pub fn capture_scene<'job>(
        &self,
        snapshot: &mut Snapshot<'job>,
        key: &Key,
        common: Option<&Common>,
        captured: &mut dyn FnMut(&mut Snapshot<'job>, &mut FieldAssets) -> Result<()>,
    ) -> Result<FieldAssets> {
        snapshot.check()?;
        if let Some(common) = common {
            common.prune();
        }
        let path = key.entry_path();
        let namespace = snapshot.library().clone();
        let mut field = self
            .assemble_documents(key, &mut *snapshot, common)
            .with_context(|| format!("assemble {path}"))?;
        for part in field.all_parts() {
            for texture in part
                .materials
                .iter()
                .flat_map(crate::SceneMaterial::stages)
                .filter_map(|(_, binding)| part.textures.get(binding.texture))
            {
                snapshot.read(texture, 64 * 1024 * 1024)?;
            }
        }
        snapshot.read(&field.toon_ramp, 64 * 1024 * 1024)?;
        captured(snapshot, &mut field)?;
        prepare_clips(field.all_parts_mut(), snapshot, |_| true, common)?;
        field.validate().with_context(|| format!("field {key}"))?;
        for resource in self.references().chain(field.references()) {
            snapshot
                .read(resource, ASSET_LIMIT)
                .with_context(|| format!("referenced by {path}"))?;
        }
        let effects = &namespace
            .document::<settings::Settings>(&field.effects)?
            .effects;
        for texture in effects.references() {
            snapshot
                .read(texture, ASSET_LIMIT)
                .with_context(|| format!("referenced by {}", field.effects))?;
        }
        for overlay in field.overlays.values() {
            let art = crate::effect::OverlayArt::load(overlay, |p| snapshot.read(p, ASSET_LIMIT))?;
            art.validate().with_context(|| overlay.clone())?;
            for (index, texture) in art.textures.iter().enumerate() {
                if overlay == crate::input_prompts::FIELD_BANK_PATH
                    && !crate::input_prompts::PANEL_GLYPHS.contains(&index)
                {
                    continue;
                }
                if let Some(texture) = texture {
                    texture.size.is_some().require_with(|| {
                        format!("overlay {overlay} needs authored image coordinates")
                    })?;
                }
                for path in texture.iter().flat_map(|texture| &texture.images) {
                    snapshot
                        .read(path, ASSET_LIMIT)
                        .with_context(|| format!("referenced by {overlay}"))?;
                }
            }
        }
        if field
            .overlays
            .values()
            .any(|path| path == crate::input_prompts::FIELD_BANK_PATH)
        {
            crate::input_prompts::capture(snapshot)?;
        }
        for path in field
            .unbound_geometry
            .iter()
            .flat_map(|geometry| &geometry.scenes)
        {
            crate::physical_scene::capture(snapshot, path)
                .with_context(|| format!("unbound geometry referenced by {}", self.scene))?;
        }
        Ok(field)
    }

    pub fn references(&self) -> impl Iterator<Item = &str> {
        [&self.script, &self.scene, &self.actors]
            .into_iter()
            .chain(self.collision.iter())
            .map(String::as_str)
    }

    pub fn validate(&self) -> Result<()> {
        crate::resources::Resource::validate(self)
    }

    /// The caller supplies captured bytes, so assembly and validation cannot
    /// observe different versions of a resource within this preparation.
    pub fn assemble(&self, key: &Key, mut read: impl Reader) -> Result<FieldAssets> {
        let mut field = self.assemble_documents(key, &mut read, None)?;
        prepare_clips(field.all_parts_mut(), &mut read, |_| true, None)?;
        field.validate().with_context(|| format!("field {key}"))?;
        Ok(field)
    }

    /// Assemble the same bindings for gameplay projection without decoding a
    /// shared motion again for each consumer. The caller supplies current clip
    /// durations and performs final field validation before using the result.
    pub(crate) fn assemble_documents(
        &self,
        key: &Key,
        mut read: impl Reader,
        common: Option<&Common>,
    ) -> Result<FieldAssets> {
        let namespace = read.metadata()?;
        self.validate()?;
        let mut scene =
            Arc::unwrap_or_clone(read.selected_json::<Scene>(&self.scene, ASSET_LIMIT)?);
        let mut doors = Vec::new();
        for part in &mut scene.parts {
            let mesh = read.read(&part.mesh)?;
            // Door transforms depend on this placement even if the mesh is shared.
            let scenery = if part.resource == 0 {
                let (json, _) =
                    resonance_formats::gltf::glb_chunks(&mesh).context("read scenery GLB")?;
                let json = serde_json::from_slice(json)?;
                doors.extend(doors::from_gltf(&json, part.translation)?);
                Some(json)
            } else {
                None
            };
            Common::prepare_geometry(part, mesh, common, scenery.as_ref())
                .with_context(|| part.mesh.clone())?;
        }
        let collision = match &self.collision {
            Some(path) => collision_mesh::decode(&read.read(path)?)
                .with_context(|| format!("decode {path}"))?,
            None => Collision::default(),
        };
        let bindings = read.selected_json::<Actors>(&self.actors, ASSET_LIMIT)?;
        let dynamic_resources = bindings.dynamic_resources;
        let local_resources = bindings.local_resources.clone();
        let (actors, model_bindings) = bindings
            .assemble(&mut read, common)
            .with_context(|| self.actors.clone())?;
        read.read(&scene.effects)?;
        let shared = namespace.document::<settings::Settings>(&scene.effects)?;
        let particles = shared.resolve_particles(scene.particles);
        let save_point = shared.resolve_save_point(scene.save_point, &model_bindings)?;
        Ok(FieldAssets {
            joint_mappings: {
                read.read(JOINT_MAPPINGS)?;
                namespace.document_arc(JOINT_MAPPINGS)?
            },
            key: key.clone(),
            ring_scenery: self.ring_scenery,
            battle_music: self.battle_music.clone(),
            script: self.script.clone(),
            parts: scene.parts,
            panorama: scene.panorama,
            water: scene.water,
            environment: scene.environment.resolve(&shared.environment)?,
            ground: collision.ground,
            regions: collision.regions,
            doors,
            camera_tracks: scene
                .camera_tracks
                .into_iter()
                .map(|(id, path)| {
                    validate_path(&path)?;
                    Ok((
                        id,
                        crate::camera_motion::CameraMotion::decode(&read.read(&path)?)
                            .with_context(|| path)?,
                    ))
                })
                .collect::<Result<_>>()?,
            texture_animations: scene.texture_animations,
            actors,
            model_bindings,
            dynamic_resources,
            local_resources,
            unbound_geometry: scene.unbound_geometry,
            contact_shadow: scene
                .contact_shadow
                .unwrap_or_else(|| shared.contact_shadow.clone()),
            toon_ramp: scene.toon_ramp.unwrap_or_else(|| shared.toon_ramp.clone()),
            effects: scene.effects,
            blink: scene.blink.unwrap_or_else(|| shared.blink.clone()),
            particles,
            overlays: scene.overlays,
            save_point,
        })
    }
}

fn prepare_clips<'a>(
    parts: impl Iterator<Item = &'a mut ScenePart>,
    read: &mut impl crate::media::Reader,
    selected: impl Fn(Option<u32>) -> bool,
    common: Option<&Common>,
) -> Result<()> {
    use std::collections::btree_map::Entry;
    // Keep reads on the snapshot thread. Each worker writes directly to the
    // selected clips, leaving the model's other prepared curves in place.
    struct Bank<'a> {
        bytes: Arc<[u8]>,
        clips: BTreeMap<MotionRef, Vec<(Arc<crate::Geometry>, &'a mut crate::SceneClip)>>,
    }
    let mut jobs = BTreeMap::new();
    for model in parts {
        for clip in &mut model.clips {
            if !selected(clip.animation_resource) {
                continue;
            }
            let reference = read.resolve(&clip.motion)?.motion()?;
            let job = match jobs.entry(reference.source.clone()) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(Bank {
                    bytes: read.read(&clip.motion)?,
                    clips: BTreeMap::new(),
                }),
            };
            job.clips
                .entry(reference)
                .or_default()
                .push((model.geometry.clone(), clip));
        }
    }

    // One bank per job, up to four workers. A clip is decoded once even
    // when it is bound to different models or selected through aliases.
    crate::library::ordered(
        jobs.into_values(),
        (8, 4, 1),
        "animation preparation worker panicked",
        |job| {
            let mut decode = common::decoder(&job.bytes, common);
            for (reference, targets) in job.clips {
                let (input, named) = decode(reference)?;
                for (geometry, clip) in targets {
                    let motion = named
                        .bind_shared(&geometry, &clip.joints)
                        .with_context(|| format!("decode field motion {:?}", input.reference))?;
                    clip.retain(geometry, Some(input.clone()), motion);
                }
            }
            Ok(())
        },
    )?;
    Ok(())
}

#[symphonia_script::asset(
    omit_none,
    sparse(camera_tracks, texture_animations, unbound_geometry, overlays),
    strict
)]
pub struct Scene {
    pub parts: Vec<ScenePart>,
    #[asset_schema(as = "Option<crate::media::links::ImageFile>")]
    pub panorama: Option<String>,
    pub water: Option<FieldWater>,
    #[serde(default, skip_serializing_if = "EnvironmentDocument::is_empty")]
    pub environment: EnvironmentDocument,
    #[asset_schema(as = "BTreeMap<u32, crate::media::links::CameraFile>")]
    pub camera_tracks: BTreeMap<u32, String>,
    pub texture_animations: Vec<FieldTextureAnimation>,
    pub unbound_geometry: Vec<UnboundGeometry>,
    pub contact_shadow: Option<ContactShadow>,
    #[asset_schema(as = "Option<crate::media::links::ImageFile>")]
    pub toon_ramp: Option<String>,
    #[serde(rename = "settings")]
    pub effects: String,
    pub blink: Option<crate::effect::BlinkCycle>,
    pub particles: Option<BTreeMap<i32, crate::effect::FlutterRecipe>>,
    #[asset_schema(as = "BTreeMap<i32, crate::media::links::OverlayFile>")]
    pub overlays: BTreeMap<i32, String>,
    pub save_point: Option<settings::SavePointText>,
}

#[symphonia_script::asset(strict, Default)]
pub struct Collision {
    pub ground: Vec<CollisionGroup>,
    pub regions: Vec<CollisionGroup>,
}

#[symphonia_script::asset(sparse, strict)]
pub struct Model {
    pub character: Option<crate::characters::Key>,
    /// Explicit original-model provenance for native face/accessory recipes.
    pub native_resource: Option<u32>,
    /// Service roles select an actual motion declared on this model's primary part.
    pub service_motions: BTreeMap<ServiceMotion, ServiceMotionBinding>,
    #[required]
    pub parts: Vec<ScenePart>,
    #[asset_schema(as = "Option<crate::media::links::MeshFile>")]
    pub collision: Option<String>,
    pub hidden_geometry: Vec<String>,
}

impl Model {
    /// Resolve the selected visibility list against the current primary GLB.
    /// Callers choose model defaults or a field override before resolving names.
    pub fn hidden_nodes(&self, geometry: &[String]) -> Result<Vec<u16>> {
        let joints = self
            .parts
            .first()
            .map(|part| part.bone_names.as_slice())
            .unwrap_or_default();
        geometry
            .iter()
            .map(|name| {
                let mut matches = joints
                    .iter()
                    .enumerate()
                    .filter(|(_, joint)| *joint == name);
                let (index, _) = matches
                    .next()
                    .with_context(|| format!("unknown hidden geometry joint {name}"))?;
                matches
                    .next()
                    .is_none()
                    .require_with(|| format!("ambiguous hidden geometry joint {name}"))?;
                Ok(u16::try_from(index)?)
            })
            .collect()
    }

    pub fn validate(&self) -> Result<()> {
        self.validate_definition()?;
        for part in &self.parts {
            part.validate_bindings()?;
        }
        Ok(())
    }

    pub fn validate_definition(&self) -> Result<()> {
        for part in &self.parts {
            part.validate_definition(|_| true)?;
        }
        if let Some(path) = &self.collision {
            validate_path(path)?;
        }
        for (role, binding) in &self.service_motions {
            crate::resources::property(
                format!("$[\"service_motions\"][{}]", serde_json::to_string(role)?),
                (|| -> Result<()> {
                    crate::animation::validate_reference(&binding.motion)?;
                    let primary = self.parts.first().into_iter().flat_map(|part| &part.clips);
                    (primary.filter(|clip| binding.matches(clip)).take(2).count() == 1)
                        .require_with(|| {
                            format!("service motion must select one primary clip: {binding:?}")
                        })
                })(),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod visibility_tests;
