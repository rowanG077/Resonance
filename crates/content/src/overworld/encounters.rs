//! Named regions, encounter pools, and travel rules shared by the cooker and gameplay.
use super::*;
use crate::battle_rules::PoolKey;
use crate::battle_stage::document::Key as ArenaKey;
use anyhow::{Context, bail};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_constants::StoryFlagBase;

#[cfg(test)]
mod tests;

#[symphonia_script::asset(PartialEq, Eq, PartialOrd, Ord)]
#[serde(untagged)]
pub enum Groups {
    Both(PoolKey),
    Symbols([PoolKey; 2]),
}
impl Groups {
    pub fn pair(&self) -> [&PoolKey; 2] {
        match self {
            Self::Both(group) => [group, group],
            Self::Symbols(pair) => [&pair[0], &pair[1]],
        }
    }
    pub fn new(pair: [PoolKey; 2]) -> Self {
        if pair[0] == pair[1] {
            Self::Both(pair[0].clone())
        } else {
            Self::Symbols(pair)
        }
    }
}

pub type TerrainGroups = BTreeMap<Terrain, Groups>;
pub type SurfaceTerrain = BTreeMap<TerrainSurface, Option<Terrain>>;

#[symphonia_script::asset]
#[serde(untagged)]
pub enum RegionGroups {
    Shared(String),
    Inline(Arc<TerrainGroups>),
}
#[symphonia_script::asset(omit_none, strict)]
pub struct Region {
    pub id: u8,
    pub groups: RegionGroups,
    pub later: Option<RegionGroups>,
}
#[symphonia_script::asset(strict)]
pub struct Continent {
    pub arenas: BTreeMap<Terrain, ArenaKey>,
    pub grid: Vec<[u8; AREA_COLUMNS]>,
    pub regions: BTreeMap<String, Region>,
    /// Overrides only the listed surfaces; null disables encounters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub surface_terrain: SurfaceTerrain,
}
#[symphonia_script::asset(strict)]
pub struct Endpoint {
    pub position: [i32; 2],
    #[serde(default, skip_serializing_if = "zero")]
    pub height: f32,
}
fn zero(value: &f32) -> bool {
    *value == 0.
}
#[symphonia_script::asset(strict)]
pub struct Dock {
    pub land: Endpoint,
    pub sea: Endpoint,
}
#[symphonia_script::asset(strict)]
pub struct Definition {
    pub default_group: Groups,
    pub surface_terrain: SurfaceTerrain,
    /// Ordered: overlapping docks select the last match; embark falls back to the first.
    pub docks: Vec<Dock>,
    pub later_story: i32,
    pub sylvarant: Continent,
    pub tethe_alla: Continent,
}

impl Definition {
    pub fn continent(&self, world: World) -> &Continent {
        match world {
            World::Sylvarant => &self.sylvarant,
            World::TetheAlla => &self.tethe_alla,
        }
    }
}

impl RegionGroups {
    /// Only an explicit late alias can select a target's late replacement.
    fn resolve(
        &self,
        continent: &Continent,
        name: &str,
        later: bool,
    ) -> Result<Arc<TerrainGroups>> {
        match self {
            Self::Inline(groups) => Ok(groups.clone()),
            Self::Shared(owner) => {
                ensure!(owner != name, "region {name} refers to itself");
                let target = continent
                    .regions
                    .get(owner)
                    .with_context(|| format!("region {name} refers to missing region {owner}"))?;
                match target
                    .later
                    .as_ref()
                    .filter(|_| later)
                    .unwrap_or(&target.groups)
                {
                    Self::Inline(groups) => Ok(groups.clone()),
                    Self::Shared(_) => {
                        bail!("region {name} must refer directly to a region with inline groups")
                    }
                }
            }
        }
    }
}

/// The battle owner resolves this group through its weighted formation table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encounter {
    pub group: PoolKey,
    pub arena: ArenaKey,
    pub terrain: Terrain,
    pub area: u8,
}

/// The validated document retains authored aliases. Grid IDs index its named regions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "Definition")]
pub struct EncounterTables {
    #[serde(flatten)]
    definition: Definition,
    #[serde(skip)]
    regions: [Vec<Option<PreparedRegion>>; 2],
    #[serde(skip)]
    surfaces: [[Option<Terrain>; SURFACES]; 2],
}

#[derive(Debug, Clone)]
struct PreparedRegion {
    early: Arc<TerrainGroups>,
    late: Arc<TerrainGroups>,
}

impl EncounterTables {
    pub fn area(&self, world: World, position: Position) -> u8 {
        let [column, row] = position.area_cell();
        self.definition.continent(world).grid[row][column]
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
        surface.is_some_and(|s| self.terrain(world, s).is_some())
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
            .or_else(|| self.definition.docks.first())?;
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
        self.definition.docks.iter().rfind(|dock| {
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
        let terrain = self.terrain(world, surface?)?;
        let area = self.area(world, position);
        let definition = &self.definition;
        let later = world == World::TetheAlla && story >= definition.later_story;
        let groups = self.groups(world, later, area, terrain)?;
        Some(Encounter {
            group: groups.pair()[usize::from(symbol_variant)].clone(),
            // The later encounter set does not replace the world's arena table.
            arena: definition.continent(world).arenas[&terrain].clone(),
            terrain,
            area,
        })
    }

    pub fn definition(&self) -> &Definition {
        &self.definition
    }

    pub fn terrain(&self, world: World, surface: TerrainSurface) -> Option<Terrain> {
        self.surfaces[world.index()][surface.index()]
    }

    pub fn groups(&self, world: World, later: bool, id: u8, terrain: Terrain) -> Option<&Groups> {
        let region = self.regions[world.index()].get(usize::from(id))?.as_ref()?;
        let groups = if later { &region.late } else { &region.early };
        Some(
            groups
                .get(&terrain)
                .unwrap_or(&self.definition.default_group),
        )
    }
}

impl TryFrom<Definition> for EncounterTables {
    type Error = anyhow::Error;

    fn try_from(definition: Definition) -> Result<Self> {
        let worlds = [World::Sylvarant, World::TetheAlla];
        let surfaces = worlds.map(|world| {
            let overrides = &definition.continent(world).surface_terrain;
            TerrainSurface::ALL.map(|surface| {
                overrides
                    .get(&surface)
                    .or_else(|| definition.surface_terrain.get(&surface))
                    .copied()
                    .flatten()
            })
        });
        let mut regions = [Vec::new(), Vec::new()];
        for world in worlds {
            let continent = definition.continent(world);
            let size = continent
                .regions
                .values()
                .map(|region| usize::from(region.id) + 1)
                .max()
                .context("world has no encounter regions")?;
            let by_id = &mut regions[world.index()];
            by_id.resize(size, None);
            for (name, region) in &continent.regions {
                let slot = &mut by_id[usize::from(region.id)];
                requirements!("empty region name or duplicate region ID" =>
                    !name.is_empty(), slot.is_none()
                );
                let early = region.groups.resolve(continent, name, false)?;
                let late = if let Some(groups) = &region.later {
                    requirements!("later encounters apply only to Tethe'alla" =>
                        world == World::TetheAlla
                    );
                    groups.resolve(continent, name, true)?
                } else {
                    early.clone()
                };
                *slot = Some(PreparedRegion { early, late });
            }
            requirements! {
                "invalid world region grids" => continent.grid.len() == AREA_ROWS;
                "world region references an absent encounter area" =>
                    continent
                        .grid
                        .iter()
                        .flatten()
                        .all(|&id| by_id.get(usize::from(id)).is_some_and(Option::is_some));
                "enabled encounter terrain has no arena" =>
                    surfaces[world.index()]
                        .iter()
                        .flatten()
                        .all(|terrain| continent.arenas.contains_key(terrain));
            }
        }
        for endpoint in definition
            .docks
            .iter()
            .flat_map(|dock| [&dock.land, &dock.sea])
        {
            let [x, z] = endpoint.position;
            requirements!("invalid world travel endpoint" =>
                (0..WORLD_WIDTH as i32).contains(&x),
                (0..WORLD_DEPTH as i32).contains(&z),
                endpoint.height.is_finite()
            );
        }
        Ok(Self {
            definition,
            regions,
            surfaces,
        })
    }
}
