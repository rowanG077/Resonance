//! One global lookup from native field model IDs to editable mesh owners.
//!
//! These maintained names describe the native model catalogues. They are
//! importer input, not a copy of the cooked mapping document.

use crate::{character_models, output};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    appearance::costume_resource,
    field::document::{Actor, Model, ModelGroup, ModelKey},
    resources::NativeBindings,
};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::FieldModelId;

/// Maintained native names and explicitly declared physical aliases, used only
/// while parsing the original source. The cooked wire is NativeBindings<Model>.
pub(crate) enum ModelTarget {
    Model(String),
    Alias(ModelAlias),
}
pub(crate) struct ModelAlias {
    pub name: String,
    pub model: String,
}
impl ModelTarget {
    pub fn name(&self) -> &str {
        match self {
            Self::Model(name) => name,
            Self::Alias(alias) => &alias.name,
        }
    }
    pub fn model(&self) -> &str {
        match self {
            Self::Model(name) => name,
            Self::Alias(alias) => &alias.model,
        }
    }
    pub fn key(&self) -> Result<ModelKey> {
        ModelKey::new(format!("models/field/{}", self.name()))
    }
}
pub(crate) struct SourceNames(pub BTreeMap<u32, ModelTarget>);
impl SourceNames {
    pub fn by_name(&self) -> Result<BTreeMap<&str, (u32, &str)>> {
        let mut names = BTreeMap::new();
        for (&id, target) in &self.0 {
            ensure!(
                names.insert(target.name(), (id, target.model())).is_none(),
                "duplicate native model name {}",
                target.name()
            );
        }
        Ok(names)
    }
}

fn merge(
    mappings: &mut BTreeMap<u32, ModelTarget>,
    entries: BTreeMap<u32, ModelTarget>,
) -> Result<()> {
    for (id, target) in entries {
        if let Some(previous) = mappings.get(&id) {
            ensure!(
                previous.name() == target.name() && previous.model() == target.model(),
                "conflicting model mapping {id}: {} -> {} versus {} -> {}",
                previous.name(),
                previous.model(),
                target.name(),
                target.model()
            );
        } else {
            mappings.insert(id, target);
        }
    }
    Ok(())
}

/// Combine the maintained names with party costumes and their physical owners.
pub(crate) fn mesh_mappings() -> Result<SourceNames> {
    let aliases: BTreeMap<u32, String> =
        serde_json::from_str(include_str!("mesh-model-aliases.json"))?;
    let mut mappings = FieldModelId::ALL
        .into_iter()
        .filter_map(|id| {
            id.resource_name()
                .map(|name| (id.raw(), ModelTarget::Model(name.to_owned())))
        })
        .collect();
    merge(&mut mappings, character_models::party_model_mappings()?)?;
    for (id, name) in aliases {
        let previous = mappings
            .get_mut(&id)
            .with_context(|| format!("model alias {id} has no physical owner"))?;
        let owner = previous.model().to_owned();
        ensure!(
            previous.name() == owner || previous.name() == name,
            "model alias {id} disagrees with the costume owner"
        );
        *previous = ModelTarget::Alias(ModelAlias { name, model: owner });
    }
    let mappings = SourceNames(mappings);
    mappings.by_name()?;
    Ok(mappings)
}

fn party_group(mappings: &SourceNames) -> Result<BTreeMap<String, ModelGroup>> {
    let mut party = Vec::new();
    let mut native = BTreeMap::new();
    for id in 1..=9 {
        for costume in 0..=4 {
            let resource = costume_resource(id, costume);
            if let Some(model) = mappings.0.get(&resource) {
                let key = model.key()?;
                native.insert(resource, key.clone());
                party.push(Actor {
                    model: key,
                    hidden_geometry: None,
                });
            }
        }
    }
    ensure!(
        party.len() == character_models::party_model_mappings()?.len(),
        "party group does not contain every costume"
    );
    Ok(BTreeMap::from([(
        "party".into(),
        ModelGroup {
            models: party,
            native_models: NativeBindings::new(native)?,
        },
    )]))
}

/// Publish actual model entries, native selectors, the party roster and joint labels.
pub fn cook(extracted: &Path, library: &Path) -> Result<()> {
    let mut source = mesh_mappings()?;
    merge(
        &mut source.0,
        crate::field_npc_models::npc_mappings(extracted)?,
    )?;
    merge(
        &mut source.0,
        crate::field_resource_models::mappings(extracted)?,
    )?;
    source.by_name()?;
    for (&id, target) in &source.0 {
        if let ModelTarget::Alias(alias) = target {
            let owner = ModelKey::new(format!("models/field/{}", alias.model))?;
            let mut value: Model = crate::authoring::read_json(library, &owner.entry_path())?;
            value.native_resource = Some(id);
            output::resource(library, &target.key()?, &value)?;
        }
    }
    let bindings = NativeBindings::new(
        source
            .0
            .iter()
            .map(|(&id, target)| Ok((id, target.key()?)))
            .collect::<Result<Vec<_>>>()?,
    )?;
    output::json(&library.join("bindings/field-models.jsonc"), &bindings)?;
    output::json(
        &library.join("bindings/field-model-groups.jsonc"),
        &party_group(&source)?,
    )?;
    output::write(
        &library.join("bindings/field-model-joints.jsonc"),
        include_bytes!("model-joints.json"),
    )
}
