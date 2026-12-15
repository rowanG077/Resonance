//! Native world encounter tables directly into named regions and dock rules.
use anyhow::{Context, Result, ensure};
use resonance_content::overworld::{
    Terrain, TerrainSurface,
    encounters::{
        Continent, Definition, Dock, Groups, Region, RegionGroups, SurfaceTerrain, TerrainGroups,
    },
};
use std::collections::BTreeMap;
use symphonia_constants::ArenaId;

pub fn pool_source_key(id: u16) -> Result<resonance_content::battle_rules::PoolKey> {
    resonance_content::battle_rules::PoolKey::new(format!("battle/encounter-pools/pool-{id:04}"))
}

const TERRAIN_COUNT: usize = 10;
const AREA_COUNT: usize = 12;
const AREA_SLOTS: usize = 21;
const ROWS: usize = 18;
const COLUMNS: usize = 24;
const SURFACES: usize = 16;
pub type NativeArea = [[u16; 2]; TERRAIN_COUNT];

const REGION_NAMES: [[&str; AREA_COUNT]; 2] = [
    [
        "iselia",
        "triet",
        "izoold",
        "palmacosta",
        "palmacosta-ranch",
        "thoda-island",
        "luin",
        "balacruf-mausoleum",
        "hima",
        "katz-village",
        "tower-of-salvation",
        "unassigned-region-11",
    ],
    [
        "fooji-mountains",
        "temple-of-earth",
        "sybak",
        "temple-of-lightning",
        "ozette",
        "tower-of-salvation",
        "flanoir",
        "altamira",
        "heimdall",
        "house-of-guidance-3",
        "toize-valley-mine",
        "house-of-guidance-6",
    ],
];

pub(crate) fn arena_key(id: u16) -> Result<resonance_content::battle_stage::document::Key> {
    crate::authoring::source_key(ArenaId::try_from(id)?)
}

fn native_surfaces(data: &[u8]) -> Result<Vec<[Option<Terrain>; 12]>> {
    data.as_chunks::<SURFACES>()
        .0
        .iter()
        .map(|row| {
            let mut values = [None; resonance_content::overworld::SURFACES];
            for (native, &id) in row.iter().enumerate() {
                let kind = crate::world_terrain_collision::surface(native as u32)?;
                if kind != TerrainSurface::Barrier {
                    values[kind.index()] = if id == u8::MAX {
                        None
                    } else {
                        Some(
                            *Terrain::ALL
                                .get(id as usize)
                                .context("invalid surface terrain")?,
                        )
                    };
                }
            }
            Ok(values)
        })
        .collect()
}

/// Preserve the native group IDs, terrain order and later-story threshold.
pub fn from_native(
    areas: &[Vec<Option<NativeArea>>],
    surface_table: &[u8],
    grids: &[u8],
    arena_table: &[u8],
    docks: Vec<Dock>,
    later_story: i32,
) -> Result<Definition> {
    ensure!(
        areas.len() == 3
            && areas.iter().all(|world| world.len() == AREA_SLOTS)
            && surface_table.len() == 2 * SURFACES
            && grids.len() == 2 * ROWS * COLUMNS
            && arena_table.len() == 2 * TERRAIN_COUNT,
        "invalid world encounter table dimensions"
    );
    let surfaces = native_surfaces(surface_table)?;
    let grids = grids
        .as_chunks::<{ ROWS * COLUMNS }>()
        .0
        .iter()
        .enumerate()
        .map(|(world, grid)| {
            ensure!(
                grid.iter()
                    .all(|&id| areas[world].get(id as usize).is_some_and(Option::is_some)),
                "world grid selects an absent encounter area"
            );
            if world == 1 {
                ensure!(
                    grid.iter()
                        .all(|&id| areas[2].get(id as usize).is_some_and(Option::is_some)),
                    "world grid selects an absent late encounter area"
                );
            }
            Ok(grid.as_chunks::<COLUMNS>().0.to_vec())
        })
        .collect::<Result<Vec<_>>>()?;
    let mut counts = BTreeMap::<[u16; 2], usize>::new();
    for pair in areas
        .iter()
        .flatten()
        .flatten()
        .flat_map(|area| area.iter())
    {
        *counts.entry(*pair).or_default() += 1;
    }
    let default = counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(pair, _)| pair)
        .unwrap_or([0; 2]);
    let pair_keys = |pair: [u16; 2]| -> Result<_> {
        Ok([pool_source_key(pair[0])?, pool_source_key(pair[1])?])
    };
    let compact = |area: NativeArea| -> Result<TerrainGroups> {
        Terrain::ALL
            .into_iter()
            .zip(area)
            .filter(|(_, pair)| *pair != default)
            .map(|(terrain, pair)| Ok((terrain, Groups::new(pair_keys(pair)?))))
            .collect()
    };
    let continent = |world: usize| -> Result<Continent> {
        let mut regions = BTreeMap::new();
        let mut owners = BTreeMap::<NativeArea, String>::new();
        let mut later_owners = BTreeMap::<NativeArea, String>::new();
        for (id, area) in areas[world].iter().enumerate() {
            let Some(&area) = area.as_ref() else {
                continue;
            };
            let name = REGION_NAMES[world]
                .get(id)
                .context("encounter region has no name")?
                .to_string();
            let groups = if let Some(owner) = owners.get(&area) {
                RegionGroups::Shared(owner.clone())
            } else {
                owners.insert(area, name.clone());
                RegionGroups::Inline(compact(area)?.into())
            };
            let later = if world == 1 {
                let late = *areas[2][id]
                    .as_ref()
                    .context("missing later encounter region")?;
                if late == area {
                    if matches!(groups, RegionGroups::Inline(_)) {
                        later_owners.entry(late).or_insert_with(|| name.clone());
                    }
                    None
                } else if let Some(owner) = later_owners.get(&late) {
                    Some(RegionGroups::Shared(owner.clone()))
                } else {
                    later_owners.insert(late, name.clone());
                    Some(RegionGroups::Inline(compact(late)?.into()))
                }
            } else {
                None
            };
            ensure!(
                regions
                    .insert(
                        name,
                        Region {
                            id: id as u8,
                            groups,
                            later
                        }
                    )
                    .is_none(),
                "duplicate encounter region name"
            );
        }
        let arenas = Terrain::ALL
            .into_iter()
            .zip(
                arena_table.as_chunks::<TERRAIN_COUNT>().0[world]
                    .iter()
                    .copied(),
            )
            .filter(|(terrain, _)| surfaces[world].contains(&Some(*terrain)))
            .map(|(terrain, id)| Ok((terrain, arena_key(u16::from(id))?)))
            .collect::<Result<_>>()?;
        let surface_terrain: SurfaceTerrain = surfaces[world]
            .iter()
            .enumerate()
            .filter_map(|(id, &terrain)| {
                (terrain != surfaces[0][id]).then_some((TerrainSurface::ALL[id], terrain))
            })
            .collect();
        Ok(Continent {
            arenas,
            grid: grids[world].clone(),
            regions,
            surface_terrain,
        })
    };
    Ok(Definition {
        default_group: Groups::new(pair_keys(default)?),
        surface_terrain: surfaces[0]
            .iter()
            .enumerate()
            .filter_map(|(id, &terrain)| terrain.map(|_| (TerrainSurface::ALL[id], terrain)))
            .collect(),
        docks,
        later_story,
        sylvarant: continent(0)?,
        tethe_alla: continent(1)?,
    })
}
