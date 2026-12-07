//! Publish shared and standalone field actors using their distinct native selectors.
use crate::prelude::*;
use crate::{
    actor_model::{self, Actor},
    resources::Resources,
    source::validate_name,
};
use crate::{field_npc_models, field_resource_models, mesh_mappings};
use resonance_content::field::document::{self, ModelKey, ModelMappings};
use std::rc::Rc;
use symphonia_constants::FIRST_SHARED_FIELD_RESOURCE;

pub(crate) type Selections = BTreeMap<u32, ModelKey>;

/// One registry holds the published routes and the exact rigs needed to
/// bind each event. Aliases share the first owner's captured media.
pub(crate) struct Models<'a> {
    pub source: &'a Source,
    pub library: &'a Path,
    pub resources: Resources,
    pub mappings: ModelMappings,
    pub party: Selections,
    pub names: ModelMappings,
    pub owners: BTreeMap<String, ModelKey>,
    pub targets: BTreeMap<ModelKey, Rc<Actor<crate::model::Rig>>>,
}

impl<'a> Models<'a> {
    pub fn new(source: &'a Source, library: &'a Path) -> Result<Self> {
        Ok(Self {
            source,
            library,
            resources: Resources::read(source)?,
            names: mesh_mappings::source_bindings()?,
            mappings: Default::default(),
            party: Selections::new(),
            owners: BTreeMap::new(),
            targets: BTreeMap::new(),
        })
    }

    pub fn publish(
        &mut self,
        name: &str,
        id: u32,
        key: &ModelKey,
        cook: impl FnOnce(crate::model::Writer<'_>) -> Result<Actor>,
    ) -> Result<()> {
        let member = name.to_ascii_lowercase();
        if let Some(owner) = self.owners.get(&member) {
            let target = self.targets[owner].clone();
            let mut document = target.document.clone();
            document.native_resource = Some(id);
            self.targets.insert(key.clone(), target);
            return self.library.publish(key, &document);
        }
        let actor = cook(self.source.model(self.library, key.as_str()))?;
        self.owners.insert(member, key.clone());
        self.install(id, key, actor)
    }

    pub fn install(&mut self, id: u32, key: &ModelKey, mut actor: Actor) -> Result<()> {
        actor.document.native_resource = Some(id);
        self.library.publish(key, &actor.document)?;
        let (descriptor, native, skeleton) = actor.body;
        self.targets.insert(
            key.clone(),
            Rc::new(Actor {
                document: actor.document,
                body: (descriptor, native.rig, skeleton),
                outline: actor.outline,
            }),
        );
        Ok(())
    }

    pub fn target(&self, key: &ModelKey) -> Result<&Actor<crate::model::Rig>> {
        self.targets
            .get(key)
            .map(Rc::as_ref)
            .with_context(|| format!("no event rig for {key}"))
    }

    fn shared(&mut self, name: &str, id: u32, selector: u32, key: ModelKey) -> Result<()> {
        self.publish(name, id, &key, |writer| {
            writer.actor(name, actor_model::Origin::Shared)
        })?;
        self.mappings.bind(selector, key)
    }
}

pub(crate) fn cook(source: &Source, library: &Path, models: &mut Models) -> Result<()> {
    let mut missing_sources = 0;
    let mut incomplete_packages = 0;
    let mut missing_tile_collisions = 0;
    let ids = models
        .resources
        .entries
        .keys()
        .copied()
        .take_while(|id| id >> 16 <= 2)
        .collect::<Vec<_>>();
    for id in ids {
        let Ok(name) = models.resources.loaded(id) else {
            continue;
        };
        if validate_name(name).is_err() {
            continue;
        }
        if !models.owners.contains_key(&name.to_ascii_lowercase()) {
            if !source.contains(name)? {
                missing_sources += 1;
                continue;
            }
            if !extension(name, "tomdlb_d") && !extension(name, "pac") {
                continue;
            }
            if extension(name, "pac") {
                let package = source.package(name)?;
                if package.len() != 31 || package.reference(0)?.is_none() {
                    continue;
                }
                let mut complete = true;
                for member in package.references(0) {
                    let (slot, member) = member?;
                    if source.contains(member)? {
                        continue;
                    }
                    if actor_model::tile_collision(name, slot, member) {
                        missing_tile_collisions += 1;
                    } else {
                        complete = false;
                    }
                }
                if !complete {
                    incomplete_packages += 1;
                    continue;
                }
            }
        }
        let name = name.to_owned();
        if field_npc_models::uses_standalone_model(id) {
            models.shared(&name, id, id, models.names.target(id)?.clone())?;
        }
        let key = if id < FIRST_SHARED_FIELD_RESOURCE {
            ModelKey::new(format!(
                "models/field/{}",
                field_resource_models::standalone_name(id)
            ))?
        } else if let Some(key) = models.names.find(id) {
            key.clone()
        } else {
            ModelKey::new(format!(
                "models/field/{}",
                field_resource_models::shared_name(id)
            ))?
        };
        eprintln!("  Field model: {key}");
        models
            .shared(&name, id, document::model_selector(id), key)
            .with_context(|| format!("global actor {id:#x}: {name}"))?;
    }
    library.save(document::JOINT_MAPPINGS, &*crate::catalogue::JOINTS)?;
    if missing_tile_collisions > 0 {
        eprintln!(
            "  Field tiles: {missing_tile_collisions} collision files absent from source archives"
        );
    }
    if missing_sources > 0 || incomplete_packages > 0 {
        eprintln!(
            "  Global resource directory: {missing_sources} source entries absent; {incomplete_packages} model packages have absent member references"
        );
    }
    Ok(())
}
