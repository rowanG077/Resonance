//! Warm up the live renderer at boot for worlds covered by the startup package.
use super::*;
use resonance_content::Required;

#[derive(Resource)]
pub(super) struct Draws {
    gpu: crate::gpu_prepare::Shared,
    pub(super) assets_ready: bool,
}

/// The destination stays private to the transaction while the renderer
/// prepares it. Its file lease also covers late loads on cancellation.
pub(crate) struct Candidate {
    pub session: crate::new_game::Session,
    since: std::time::Instant,
    _loads: crate::loading::LoadTasks,
}
impl Candidate {
    pub(crate) fn begin(world: &mut World, session: crate::new_game::Session) -> Result<Box<Self>> {
        (!world.contains_resource::<Draws>())
            .require("world graphics preparation already active")?;
        let resident = world.resource::<crate::loading::Resident>();
        let loads = resident.scope(session.files());
        resident.active.store(false, Ordering::Release);
        Draws::start(world, false);
        Ok(Box::new(Self {
            session,
            since: std::time::Instant::now(),
            _loads: loads,
        }))
    }
    pub(crate) fn ready(&self, world: &World) -> Result<bool> {
        Draws::ready(
            world,
            self.since,
            "world graphics preparation",
            "world pipeline",
        )
    }

    pub(crate) fn finish(world: &mut World) {
        world.remove_resource::<Draws>();
    }
    pub(crate) fn abort(world: &mut World) {
        Self::finish(world);
        super::retire(world);
        world
            .resource::<crate::loading::Resident>()
            .active
            .store(true, Ordering::Release);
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
        (since.elapsed().as_secs() < 120).require_with(|| format!("{operation} timed out"))?;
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
    mut roots: Query<(&ModelBatch, &mut Visibility), With<Instance>>,
    materials: Res<Assets<WorldSurface>>,
    cameras: Query<&Msaa, With<crate::FieldCamera>>,
) {
    // Only the newly binding world's batches are exposed during preparation.
    for (_, mut visibility) in &mut roots {
        visibility.set_if_neq(Visibility::Hidden);
    }
    if !warming.assets_ready || art.is_none_or(|a| !a.ready) {
        return;
    }
    let mut report = warming.gpu.0.lock().unwrap();
    if report.armed {
        return;
    }
    let samples = cameras.single().unwrap().samples();
    // Bound draws already contain every mesh mapped from the model layout.
    for (batch, _) in &roots {
        for draw in &batch.data.draws {
            let surface = materials
                .get(&batch.slots[draw.slot.0].material)
                .expect("prepared world material");
            report.field(draw.mesh.id(), surface, samples);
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
        let persistent = crate::new_game::initial_progress(&self.package.menu().session, None)?;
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
