//! World landmark models, skies and footstep artwork.
use super::*;

mod dust;

pub(crate) fn marker_key(world: usize, id: u8) -> Result<document::ModelKey> {
    let key = resonance_importer::world_markers::source_key(world, id)?;
    // Both guideposts decode to the same model. Steam's discovery points
    // have different geometry and textures on the two continents.
    if world == 1 && id == 17 {
        document::ModelKey::new(format!("{key}-tethe-alla"))
    } else {
        Ok(key)
    }
}

fn model(
    source: &Source,
    library: &Path,
    resource: &str,
    key: &document::ModelKey,
    marker: Option<u8>,
) -> Result<()> {
    let owner = key.as_str();
    let bytes = source.require(resource)?;
    let package = Package::parse(&bytes)?;
    ensure!(
        matches!(package.len(), 1 | 19),
        "unexpected world visual package"
    );
    let motions = if package.len() == 19 {
        package
            .reference(2)?
            .map(|name| vec![(0, name.to_owned())])
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let body = package.reference(0)?.context("world visual has no body")?;
    let (mut part, native) = preview_model::part(source, library, body, owner, "body", &motions)?;
    part.autoplay = !part.clips.is_empty();
    for (mesh, material) in native
        .meshes
        .iter()
        .filter(|mesh| !mesh.indices.is_empty())
        .zip(&mut part.materials)
    {
        if marker.is_some() {
            material.alpha_cutoff =
                native.materials.records[usize::from(mesh.material)].alpha_cutoff()?;
        } else {
            material.depth_write = false;
        }
    }
    resonance_importer::output::resource(
        library,
        key,
        &document::Model {
            parts: vec![part],
            rider: None,
            marker_presentation: match marker {
                Some(1) => document::MarkerPresentation::Portal,
                Some(17) => document::MarkerPresentation::FieldPoint,
                _ => Default::default(),
            },
        },
    )
}

pub(super) fn cook(source: &Source, library: &Path, image: &pe::Image) -> Result<()> {
    let mut mappings = BTreeMap::new();
    for (world, address) in [0x86ff6c, 0x86ff74].into_iter().enumerate() {
        let bytes = source.require(image.text(address)?)?;
        let directory = Package::parse(&bytes)?;
        ensure!(directory.len() == 17, "world marker directory changed");
        for slot in 0..directory.len() {
            let Some(resource) = directory.reference(slot)? else {
                continue;
            };
            let id = slot as u8 + 1;
            let target = marker_key(world, id)?;
            if !mappings.values().any(|owner| owner == &target) {
                model(source, library, resource, &target, Some(id))?;
            }
            mappings.insert(world as u32 * 256 + u32::from(id), target);
        }
    }
    output::json(
        &library.join(document::MARKERS),
        &NativeBindings::new(mappings)?,
    )?;
    for (name, address) in [("normal", 0x86fee4), ("late", 0x86fed8)] {
        model(
            source,
            library,
            image.text(address)?,
            &document::ModelKey::new(format!("world/models/skies/{name}"))?,
            None,
        )?;
    }
    dust::cook(source, library, image)?;
    eprintln!("  World markers/skies and four native footstep sprites cooked");
    Ok(())
}
