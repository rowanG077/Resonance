//! Shared rosters declare model keys and their explicit native selector routing.
use super::*;

pub const MODEL_GROUPS: &str = "bindings/field-model-groups.jsonc";
pub type ModelMappings = crate::resources::NativeBindings<Model>;

#[symphonia_script::asset(strict, Default)]
pub struct ModelGroup {
    pub models: Vec<Actor>,
    #[serde(default, skip_serializing_if = "ModelMappings::is_empty")]
    pub native_models: ModelMappings,
}

impl Actors {
    pub(super) fn expand_models(
        models: Vec<ModelBinding>,
        native_models: ModelMappings,
        namespace: &crate::library::Library,
    ) -> Result<(Vec<Actor>, BTreeMap<u32, ModelKey>)> {
        let mut result = indexmap::IndexMap::<ModelKey, Actor>::new();
        let mut routes = BTreeMap::new();
        for binding in models {
            let (actors, local) = match binding {
                ModelBinding::Shared(model) => (
                    vec![Actor {
                        model,
                        hidden_geometry: None,
                    }],
                    false,
                ),
                ModelBinding::Local(actor) => (vec![actor], true),
                ModelBinding::Group { group } => {
                    let group = namespace
                        .document::<BTreeMap<String, ModelGroup>>(MODEL_GROUPS)?
                        .get(&group)
                        .with_context(|| format!("unknown model group {group}"))?;
                    for (id, key) in group.native_models.iter() {
                        if let Some(previous) = routes.insert(id, key.clone()) {
                            ensure!(
                                previous == *key,
                                "model groups disagree on native selector {id}"
                            );
                        }
                    }
                    (group.models.clone(), false)
                }
            };
            for actor in actors {
                // IndexMap replacement leaves the first declaration in place.
                if !local && let Some(previous) = result.get(&actor.model) {
                    ensure!(
                        previous == &actor,
                        "conflicting model selection {}",
                        actor.model
                    );
                } else {
                    result.insert(actor.model.clone(), actor);
                }
            }
        }
        routes.extend(native_models.iter().map(|(id, key)| (id, key.clone())));
        Ok((result.into_values().collect(), routes))
    }
}
