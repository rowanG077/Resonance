//! Overworld simulation. Rendering and original executable layouts stay outside gameplay.
use symphonia_constants::StoryFlagBase;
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
use anyhow::Result;
use resonance_content::overworld::{
    EncounterTables, Terrain, TerrainSurface,
    encounters::{Dock, Endpoint},
};
pub use resonance_content::overworld::{Position, TileCoordinate, World};

/// The battle owner resolves this group through its weighted formation table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encounter {
    pub group: resonance_content::battle_rules::PoolKey,
    pub arena: resonance_content::battle_stage::document::Key,
    pub terrain: Terrain,
    pub area: u8,
}

pub struct Rules(EncounterTables);
impl Rules {
    pub fn new(tables: impl TryInto<EncounterTables, Error: Into<anyhow::Error>>) -> Result<Self> {
        tables.try_into().map(Self).map_err(Into::into)
    }

    pub fn area(&self, world: World, position: Position) -> u8 {
        let [column, row] = position.area_cell();
        self.0.definition().continent(world).grid[row][column]
    }

    pub fn terrain(&self, world: World, surface: Option<TerrainSurface>) -> Option<Terrain> {
        self.0.terrain(world, surface?)
    }

    /// Guidepost flags unlock Noishe independently for each travel region.
    pub fn noishe_available(
        &self,
        world: World,
        position: Position,
        event_flags: &std::collections::BTreeSet<u16>,
    ) -> bool {
        let base = match world {
            World::Sylvarant => StoryFlagBase::LongRangeSylvarantBank,
            World::TetheAlla => StoryFlagBase::LongRangeTetheallaBank,
        };
        event_flags.contains(&(base.raw() + u16::from(self.area(world, position))))
    }

    /// Rheaird landing requires a ground surface with a mapped terrain. The
    /// caller must also resolve any landmark contact before starting descent.
    pub fn can_land(&self, world: World, surface: Option<TerrainSurface>) -> bool {
        self.terrain(world, surface).is_some()
    }

    /// Embarking requires a pier. The native search chooses the
    /// last nearby endpoint, retaining pair zero if no other pier pair matches.
    pub fn embark_destination(
        &self,
        position: Position,
        surface: Option<TerrainSurface>,
    ) -> Option<Position> {
        if surface != Some(TerrainSurface::Pier) {
            return None;
        }
        let dock = self
            .last_dock(position, 2000, |dock| &dock.land)
            .or_else(|| self.0.definition().docks.first())?;
        Self::endpoint(&dock.sea)
    }

    /// Sailing cannot disembark along an arbitrary coast: only an authored sea
    /// endpoint within the strict 200-unit box offers the paired land position.
    pub fn disembark_destination(&self, position: Position) -> Option<Position> {
        Self::endpoint(&self.last_dock(position, 200, |dock| &dock.sea)?.land)
    }

    fn last_dock(
        &self,
        position: Position,
        radius: i32,
        endpoint: impl Fn(&Dock) -> &Endpoint,
    ) -> Option<&Dock> {
        let [x, z, _] = position.map();
        self.0.definition().docks.iter().rfind(|dock| {
            let [dx, dz] = endpoint(dock).position;
            (dx - x as i32).abs() < radius && (dz - z as i32).abs() < radius
        })
    }

    fn endpoint(point: &Endpoint) -> Option<Position> {
        let [x, z] = point.position;
        Position::from_map([x as f32, z as f32, point.height]).ok()
    }

    /// The player's named collision surface selects battle terrain. The enemy symbol
    /// supplies its variant and location. Neither lookup consumes gameplay RNG.
    pub fn lookup(
        &self,
        world: World,
        position: Position,
        surface: Option<TerrainSurface>,
        symbol_variant: u8,
        story: i32,
    ) -> Option<Encounter> {
        if symbol_variant > 1 {
            return None;
        }
        let terrain = self.terrain(world, surface)?;
        let area = self.area(world, position);
        let definition = self.0.definition();
        let later = world == World::TetheAlla && story >= definition.later_story;
        let groups = self.0.groups(world, later, area, terrain)?;
        Some(Encounter {
            group: groups.pair()[usize::from(symbol_variant)].clone(),
            // The later encounter set does not replace the world's arena table.
            arena: definition.continent(world).arenas[&terrain].clone(),
            terrain,
            area,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::landmarks::tests::{arena, pool};
    use super::*;
    use resonance_content::overworld::encounters::{
        Continent, Definition, Groups, Region, RegionGroups,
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
                    land: Endpoint {
                        position: [0, 0],
                        height: 0.
                    },
                    sea: Endpoint {
                        position: [200, 0],
                        height: 0.
                    }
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
        let encounters = Rules::new(tables())?;
        let northwest = Position::from_map([3199., 3199., 0.])?;
        let southeast = Position::from_map([3200., 3200., 0.])?;
        assert_eq!(
            encounters
                .lookup(
                    World::Sylvarant,
                    northwest,
                    Some(TerrainSurface::Grassland),
                    0,
                    0
                )
                .unwrap()
                .group,
            pool(1000)
        );
        assert_eq!(
            encounters
                .lookup(
                    World::Sylvarant,
                    southeast,
                    Some(TerrainSurface::Grassland),
                    1,
                    0
                )
                .unwrap()
                .group,
            pool(1007)
        );
        assert!(
            encounters
                .lookup(
                    World::Sylvarant,
                    southeast,
                    Some(TerrainSurface::Water),
                    0,
                    0
                )
                .is_none()
        );
        assert!(
            encounters
                .lookup(World::Sylvarant, southeast, None, 0, 0)
                .is_none()
        );
        assert!(
            encounters
                .lookup(World::Sylvarant, southeast, None, 0, 0)
                .is_none()
        );
        assert!(
            encounters
                .lookup(
                    World::Sylvarant,
                    southeast,
                    Some(TerrainSurface::Grassland),
                    2,
                    0
                )
                .is_none()
        );
        assert_eq!(
            encounters
                .lookup(
                    World::TetheAlla,
                    southeast,
                    Some(TerrainSurface::Grassland),
                    0,
                    10_404_999
                )
                .unwrap()
                .group,
            pool(1100)
        );
        let late = encounters
            .lookup(
                World::TetheAlla,
                southeast,
                Some(TerrainSurface::Grassland),
                1,
                10_405_000,
            )
            .unwrap();
        assert_eq!((late.group, late.arena), (pool(1201), arena(1)));
        assert_eq!(
            encounters
                .lookup(
                    World::Sylvarant,
                    southeast,
                    Some(TerrainSurface::Grassland),
                    0,
                    i32::MAX
                )
                .unwrap()
                .group,
            pool(1006)
        );
        Ok(())
    }

    #[test]
    fn mount_permissions_and_docks_follow_region_and_surface_rules() -> Result<()> {
        let mut data = tables();
        for (index, pair) in data.docks.iter_mut().enumerate() {
            pair.land.position[0] = 1000 + index as i32 * 5000;
            pair.land.height = 75.;
            pair.sea.position[0] = pair.land.position[0] + 300;
        }
        let rules = Rules::new(data)?;
        let pier = Position::from_map([1000., 0., 75.])?;
        assert!(!rules.noishe_available(World::Sylvarant, pier, &Default::default()));
        assert!(rules.noishe_available(World::Sylvarant, pier, &[900].into()));
        assert!(!rules.noishe_available(World::TetheAlla, pier, &[900].into()));
        assert!(rules.noishe_available(World::TetheAlla, pier, &[911].into()));
        assert!(rules.can_land(World::Sylvarant, Some(TerrainSurface::Grassland)));
        assert!(!rules.can_land(World::Sylvarant, Some(TerrainSurface::Water)));
        assert!(!rules.can_land(World::Sylvarant, None));
        assert!(
            rules
                .embark_destination(pier, Some(TerrainSurface::Grassland))
                .is_none()
        );
        let sea = rules
            .embark_destination(pier, Some(TerrainSurface::Pier))
            .unwrap();
        assert_eq!(sea.map(), [1300., 0., 0.]);
        assert_eq!(rules.disembark_destination(sea), Some(pier));
        assert!(
            rules
                .disembark_destination(sea.translated([200., 0., 0.])?)
                .is_none()
        );
        assert_eq!(
            rules.disembark_destination(sea.translated([199., 0., 0.])?),
            Some(pier)
        );
        Ok(())
    }

    #[test]
    fn overlapping_docks_choose_the_last_pair_and_piers_keep_the_native_fallback() -> Result<()> {
        let mut data = tables();
        data.docks[7].sea.position[0] = 250;
        let rules = Rules::new(data)?;
        assert_eq!(
            rules
                .embark_destination(Position::from_map([0.; 3])?, Some(TerrainSurface::Pier))
                .unwrap()
                .map()[0],
            250.
        );
        assert_eq!(
            rules
                .embark_destination(
                    Position::from_map([50000., 10000., 0.])?,
                    Some(TerrainSurface::Pier)
                )
                .unwrap()
                .map()[0],
            200.
        );
        assert!(
            rules
                .disembark_destination(Position::from_map([50000., 10000., 0.])?)
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn preparation_rejects_incomplete_and_dangling_encounter_data() {
        let mut invalid = tables();
        invalid.sylvarant.grid[0][0] = 20;
        assert!(Rules::new(invalid).is_err());
        let mut invalid = tables();
        invalid.tethe_alla.grid.pop();
        assert!(Rules::new(invalid).is_err());
        let mut invalid = tables();
        std::mem::swap(&mut invalid.sylvarant, &mut invalid.tethe_alla);
        assert!(Rules::new(invalid).is_err());
    }
}
