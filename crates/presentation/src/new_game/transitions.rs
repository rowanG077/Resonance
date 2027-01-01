//! A scene change owns one worker. Until its complete session is admitted,
//! the source retains its event, slot menu, or title for recovery and retry.
use super::*;
use crate::{
    field_audio,
    loading::{self, FieldPrefetch, Prefetch},
    overworld::warm::Candidate,
    transition_metrics::{self, Place},
};
use resonance_content::Required;
use resonance_events::Operation;
use std::sync::atomic::Ordering;

#[derive(Resource)]
pub(crate) enum Request {
    Start(Option<Vec<u8>>),
    Preparing(Source, Pending),
    Warming(Source, Box<Candidate>),
}
pub(crate) enum Source {
    Title,
    Menu,
    Field(Prefetch),
    World(Option<Operation>),
}

impl Request {
    pub(crate) fn source(&self) -> &Source {
        match self {
            Self::Start(_) => &Source::Title,
            Self::Preparing(source, _) | Self::Warming(source, _) => source,
        }
    }

    pub fn candidate(&self) -> Option<&overworld::Scene> {
        match self {
            Self::Warming(_, candidate) => candidate.session.overworld(),
            _ => None,
        }
    }
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Preparing(_, worker) if worker.is_running())
    }
    pub fn starting(&self) -> bool {
        matches!(self.source(), Source::Title)
    }
    pub fn warming(request: Option<Res<Self>>) -> bool {
        request.is_some_and(|r| matches!(*r, Self::Warming(..)))
    }
    pub fn warms_field(&self, map: &resonance_content::field::document::Key) -> bool {
        matches!(self.source(), Source::Field(pending) if pending.map == *map)
    }
    pub fn hold(&self) -> bool {
        matches!(self.source(), Source::Title | Source::Field(_))
    }
    pub fn restoring(&self) -> bool {
        matches!(self.source(), Source::Menu)
    }
    pub fn cancel(world: &mut World) {
        world.remove_resource::<FieldPrefetch>();
        if let Some(Self::Warming(..)) = world.remove_resource::<Self>() {
            Candidate::abort(world);
        }
    }

    /// Keep a waiting candidate's ECS change tick until the renderer confirms
    /// its first draw. Consume only an admitted stage, never a partial session.
    fn receive(world: &mut World) -> Result<()> {
        let request = world.resource::<Self>();
        if let Self::Start(_) = request
            && !loading::startup::ready(world)
        {
            return Ok(());
        }
        let source = request.source();
        if let Some(session) = world.get_resource::<Session>() {
            source.validate(session)?;
        }
        if matches!(source, Source::World(_)) {
            if scene_fade::outgoing(world) {
                return Ok(());
            }
            world
                .resource::<Resident>()
                .active
                .store(false, Ordering::Release);
        }
        let ready = match request {
            Self::Warming(_, candidate) => candidate.ready(world)?,
            _ => !request.is_running(),
        };
        // Geometry is available before compilation finishes. Check after the
        // worker state so its final publication cannot be lost at admission.
        let release_audio = match source {
            Source::Field(field) => {
                if let Some(graphics) = field.take_graphics() {
                    world.insert_resource(graphics);
                }
                true
            }
            Source::World(_) => ready && matches!(request, Self::Warming(..)),
            _ => false,
        };
        if release_audio && !field_audio::leave_field(world)? || !ready {
            return Ok(());
        }
        match world.remove_resource::<Self>().unwrap() {
            Self::Start(checkpoint) => {
                let task = Pending::request(world, checkpoint)?;
                world.insert_resource(Self::Preparing(Source::Title, task));
            }
            Self::Preparing(source, worker) => {
                let session = worker.result().expect("finished scene worker")?;
                if session.overworld().is_some() {
                    let candidate = Candidate::begin(world, session)?;
                    world.insert_resource(Self::Warming(source, candidate));
                } else {
                    source.commit(world, session);
                }
            }
            Self::Warming(source, candidate) => {
                Candidate::finish(world);
                source.commit(world, candidate.session);
            }
        }
        Ok(())
    }
}

impl Source {
    fn validate(&self, session: &Session) -> Result<()> {
        let events = &session.events.world;
        let (name, operation, current) = match self {
            Self::Field(field) => (
                "field",
                &field.source,
                events.field_transition.as_ref().map(|r| &r.operation),
            ),
            Self::World(Some(operation)) => (
                "world",
                operation,
                events.world_transition.as_ref().map(|r| &r.operation),
            ),
            _ => return Ok(()),
        };
        (operation.is_pending() && current.is_some_and(|op| op.same_token(operation)))
            .require_with(|| format!("{name} entry request was cancelled or replaced"))
    }

    fn commit(self, world: &mut World, candidate: Session) {
        match self {
            Self::Title if candidate.is_field() && candidate.restored_checkpoint.is_none() => {
                activate(world, candidate);
                return;
            }
            Self::Title | Self::Menu => {
                saves::install_loaded(world, candidate);
                return;
            }
            Self::Field(_) => {}
            Self::World(_) => scene_fade::cover(world),
        }
        world.resource_mut::<Session>().commit_transition(candidate);
        let session = world.resource::<Session>();
        world.resource::<Resident>().files.install(session.files());
        info!("Entered {} through SymphoniaScript", session.scene_name());
        diagnostics::record(world, true);
    }
}

pub(crate) fn transition(world: &mut World) {
    if let Some(request) = world.get_resource::<Request>() {
        let failure = match request.source() {
            Source::Title => entry_failed,
            Source::Menu => saves::menu::failed,
            _ if world.contains_resource::<Session>() => transition_failed,
            _ => return Request::cancel(world),
        };
        if let Err(error) = Request::receive(world) {
            Request::cancel(world);
            failure(world, error);
        }
        return;
    }
    if world.contains_resource::<TransitionFailure>() {
        if !world
            .resource::<ButtonInput<KeyCode>>()
            .just_pressed(KeyCode::Enter)
            && !world
                .query::<&Gamepad>()
                .iter(world)
                .any(|pad| pad.just_pressed(GamepadButton::South))
        {
            return;
        }
        world.remove_resource::<TransitionFailure>();
    }
    let Some(owner) = world.get_resource::<Session>() else {
        return;
    };
    let destination = if owner.events.world.world_transition.is_some()
        || owner
            .overworld()
            .is_some_and(|s| s.session.world_destination().is_some())
    {
        Place::World
    } else if let Some(request) = &owner.events.world.field_transition {
        Place::Field(request.map.clone())
    } else {
        return;
    };
    if let Err(error) = begin(world, destination) {
        transition_failed(world, error);
    }
}

fn begin(world: &mut World, destination: Place) -> Result<()> {
    info!(
        "Preparing transition from {}",
        world.resource::<Session>().scene_name()
    );
    diagnostics::record(world, true);
    world.remove_resource::<FieldPrefetch>();
    let to_world = destination == Place::World;
    if let Some(from) = Place::current(world) {
        transition_metrics::begin(world, from, destination);
    }
    if to_world {
        scene_fade::begin(world);
    } else {
        field_audio::leave_field(world)?;
    }
    if !to_world || !scene_fade::outgoing(world) {
        world
            .resource::<Resident>()
            .active
            .store(false, Ordering::Release);
    }
    let owner = world.resource::<Session>();
    let (source, worker) = if to_world {
        let operation = owner
            .events
            .world
            .world_transition
            .as_ref()
            .map(|r| r.operation.clone());
        (
            Source::World(operation),
            owner.world_worker(world.resource::<Resident>())?,
        )
    } else {
        let (prefetch, worker) = Prefetch::begin(world, FieldArrival::stage(owner)?)?;
        (Source::Field(prefetch), worker)
    };
    world.insert_resource(Request::Preparing(source, worker));
    Ok(())
}

impl Session {
    fn world_worker(&self, resident: &Resident) -> Result<Pending> {
        let library = self.data().namespace.clone();
        let selection = overworld::Selection::transition(&library, &self.events)?;
        let prepared = self.world_package().filter(|package| {
            let visuals = &package.world.definition.visuals;
            let compatible = match &selection.cinematic {
                Some(key) => visuals.cinematics.contains_key(key),
                None => visuals.cinematics.is_empty(),
            };
            compatible && selection.ready(&package.world)
        });
        let entry = self.world_entry()?;
        Pending::cached("world entry", resident, move |cache, diagnostics, stop| {
            let package = match prepared {
                Some(package) => package,
                None => selection.capture(&library, cache, stop, diagnostics)?,
            };
            Self::world_session(entry.start(&package.world)?, package, cache, stop)
        })
    }
}

pub(super) fn transition_failed(world: &mut World, error: anyhow::Error) {
    transition_metrics::failed(world);
    diagnostics::remember_failure("area transition", &format_args!("{error:#}"));
    diagnostics::record(world, true);
    error!("Area transition failed: {error:#}");
    world.insert_resource(TransitionFailure);
    let resident = world.resource::<Resident>();
    resident.active.store(true, Ordering::Release);
    let title = format!(
        "Resonance — {error:#} — {}",
        resident.menu_labels()["area_retry"]
    );
    for mut window in world.query::<&mut Window>().iter_mut(world) {
        window.title.clone_from(&title);
    }
}
