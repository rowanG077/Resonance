//! One owned appearance shared by title selection and scene preparation.
use serde::{Deserialize, Serialize};

pub type Key = crate::resources::Key<Entry>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub character: crate::characters::Key,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battle: Option<crate::battle_model::document::PartyKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<crate::field::document::ModelKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<crate::overworld::document::ModelKey>,
}

impl crate::resources::Resource for Entry {
    const FAMILY: &'static str = "costume";
    const ROOT: &'static str = "costumes";
    const ENTRY: &'static str = "costume.jsonc";
}
