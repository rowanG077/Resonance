//! One owned appearance shared by title selection and scene preparation.
use crate::library::Library;
use anyhow::Result;
use serde::{Deserialize, Serialize};

pub type Key = crate::resources::Key<Entry>;

impl crate::characters::CharacterBound for Entry {
    const BINDINGS: &'static str = "bindings/costumes.jsonc";
}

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

impl Key {
    // A story outfit may start a new run, but only the initial costume owns the base models.
    fn appearance<'a>(
        &'a self,
        library: &'a Library,
        has_model: fn(&Entry) -> bool,
    ) -> Result<(&'a Key, &'a Entry)> {
        let costumes = library.catalogue()?;
        let selected = costumes.get(self)?;
        if !has_model(selected)
            && let Some(base) = &library.catalogue()?.get(&selected.character)?.initial
        {
            return Ok((&base.costume, costumes.get(&base.costume)?));
        }
        Ok((self, selected))
    }

    pub fn field_model(
        &self,
        library: &Library,
    ) -> Result<Option<crate::field::document::ModelKey>> {
        let (_, outfit) = self.appearance(library, |entry| entry.field.is_some())?;
        Ok(outfit.field.clone())
    }

    pub fn battle_costume<'a>(&'a self, library: &'a Library) -> Result<&'a Key> {
        let (key, _) = self.appearance(library, |entry| entry.battle.is_some())?;
        Ok(key)
    }
}

impl crate::resources::Resource for Entry {
    const FAMILY: &'static str = "costume";
    const ROOT: &'static str = "costumes";
    const ENTRY: &'static str = "costume.jsonc";
}
