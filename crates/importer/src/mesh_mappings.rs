//! Named field models and aliases. The Steam model pass resolves shared
//! physical packages independently of the name of each script selector.
use crate::character_models;
use anyhow::Result;
use resonance_content::{
    appearance::costume_resource,
    field::document::{Model, ModelKey},
    resources::NativeBindings,
};
use std::collections::BTreeMap;
use symphonia_constants::FieldModelId;

pub fn source_bindings() -> Result<NativeBindings<Model>> {
    let mut keys = BTreeMap::new();
    for id in FieldModelId::ALL {
        if let Some(name) = id.resource_name() {
            keys.insert(id.raw(), ModelKey::new(format!("models/field/{name}"))?);
        }
    }
    for (&character, variants) in character_models::costumes()? {
        for &variant in variants.keys() {
            let resource = costume_resource(u32::from(character), variant);
            keys.insert(resource, character_models::source_key(character, variant)?);
        }
    }
    let aliases: BTreeMap<u32, String> =
        serde_json::from_str(include_str!("mesh-model-aliases.json"))?;
    for (id, name) in aliases {
        keys.insert(id, ModelKey::new(format!("models/field/{name}"))?);
    }
    NativeBindings::new(keys)
}
