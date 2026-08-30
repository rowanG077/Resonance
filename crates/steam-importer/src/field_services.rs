//! Native save circles and treasure chests use ordinary shared actor models.
use crate::{actor_model, pe, source::Source};
use anyhow::{Result, ensure};
use resonance_content::field::{
    SAVE_POINT_RESOURCE, TREASURE_RESOURCE_BASE,
    document::{ModelKey, ModelMappings},
};
use resonance_importer::output::resource;
use std::path::Path;

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    names: &ModelMappings,
) -> Result<Vec<(u32, ModelKey)>> {
    let image = source.executable.as_ref();
    let resources = [
        SAVE_POINT_RESOURCE,
        TREASURE_RESOURCE_BASE,
        TREASURE_RESOURCE_BASE + 1,
        TREASURE_RESOURCE_BASE + 2,
    ];
    let mut services = Vec::new();
    for (index, id) in resources.into_iter().enumerate() {
        // Field initialization loads these four packages, independent of the
        // scenario's explicit ResolveScriptResource declarations.
        let call = image.slice(0x4c3649 + index as u32 * 18, 5)?;
        ensure!(call[0] == 0x68, "unknown service package selection");
        let source_name = image.text(pe::word(call, 1)?)?;
        let key = names.target(id)?;
        eprintln!("  Field service: {key} ({source_name})");
        let (mut model, _) = actor_model::cook(
            source,
            library,
            source_name,
            key.as_str(),
            actor_model::Origin::Shared,
        )?;
        model.native_resource = Some(id);
        resource(library, key, &model)?;
        services.push((id, key.clone()));
    }
    Ok(services)
}
