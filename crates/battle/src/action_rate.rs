//! An encounter-local action clock. Status lifetime follows ordinary combat updates.
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActionRate {
    percent: u8,
    remaining: u16,
    fraction: u16,
}

impl ActionRate {
    pub fn new(percent: u8, updates: u16) -> Result<Self> {
        ensure!(percent <= 100 && updates > 0, "invalid action rate");
        Ok(Self {
            percent,
            remaining: updates,
            fraction: 0,
        })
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

    pub(crate) fn advance(&mut self) -> bool {
        if self.remaining == 0 {
            return false;
        }
        self.remaining -= 1;
        self.fraction += u16::from(self.percent);
        let extra = self.fraction >= 100;
        self.fraction %= 100;
        extra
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
        if current != previous
            && matches!(
                self.activity(actor),
                crate::Activity::Idle | crate::Activity::Approaching | crate::Activity::Escaping
            )
            && (matches!(
                owner.movement.locomotion,
                crate::Locomotion::Walk | crate::Locomotion::Run
            ) || matches!(
                self.activity(actor),
                crate::Activity::Approaching | crate::Activity::Escaping
            ))
        {
            let pending = self
                .model_requests
                .iter()
                .rev()
                .find_map(|request| match request {
                    crate::ModelRequest::Play {
                        actor: owner, pose, ..
                    }
                    | crate::ModelRequest::PlayKeepingParts {
                        actor: owner, pose, ..
                    } if *owner == actor => Some(pose.rate),
                    crate::ModelRequest::AnimationRate { actor: owner, rate }
                        if *owner == actor =>
                    {
                        Some(*rate)
                    }
                    _ => None,
                });
            if let Some(rate) = pending.or_else(|| {
                self.models
                    .as_ref()
                    .and_then(|models| models.main_motion_observation(actor))
                    .map(|motion| motion.rate)
            }) {
                self.model_requests
                    .push(crate::ModelRequest::AnimationRate {
                        actor,
                        rate: rate / previous * current,
                    });
            }
        }
    }
}
