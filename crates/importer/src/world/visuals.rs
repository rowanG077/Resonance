//! World landmark models, skies and footstep artwork.
use super::*;
use crate::output::Stage;
use resonance_content::Required;

mod dust;

pub(crate) fn marker_key(world: usize, id: u8) -> Result<document::ModelKey> {
    let key = crate::world_markers::source_key(world, id)?;
    // Both guideposts decode to the same model. Steam's discovery points
    // have different geometry and textures on the two continents.
    if world == 1 && id == 17 {
        document::ModelKey::new(format!("{key}-tethe-alla"))
    } else {
        Ok(key)
    }
}

fn model(
    job: Import<'_>,
    resource: &str,
    key: &document::ModelKey,
    marker: Option<u8>,
) -> Result<()> {
    let owner = key.as_str();
    native!(package = job.source.package(resource)? =>
        matches!(package.len(), 1 | 19), "unexpected world visual package");
    let motion = if package.len() == 19 {
        package.reference(2)?.map(|name| (0, name))
    } else {
        None
    };
    let body = package.name(0, "world visual has no body")?;
    let (mut part, native, _) = job.model(owner).part(body, "body", motion.as_slice())?;
    for ((_, record), material) in native.draws().zip(&mut part.materials) {
        if marker.is_some() {
            material.alpha_cutoff = record.alpha_cutoff()?;
        } else {
            material.depth_write = false;
        }
    }
    publish_model(job.output, key, vec![part], None, marker)
}

pub(super) fn cook(job: Import<'_>) -> Result<()> {
    let image = job.source.image();
    let mut mappings = BTreeMap::new();
    for (world, address) in [0x86ff6c, 0x86ff74].into_iter().enumerate() {
        let directory = job.source.package(image.text(address)?)?;
        (directory.len() == 17).require("world marker directory changed")?;
        for entry in directory.references(0) {
            let (slot, resource) = entry?;
            let id = slot as u8 + 1;
            let target = marker_key(world, id)?;
            if !mappings.values().any(|owner| owner == &target) {
                model(job, resource, &target, Some(id))?;
            }
            mappings.insert(world as u32 * 256 + u32::from(id), target);
        }
    }
    job.output
        .save(document::MARKERS, &NativeBindings::new(mappings)?)?;
    for (name, address) in [("normal", 0x86fee4), ("late", 0x86fed8)] {
        model(
            job,
            image.text(address)?,
            &document::ModelKey::new(format!("world/models/skies/{name}"))?,
            None,
        )?;
    }
    dust::cook(job)?;
    eprintln!("  World markers/skies and four native footstep sprites cooked");
    Ok(())
}
