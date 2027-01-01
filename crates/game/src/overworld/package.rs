//! Verified world loading. Runtime travel never discovers files while stepping.
use super::{Session, session::Arrival, travel::State};
use super::{
    TileCoordinate, World, collision,
    landmarks::{Locations, Progress},
};
use crate::clock::PlayTime;
use crate::menu::Resources;
use crate::prelude::*;
use resonance_content::overworld::landmarks::Key;
use resonance_content::overworld::{Package, document};
use resonance_events::{PersistentState, ResourceLibrary, SceneDestination, WorldTarget};
use symphonia_script::Program;

/// A pending transition owns its progress, never the launching VM or operation.
/// A portal supplies a precise pose. A scripted target resolves against the new package.
pub struct Entry {
    target: Destination,
    persistent: PersistentState,
    pub play_time: PlayTime,
}
enum Destination {
    Portal(State),
    Script(WorldTarget),
}
impl Entry {
    pub fn from_transition(previous: &crate::Live, world: Option<&Session>) -> Result<Self> {
        let target = match world {
            Some(session) if session.world_destination().is_some() => {
                Destination::Portal(session.portal_arrival()?)
            }
            _ => Destination::Script(
                previous
                    .events
                    .world
                    .world_transition
                    .as_ref()
                    .context("world transition is missing")?
                    .target
                    .clone(),
            ),
        };
        Ok(Self {
            target,
            persistent: previous.events.persistent_state()?,
            play_time: previous.play_time,
        })
    }

    pub fn start(self, prepared: &Prepared) -> Result<Session> {
        match self.target {
            Destination::Portal(state) => {
                prepared.arrive(state, self.persistent, self.play_time, Arrival::Portal)
            }
            Destination::Script(target) => prepared.enter(&target, self.persistent, self.play_time),
        }
    }
}

/// Story-selected geometry and the landmark state used to choose it.
/// Entry consumes these together. Language changes never replace the collision mesh.
pub struct Map {
    pub terrain: Arc<collision::Terrain>,
    pub(super) world: World,
    pub(super) alternates: Arc<BTreeSet<TileCoordinate>>,
    pub(super) locations: Locations,
}

#[derive(Clone)]
pub struct Prepared {
    pub definition: Arc<Package>,
    pub(super) menu: Resources,
    pub(super) resources: Arc<ResourceLibrary>,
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
        menu: Resources,
        skits: Arc<resonance_content::skit::SkitCatalog>,
        programs: super::scripts::Programs,
    ) -> Result<Self> {
        let fields = menu.files.catalogue()?.clone();
        definition.validate_content(|path| menu.files.contains_key(path))?;
        skits.validate()?;
        menu.session
            .namespace
            .validate_message_names(menu.files.diagnostics())?;
        let resources = Arc::new(ResourceLibrary {
            content: menu.session.clone().into(),
            skits: Some(skits),
            fields,
            ..Default::default()
        });
        Self::bind_scripts(Arc::new(definition), menu, resources, programs)
    }

    /// Re-enter with fresh code while keeping the world geometry and session data.
    pub fn with_scripts(
        &self,
        files: Arc<Files>,
        programs: super::scripts::Programs,
    ) -> Result<Self> {
        Self::bind_scripts(
            self.definition.clone(),
            self.menu.recapture(files)?,
            self.resources.clone(),
            programs,
        )
    }

    /// Artwork selected after entry belongs to the running world. Keep its
    /// linked controllers, event resources and script inputs together.
    pub fn with_models(
        &self,
        mut snapshot: Snapshot,
        models: &BTreeSet<document::ModelKey>,
    ) -> Result<Self> {
        let mut next = self.clone();
        let visuals = &mut Arc::make_mut(&mut next.definition).visuals;
        document::capture_models(&mut snapshot, &mut visuals.models, models)?;
        let files = next.menu.extend(&snapshot)?;
        self.menu
            .files
            .same_script_sources(files)
            .require("world artwork changed script sources")?;
        snapshot.check()?;
        Ok(next)
    }

    fn bind_scripts(
        definition: Arc<Package>,
        menu: Resources,
        mut resources: Arc<ResourceLibrary>,
        programs: super::scripts::Programs,
    ) -> Result<Self> {
        let menu_scripts = menu
            .scripts
            .as_ref()
            .context("missing world menu scripts")?;
        for (module, program) in &programs.landmark_modules {
            menu_scripts
                .check_event_links(program)
                .with_context(|| format!("link world landmark task module {module}"))?;
        }
        if !programs.landmark_tasks.is_empty() || !resources.landmark_tasks.is_empty() {
            Arc::make_mut(&mut resources).landmark_tasks = programs.landmark_tasks;
        }
        Ok(Self {
            story_rules: programs.rules,
            definition,
            menu,
            resources,
            program: Arc::new(programs.scenario),
        })
    }

    pub fn menu(&self) -> &Resources {
        &self.menu
    }

    pub fn resources(&self) -> &Arc<ResourceLibrary> {
        &self.resources
    }

    pub fn namespace(&self) -> &resonance_content::library::Library {
        &self.menu.session.namespace
    }

    /// Direct launch and portal transfer both arrive with an explicit pose.
    pub fn start(
        &self,
        state: State,
        progress: PersistentState,
        time: PlayTime,
    ) -> Result<Session> {
        self.arrive(state, progress, time, Arrival::Enter)
    }

    pub(super) fn arrive(
        &self,
        state: State,
        progress: PersistentState,
        time: PlayTime,
        arrival: Arrival,
    ) -> Result<Session> {
        let map = self.map_for(state.world, &progress)?;
        Session::construct(self, map, state, progress, time, arrival)
    }

    /// Build a destination without retiring the source's pending operation.
    /// Field exits, scripted returns, save recovery and capture all resolve the
    /// same prepared content before the new world acquires control.
    pub fn enter(
        &self,
        target: &WorldTarget,
        progress: PersistentState,
        play_time: PlayTime,
    ) -> Result<Session> {
        let landmark = match target {
            WorldTarget::Resume => None,
            WorldTarget::Landmark { key, direction } => Some((key, *direction)),
            WorldTarget::Cinematic {
                key,
                original,
                following,
            } => {
                return Session::play_cinematic(
                    self, key, *original, following, progress, play_time,
                );
            }
        };
        let (map, state) = self.placement(landmark, &progress)?;
        Session::construct(self, map, state, progress, play_time, Arrival::Return)
    }

    /// Cinematic validation and actual return use the same entrance, clearance
    /// and story-dependent tile selection. A failed stage leaves the caller alive.
    fn placement(
        &self,
        landmark: Option<(&Key, i16)>,
        persistent: &PersistentState,
    ) -> Result<(Map, State)> {
        let saved = persistent
            .party
            .as_ref()
            .and_then(|p| p.travel.overworld.as_ref());
        let world = match landmark {
            None => saved.context("world resume has no saved location")?.world,
            Some((key, _)) => self.namespace().entry(key)?.world,
        };
        let map = self.map_for(world, persistent)?;
        let mut state = match landmark {
            None => saved.unwrap().clone(),
            Some((key, direction)) => {
                super::entry::resolve(&map.locations, &self.movement, saved, key, direction)?
            }
        };
        state.validate_shape()?;
        (world == state.world).require("wrong prepared world terrain")?;
        state.position = map.locations.push_out(world, state.position, state.mount)?;
        Ok((map, state))
    }

    pub(super) fn validate_destination(
        &self,
        destination: &SceneDestination,
        persistent: &PersistentState,
    ) -> Result<()> {
        let landmark = match destination {
            SceneDestination::Field {
                field,
                position,
                heading,
            } => {
                self.resources.fields.resolve(field)?;
                position
                    .iter()
                    .chain([heading])
                    .all(|n| n.is_finite())
                    .require("invalid field destination")?;
                return Ok(());
            }
            SceneDestination::ResumeWorld => None,
            SceneDestination::Landmark { key, direction } => Some((key, *direction)),
        };
        let (map, state) = self.placement(landmark, persistent)?;
        Session::prepare_travel(self, &map, state, true).map(drop)
    }

    pub(super) fn terrain(
        &self,
        world: World,
        alternates: &BTreeSet<TileCoordinate>,
    ) -> Result<collision::Terrain> {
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
                Ok((coordinate, resources.collision.clone()))
            })
            .collect::<Result<Vec<_>>>()?;
        collision::Terrain::new(meshes, self.movement.collision)
    }

    pub fn map_for(&self, world: World, persistent: &PersistentState) -> Result<Map> {
        let progress = Progress::new(&persistent.memory, persistent, self.namespace())?;
        let locations = Locations::new(
            self.landmarks.clone(),
            self.story_rules.clone(),
            Some(&progress),
        )?;
        let alternates = self
            .story_rules
            .terrain_variants(&locations, &progress, world)?;
        Ok(Map {
            locations,
            world,
            terrain: Arc::new(self.terrain(world, &alternates)?),
            alternates: Arc::new(alternates),
        })
    }
}

/// Use the same assembled package for ordinary entry, completion and script replacement.
#[cfg(test)]
pub(super) fn test_package(
    landmarks: resonance_content::overworld::Landmarks,
    menu: Resources,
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
                        collision: collision::Mesh::new(&if (column, row) == (0, 0) {
                            super::travel::tests::tile(TerrainSurface::Grassland, 0.)
                        } else {
                            vec![collision::tests::rectangle(
                                TerrainSurface::Grassland,
                                [-3200.; 2],
                                [3200.; 2],
                                0.,
                            )]
                        })
                        .unwrap(),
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
            worlds: Arc::new([tiles(), tiles()]),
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
        resources: Arc::new(ResourceLibrary {
            content: menu.session.clone().into(),
            fields: menu
                .session
                .namespace
                .catalogue()?
                .select([resonance_content::field::document::Key::new("fields/test")?])?,
            skits: Some(Arc::new(resonance_content::skit::document::read(
                &menu.files,
            )?)),
            ..Default::default()
        }),
        menu,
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
            if let Some(appearance) = locations.edit(&location(blocked)) {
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
