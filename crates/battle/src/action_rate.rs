//! An encounter-local action clock. Status lifetime follows ordinary combat updates.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActionRate {
    percent: u8,
    remaining: u16,
    fraction: u16,
}

impl ActionRate {
    pub fn new(percent: u8, updates: u16) -> Self {
        Self {
            percent,
            remaining: updates,
            fraction: 0,
        }
    }

    pub fn remaining(self) -> u16 {
        self.remaining
    }

    pub(crate) fn multiplier(self) -> f32 {
        1. + if self.remaining > 0 {
            f32::from(self.percent) / 100.
        } else {
            0.
        }
    }

    pub(crate) const MAX_EXTRA: usize = (u8::MAX as usize).div_ceil(100);

    pub(crate) fn advance(&mut self) -> usize {
        if self.remaining == 0 {
            return 0;
        }
        self.remaining -= 1;
        self.fraction += u16::from(self.percent);
        let extra = self.fraction / 100;
        self.fraction %= 100;
        usize::from(extra)
    }
}

impl crate::Battle {
    pub(crate) fn set_haste(&mut self, actor: crate::ActorId, status: ActionRate) {
        let old = self.actors[actor.index()].haste.multiplier();
        self.actors[actor.index()].haste = status;
        self.refresh_haste_motion(actor, old);
    }

    pub(crate) fn refresh_haste_motion(&mut self, actor: crate::ActorId, previous: f32) {
        let owner = &self.actors[actor.index()];
        let current = owner.haste.multiplier();
        use crate::{Activity::*, Locomotion, ModelRequest::*};
        if current == previous {
            return;
        }
        match self.activity(actor) {
            Approaching | Escaping => {}
            Idle if matches!(
                owner.movement.locomotion,
                Locomotion::Walk | Locomotion::Run
            ) => {}
            _ => return,
        }
        let pending = self
            .model_requests
            .iter()
            .rev()
            .find_map(|request| match request {
                Play {
                    actor: id, pose, ..
                }
                | PlayKeepingParts {
                    actor: id, pose, ..
                } if *id == actor => Some(pose.rate),
                AnimationRate { actor: id, rate } if *id == actor => Some(*rate),
                _ => None,
            });
        let active = || Some(self.models.as_ref()?.main_motion_observation(actor)?.rate);
        if let Some(rate) = pending.or_else(active) {
            self.model_requests.push(AnimationRate {
                actor,
                rate: rate / previous * current,
            });
        }
    }
}
