//! One owned appearance shared by title selection and scene preparation.
use crate::library::Library;
use anyhow::Result;

resource_paths!(Entry as Key; "costume", "costumes");

impl crate::characters::CharacterBound for Entry {
    const BINDINGS: &'static str = "bindings/costumes.jsonc";
}

#[symphonia_script::asset(omit_none, strict)]
pub struct Entry {
    pub character: crate::characters::Key,
    pub battle: Option<crate::battle_model::document::PartyKey>,
    pub field: Option<crate::field::document::ModelKey>,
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
