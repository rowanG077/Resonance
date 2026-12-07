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

impl FieldAssets {
    /// Extend a private snapshot in place. The returned actor range is the
    /// exact set of graphics that must be published before the script resumes.
    pub fn capture_resource(
        &mut self,
        snapshot: &mut crate::library::Snapshot,
        selection: &ResourceSelection,
        cancelled: &impl Fn() -> bool,
    ) -> Result<std::ops::Range<usize>> {
        use crate::media::Reader as _;
        let namespace = snapshot.library().clone();
        let mut read = snapshot.reader(cancelled);
        let mut routes = BTreeMap::new();
        let (start, animation) = match selection {
            ResourceSelection::NativeCamera { resource, path } => {
                ensure!(!cancelled(), "resource preparation cancelled");
                let camera = crate::camera_motion::CameraMotion::decode(&read.read(path)?)?;
                self.camera_tracks.insert(*resource, camera);
                return Ok(0..0);
            }
            ResourceSelection::NativeAnimation(id) => {
                let name = namespace
                    .optional_document::<AnimationMappings>(ANIMATIONS)?
                    .context("missing native animation declarations")?
                    .target(*id)?;
                Actors::bind_animations(
                    &[name.to_owned()].into(),
                    &BTreeMap::new(),
                    &mut self.actors,
                    &namespace,
                    &mut read,
                )?;
                (0, Some(*id))
            }
            ResourceSelection::Model { model, binding } => {
                let resource = u32::try_from(namespace.catalogue::<Model>()?.resolve(model)?)?;
                if self.actors.iter().any(|a| a.resource == resource) {
                    return Ok(0..0);
                }
                let animations = namespace.optional_document::<AnimationMappings>(ANIMATIONS)?;
                let animations = self
                    .actors
                    .iter()
                    .flat_map(|actor| &actor.parts)
                    .flat_map(|part| &part.clips)
                    .filter_map(|clip| animations?.banks.get(&clip.animation_resource?))
                    .map(|bank| bank.name.clone())
                    .collect();
                let selected = Actors {
                    models: vec![ModelBinding::Shared(model.clone())],
                    animations,
                    ..Default::default()
                };
                let (actors, bindings) = selected.assemble(&namespace, &mut read, None)?;
                routes = bindings;
                routes.retain(|id, _| !self.model_bindings.contains_key(id));
                if let Some(id) = binding {
                    routes.insert(*id, resource);
                }
                let first = self.actors.len();
                self.actors.extend(actors);
                (first, None)
            }
        };
        let actors = &mut self.actors[start..];
        super::super::prepare_clips(
            actors.iter_mut().flat_map(|actor| &mut actor.parts),
            &mut read,
            |id| animation.is_none() || animation == id,
            None,
        )?;
        for path in actors
            .iter()
            .flat_map(|actor| &actor.parts)
            .flat_map(crate::ScenePart::references)
        {
            read.read(path)?;
        }
        // A script can introduce the first save-point binding after field entry.
        // Resolve its notices before publishing any of the new bindings.
        if routes.contains_key(&SAVE_POINT_RESOURCE)
            && !self.model_bindings.contains_key(&SAVE_POINT_RESOURCE)
        {
            let definition = namespace.entry(&self.key)?;
            let scene = json::<Scene>(&mut read, &definition.scene)?;
            let shared = namespace.document::<settings::Settings>(&self.effects)?;
            self.save_point = shared.resolve_save_point(scene.save_point.clone(), &routes)?;
        }
        self.model_bindings.extend(routes);
        Ok(start..self.actors.len())
    }
}
