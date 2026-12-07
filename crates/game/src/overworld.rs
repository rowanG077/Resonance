//! Overworld simulation. Rendering and original executable layouts stay outside gameplay.
pub mod camera;
pub mod cinematic;
pub mod collision;
pub mod enemies;
mod entry;
pub mod landmarks;
mod package;
mod portal;
pub mod scripts;
mod session;
pub use package::Prepared;
pub use portal::Portal;
pub use session::{Assets, Checkpoint, Input, Prompt, Session};
pub mod travel;
pub use resonance_content::overworld::{Position, TileCoordinate, World};

#[cfg(test)]
mod tests {
    use super::landmarks::tests::{arena, pool};
    use super::*;
    use anyhow::Result;
    use resonance_content::overworld::encounters::{
        Continent, Definition, Groups, Region, RegionGroups,
    };
    use resonance_content::overworld::{
        EncounterTables, Terrain, TerrainSurface,
        encounters::{Dock, Endpoint},
    };

    pub(super) fn tables() -> Definition {
        let continent = |world: u16| {
            let regions = (0..12)
                .map(|id| {
                    let groups = |period: u16| {
                        let group = 1000 + period * 100 + u16::from(id) * 2;
                        RegionGroups::Inline(
                            Terrain::ALL
                                .into_iter()
                                .map(|terrain| {
                                    (terrain, Groups::Symbols([pool(group), pool(group + 1)]))
                                })
                                .collect::<std::collections::BTreeMap<_, _>>()
                                .into(),
                        )
                    };
                    (
                        format!("region-{id}"),
                        Region {
                            id,
                            groups: groups(world),
                            later: (world == 1).then(|| groups(2)),
                        },
                    )
                })
                .collect();
            Continent {
                regions,
                arenas: Terrain::ALL
                    .into_iter()
                    .map(|terrain| (terrain, arena(world)))
                    .collect(),
                grid: vec![[0; 24]; 18],
                surface_terrain: Default::default(),
            }
        };
        let endpoint = |x| Endpoint {
            position: [x, 0],
            height: 0.,
        };
        let mut definition = Definition {
            default_group: Groups::Both(pool(1000)),
            surface_terrain: TerrainSurface::ALL
                .into_iter()
                .map(|surface| (surface, Some(Terrain::Grassland)))
                .collect(),
            sylvarant: continent(0),
            tethe_alla: continent(1),
            docks: vec![
                Dock {
                    land: endpoint(0),
                    sea: endpoint(200)
                };
                8
            ],
            later_story: 10_405_000,
        };
        definition
            .sylvarant
            .surface_terrain
            .insert(TerrainSurface::Water, None);
        definition.sylvarant.grid[1][1] = 3;
        definition
    }

    #[test]
    fn region_quadrants_symbols_and_story_switch_select_the_correct_encounter() -> Result<()> {
        use World::{Sylvarant, TetheAlla};
        let rules = EncounterTables::try_from(tables())?;
        let nw = Position::from_map([3199., 3199., 0.])?;
        let se = Position::from_map([3200., 3200., 0.])?;
        let grass = Some(TerrainSurface::Grassland);
        let water = Some(TerrainSurface::Water);
        // Map quadrant, symbol index and story boundary select the pool.
        for (world, point, floor, symbol, story, expected) in [
            (Sylvarant, nw, grass, 0, 0, Some(1000)),
            (Sylvarant, se, grass, 1, 0, Some(1007)),
            (Sylvarant, se, water, 0, 0, None),
            (Sylvarant, se, None, 0, 0, None),
            (Sylvarant, se, None, 0, 0, None),
            (Sylvarant, se, grass, 2, 0, None),
            (TetheAlla, se, grass, 0, 10_404_999, Some(1100)),
            (TetheAlla, se, grass, 1, 10_405_000, Some(1201)),
            (Sylvarant, se, grass, 0, i32::MAX, Some(1006)),
        ] {
            let contact = rules.lookup(world, point, floor, symbol, story);
            if story == 10_405_000 {
                assert_eq!(contact.as_ref().unwrap().arena, arena(1));
            }
            assert_eq!(
                contact.map(|c| c.group),
                expected.map(pool),
                "{world:?} {point:?} {floor:?} symbol {symbol}, story {story}"
            );
        }
        Ok(())
    }

    resonance_content::scenarios! {
        setup { let mut data = tables(); }
        mount_permissions_and_docks_follow_region_and_surface_rules {
            for (index, pair) in data.docks.iter_mut().enumerate() {
                pair.land.position[0] = 1000 + index as i32 * 5000;
                pair.land.height = 75.;
                pair.sea.position[0] = pair.land.position[0] + 300;
            }
            let rules = EncounterTables::try_from(data)?;
            let pier = Position::from_map([1000., 0., 75.])?;
            observe!("Noishe and ship access";
                !rules.noishe_available(World::Sylvarant, pier, &Default::default());
                rules.noishe_available(World::Sylvarant, pier, &[900].into());
                !rules.noishe_available(World::TetheAlla, pier, &[900].into());
                rules.noishe_available(World::TetheAlla, pier, &[911].into());
                rules.can_land(World::Sylvarant, Some(TerrainSurface::Grassland));
                !rules.can_land(World::Sylvarant, Some(TerrainSurface::Water));
                !rules.can_land(World::Sylvarant, None);
                rules.embark_destination(pier, Some(TerrainSurface::Grassland)).is_none();
            );
            let sea = rules
                .embark_destination(pier, Some(TerrainSurface::Pier))
                .unwrap();
            observe!("return to port";
                sea.map() => [1300., 0., 0.];
                rules.disembark_destination(sea) => Some(pier);
                rules.disembark_destination(sea.translated([200., 0., 0.])?).is_none();
                rules.disembark_destination(sea.translated([199., 0., 0.])?) => Some(pier);
            );
        }

        overlapping_docks_choose_the_last_pair_and_piers_keep_the_native_fallback {
            data.docks[7].sea.position[0] = 250;
            let rules = EncounterTables::try_from(data)?;
            let embark = |land| {
                rules
                    .embark_destination(land, Some(TerrainSurface::Pier))
                    .unwrap()
                    .map()[0]
            };
            let far = Position::from_map([50000., 10000., 0.])?;
            observe!("overlapping docks";
                embark(Position::from_map([0.;3])?) => 250.;
                embark(far) => 200.;
                rules.disembark_destination(far).is_none();
            );
        }
    }

    #[test]
    fn preparation_rejects_incomplete_and_dangling_encounter_data() {
        let mut invalid = tables();
        invalid.sylvarant.grid[0][0] = 20;
        assert!(EncounterTables::try_from(invalid).is_err());
        let mut invalid = tables();
        invalid.tethe_alla.grid.pop();
        assert!(EncounterTables::try_from(invalid).is_err());
        let mut invalid = tables();
        std::mem::swap(&mut invalid.sylvarant, &mut invalid.tethe_alla);
        assert!(EncounterTables::try_from(invalid).is_err());
    }
}
