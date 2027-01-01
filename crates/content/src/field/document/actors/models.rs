//! Model order, imported selectors and visibility share one roster.
use super::*;
use crate::Required;

pub const MODEL_GROUPS: &str = "bindings/field-model-groups.jsonc";
pub type ModelMappings = crate::resources::NativeBindings<Model>;
pub type ModelGroup = Vec<Actor>;
type Roster<'a> = indexmap::IndexMap<&'a ModelKey, Option<&'a [String]>>;

/// Low archive slots can also name resident actors. Keep the two selectors
/// distinct in the native catalogue and in every prepared field.
pub const fn model_selector(resource: u32) -> u32 {
    if resource < symphonia_constants::FIRST_SHARED_FIELD_RESOURCE {
        crate::field::STANDALONE_MODEL_RESOURCE_BASE | resource
    } else {
        resource
    }
}

impl Actor {
    pub fn mapped(selector: u32, model: ModelKey) -> Self {
        Self {
            selector: Some(selector),
            model,
            hidden_geometry: None,
        }
    }

    pub fn route(&self) -> Option<(u32, &ModelKey)> {
        Some((self.selector?, &self.model))
    }
}

impl Actors {
    pub fn local_routes(&self) -> impl Iterator<Item = (u32, &ModelKey)> {
        self.models.iter().filter_map(|row| match row {
            ModelBinding::Local(actor) => actor.route(),
            _ => None,
        })
    }

    pub fn local_target(&self, id: u32) -> Result<&ModelKey> {
        self.local_routes()
            .find_map(|(selector, key)| (selector == id).then_some(key))
            .with_context(|| format!("unbound original model selector {id}"))
    }

    pub fn bind_model(&mut self, id: u32, model: ModelKey) -> Result<()> {
        (!self.local_routes().any(|(selector, _)| selector == id))
            .require_with(|| format!("duplicate native selector {id}"))?;
        self.models
            .push(ModelBinding::Local(Actor::mapped(id, model)));
        Ok(())
    }

    pub(super) fn expand_models<'a>(
        &'a self,
        namespace: &'a crate::library::Library,
    ) -> Result<(Roster<'a>, BTreeMap<u32, ModelKey>)> {
        let mut models = Roster::new();
        let mut routes = BTreeMap::new();
        // Replacement in IndexMap keeps the original insertion position.
        // Only a field-owned row can change visibility on an existing body.
        let mut add =
            |model: &'a ModelKey, hidden: Option<&'a [String]>, local: bool| -> Result<()> {
                if let Some(previous) = models.insert(model, hidden) {
                    (local || previous == hidden)
                        .require_with(|| format!("conflicting model selection {model}"))?;
                }
                Ok(())
            };
        let mut seen = BTreeSet::new();
        for row in &self.models {
            match row {
                ModelBinding::Local(actor) => {
                    add(&actor.model, actor.hidden_geometry.as_deref(), true)?
                }
                ModelBinding::Shared(model) => add(model, None, false)?,
                ModelBinding::Group { group } => {
                    let members = namespace
                        .document::<BTreeMap<String, ModelGroup>>(MODEL_GROUPS)?
                        .get(group)
                        .with_context(|| format!("unknown model group {group}"))?;
                    seen.clear();
                    for actor in members {
                        add(&actor.model, actor.hidden_geometry.as_deref(), false)?;
                        if let Some((id, key)) = actor.route() {
                            seen.insert(id).require_with(|| {
                                format!("duplicate native selector {id} in {group}")
                            })?;
                            if let Some(previous) = routes.insert(id, key.clone()) {
                                (previous == *key).require_with(|| {
                                    format!("model groups disagree on native selector {id}")
                                })?;
                            }
                        }
                    }
                }
            }
        }
        // Local selectors redirect shared routes regardless of declaration order.
        seen.clear();
        for (id, key) in self.local_routes() {
            seen.insert(id)
                .require_with(|| format!("duplicate native selector {id}"))?;
            routes.insert(id, key.clone());
        }
        Ok((models, routes))
    }
}
