//! Named regions, encounter pools, and travel rules shared by the cooker and gameplay.
use super::*;
use crate::battle_rules::PoolKey;
use crate::battle_stage::document::Key as ArenaKey;
use anyhow::bail;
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
    Inline(TerrainGroups),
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

impl Continent {
    /// An early alias always selects its owner's original groups, even if the
    /// owner has a separate late table. Only explicit late aliases follow it.
    fn groups<'a>(
        &'a self,
        name: &str,
        region: &'a Region,
        later: bool,
    ) -> Result<&'a TerrainGroups> {
        let late = region.later.as_ref().filter(|_| later);
        let groups = late.unwrap_or(&region.groups);
        let owner = match groups {
            RegionGroups::Inline(table) => return Ok(table),
            RegionGroups::Shared(owner) => owner,
        };
        (owner != name).require_with(|| format!("region {name} refers to itself"))?;
        let target = self
            .regions
            .get(owner)
            .with_context(|| format!("region {name} refers to missing region {owner}"))?;
        match target
            .later
            .as_ref()
            .filter(|_| late.is_some())
            .unwrap_or(&target.groups)
        {
            RegionGroups::Inline(table) => Ok(table),
            RegionGroups::Shared(_) => {
                bail!("region {name} must refer directly to a region with inline groups")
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

/// Only encounter contacts resolve a region. The validated document owns
/// its tables directly, including aliases preserved by an authoring round trip.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "Definition")]
pub struct EncounterTables(Definition);

impl EncounterTables {
    pub fn area(&self, world: World, position: Position) -> u8 {
        let [column, row] = position.area_cell();
        self.0.continent(world).grid[row][column]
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
            .or_else(|| self.0.docks.first())?;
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
        self.0.docks.iter().rfind(|dock| {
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
        let definition = &self.0;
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
        &self.0
    }

    pub fn terrain(&self, world: World, surface: TerrainSurface) -> Option<Terrain> {
        self.0
            .continent(world)
            .surface_terrain
            .get(&surface)
            .or_else(|| self.0.surface_terrain.get(&surface))
            .copied()
            .flatten()
    }

    pub fn groups(&self, world: World, later: bool, id: u8, terrain: Terrain) -> Option<&Groups> {
        let continent = self.0.continent(world);
        let (name, region) = continent.regions.iter().find(|(_, r)| r.id == id)?;
        let table = continent.groups(name, region, later).ok()?;
        Some(table.get(&terrain).unwrap_or(&self.0.default_group))
    }
}

impl TryFrom<Definition> for EncounterTables {
    type Error = anyhow::Error;

    fn try_from(definition: Definition) -> Result<Self> {
        let tables = Self(definition);
        let definition = &tables.0;
        for world in [World::Sylvarant, World::TetheAlla] {
            let continent = definition.continent(world);
            (!continent.regions.is_empty()).require("world has no encounter regions")?;
            let mut ids = BTreeSet::new();
            for (name, region) in &continent.regions {
                (!name.is_empty() && ids.insert(region.id))
                    .require("empty region name or duplicate region ID")?;
                continent.groups(name, region, false)?;
                if region.later.is_some() {
                    (world == World::TetheAlla)
                        .require("later encounters apply only to Tethe'alla")?;
                    continent.groups(name, region, true)?;
                }
            }
            (continent.grid.len() == AREA_ROWS).require("invalid world region grids")?;
            continent
                .grid
                .iter()
                .flatten()
                .all(|id| ids.contains(id))
                .require("world region references an absent encounter area")?;
            TerrainSurface::ALL
                .into_iter()
                .filter_map(|s| tables.terrain(world, s))
                .all(|terrain| continent.arenas.contains_key(&terrain))
                .require("enabled encounter terrain has no arena")?;
        }
        for endpoint in definition
            .docks
            .iter()
            .flat_map(|dock| [&dock.land, &dock.sea])
        {
            let [x, z] = endpoint.position;
            ((0..WORLD_WIDTH as i32).contains(&x)
                && (0..WORLD_DEPTH as i32).contains(&z)
                && endpoint.height.is_finite())
            .require("invalid world travel endpoint")?;
        }
        Ok(tables)
    }
}
