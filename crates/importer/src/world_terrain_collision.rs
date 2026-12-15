//! Collision surface order used by terrain and encounter tables.
use anyhow::Result;
use resonance_content::overworld::TerrainSurface;

pub fn surface(native: u32) -> Result<TerrainSurface> {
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
