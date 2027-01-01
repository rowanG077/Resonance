//! Explicit operation-aware copies for a disposable simulation branch.
//! World and actor fields declare their copy policy alongside their types.
use crate::prelude::*;
use crate::{AudioCommand, NamedAudioCommand, OperationFork, VoiceCompletion};
use std::sync::atomic::AtomicBool;

/// Copy a live scene into a disposable branch with independent operation
/// tokens. Use one fork for every record that can share an operation.
pub trait Fork: Sized {
    fn fork(&self, fork: &mut OperationFork) -> Self;
}
impl Fork for Arc<AtomicBool> {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        fork.fork_flag(self)
    }
}
impl<T: Fork> Fork for Option<T> {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        self.as_ref().map(|value| value.fork(fork))
    }
}
impl<T: Fork> Fork for Box<T> {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        Box::new((**self).fork(fork))
    }
}
impl<T: Fork, const N: usize> Fork for [T; N] {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        self.each_ref().map(|value| value.fork(fork))
    }
}
impl<T: Fork> Fork for Vec<T> {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        self.iter().map(|value| value.fork(fork)).collect()
    }
}
impl<K: Clone + Ord, V: Fork> Fork for BTreeMap<K, V> {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        self.iter()
            .map(|(key, value)| (key.clone(), value.fork(fork)))
            .collect()
    }
}
impl Fork for Operation {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        fork.fork(self)
    }
}

// These records contain exactly one operation; all other fields are values or
// immutable asset references. Scopes and VM instances have explicit constructors.
macro_rules! operation_record {
    ($($record:ty),* $(,)?) => { $(
        impl Fork for $record {
            fn fork(&self, fork: &mut OperationFork) -> Self {
                let mut result = self.clone();
                result.operation = self.operation.fork(fork);
                result
            }
        }
    )* };
}
operation_record!(
    crate::projectile::VisualLift,
    crate::projectile::ChainImpulse,
    crate::camera::FogEffect,
    crate::skit::Request,
    crate::menu::Request,
    crate::session_screen::Request,
    crate::dialogue::Dialogue,
    crate::dialogue::Choice,
    crate::dialogue::Movie,
    crate::FieldTransition,
    crate::WorldTransition,
    crate::effect::BillboardEffect,
    crate::effect::station::Transfer,
    crate::model_particle::ModelParticle,
    crate::effect::RefractionPulse,
    crate::battle::Request,
    crate::ResourceRequest,
);

impl Fork for crate::VoicePlayback {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        Self {
            resource: self.resource.clone(),
            completion: self.completion.fork(fork),
            end_tick: self.end_tick,
        }
    }
}

impl Fork for VoiceCompletion {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        Self {
            operation: self.operation.fork(fork),
            signal: self.signal.fork(fork),
        }
    }
}

// A voice can still be queued when its caller is already waiting for the mixer.
impl Fork for AudioCommand {
    fn fork(&self, fork: &mut OperationFork) -> Self {
        let mut command = self.clone();
        match &mut command {
            Self::Voice { completion, .. } => *completion = completion.fork(fork),
            Self::Named(NamedAudioCommand::Voice { completion, .. }) => {
                *completion = completion.fork(fork);
            }
            _ => {}
        }
        command
    }
}

impl GameWorld {
    /// Nested scenes started by speculation inherit its private ID allocator.
    pub fn inherit_prediction_allocator(&mut self, source: &Self) {
        self.operations.inherit_allocator(&source.operations);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_effects_and_resource_replies_share_only_the_forked_operation() {
        let mut world = GameWorld::default();
        let operation = world.operations.begin().unwrap();
        let mut actor = crate::Actor::new(1, [0.; 3]);
        actor.visual_lift = Some(crate::projectile::VisualLift {
            height: 20.,
            operation: operation.clone(),
        });
        actor.chain_impulses.insert(
            1,
            crate::projectile::ChainImpulse {
                acceleration: [1., 2., 3.],
                operation: operation.clone(),
            },
        );
        world.insert_actor(1, actor);
        world.resource_requests.push(crate::ResourceRequest {
            selection: resonance_content::field::document::ResourceSelection::NativeAnimation(1),
            handle: Some(2),
            operation: operation.clone(),
        });
        let mut resources = ResourceLibrary::default();
        resources.animations.insert(1, Default::default());
        let program = crate::scene::program(&[0x20ff], &[], None);
        let mut live =
            crate::EventRuntime::suspended(program, Arc::new(resources), world, Default::default())
                .unwrap();
        let branch = live.fork(&mut OperationFork::default());
        let foreign = &branch.world.resource_requests[0];
        assert_eq!(operation.id(), foreign.operation.id());
        assert!(live.resume_resource(foreign).is_err());
        assert!(live.world.loaded_resources.is_empty());
        assert!(foreign.operation.is_pending());
        let branch_actor = &branch.world.actors[&1];
        branch_actor.chain_impulses[&1]
            .operation
            .complete(None)
            .unwrap();
        assert_eq!(branch_actor.visual_position()[2], 0.);
        assert_eq!(live.world.actors[&1].visual_position()[2], 20.);
        assert!(!foreign.operation.is_pending());
        let local = live.world.resource_requests[0].clone();
        assert!(local.operation.is_pending());
        drop(branch);
        assert!(operation.is_pending());
        assert!(live.resume_resource(&local).unwrap());
        assert!(!operation.is_pending());
        assert!(live.world.resource_requests.is_empty());
    }
}
