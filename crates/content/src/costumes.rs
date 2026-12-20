//! One owned appearance shared by title selection and scene preparation.
use crate::prelude::*;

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
        &self,
        library: &'a Library,
        has_model: fn(&Entry) -> bool,
    ) -> Result<&'a Entry> {
        let costumes = library.catalogue()?;
        let selected = costumes.get(self)?;
        if !has_model(selected)
            && let Some(base) = &library.catalogue()?.get(&selected.character)?.initial
        {
            return costumes.get(&base.costume);
        }
        Ok(selected)
    }

    pub fn field_model(
        &self,
        library: &Library,
    ) -> Result<Option<crate::field::document::ModelKey>> {
        let outfit = self.appearance(library, |entry| entry.field.is_some())?;
        Ok(outfit.field.clone())
    }

    /// Different outfits can select one model. Keep the saved costume on the
    /// wearer, including when a story outfit borrows the initial rig.
    pub fn battle_model<'a>(
        &self,
        library: &'a Library,
        owner: &crate::characters::Key,
    ) -> Result<&'a crate::battle_model::document::PartyKey> {
        let outfit = self.appearance(library, |entry| entry.battle.is_some())?;
        (&outfit.character == owner).require("battle costume belongs to another character")?;
        outfit
            .battle
            .as_ref()
            .context("costume has no battle model")
    }
}
