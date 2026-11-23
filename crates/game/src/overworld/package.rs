//! Verified world loading. Runtime travel never discovers files while stepping.
use super::{
    Assets, TileCoordinate, World, collision,
    landmarks::{Locations, Progress},
};
use anyhow::{Context, Result};
use resonance_content::{
    overworld::{Package, TileResources},
    prepared::Files,
};
use resonance_events::{PersistentState, ResourceLibrary};
use std::sync::Arc;
use symphonia_script::Program;

pub struct Prepared {
    pub definition: Arc<Package>,
    pub files: Arc<Files>,
    pub resources: Arc<ResourceLibrary>,
    program: Arc<Program>,
    story_rules: Arc<super::scripts::Rules>,
}

impl Prepared {
    pub fn from_prepared(
        definition: Package,
        files: Arc<Files>,
        skits: Arc<resonance_content::skit::SkitCatalog>,
        available_fields: resonance_content::field::document::Catalogue,
        programs: &crate::screen_resources::Programs,
    ) -> Result<Self> {
        definition.validate_content(|path| files.contains_key(path))?;
        let data = Arc::new(resonance_content::session::SessionData::load(&files)?);
        skits.validate()?;
        let text = Arc::new(data.game_text(files.diagnostics())?);
        let resources = Arc::new(ResourceLibrary {
            library: files.library().cloned(),
            menu_data: data.rules.clone(),
            session_data: Some(data),
            text,
            skits: Some(skits),
            messages: files.json_or_default(definition.messages.as_deref())?,
            fields: available_fields,
            ..Default::default()
        });
        let program = programs.program(&files, &definition.script)?;
        for location in definition.landmarks.worlds.iter().flatten() {
            if let Some(resonance_content::overworld::landmarks::LocationEvent::Task { function }) =
                &location.event
            {
                let module = program
                    .authored()
                    .context("authored landmark task requires an authored world program")?;
                let task = module
                    .functions
                    .iter()
                    .find(|task| &task.name == function)
                    .with_context(|| format!("landmark task {function} is missing"))?;
                anyhow::ensure!(
                    task.is_task && task.results == 0,
                    "landmark handler must be a task without a result: {function}"
                );
                symphonia_script_vm::Vm::validate_values(
                    &program,
                    task.entry,
                    &[ResourceLibrary::asset(&location.key), 0.into()],
                )
                .with_context(|| format!("landmark {} task {function}", location.key))?;
            }
        }

        let story_rules =
            super::scripts::Rules::prepare(&mut Default::default(), &files.script_sources()?)?;
        Ok(Self {
            story_rules,
            definition: Arc::new(definition),
            files,
            resources,
            program,
        })
    }

    /// Validate the actual completion placement against its staged persistent state.
    pub fn validate_destination(
        &self,
        destination: &resonance_events::SceneDestination,
        persistent: &PersistentState,
    ) -> Result<()> {
        let library = self.files.library().context("world namespace missing")?;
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
                let mut locations = Locations::new(
                    Arc::new(self.definition.landmarks.clone()),
                    self.story_rules.clone(),
                )?;
                locations.refresh(&Progress::new(
                    &persistent.memory,
                    party,
                    &persistent.event_flags,
                    &persistent.script_state,
                    library,
                ))?;
                super::entry::resolve(
                    &locations,
                    &self.definition.movement,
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
    pub fn terrain<'a>(
        &'a self,
        world: World,
        persistent: &PersistentState,
    ) -> Result<Vec<(TileCoordinate, &'a TileResources)>> {
        let mut locations = Locations::new(
            Arc::new(self.definition.landmarks.clone()),
            self.story_rules.clone(),
        )?;
        let party = persistent.party.as_ref().context("world party missing")?;
        let progress = Progress::new(
            &persistent.memory,
            party,
            &persistent.event_flags,
            &persistent.script_state,
            self.files.library().context("world namespace missing")?,
        );
        locations.refresh(&progress)?;
        let alternates = self
            .story_rules
            .terrain_variants(&locations, &progress, world)?;
        self.definition.worlds[world.index()]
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
                Ok((coordinate, resources))
            })
            .collect()
    }

    /// Build collision from the same selected tiles used to draw this world.
    pub fn collision(
        &self,
        tiles: &[(TileCoordinate, &TileResources)],
    ) -> Result<collision::Terrain> {
        let meshes = tiles
            .iter()
            .map(|(coordinate, resources)| {
                Ok((*coordinate, collision::Mesh::new(&resources.ground)?))
            })
            .collect::<Result<Vec<_>>>()?;
        collision::Terrain::new(meshes, self.definition.movement.collision)
    }

    pub fn assets(&self, world: World, persistent: &PersistentState) -> Result<Arc<Assets>> {
        let terrain = self.collision(&self.terrain(world, persistent)?)?;
        Ok(Arc::new(Assets {
            files: self.files.clone(),
            world,
            terrain: Arc::new(terrain),
            rules: Arc::new(super::Rules::new(self.definition.encounters.clone())?),
            movement: Arc::new(self.definition.movement.clone()),
            landmarks: Arc::new(self.definition.landmarks.clone()),
            program: self.program.clone(),
            story_rules: self.story_rules.clone(),
            resources: self.resources.clone(),
            rheairds_item: self.definition.rheairds_item.clone(),
        }))
    }
}

/// Reuse the scene's actual namespace and collision fixture for completion/lifecycle tests.
#[cfg(test)]
pub(super) fn test_prepared(assets: &Assets) -> Result<Prepared> {
    use resonance_content::overworld::{
        TILE_COLUMNS, TILE_ROWS, TerrainSurface, TerrainTile, Visuals,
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
            messages: None,
            movement: (*assets.movement).clone(),
            encounters: assets.rules.0.clone(),
            landmarks: (*assets.landmarks).clone(),
            worlds: [tiles(), tiles()],
            visuals: Visuals {
                dust: Default::default(),
                models: Default::default(),
                native_actors: Default::default(),
                skies: [sky.clone(), sky],
                cinematics: Default::default(),
            },
            rheairds_item: assets.rheairds_item.clone(),
        }),
        files: assets.files.clone(),
        resources: assets.resources.clone(),
        program: assets.program.clone(),
        story_rules: assets.story_rules.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::landmarks::tests::{Global, location};
    use super::*;
    use resonance_content::overworld::Interaction;
    #[test]
    fn destroyed_landmarks_and_story_select_only_authored_terrain_variants() {
        let selected = |world: World, story, ranch, blocked| {
            let mut locations = Locations::new(
                Arc::new(super::super::landmarks::tests::definitions()),
                super::super::scripts::fixture(),
            )
            .unwrap();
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
        assert_eq!(selected(World::Sylvarant, 0, false, 19), [(10, 8)]);
        assert_eq!(selected(World::Sylvarant, 0, false, 16), [(0, 6), (0, 7)]);
        assert_eq!(selected(World::Sylvarant, 0, true, 0), [(9, 6)]);
        assert!(selected(World::TetheAlla, 22_600_999, true, 19).is_empty());
        assert_eq!(
            selected(World::TetheAlla, 22_601_000, false, 0),
            [(5, 5), (6, 5)]
        );
    }
}
