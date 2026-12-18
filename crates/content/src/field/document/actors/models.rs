//! Shared rosters declare model keys and their explicit native selector routing.
use super::*;

pub const MODEL_GROUPS: &str = "bindings/field-model-groups.jsonc";
pub type ModelMappings = crate::resources::NativeBindings<Model>;

#[derive(Debug, Default, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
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
        let groups = if models
            .iter()
            .any(|model| matches!(model, ModelBinding::Group { .. }))
        {
            Some(namespace.document::<BTreeMap<String, ModelGroup>>(MODEL_GROUPS)?)
        } else {
            None
        };
        let mut result: Vec<Actor> = Vec::new();
        let mut indices = BTreeMap::<ModelKey, usize>::new();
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
                    let group = groups
                        .unwrap()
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
                if let Some(&index) = indices.get(&actor.model) {
                    ensure!(
                        local || result[index] == actor,
                        "conflicting model selection {}",
                        actor.model
                    );
                    if local {
                        result[index] = actor;
                    }
                } else {
                    indices.insert(actor.model.clone(), result.len());
                    result.push(actor);
                }
            }
        }
        for (id, key) in native_models.iter() {
            routes.insert(id, key.clone());
        }
        Ok((result, routes))
    }
}
