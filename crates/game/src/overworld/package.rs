//! Verified world loading. Runtime travel never discovers files while stepping.
use super::{
    Assets, TileCoordinate, World, collision,
    landmarks::{Locations, Progress},
};
use crate::menu::Resources;
use anyhow::{Context, Result};
use resonance_content::{overworld::Package, prepared::Files};
use resonance_events::{PersistentState, ResourceLibrary, WorldTarget};
use std::sync::Arc;
use symphonia_script::Program;

#[derive(Clone)]
pub struct Prepared {
    pub definition: Arc<Package>,
    pub menu: Arc<Resources>,
    pub resources: Arc<ResourceLibrary>,
    pub(super) program: Arc<Program>,
    pub(super) story_rules: Arc<super::scripts::Rules>,
}

impl std::ops::Deref for Prepared {
    type Target = Package;
    fn deref(&self) -> &Package {
        &self.definition
    }
}

impl Prepared {
    pub fn from_prepared(
        definition: Package,
        files: Arc<Files>,
        skits: Arc<resonance_content::skit::SkitCatalog>,
        programs: super::scripts::Programs,
        menu_scripts: Arc<crate::menu::script::Catalog>,
    ) -> Result<Self> {
        let fields = files.catalogue()?.clone();
        definition.validate_content(|path| files.contains_key(path))?;
        let data = Arc::new(resonance_content::session::SessionData::load(&files)?);
        skits.validate()?;
        let text = Arc::new(data.game_text(files.diagnostics())?);
        let resources = Arc::new(ResourceLibrary {
            library: files.library().cloned(),
            session_data: Some(data),
            text,
            skits: Some(skits),
            fields,
            ..Default::default()
        });
        Self::with_scripts(
            Arc::new(definition),
            files,
            resources,
            programs,
            menu_scripts,
        )
    }

    /// Re-enter with fresh code while keeping the world geometry and session data.
    pub fn with_scripts(
        definition: Arc<Package>,
        files: Arc<Files>,
        mut resources: Arc<ResourceLibrary>,
        programs: super::scripts::Programs,
        menu_scripts: Arc<crate::menu::script::Catalog>,
    ) -> Result<Self> {
        for (module, program) in &programs.landmark_modules {
            menu_scripts
                .check_event_links(program)
                .with_context(|| format!("link world landmark task module {module}"))?;
        }
        if !programs.landmark_modules.is_empty() || !resources.landmark_modules.is_empty() {
            Arc::make_mut(&mut resources).landmark_modules = programs.landmark_modules;
        }
        Ok(Self {
            story_rules: programs.rules,
            definition,
            menu: Resources::prepared(
                files,
                resources
                    .session_data
                    .clone()
                    .context("world session definitions are missing")?,
                Some(menu_scripts),
            ),
            resources,
            program: Arc::new(programs.scenario),
        })
    }

    pub fn namespace(&self) -> Result<&resonance_content::library::Library> {
        self.menu.files.library().context("world namespace missing")
    }

    pub fn resource_library(&self) -> Result<&resonance_content::library::Library> {
        self.resources.namespace().map_err(anyhow::Error::msg)
    }

    /// Entry from a known position uses the same progress for tile selection and startup.
    pub fn start(
        &self,
        state: super::travel::State,
        progress: PersistentState,
        play_time: crate::clock::PlayTime,
    ) -> Result<super::Session> {
        super::Session::enter(
            self.assets(state.world, &progress)?,
            state,
            progress,
            play_time,
        )
    }

    /// Build a destination without retiring the source's pending operation.
    /// Field exits, scripted returns, save recovery and capture all resolve the
    /// same prepared content before the new world acquires control.
    pub fn enter(
        &self,
        target: &WorldTarget,
        progress: PersistentState,
        play_time: crate::clock::PlayTime,
    ) -> Result<super::Session> {
        let world = match target {
            WorldTarget::Resume => {
                progress
                    .party
                    .as_ref()
                    .and_then(|party| party.travel.overworld.as_ref())
                    .context("world resume has no return position")?
                    .world
            }
            WorldTarget::Landmark { key, .. } => self.resource_library()?.entry(key)?.world,
            WorldTarget::Cinematic {
                key,
                original,
                following,
            } => {
                return super::Session::play_cinematic(
                    self, key, *original, following, progress, play_time,
                );
            }
        };
        super::Session::return_to_target(
            self.assets(world, &progress)?,
            target,
            progress,
            play_time,
        )
    }

    pub(super) fn locations(&self) -> Result<Locations> {
        Locations::new(self.landmarks.clone(), self.story_rules.clone())
    }

    /// Validate the actual completion placement against its staged persistent state.
    pub fn validate_destination(
        &self,
        destination: &resonance_events::SceneDestination,
        persistent: &PersistentState,
    ) -> Result<()> {
        let library = self.namespace()?;
        let party = persistent
            .party
            .as_ref()
            .context("world destination party missing")?;
        let state = match destination {
            resonance_events::SceneDestination::Field {
                field,
                position,
                heading,
            } => {
                library
                    .catalogue::<resonance_content::field::document::Definition>()?
                    .get(field)?;
                anyhow::ensure!(
                    position.iter().chain([heading]).all(|n| n.is_finite()),
                    "invalid field destination"
                );
                return Ok(());
            }
            resonance_events::SceneDestination::ResumeWorld => party
                .travel
                .overworld
                .clone()
                .context("world resume has no return position")?,
            resonance_events::SceneDestination::Landmark { key, direction } => {
                let mut locations = self.locations()?;
                locations.refresh(&Progress::saved(persistent, party, library))?;
                super::entry::resolve(
                    &locations,
                    &self.movement,
                    party.travel.overworld.as_ref(),
                    key,
                    *direction,
                )?
            }
        };
        state.validate_shape()?;
        let assets = self.assets(state.world, persistent)?;
        super::Session::prepare_travel(&assets, state, true)?;
        Ok(())
    }

    /// Both collision and presentation use this selection, including destroyed
    /// ranches and the late Tethe'alla terrain. Missing alternates fail preparation.
    pub fn terrain(
        &self,
        world: World,
        persistent: &PersistentState,
    ) -> Result<(
        collision::Terrain,
        std::collections::BTreeSet<TileCoordinate>,
    )> {
        let mut locations = self.locations()?;
        let party = persistent.party.as_ref().context("world party missing")?;
        let library = self.namespace()?;
        let progress = Progress::saved(persistent, party, library);
        locations.refresh(&progress)?;
        let alternates = self
            .story_rules
            .terrain_variants(&locations, &progress, world)?;
        let meshes = self.worlds[world.index()]
            .iter()
            .map(|tile| {
                let coordinate = TileCoordinate::new(tile.column, tile.row)?;
                let resources = if alternates.contains(&coordinate) {
                    tile.alternate
                        .as_ref()
                        .context("required world terrain variant is missing")?
                } else {
                    &tile.base
                };
                Ok((coordinate, collision::Mesh::new(&resources.ground)?))
            })
            .collect::<Result<Vec<_>>>()?;
        let terrain = collision::Terrain::new(meshes, self.movement.collision)?;
        Ok((terrain, alternates))
    }

    pub fn assets(&self, world: World, persistent: &PersistentState) -> Result<Arc<Assets>> {
        let (terrain, _) = self.terrain(world, persistent)?;
        Ok(self.bind(world, terrain))
    }

    /// The live world keeps the captured program, menu and namespace together.
    /// Only the selected terrain and active simulation tables vary by entry.
    pub(super) fn bind(&self, world: World, terrain: collision::Terrain) -> Arc<Assets> {
        Arc::new(Assets {
            prepared: self.clone(),
            world,
            terrain: Arc::new(terrain),
        })
    }
}

/// Use the same assembled package for ordinary entry, completion and script replacement.
#[cfg(test)]
pub(super) fn test_package(
    landmarks: resonance_content::overworld::Landmarks,
    files: Arc<Files>,
    resources: Arc<ResourceLibrary>,
    program: Arc<Program>,
) -> Result<Prepared> {
    use resonance_content::overworld::{
        TILE_COLUMNS, TILE_ROWS, TerrainSurface, TerrainTile, TileResources, Visuals,
    };
    let tiles = || {
        (0..TILE_ROWS)
            .flat_map(|row| {
                (0..TILE_COLUMNS).map(move |column| {
                    let resources = TileResources {
                        ground: vec![collision::tests::rectangle(
                            TerrainSurface::Grassland,
                            [-3200.; 2],
                            [3200.; 2],
                            0.,
                        )],
                        parts: vec![],
                    };
                    TerrainTile {
                        column: column as u8,
                        row: row as u8,
                        base: resources.clone(),
                        alternate: Some(resources),
                    }
                })
            })
            .collect()
    };
    let sky = super::landmarks::tests::marker(0, 1);
    Ok(Prepared {
        definition: Arc::new(Package {
            script: "world/scenario.sym".into(),
            movement: super::travel::tests::parameters(),
            encounters: Arc::new(super::tests::tables().try_into()?),
            landmarks: Arc::new(landmarks),
            worlds: [tiles(), tiles()],
            visuals: Visuals {
                dust: Default::default(),
                models: Default::default(),
                native_actors: Default::default(),
                skies: [sky.clone(), sky],
                sky_fog_colors: Default::default(),
                cinematics: Default::default(),
            },
            rheairds_item: None,
        }),
        menu: Resources::prepared(
            files,
            resources.session_data.clone().unwrap(),
            Some(crate::menu::script::Catalog::stock()?),
        ),
        resources,
        program,
        story_rules: super::scripts::fixture(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::landmarks::tests::{Global, definitions, location};
    use super::*;
    use resonance_content::overworld::Interaction;
    #[test]
    fn destroyed_landmarks_and_story_select_only_authored_terrain_variants() {
        let selected = |world: World, story, ranch, blocked| {
            let mut locations = Locations::from_test_data(definitions()).unwrap();
            if let Some(appearance) = locations.appearances.get_mut(&location(blocked)) {
                appearance.interaction = Interaction::Blocked;
            }
            let mut progress = super::super::landmarks::tests::progress();
            progress.set(Global::Story, story);
            progress.set(
                Global::PalmacostaRanchAssaultRoute,
                if ranch { 10_000 } else { 0 },
            );
            locations
                .story_rules
                .terrain_variants(&locations, &progress.view(), world)
                .unwrap()
                .into_iter()
                .map(|tile| (tile.column(), tile.row()))
                .collect::<Vec<_>>()
        };
        resonance_content::observe!(
            selected(World::Sylvarant, 0, false, 19) => [(10, 8)],
            selected(World::Sylvarant, 0, false, 16) => [(0, 6), (0, 7)],
            selected(World::Sylvarant, 0, true, 0) => [(9, 6)],
            selected(World::TetheAlla, 22_600_999, true, 19).is_empty(),
            selected(World::TetheAlla, 22_601_000, false, 0) => [(5, 5), (6, 5)],
        );
    }
}
