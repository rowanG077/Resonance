//! Native save circles and treasure chests use ordinary shared actor models.
use crate::actor_model;
use crate::prelude::*;
use resonance_content::field::{SAVE_POINT_RESOURCE, TREASURE_RESOURCE_BASE, document::ModelKey};

pub(crate) const RESOURCES: [u32; 4] = [
    SAVE_POINT_RESOURCE,
    TREASURE_RESOURCE_BASE,
    TREASURE_RESOURCE_BASE + 1,
    TREASURE_RESOURCE_BASE + 2,
];

pub(crate) fn cook(models: &mut crate::field_models::Models) -> Result<Vec<(u32, ModelKey)>> {
    let source = models.source;
    let image = source.executable.as_ref();
    read_rows(RESOURCES.into_iter().enumerate(), |(index, id)| {
        // Field initialization loads these four packages, independent of the
        // scenario's explicit ResolveScriptResource declarations.
        instruction!(image, 0x4c3649 + index as u32 * 18, "unknown service package selection";
            [0x68] => pointer: u32);
        let source_name = image.text(pointer)?;
        let key = models.names.target(id)?.clone();
        eprintln!("  Field service: {key} ({source_name})");
        let model = source
            .model(models.library, key.as_str())
            .actor(source_name, actor_model::Origin::Shared)?;
        models.install(id, &key, model)?;
        Ok((id, key))
    })
}
