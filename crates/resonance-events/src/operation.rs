//! Completion tokens shared with presentation and other game services.
//! Dropping a scene cancels its outstanding work; late callbacks cannot complete
//! an operation belonging to a different scene or a reused dialogue slot.
use crate::prelude::*;
use std::sync::{
    Mutex, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Outcome {
    Completed(Option<i32>),
    Cancelled,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub ready: bool,
    pub position: u32,
    pub outcome: Option<Outcome>,
}

#[derive(Debug, Clone)]
pub struct Operation {
    id: u64,
    state: Arc<Mutex<Progress>>,
}

impl Operation {
    /// Forks retain this number for observations. Check [token identity](Self::same_token)
    /// before accepting a callback.
    pub fn id(&self) -> u64 {
        self.id
    }
    /// Predictions retain the ID, but have independent completion tokens.
    pub fn same_token(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }
    pub fn is_pending(&self) -> bool {
        self.progress().outcome.is_none()
    }
    pub fn progress(&self) -> Progress {
        *self.state.lock().expect("operation state poisoned")
    }
    pub fn advance(&self, position: u32) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "operation state poisoned")?;
        if state.outcome.is_some() || position < state.position {
            return Err("cannot advance a completed or rewound operation".into());
        }
        state.ready = true;
        state.position = position;
        Ok(())
    }
    pub fn complete(&self, value: Option<i32>) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "operation state poisoned")?;
        if state.outcome.is_some() {
            return Err("operation already completed or cancelled".into());
        }
        state.outcome = Some(Outcome::Completed(value));
        Ok(())
    }
    pub fn cancel(&self) {
        let mut state = self.state.lock().expect("operation state poisoned");
        if state.outcome.is_none() {
            state.outcome = Some(Outcome::Cancelled);
        }
    }
}

#[derive(Default)]
pub(crate) struct OperationScope {
    active: Vec<Weak<Mutex<Progress>>>,
    // A prediction allocates IDs locally, without advancing the live allocator.
    prediction_ids: Option<Arc<AtomicU64>>,
}
impl crate::Fork for OperationScope {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        Self {
            active: self
                .active
                .iter()
                .filter_map(Weak::upgrade)
                .map(|state| Arc::downgrade(&fork.state(&state)))
                .collect(),
            prediction_ids: Some(fork.ids.clone()),
        }
    }
}
impl OperationScope {
    pub(crate) fn inherit_allocator(&mut self, source: &Self) {
        self.prediction_ids.clone_from(&source.prediction_ids);
    }

    /// After a worker takes the request, its scene still tracks the completion token.
    pub(crate) fn owns(&self, operation: &Operation) -> bool {
        let state = Arc::downgrade(&operation.state);
        self.active.iter().any(|tracked| tracked.ptr_eq(&state))
    }

    /// Also retain cancellation ownership for an operation published by a game service.
    pub fn track(&mut self, operation: &Operation) -> Result<(), String> {
        self.active.retain(|task| task.strong_count() != 0);
        if self.active.len() >= 4096 {
            return Err("too many retained game operations".into());
        }
        self.active.push(Arc::downgrade(&operation.state));
        Ok(())
    }
    pub fn begin(&mut self) -> Result<Operation, String> {
        let id = self
            .prediction_ids
            .as_deref()
            .unwrap_or(&NEXT_ID)
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| "operation ID exhausted")?;
        let state = Arc::new(Mutex::new(Progress::default()));
        let operation = Operation { id, state };
        self.track(&operation)?;
        Ok(operation)
    }
    pub fn cancel(&mut self) {
        for state in self.active.drain(..).filter_map(|w| w.upgrade()) {
            let mut state = state.lock().expect("operation state poisoned");
            if state.outcome.is_none() {
                state.outcome = Some(Outcome::Cancelled);
            }
        }
    }
}

/// Copies an operation graph while preserving aliases *within* a prediction.
/// Never share this context between independent predictions. Immutable assets
/// can be shared, but completion/cancellation state must belong to the branch.
pub struct OperationFork {
    states: std::collections::BTreeMap<usize, ForkedProgress>,
    flags: Vec<(Weak<AtomicBool>, bool, Arc<AtomicBool>)>,
    ids: Arc<AtomicU64>,
}
struct ForkedProgress {
    source: Weak<Mutex<Progress>>,
    observed: Progress,
    branch: Arc<Mutex<Progress>>,
}
impl Default for OperationFork {
    fn default() -> Self {
        Self {
            states: Default::default(),
            flags: Vec::new(),
            ids: Arc::new(AtomicU64::new(NEXT_ID.load(Ordering::Relaxed))),
        }
    }
}
impl OperationFork {
    fn state(&mut self, source: &Arc<Mutex<Progress>>) -> Arc<Mutex<Progress>> {
        self.states
            .entry(Arc::as_ptr(source) as usize)
            .or_insert_with(|| {
                let observed = *source.lock().expect("operation state poisoned");
                ForkedProgress {
                    source: Arc::downgrade(source),
                    observed,
                    branch: Arc::new(Mutex::new(observed)),
                }
            })
            .branch
            .clone()
    }

    /// Service callbacks can mutate operations without touching the owning
    /// session. A cached prediction is valid only while these inputs match the
    /// values observed when it was forked; changes inside the branch don't count.
    pub fn sources_unchanged(&self) -> bool {
        self.states.values().all(|state| {
            state.source.upgrade().is_some_and(|source| {
                *source.lock().expect("operation state poisoned") == state.observed
            })
        }) && self.flags.iter().all(|(source, observed, _)| {
            source
                .upgrade()
                .is_some_and(|source| source.load(Ordering::Acquire) == *observed)
        })
    }

    /// Snapshot asynchronous voice completion, preserving branch-local aliases.
    pub fn fork_flag(&mut self, source: &Arc<AtomicBool>) -> Arc<AtomicBool> {
        if let Some((_, _, branch)) = self
            .flags
            .iter()
            .find(|(weak, _, _)| weak.as_ptr() == Arc::as_ptr(source))
        {
            return branch.clone();
        }
        let observed = source.load(Ordering::Acquire);
        let branch = Arc::new(AtomicBool::new(observed));
        self.flags
            .push((Arc::downgrade(source), observed, branch.clone()));
        branch
    }

    pub fn fork(&mut self, source: &Operation) -> Operation {
        self.ids
            .fetch_max(source.id.saturating_add(1), Ordering::Relaxed);
        Operation {
            id: source.id,
            state: self.state(&source.state),
        }
    }
}
impl Drop for OperationScope {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Fork;
    use crate::wait::Wait;

    fn pending() -> (OperationScope, Operation) {
        let mut scope = OperationScope::default();
        let op = scope.begin().unwrap();
        (scope, op)
    }

    fn prediction(source: &Operation) -> (OperationFork, Operation) {
        let mut fork = OperationFork::default();
        let copy = fork.fork(source);
        (fork, copy)
    }

    #[test]
    fn voice_acknowledgements_are_isolated_and_invalidate_the_cache() {
        use crate::{AudioCommand::Named, GameWorld, NamedAudioCommand::Voice, VoiceCompletion};

        let mut world = GameWorld::default();
        let live = VoiceCompletion {
            operation: world.operations.begin().unwrap(),
            signal: Default::default(),
        };
        world.audio_commands.push(Named(Voice {
            sound: resonance_content::sound::Key::new("audio/sounds/test/line").unwrap(),
            sample_rate: None,
            completion: Some(live.clone()),
        }));
        let mut wait = Wait::Signal(live.clone());
        let mut fork = OperationFork::default();
        let mut prediction = world.fork(&mut fork);
        let mut predicted_wait = wait.fork(&mut fork);
        let Some(Named(Voice {
            completion: Some(branch),
            ..
        })) = prediction.audio_commands.pop()
        else {
            panic!("missing predicted voice");
        };
        assert!(Arc::ptr_eq(&branch.signal, &fork.fork_flag(&live.signal)));
        branch.signal.store(true, Ordering::Release);
        assert!(predicted_wait.poll(&mut prediction).unwrap());
        assert!(!branch.operation.is_pending());
        assert!(!live.signal.load(Ordering::Acquire));
        assert!(!wait.poll(&mut world).unwrap());
        assert!(fork.sources_unchanged());
        live.signal.store(true, Ordering::Release);
        assert!(!fork.sources_unchanged());
    }

    #[test]
    fn prediction_preserves_aliases_without_completing_or_cancelling_live_operations() {
        let (live, source) = pending();
        source.advance(7).unwrap();
        let mut fork = OperationFork::default();
        let mut branch_scope = live.fork(&mut fork);
        let first = fork.fork(&source);
        let alias = fork.fork(&source.clone());
        drop(fork);
        first.complete(Some(42)).unwrap();
        assert_eq!(alias.progress().outcome, Some(Outcome::Completed(Some(42))));
        assert_eq!(source.progress().outcome, None);
        assert_eq!(source.progress().position, 7);
        let created = branch_scope.begin().unwrap();
        drop(branch_scope);
        assert_eq!(created.progress().outcome, Some(Outcome::Cancelled));
        assert!(source.is_pending());
        drop(live);
        assert_eq!(source.progress().outcome, Some(Outcome::Cancelled));
    }

    #[test]
    fn cached_forks_detect_service_updates_even_without_a_simulation_step() {
        let (mut scope, source) = pending();
        for position in [0, 4, 8] {
            let (fork, copy) = prediction(&source);
            assert!(fork.sources_unchanged());
            copy.cancel();
            assert!(fork.sources_unchanged());
            source.advance(position).unwrap();
            assert!(!fork.sources_unchanged());
        }
        let (fork, _copy) = prediction(&source);
        source.complete(None).unwrap();
        assert!(!fork.sources_unchanged());

        let pending = scope.begin().unwrap();
        let (fork, _copy) = prediction(&pending);
        drop(scope);
        assert!(!fork.sources_unchanged());
    }

    #[test]
    fn cached_fork_does_not_keep_a_live_operation_pending() {
        let (scope, source) = pending();
        let (fork, _copy) = prediction(&source);
        drop(source);
        resonance_content::observe!(scope.active[0].strong_count() => 0, !fork.sources_unchanged());
    }

    #[test]
    fn discarded_prediction_does_not_cancel_a_pending_live_wait() {
        let (live, source) = pending();
        let mut fork = OperationFork::default();
        let scope = live.fork(&mut fork);
        let copy = fork.fork(&source);
        drop(fork);
        drop(scope);
        assert_eq!(copy.progress().outcome, Some(Outcome::Cancelled));
        assert!(source.is_pending());
    }
    #[test]
    fn deferred_facing_preserves_movement_then_waits_for_the_turn() {
        let mut world = crate::GameWorld::default();
        let mut actor = crate::Actor::new(1, [0.; 3]);
        actor.motion = Some(crate::ActorMotion {
            target: [10., 0., 0.],
            speed: 2.,
        });
        world.actors.insert(1, actor);
        let mut wait = Wait::FaceAfterMotion {
            actor: 1,
            heading: 135.,
        };
        assert!(!wait.poll(&mut world).unwrap());
        assert_eq!(world.actors[&1].target_heading, 0.);
        world.actors.get_mut(&1).unwrap().motion = None;
        assert!(!wait.poll(&mut world).unwrap());
        assert_eq!(world.actors[&1].target_heading, 135.);
        world.actors.get_mut(&1).unwrap().heading = 135.;
        assert!(wait.poll(&mut world).unwrap());
    }
    #[test]
    fn observed_service_completion_survives_a_later_state_change() {
        let mut world = crate::GameWorld::default();
        let mut wait = Wait::Voice.service();
        assert!(!wait.poll(&mut world).unwrap());
        // Another caller can start a voice after this caller's wait cleared.
        // That must not re-block an already completed service command.
        world.voice = Some(crate::VoicePlayback {
            resource: symphonia_script::vm::NativeValue::Scalar(7),
            completion: None,
            end_tick: Some(100),
        });
        assert!(!wait.poll(&mut world).unwrap());
        world.tick += 1;
        assert!(wait.poll(&mut world).unwrap());
    }

    #[test]
    fn scene_exit_cancels_live_callbacks_without_reusing_tokens() {
        let (first, old) = pending();
        old.advance(4).unwrap();
        drop(first);
        assert!(old.complete(None).is_err());
        let (_second, new) = pending();
        assert_ne!(old.id(), new.id());
        assert_eq!(new.progress().outcome, None);
        let stale = Wait::Ready(old).poll(&mut crate::GameWorld::default());
        assert!(stale.is_err());
        new.complete(Some(7)).unwrap();
        assert!(new.complete(None).is_err());
        assert_eq!(new.progress().outcome, Some(Outcome::Completed(Some(7))));
    }
}
