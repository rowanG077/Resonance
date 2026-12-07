//! Explicit operation-aware copies for a disposable simulation branch.
//! World and actor fields declare their copy policy alongside their types.
use crate::{GameWorld, Operation, OperationFork};
use std::collections::BTreeMap;
use std::sync::{Arc, atomic::AtomicBool};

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
    fn nested_actor_effects_share_only_the_forked_operation() {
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
        let mut fork = OperationFork::default();
        let branch = world.fork(&mut fork);
        let branch_actor = &branch.actors[&1];
        branch_actor.chain_impulses[&1]
            .operation
            .complete(None)
            .unwrap();
        assert_eq!(branch_actor.visual_position()[2], 0.);
        assert_eq!(world.actors[&1].visual_position()[2], 20.);
        assert!(!branch.resource_requests[0].operation.is_pending());
        assert!(world.resource_requests[0].operation.is_pending());
        drop(branch);
        assert!(operation.is_pending());
    }
}
