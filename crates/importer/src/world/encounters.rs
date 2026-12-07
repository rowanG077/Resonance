//! Decode native regions and dock rules into validated world encounter tables.
use super::*;
use symphonia_constants::ArenaId;
use world::encounters::{Continent, Definition, Dock, Endpoint, Groups, Region, RegionGroups};
use world::{AREA_COLUMNS, AREA_ROWS, TERRAINS, Terrain, TerrainSurface};

type Area = [[u16; 2]; TERRAINS];

pub fn pool_source_key(id: u16) -> Result<resonance_content::battle_rules::PoolKey> {
    resonance_content::battle_rules::PoolKey::new(format!("battle/encounter-pools/pool-{id:04}"))
}

const REGION_NAMES: [[&str; 12]; 2] = [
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
    authoring::source_key(ArenaId::try_from(id)?)
}

pub(super) fn read(image: &PeImage) -> Result<world::EncounterTables> {
    // Sylvarant, Tethe'alla and later Tethe'alla. Count each pair as it
    // occurs, including alias entries, to select the most common default.
    let mut counts = BTreeMap::<[u16; 2], usize>::new();
    let areas: [[Option<Area>; 21]; 3] = read_array(|index| {
        let directory = image.word(0x8e5a3c + index as u32 * 4)?;
        let rows = image.rows::<4>(directory, 21)?;
        read_array(|slot| {
            let at = u32::from_le_bytes(rows[slot]);
            if at == 0 {
                return Ok(None);
            }
            let pairs = image.rows::<4>(at, TERRAINS)?;
            let area = read_array(|i| {
                let pair = [half(&pairs[i], 0)?, half(&pairs[i], 2)?];
                *counts.entry(pair).or_default() += 1;
                Ok(pair)
            })?;
            Ok(Some(area))
        })
    })?;
    let surfaces = stack_array(image, -0x24, &[(0x4b18f1, 8, 7)])?;
    // Read two row-major 24x18 grids. The calculations between runs
    // locate the query position without changing the grids.
    let grids = stack_array(
        image,
        -0x364,
        &[
            (0x4b1968, 158, 10),
            (0x4b1f97, 1, 10),
            (0x4b1fa7, 1, 10),
            (0x4b1fb3, 1, 10),
            (0x4b1fbf, 2, 10),
            (0x4b1fd9, 22, 10),
            (0x4b20b5, 31, 7),
        ],
    )?;
    let endpoint = |row: &[u8]| -> Result<Endpoint> {
        Ok(Endpoint {
            position: [pe::word(row, 0)? as i32, pe::word(row, 4)? as i32],
            height: f32::from_bits(pe::word(row, 8)?),
        })
    };
    let docks = read_rows(image.rows::<32>(0x7a35b8, 8)?, |row| {
        Ok(Dock {
            land: endpoint(&row[..16])?,
            sea: endpoint(&row[16..])?,
        })
    })?;
    // Both story phases select an arena by continent and terrain.
    let arenas = image.rows::<TERRAINS>(0x9190fc, 2)?;
    const CELLS: usize = AREA_ROWS * AREA_COLUMNS;
    requirements!("invalid world encounter table dimensions" =>
        surfaces.len() == 2 * 16, grids.len() == 2 * CELLS
    );
    let mut terrain = [[None; world::SURFACES]; 2];
    for (row, values) in surfaces.as_chunks::<16>().0.iter().zip(&mut terrain) {
        for (native, &id) in row.iter().enumerate() {
            let surface = terrain::surface(native as u32)?;
            if surface != TerrainSurface::Barrier && id != u8::MAX {
                values[surface.index()] = Some(
                    *Terrain::ALL
                        .get(id as usize)
                        .context("invalid surface terrain")?,
                );
            }
        }
    }
    let default = counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(pair, _)| pair)
        .unwrap_or_default();
    let groups = |[a, b]: [u16; 2]| -> Result<Groups> {
        Ok(Groups::new([pool_source_key(a)?, pool_source_key(b)?]))
    };
    let continent = |world: usize| -> Result<Continent> {
        let cells = &grids.as_chunks::<CELLS>().0[world];
        let covered = |index: usize| {
            cells
                .iter()
                .all(|&id| areas[index].get(id as usize).is_some_and(Option::is_some))
        };
        ensure!(
            covered(world),
            "world grid selects an absent encounter area"
        );
        ensure!(
            world == 0 || covered(2),
            "world grid selects an absent late encounter area"
        );
        let mut regions = BTreeMap::new();
        let mut owners = BTreeMap::<Area, String>::new();
        let mut later_owners = BTreeMap::new();
        for (id, area) in areas[world].iter().enumerate() {
            let Some(area) = *area else { continue };
            let name = REGION_NAMES[world]
                .get(id)
                .context("encounter region has no name")?
                .to_string();
            let bind = |known: &mut BTreeMap<Area, String>, area: Area| -> Result<_> {
                if let Some(owner) = known.get(&area) {
                    return Ok(RegionGroups::Shared(owner.clone()));
                }
                known.insert(area, name.clone());
                let pairs = Terrain::ALL
                    .into_iter()
                    .zip(area)
                    .filter(|(_, pair)| *pair != default);
                let table = read_table(pairs, |(t, pair)| Ok((t, groups(pair)?)))?;
                Ok(RegionGroups::Inline(std::sync::Arc::new(table)))
            };
            let groups = bind(&mut owners, area)?;
            let later = if world == 0 {
                None
            } else {
                let late = areas[2][id].context("missing later encounter region")?;
                if late != area {
                    Some(bind(&mut later_owners, late)?)
                } else {
                    if matches!(groups, RegionGroups::Inline(_)) {
                        later_owners.entry(late).or_insert_with(|| name.clone());
                    }
                    None
                }
            };
            declare!(regions, name => Region { id: id as u8, groups, later }, "duplicate encounter region name");
        }
        let enabled = Terrain::ALL
            .into_iter()
            .zip(arenas[world])
            .filter(|(t, _)| terrain[world].contains(&Some(*t)));
        let overrides = TerrainSurface::ALL.into_iter().zip(terrain[world]);
        Ok(Continent {
            regions,
            grid: cells.as_chunks::<AREA_COLUMNS>().0.to_vec(),
            arenas: read_table(enabled, |(t, id)| Ok((t, arena_key(id.into())?)))?,
            surface_terrain: overrides
                .filter(|(s, t)| *t != terrain[0][s.index()])
                .collect(),
        })
    };
    Definition {
        default_group: groups(default)?,
        surface_terrain: TerrainSurface::ALL
            .into_iter()
            .zip(terrain[0])
            .filter(|(_, t)| t.is_some())
            .collect(),
        docks,
        later_story: image.word(0x460397)? as i32,
        sylvarant: continent(0)?,
        tethe_alla: continent(1)?,
    }
    .try_into()
}
