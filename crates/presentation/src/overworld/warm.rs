//! Warm up the live renderer at boot for worlds covered by the startup package.
use super::*;
use crate::native::MeshMaterial3d;

#[derive(Resource)]
pub(super) struct Draws {
    gpu: crate::gpu_prepare::Shared,
    pub(super) assets_ready: bool,
}

#[derive(Clone)]
pub(crate) enum Commit {
    Transition(Option<resonance_events::Operation>),
    Loaded,
}

/// The real destination stays private while the production renderer prepares it.
#[derive(Resource)]
pub(crate) struct Candidate {
    session: crate::new_game::Session,
    commit: Commit,
    since: std::time::Instant,
    _loads: crate::loading::LoadTasks,
}
impl Candidate {
    pub(super) fn scene(&self) -> &Scene {
        self.session.overworld().unwrap()
    }
    pub(crate) fn begin(
        world: &mut World,
        session: crate::new_game::Session,
        commit: Commit,
    ) -> Result<()> {
        anyhow::ensure!(
            session.overworld().is_some(),
            "world graphics require a world candidate"
        );
        anyhow::ensure!(
            !world.contains_resource::<Draws>() && !world.contains_resource::<Self>(),
            "world graphics preparation already active"
        );
        let loads = world
            .resource::<crate::loading::Resident>()
            .scope(session.files());
        world
            .resource::<crate::loading::Resident>()
            .active
            .store(false, Ordering::Release);
        world.insert_resource(Self {
            session,
            commit,
            since: std::time::Instant::now(),
            _loads: loads,
        });
        Draws::start(world, false);
        Ok(())
    }
    pub(crate) fn commit(&self) -> &Commit {
        &self.commit
    }
    pub(crate) fn ready(&self, world: &World) -> Result<bool> {
        Draws::ready(
            world,
            self.since,
            "world graphics preparation",
            "world pipeline",
        )
    }
    pub(crate) fn take(world: &mut World) -> (crate::new_game::Session, Commit) {
        let files = world.resource::<Self>().session.files();
        world
            .resource::<crate::loading::Resident>()
            .files
            .install(files);
        world.remove_resource::<Draws>();
        let candidate = world.remove_resource::<Self>().unwrap();
        (candidate.session, candidate.commit)
    }
    pub(crate) fn abort(world: &mut World) {
        if world.remove_resource::<Self>().is_some() {
            world.remove_resource::<Draws>();
            super::retire(world);
            world
                .resource::<crate::loading::Resident>()
                .active
                .store(true, Ordering::Release);
        }
    }
}

impl Draws {
    fn start(world: &mut World, assets_ready: bool) {
        world.insert_resource(Self {
            gpu: crate::gpu_prepare::Shared::new(world),
            assets_ready,
        });
    }
    fn ready(
        world: &World,
        since: std::time::Instant,
        operation: &str,
        pipeline: &str,
    ) -> Result<bool> {
        anyhow::ensure!(since.elapsed().as_secs() < 120, "{operation} timed out");
        world
            .resource::<Self>()
            .gpu
            .0
            .lock()
            .unwrap()
            .ready(pipeline)
    }
    pub(super) fn fail(&self, scope: &str, error: anyhow::Error) {
        self.gpu
            .0
            .lock()
            .unwrap()
            .error
            .get_or_insert_with(|| format!("{scope}: {error:#}"));
    }
}

pub(crate) fn abort(world: &mut World) {
    if let Some(mut art) = world.get_resource_mut::<Art>() {
        art.ready = false;
    }
    retire(world);
}

fn retire(world: &mut World) {
    world.remove_resource::<Draws>();
    world.remove_resource::<capture::Scene>();
    super::retire(world);
    world
        .resource::<crate::loading::Resident>()
        .active
        .store(false, Ordering::Release);
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Draw;

pub(super) fn install(app: &mut App) {
    app.add_systems(
        PostUpdate,
        draw.in_set(Draw)
            .run_if(resource_exists::<Draws>)
            .after(super::animate)
            .before(bevy::transform::TransformSystems::Propagate),
    );
}
fn draw(
    warming: Res<Draws>,
    art: Option<Res<Art>>,
    mut roots: Query<(&Instance, &mut Visibility)>,
    meshes: Query<(&Mesh3d, &MeshMaterial3d<WorldSurface>)>,
    materials: Res<Assets<WorldSurface>>,
    cameras: Query<&Msaa, With<crate::FieldCamera>>,
) {
    // Retired roots lose Instance. Hiding them here would restore their
    // suspended ViewVisibility component.
    for (_, mut visibility) in &mut roots {
        visibility.set_if_neq(Visibility::Hidden);
    }
    if !warming.assets_ready || art.is_none_or(|a| !a.ready || !a.spawned) {
        return;
    }
    let mut report = warming.gpu.0.lock().unwrap();
    if report.armed {
        return;
    }
    let samples = cameras.single().unwrap().samples();
    // Bound draws already contain every mesh mapped from the model layout.
    for (instance, _) in &roots {
        for &(entity, _) in &instance.draws {
            if let Ok((mesh, material)) = meshes.get(entity) {
                let surface = materials.get(&material.0).expect("prepared world material");
                report.field(mesh.0.id(), surface, samples);
            }
        }
    }
    report.armed = true;
}

pub(crate) struct Warm {
    package: Arc<game::Prepared>,
    remaining: std::array::IntoIter<game::World, 2>,
    since: std::time::Instant,
}
impl Warm {
    pub(crate) fn new(world: &mut World) -> Result<Option<Self>> {
        let Some(package) = world
            .resource::<crate::loading::Resident>()
            .common
            .get()
            .and_then(|common| common.world.as_ref().map(|package| package.world.clone()))
        else {
            return Ok(None);
        };
        let mut warm = Self {
            package,
            remaining: [game::World::Sylvarant, game::World::TetheAlla].into_iter(),
            since: std::time::Instant::now(),
        };
        Ok(warm.enter_next(world)?.then_some(warm))
    }
    fn enter_next(&mut self, world: &mut World) -> Result<bool> {
        while let Some(selected) = self.remaining.next() {
            let session = self.session(selected)?;
            // Defer this synthetic scene if it would need another world
            // capture. Real entry prepares the models selected by live rules.
            if Selection::entry(&self.package, &session)?.is_some() {
                continue;
            }
            world.insert_resource(capture::Scene(Scene::new(session, self.package.clone())?));
            // The synthetic boot scene does not require the live UI.
            Draws::start(world, true);
            return Ok(true);
        }
        Ok(false)
    }
    fn session(&self, selected: game::World) -> Result<game::Session> {
        let persistent = crate::new_game::initial_progress(&self.package.menu.session, None)?;
        let origin = Position::from_map([2., 0., 0.])?;
        let state = game::travel::State::standing(selected, origin);
        self.package.start(state, persistent, Default::default())
    }
    pub(crate) fn update(&mut self, world: &mut World) -> Result<bool> {
        if !Draws::ready(
            world,
            self.since,
            "world boot preparation",
            "world boot pipeline",
        )? {
            return Ok(false);
        }
        retire(world);
        Ok(!self.enter_next(world)?)
    }
}
