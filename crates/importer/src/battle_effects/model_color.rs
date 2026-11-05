//! Native effect models use half-range RGB; the shared GC model pass uses white.
use super::*;

// Steam's neutral effect vertex is RGB128 (expanded source colors can be
// 129), whereas the GC effect mesh has RGB255. Opacity is full-range.
pub(super) fn normalized(mut color: [f32; 4]) -> [f32; 4] {
    for channel in &mut color[..3] {
        *channel = (*channel * 2.).min(1.);
    }
    color
}

pub(crate) fn normalize(
    library: &Path,
    scene: &resonance_content::ScenePart,
    model: &mut model::Model,
) -> Result<()> {
    if scene
        .materials
        .iter()
        .all(|material| material.additive_light)
    {
        return Ok(());
    }
    for (mesh, material) in model
        .meshes
        .iter_mut()
        .filter(|mesh| !mesh.indices.is_empty())
        .zip(&scene.materials)
    {
        if material.additive_light {
            continue;
        }
        for color in &mut mesh.colors {
            *color = normalized(*color);
        }
    }
    output::write(
        &library.join(&scene.mesh),
        &model.glb(&model.materials.tints())?,
    )
}
