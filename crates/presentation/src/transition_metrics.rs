//! Transition readiness ends at the GPU fence for a ready frame, not CPU load.
use bevy::{
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        renderer::{RenderDevice, RenderQueue},
    },
};
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Place {
    #[cfg(test)]
    Title,
    Field(resonance_content::field::document::Key),
    World,
    Battle,
}
impl Place {
    pub(crate) fn current(world: &World) -> Option<Self> {
        let session = world.get_resource::<crate::new_game::Session>()?;
        Some(if session.is_field() {
            Self::Field(session.field_key()?.clone())
        } else {
            Self::World
        })
    }
    fn label(&self) -> String {
        match self {
            #[cfg(test)]
            Self::Title => "title".into(),
            Self::Field(map) => format!("field:{map}"),
            Self::World => "overworld".into(),
            Self::Battle => "battle".into(),
        }
    }
    fn ready(&self, world: &mut World) -> bool {
        if *self == Self::Battle {
            return world
                .get_resource::<crate::battle::Owner>()
                .is_some_and(crate::battle::Owner::view_ready);
        }
        Self::current(world).as_ref() == Some(self)
            && !world.contains_resource::<crate::battle::Owner>()
            && world
                .resource::<crate::loading::Resident>()
                .active
                .load(Ordering::Acquire)
            && crate::new_game::scene_ready(world)
    }
}

#[derive(serde::Serialize)]
pub(crate) struct Record {
    pub sequence: u64,
    pub source: String,
    pub destination: String,
    pub outcome: &'static str,
    pub total_ms: f64,
}
#[derive(Resource, Default)]
pub(crate) struct Trace {
    sequence: u64,
    pending: Option<Pending>,
    pub last: Option<Record>,
}
struct Pending {
    from: Place,
    to: Place,
    started: Instant,
    frame: Option<Arc<Ticket>>,
}
struct Ticket {
    started: Instant,
    submitted: AtomicBool,
    completed: OnceLock<f64>,
}
#[derive(Resource)]
struct Frame(Option<Arc<Ticket>>);

impl ExtractResource<RenderApp> for Frame {
    type Source = Trace;

    fn extract_resource(trace: &Trace) -> Self {
        Self(
            trace
                .pending
                .as_ref()
                .and_then(|pending| pending.frame.clone()),
        )
    }
}

pub(crate) fn install(app: &mut App) {
    app.init_resource::<Trace>()
        .add_plugins(ExtractResourcePlugin::<Frame>::default())
        .add_systems(Last, observe);
    app.sub_app_mut(RenderApp)
        .add_systems(Render, submitted.in_set(RenderSystems::Cleanup));
}

pub(crate) fn begin(world: &mut World, from: Place, to: Place) {
    let Some(mut trace) = world.get_resource_mut::<Trace>() else {
        return;
    };
    if trace
        .pending
        .as_ref()
        .is_some_and(|p| p.from == from && p.to == to)
    {
        return;
    }
    if trace.pending.is_some() {
        trace.finish("superseded");
    }
    trace.pending = Some(Pending {
        from,
        to,
        started: Instant::now(),
        frame: None,
    });
}

pub(crate) fn failed(world: &mut World) {
    if let Some(mut trace) = world.get_resource_mut::<Trace>() {
        trace.finish("failed");
    }
}

impl Trace {
    #[cfg(test)]
    pub(crate) fn completed_since(&self, sequence: u64, destination: Place) -> Option<&Record> {
        self.last.as_ref().filter(|record| {
            record.sequence > sequence
                && record.destination == destination.label()
                && record.outcome == "ready"
        })
    }

    fn finish(&mut self, outcome: &'static str) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        let completed = pending
            .frame
            .and_then(|frame| frame.completed.get().copied());
        let record = Record {
            sequence: self.sequence + 1,
            source: pending.from.label(),
            destination: pending.to.label(),
            outcome: if completed.is_some() {
                "ready"
            } else {
                outcome
            },
            total_ms: completed.unwrap_or_else(|| pending.started.elapsed().as_secs_f64() * 1000.),
        };
        info!(source=%record.source, destination=%record.destination, outcome=record.outcome, total_ms=record.total_ms, "Scene transition");
        self.sequence = record.sequence;
        self.last = Some(record);
    }
}

pub(crate) fn observe(world: &mut World) {
    if world.resource::<Trace>().pending.is_none() {
        return;
    }
    world.resource_scope(|world, mut trace: Mut<Trace>| {
        let pending = trace.pending.as_mut().unwrap();
        if let Some(frame) = &pending.frame {
            if frame.completed.get().is_some() {
                trace.finish("ready");
            }
        } else if pending.to.ready(world) {
            pending.frame = Some(Arc::new(Ticket {
                started: pending.started,
                submitted: AtomicBool::new(false),
                completed: OnceLock::new(),
            }));
        }
    });
}

fn submitted(frame: Res<Frame>, device: Res<RenderDevice>, queue: Res<RenderQueue>) {
    let Some(frame) = &frame.0 else { return };
    let _ = device.poll(bevy::render::render_resource::PollType::Poll);
    if !frame.submitted.swap(true, Ordering::AcqRel) {
        let frame = frame.clone();
        queue.on_submitted_work_done(move || {
            let _ = frame
                .completed
                .set(frame.started.elapsed().as_secs_f64() * 1000.);
        });
        // Ordinary transitions poll without blocking on GPU work. Opt-in
        // profiling also polls in the background for a prompt callback timestamp.
        #[cfg(all(test, feature = "preparation-trace", not(target_arch = "wasm32")))]
        if crate::preparation_profile::enabled() {
            let device = device.clone();
            bevy::tasks::IoTaskPool::get()
                .spawn(async move {
                    let _ = device.poll(bevy::render::render_resource::PollType::Wait {
                        submission_index: None,
                        timeout: Some(std::time::Duration::from_secs(1)),
                    });
                })
                .detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_observation_keeps_the_request_start_and_uses_the_gpu_timestamp() {
        let field =
            |name| Place::Field(resonance_content::field::document::Key::new(name).unwrap());
        let mut world = World::new();
        world.init_resource::<Trace>();
        let from = field("fields/test/332");
        let to = field("fields/test/340");
        begin(&mut world, from.clone(), to.clone());
        let trace = world.resource::<Trace>();
        let started = trace.pending.as_ref().unwrap().started;
        assert!(trace.completed_since(0, to.clone()).is_none());
        begin(&mut world, from, to.clone());
        let trace = world.resource_mut::<Trace>().into_inner();
        let pending = trace.pending.as_mut().unwrap();
        assert_eq!(pending.started, started);
        pending.frame = Some(Arc::new(Ticket {
            started,
            submitted: AtomicBool::new(true),
            completed: OnceLock::new(),
        }));
        // Signal the very ticket that reaches the render world.
        Frame::extract_resource(trace)
            .0
            .unwrap()
            .completed
            .set(37.5)
            .unwrap();
        observe(&mut world);
        let trace = world.resource::<Trace>();
        let record = trace.completed_since(0, to.clone()).unwrap();
        assert!(trace.completed_since(1, to.clone()).is_none());
        assert!(trace.completed_since(0, Place::Battle).is_none());
        assert_eq!(
            (record.sequence, record.outcome, record.total_ms),
            (1, "ready", 37.5)
        );
        assert_eq!(
            (&*record.source, &*record.destination),
            ("field:fields/test/332", "field:fields/test/340")
        );
        observe(&mut world);
        assert_eq!(world.resource::<Trace>().sequence, 1);
        begin(&mut world, to, Place::Battle);
        failed(&mut world);
        let trace = world.resource::<Trace>();
        assert_eq!(trace.last.as_ref().unwrap().outcome, "failed");
        assert_eq!(trace.sequence, 2);
        assert!(trace.pending.is_none());
        assert!(Frame::extract_resource(trace).0.is_none());
    }
}
