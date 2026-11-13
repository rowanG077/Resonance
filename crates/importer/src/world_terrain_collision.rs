//! One native terrain tile's collision section directly into a GLB mesh.
use anyhow::{Context, Result};
use resonance_content::{
    field::CollisionGroup,
    overworld::{TerrainSurface, collision_mesh},
};
use std::path::Path;

pub(crate) fn section(bytes: &[u8], index: usize) -> Result<&[u8]> {
    crate::native_archive::member(bytes, index, 5)?
        .filter(|member| !member.is_empty())
        .with_context(|| format!("missing tile section {index}"))
}

pub(crate) fn surface(native: u32) -> Result<TerrainSurface> {
    use TerrainSurface::*;
    Ok(match native {
        0 | 8 | 9 | 12 | 14 => Barrier,
        1 => Grassland,
        2 => Road,
        3 => Wasteland,
        4 => Snowfield,
        5 => Desert,
        6 => Forest,
        7 => DeepForest,
        10 => Beach,
        11 => Water,
        13 => Bridge,
        15 => Pier,
        _ => anyhow::bail!("unknown world collision surface {native}"),
    })
}

fn groups(bytes: &[u8]) -> Result<Vec<CollisionGroup>> {
    let mut groups = crate::field_core::collision_groups(bytes, false)?;
    for group in &mut groups {
        group.surface = surface(group.surface)?.index() as u32;
    }
    Ok(groups)
}

pub(crate) fn collision(tile: &[u8]) -> Result<Vec<u8>> {
    Ok(collision_mesh::encode(&groups(section(tile, 4)?)?)?)
}

pub fn cook(source: &Path, output: &Path) -> Result<()> {
    crate::output::convert_file(source, output, collision)
}
