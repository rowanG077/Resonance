use super::*;
use symphonia_constants::FIRST_SHARED_FIELD_RESOURCE;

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
        let definition = namespace.entry(field)?;
        let selected = namespace.document::<Self>(&definition.actors)?;
        let (_, routes) = selected.expand_models(namespace)?;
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
        if namespace
            .optional_document::<AnimationMappings>(ANIMATIONS)?
            .is_some_and(|m| m.banks.contains_key(&resource))
        {
            return Ok(ResourceSelection::NativeAnimation(resource));
        }
        let selector = model_selector(resource);
        let declared = namespace.optional_document::<ModelMappings>(MODELS)?;
        if let Some(model) = routes
            .get(&selector)
            .filter(|_| selector == resource)
            .or_else(|| declared?.find(selector))
        {
            return Ok(ResourceSelection::Model {
                model: model.clone(),
                binding: Some(selector),
            });
        }
        let cameras = namespace.document::<CameraBindings>(CAMERAS)?;
        let path = cameras.0.target(resource)?.to_owned();
        validate_path(&path)?;
        Ok(ResourceSelection::NativeCamera { resource, path })
    }
}

impl ActorAssets {
    fn animation_banks(&self) -> impl Iterator<Item = u32> + '_ {
        self.parts
            .iter()
            .flat_map(|p| &p.clips)
            .filter_map(|clip| clip.animation_resource)
    }
}

impl FieldAssets {
    /// Extend a private snapshot. Only the affected models need to be installed
    /// into the event and rendering worlds before the suspended script resumes.
    pub fn capture_resource(
        &mut self,
        snapshot: &mut Snapshot,
        selection: &ResourceSelection,
    ) -> Result<Vec<Arc<ActorAssets>>> {
        let namespace = snapshot.library().clone();
        match selection {
            ResourceSelection::NativeCamera { resource, path } => {
                let camera =
                    crate::camera_motion::CameraMotion::decode(&snapshot.read(path, ASSET_LIMIT)?)?;
                self.camera_tracks.insert(*resource, camera);
                Ok(Vec::new())
            }
            ResourceSelection::NativeAnimation(id) => {
                let name = namespace
                    .document::<AnimationMappings>(ANIMATIONS)?
                    .target(*id)?;
                Actors::bind_animations(
                    &[name.to_owned()].into(),
                    &BTreeMap::new(),
                    &mut self.actors,
                    snapshot,
                )?;
                let mut changed: Vec<_> = self
                    .actors
                    .iter_mut()
                    .filter(|actor| actor.animation_banks().any(|bank| bank == *id))
                    .collect();
                super::super::prepare_clips(
                    changed
                        .iter_mut()
                        .flat_map(|actor| &mut Arc::make_mut(actor).parts),
                    snapshot,
                    |bank| bank == Some(*id),
                    None,
                )?;
                Ok(changed.into_iter().map(|actor| actor.clone()).collect())
            }
            ResourceSelection::Model { model, binding } => {
                let resource = u32::try_from(namespace.catalogue::<Model>()?.resolve(model)?)?;
                if self.actors.iter().any(|a| a.resource == resource) {
                    return Ok(Vec::new());
                }
                let animations = namespace.optional_document::<AnimationMappings>(ANIMATIONS)?;
                let selected = Actors {
                    models: vec![ModelBinding::Shared(model.clone())],
                    animations: self
                        .actors
                        .iter()
                        .flat_map(|a| a.animation_banks())
                        .filter_map(|id| Some(animations?.banks.get(&id)?.name.clone()))
                        .collect(),
                    ..Default::default()
                };
                let (mut actors, mut routes) = selected.assemble(snapshot, None)?;
                let parts = actors
                    .iter_mut()
                    .flat_map(|actor| &mut Arc::make_mut(actor).parts);
                super::super::prepare_clips(parts, snapshot, |_| true, None)?;
                // Assembly has already captured the meshes and their motion banks.
                for path in actors
                    .iter()
                    .flat_map(|a| &a.parts)
                    .flat_map(|p| &p.textures)
                {
                    snapshot.read(path, ASSET_LIMIT)?;
                }
                routes.retain(|id, _| !self.model_bindings.contains_key(id));
                if let Some(id) = binding {
                    routes.insert(*id, resource);
                }
                // A script can introduce the first save point after field entry.
                if routes.contains_key(&SAVE_POINT_RESOURCE)
                    && !self.model_bindings.contains_key(&SAVE_POINT_RESOURCE)
                {
                    let definition = namespace.entry(&self.key)?;
                    let scene = snapshot.selected_json::<Scene>(&definition.scene, ASSET_LIMIT)?;
                    let shared = namespace.document::<settings::Settings>(&self.effects)?;
                    self.save_point =
                        shared.resolve_save_point(scene.save_point.clone(), &routes)?;
                }
                self.model_bindings.extend(routes);
                self.actors.extend(actors.iter().cloned());
                Ok(actors)
            }
        }
    }
}
