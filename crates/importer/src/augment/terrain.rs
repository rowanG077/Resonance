//! Add the sharper Sylvarant pages without touching Steam materials or UVs.
use crate::prelude::*;
use crate::{media, native_archive, world_texture};
use resonance_formats::texture;

pub(super) fn install(
    source: &mut super::Disc,
    assets: output::Inputs<'_>,
    output: &Path,
) -> Result<usize> {
    const BANK: &str = "world/sylvarant/terrain";
    let members = assets
        .members
        .context("missing installed terrain bindings")?;
    let mut pages = BTreeSet::new();
    let tiles = read_rows(TILES, |&Tile(row, column, alternate, slots)| {
        let suffix = if alternate { "a" } else { "" };
        let tile = source.read(&format!("FIELD/{row:x}{column:x}{suffix}.dat"))?;
        let prefix = if alternate { "alternate-" } else { "" };
        let cell = format!("column-{column:02}-row-{row:02}");
        let mut upgrades = Vec::new();
        for &(gc, steam) in slots {
            let key = format!("{BANK}#{cell}-{prefix}part-0-slot-{steam}");
            let entry = members
                .media(&key)
                .with_context(|| format!("missing {key}"))?;
            (entry.source.as_str().ends_with(".ktx2")
                && entry.region().is_none()
                && pages.insert(entry.source.as_str()))
            .require_with(|| format!("expected a distinct whole texture for {key}"))?;
            upgrades.push((gc, entry.source.as_str()));
        }
        Ok((tile, upgrades))
    })?;
    parallel(tiles.iter(), tiles.len(), |(tile, upgrades)| {
        let model = native_archive::member(tile, 0, 5)?.context("missing terrain surface")?;
        let tpl = world_texture::model_palette(model)?;
        for &(gc, path) in upgrades {
            upgrade_texture(assets, output, path, tpl, gc)?;
        }
        Ok(())
    })?;
    // Keep every alias of an enhanced page. A loose page already declares
    // its own slot, so only the collection-backed names need explicit rows.
    let prefix = format!("{BANK}#");
    let rows = members
        .bindings()
        .filter(|(name, entry)| {
            name.starts_with(&prefix)
                && pages.contains(entry.source.as_str())
                && members.supplier(name) != Some(entry.source.as_str())
        })
        .collect::<BTreeMap<_, _>>();
    output.save(format!("{BANK}{}", media::SUFFIX), &rows)?;
    Ok(pages.len())
}

/// The disc has only the top level. Keep Steam's original mip chain below it.
pub(super) fn upgrade_texture(
    assets: output::Inputs<'_>,
    output: &Path,
    path: &str,
    tpl: &[u8],
    index: usize,
) -> Result<()> {
    let top = world_texture::Texture::read(tpl, index)?.base()?;
    native!(levels = texture::ktx2(&output::read(&assets.root.join(path))?)? =>
        top.width == 2 * levels[0].width && top.height == 2 * levels[0].height,
        "unexpected texture dimensions for {path}");
    let mut levels = levels;
    levels.insert(0, top);
    output.save_bytes(path, &crate::texture::lossless(&levels)?)
}

// Row, column, alternate, and (TPL index, Steam texture slot) on the first
// surface. Only the first tile using each shared page supplies its sharper mip.
// Solid fills and near-uniform pages stay on Steam.
struct Tile(u8, u8, bool, &'static [(usize, usize)]);

#[rustfmt::skip]
const TILES: &[Tile] = &[
    Tile(0, 0, false, &[(0, 8), (4, 2), (5, 5), (6, 4), (7, 7), (8, 9), (10, 11)]),
    Tile(0, 1, false, &[(1, 13)]),
    Tile(0, 2, false, &[(4, 5), (6, 6)]),
    Tile(0, 3, false, &[(1, 4), (7, 8), (9, 9), (10, 10)]),
    Tile(0, 4, false, &[(2, 1)]),
    Tile(0, 5, false, &[(1, 1), (3, 3), (7, 6)]),
    Tile(0, 6, false, &[(5, 8), (10, 10), (11, 11)]),
    Tile(0, 6, true, &[(11, 11), (12, 12)]),
    Tile(0, 7, false, &[(0, 7), (2, 11), (10, 8)]),
    Tile(0, 7, true, &[(8, 11), (12, 12)]),
    Tile(1, 0, false, &[(6, 5), (7, 6), (9, 7)]),
    Tile(1, 4, false, &[(4, 7), (7, 6)]),
    Tile(1, 6, false, &[(5, 8)]),
    Tile(2, 3, false, &[(5, 7), (9, 8)]),
    Tile(2, 4, false, &[(1, 8), (2, 5), (3, 9), (5, 6), (6, 4), (8, 10), (11, 11)]),
    Tile(2, 5, false, &[(4, 6), (8, 9)]),
    Tile(2, 6, false, &[(12, 13)]),
    Tile(2, 8, false, &[(4, 5)]),
    Tile(2, 10, false, &[(7, 8), (9, 9)]),
    Tile(2, 10, true, &[(2, 9)]),
    Tile(3, 0, false, &[(1, 7), (2, 8), (7, 10)]),
    Tile(3, 1, false, &[(6, 11), (8, 10)]),
    Tile(3, 3, false, &[(3, 12)]),
    Tile(3, 4, false, &[(5, 16), (6, 12), (16, 18), (17, 19)]),
    Tile(3, 5, false, &[(5, 6), (9, 10)]),
    Tile(3, 6, false, &[(5, 7), (10, 8)]),
    Tile(3, 7, false, &[(6, 14), (10, 15), (11, 16), (12, 10), (13, 11)]),
    Tile(3, 8, false, &[(3, 8), (4, 15), (7, 12), (14, 13), (15, 14)]),
    Tile(4, 3, false, &[(3, 16), (6, 12), (14, 13)]),
    Tile(4, 4, false, &[(2, 6)]),
    Tile(4, 8, false, &[(9, 12)]),
    Tile(5, 0, false, &[(11, 11)]),
    Tile(5, 1, false, &[(4, 10), (9, 11)]),
    Tile(5, 3, false, &[(6, 8)]),
    Tile(5, 9, false, &[(7, 7)]),
    Tile(6, 0, false, &[(1, 12), (7, 6), (8, 7), (10, 9), (12, 14), (13, 10), (14, 11)]),
    Tile(6, 0, true, &[(4, 11), (5, 12)]),
    Tile(6, 1, false, &[(5, 6)]),
    Tile(6, 2, false, &[(4, 5), (5, 6)]),
    Tile(6, 3, false, &[(8, 13), (11, 14), (14, 15)]),
    Tile(6, 8, false, &[(9, 9), (11, 10)]),
    Tile(7, 0, false, &[(10, 10)]),
    Tile(7, 5, false, &[(4, 9), (5, 10), (7, 11)]),
    Tile(7, 5, true, &[(9, 11)]),
    Tile(7, 6, true, &[(11, 12)]),
    Tile(7, 7, false, &[(4, 7)]),
    Tile(7, 10, false, &[(6, 10), (7, 11), (8, 12)]),
    Tile(8, 5, false, &[(0, 5), (3, 6), (5, 7)]),
    Tile(8, 6, false, &[(1, 9)]),
    Tile(8, 10, false, &[(2, 2), (3, 3), (4, 4), (6, 6)]),
    Tile(8, 10, true, &[(6, 6)]),
];
