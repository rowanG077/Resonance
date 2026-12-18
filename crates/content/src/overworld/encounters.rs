//! Named regions, encounter pools, and travel rules shared by the cooker and gameplay.
use super::*;
use crate::battle_rules::PoolKey;
use crate::battle_stage::document::Key as ArenaKey;
use anyhow::{Context, bail};
use std::{collections::BTreeMap, sync::Arc};

#[cfg(test)]
mod tests;

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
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

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub enum RegionGroups {
    Shared(String),
    Inline(Arc<TerrainGroups>),
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub id: u8,
    pub groups: RegionGroups,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub later: Option<RegionGroups>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Continent {
    pub arenas: BTreeMap<Terrain, ArenaKey>,
    pub grid: Vec<[u8; AREA_COLUMNS]>,
    pub regions: BTreeMap<String, Region>,
    /// Overrides only the listed surfaces; null disables encounters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub surface_terrain: SurfaceTerrain,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub position: [i32; 2],
    #[serde(default, skip_serializing_if = "zero")]
    pub height: f32,
}
fn zero(value: &f32) -> bool {
    *value == 0.
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Dock {
    pub land: Endpoint,
    pub sea: Endpoint,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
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
                ensure!(
                    !name.is_empty() && slot.is_none(),
                    "empty region name or duplicate region ID"
                );
                let early = region.groups.resolve(continent, name, false)?;
                let late = if let Some(groups) = &region.later {
                    ensure!(
                        world == World::TetheAlla,
                        "later encounters apply only to Tethe'alla"
                    );
                    groups.resolve(continent, name, true)?
                } else {
                    early.clone()
                };
                *slot = Some(PreparedRegion { early, late });
            }
            ensure!(
                continent.grid.len() == AREA_ROWS,
                "invalid world region grids"
            );
            ensure!(
                continent
                    .grid
                    .iter()
                    .flatten()
                    .all(|&id| by_id.get(usize::from(id)).is_some_and(Option::is_some)),
                "world region references an absent encounter area"
            );
            ensure!(
                surfaces[world.index()]
                    .iter()
                    .flatten()
                    .all(|terrain| continent.arenas.contains_key(terrain)),
                "enabled encounter terrain has no arena"
            );
        }
        for endpoint in definition
            .docks
            .iter()
            .flat_map(|dock| [&dock.land, &dock.sea])
        {
            let [x, z] = endpoint.position;
            ensure!(
                (0..WORLD_WIDTH as i32).contains(&x)
                    && (0..WORLD_DEPTH as i32).contains(&z)
                    && endpoint.height.is_finite(),
                "invalid world travel endpoint"
            );
        }
        Ok(Self {
            definition,
            regions,
            surfaces,
        })
    }
}
