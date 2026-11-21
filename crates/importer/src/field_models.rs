//! Publish shared and standalone field actors using their distinct native selectors.
use crate::prelude::*;
use crate::{actor_model, resources::Resources, source::validate_name};
use crate::{field_npc_models, field_resource_models, mesh_mappings};
use resonance_content::field::document::{self, ModelKey, ModelMappings};
use symphonia_constants::FIRST_SHARED_FIELD_RESOURCE;

pub(crate) struct Models<'a> {
    source: &'a Source,
    library: &'a Path,
    pub resources: Resources,
    pub mappings: ModelMappings,
    pub standalone: ModelMappings,
    pub names: ModelMappings,
    // A shared native package can supply media for multiple named selectors.
    owners: BTreeMap<String, ModelKey>,
}

impl Models<'_> {
    pub fn publish(
        &mut self,
        name: &str,
        id: u32,
        key: &ModelKey,
        origin: actor_model::Origin,
    ) -> Result<()> {
        let mut model =
            self.library
                .shared_entry(&mut self.owners, name.to_ascii_lowercase(), key, || {
                    Ok(actor_model::cook(self.source, self.library, name, key.as_str(), origin)?.0)
                })?;
        model.native_resource = Some(id);
        self.library.publish(key, &model)
    }
}

pub(crate) fn cook<'a>(
    source: &'a Source,
    library: &'a Path,
    party: ModelMappings,
) -> Result<Models<'a>> {
    let mut models = Models {
        source,
        library,
        resources: Resources::read(source)?,
        mappings: party,
        standalone: ModelMappings::default(),
        names: mesh_mappings::source_bindings()?,
        owners: BTreeMap::new(),
    };
    let mut shared = Vec::new();
    let mut standalone = Vec::new();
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
            let extension = name
                .rsplit_once('.')
                .map(|(_, ext)| ext.to_ascii_lowercase());
            if !matches!(extension.as_deref(), Some("tomdlb_d" | "pac")) {
                continue;
            }
            if extension.as_deref() == Some("pac") {
                let package = source.package(name)?;
                if package.len() != 31 || package.reference(0)?.is_none() {
                    continue;
                }
                let mut complete = true;
                for slot in 0..package.len() {
                    if let Some(member) = package.reference(slot)?
                        && !source.contains(member)?
                    {
                        if actor_model::tile_collision(name, slot, member) {
                            missing_tile_collisions += 1;
                        } else {
                            complete = false;
                        }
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
            let key = models.names.target(id)?.clone();
            models.publish(&name, id, &key, actor_model::Origin::Shared)?;
            shared.push((id, key));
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
            .publish(&name, id, &key, actor_model::Origin::Shared)
            .with_context(|| format!("global actor {id:#x}: {name}"))?;
        if id < FIRST_SHARED_FIELD_RESOURCE {
            standalone.push((id, key));
        } else {
            shared.push((id, key));
        }
    }
    authoring::extend(&mut models.mappings, shared)?;
    models.standalone = ModelMappings::new(standalone)?;
    library.save(document::STANDALONE_MODELS, &models.standalone)?;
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
    Ok(models)
}
