//! Link field-local event banks to shared animation targets once the full
//! set of shared model selectors is known.
use crate::output::{clip, read};
use crate::prelude::*;
use crate::{field_models::Models, resources::Resources};
use resonance_content::{
    animation::Skeleton,
    field::{
        COLETTE_WINGS_RESOURCE,
        document::{self, Actor, Actors, Model, ModelBinding, ModelMappings},
    },
};

mod catalogue;
mod legacy;
mod party_banks;
mod scenery;
pub(crate) use scenery::Scenery;

pub(crate) struct FieldActors<'a> {
    pub root: &'a str,
    pub actors: Actors,
    // These packages use the original disc layout. Select their model names
    // after ordinary Steam packages have claimed their shared selectors.
    pub retained: Vec<(u32, String)>,
}

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    models: &mut Models,
    mut fields: Vec<FieldActors<'_>>,
    pending: &mut BTreeSet<String>,
) -> Result<()> {
    legacy::actors(source, library, models, &mut fields, pending)?;
    library.save(document::MODELS, &models.mappings)?;
    catalogue::cook(source, library, models, fields)
}
