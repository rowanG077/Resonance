//! Death and revival change availability independently of their visual feedback.
use crate::attack::PlayPose;
use crate::prelude::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ActorAvailability {
    Absent,
    Petrified,
    Dead,
    #[default]
    Active,
}

/// Pose selected on defeat entry or by the last visit before its movement.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DefeatPose {
    #[default]
    Hit,
    Preserve,
    Grounded,
}

impl DefeatPose {
    pub(crate) fn at_visit(actor: &Actor) -> Self {
        if actor.airborne() {
            Self::Preserve
        } else {
            Self::Grounded
        }
    }
}

impl Actor {
    pub fn available(&self) -> bool {
        self.availability == ActorAvailability::Active
    }

    pub fn is_petrified(&self) -> bool {
        self.availability == ActorAvailability::Petrified
    }
}

impl Battle {
    /// Result performance requires active Over Limit; a merely full gauge is insufficient.
    pub fn end_overlimit(&mut self, id: ActorId) -> Result<()> {
        (!self.ended).require("Over Limit change after battle completion")?;
        self.actor(id)?;
        let actor = &mut self.actors[id];
        if actor.overlimit.is_active() {
            actor.overlimit = crate::OverLimit::default();
        }
        Ok(())
    }

    pub(crate) fn advance_dead(&mut self, id: ActorId) {
        let actor = &mut self.actors[id];
        actor.reaction.defeat_pose = DefeatPose::at_visit(actor);
        if !self.prepared.actor_setup[id].stationary_defeat {
            // Defeat retains the motion established by the last action or recoil.
            // In particular, scripted airborne defeat can keep zero gravity.
            actor
                .movement
                .integrate_along(&mut actor.position, actor.reaction.direction);
        }
        actor
            .movement
            .brake(actor.position[1], crate::Activity::Defeated);
    }

    pub(crate) fn enter_death(&mut self, id: ActorId) -> bool {
        if !self.defeat_actor(id) {
            return false;
        }
        if let Some(layers) = self.prepared.actor_setup[id].knockout_expression {
            self.model_requests
                .push(crate::ModelRequest::KnockoutExpression { actor: id, layers });
        }
        self.cues.push(Cue::Defeated { actor: id });
        true
    }

    pub(crate) fn enter_contact_death(&mut self, id: ActorId) {
        if self.enter_death(id) {
            // Interrupt an outgoing guard or stun hold, then respect later pose requests.
            self.model_requests.push(crate::ModelRequest::Hurt {
                actor: id,
                alternate: false,
            });
            self.actors[id].reaction.defeat_pose = DefeatPose::Preserve;
        }
    }

    /// Scripted deaths supply their own feedback through the action timeline.
    pub(crate) fn defeat_actor(&mut self, id: ActorId) -> bool {
        if self.actors[id].availability == ActorAvailability::Dead {
            return false;
        }
        self.disable_actor(id, ActorAvailability::Dead);
        if self.actors[id].side == Side::Party {
            let first = self.actors[id].control_slot == crate::ControllerPort::One;
            self.ledger.death(id, first);
            for ally in self.actor_ids() {
                let actor = &self.actors[ally];
                if actor.side == Side::Party && actor.available() {
                    self.gain_overlimit(ally, 10);
                }
            }
        }
        let actor = &mut self.actors[id];
        actor.sample_gauge_trails();
        actor.reaction.defeat_pose = DefeatPose::Hit;
        actor.time_stop = 0;
        actor.reaction.protection = Default::default();
        actor.overlimit = crate::OverLimit::default();
        true
    }

    /// Inactive actors cannot own captures, queued commands, or a live action.
    pub(crate) fn cancel_actor_tasks(&mut self, id: ActorId) {
        self.release_capture_links(id);
        self.cancel_pending_item(id);
        self.clear_technique_command(id);
        self.interrupt_actor(id);
    }

    pub(crate) fn disable_actor(&mut self, id: ActorId, status: ActorAvailability) {
        self.cancel_actor_tasks(id);
        let actor = &mut self.actors[id];
        let stone = status == ActorAvailability::Petrified;
        if actor.conditions.clear_base(stone) {
            actor.elements.enchantment = None;
        }
        actor.availability = status;
        actor.guard.active = false;
        if stone {
            actor.guard.recovery = 0;
        } else {
            self.ledger.record_combo_damage(actor.reaction.combo_damage);
        }
        actor.reaction.combo_hits = 0;
        actor.reaction.combo_damage = 0;
    }

    pub(crate) fn enter_revival(&mut self, id: ActorId) {
        self.interrupt_actor(id);
        let actor = &mut self.actors[id];
        actor.reaction.protection.recover();
        actor.reaction.recoil = Default::default();
        actor.reaction.defeat_pose = DefeatPose::Hit;
        actor.availability = ActorAvailability::Active;
        if let Some((pose, ticks)) = self.prepared.actor_setup[id].revival {
            pose.play(self, id);
            self.set_task(
                id,
                crate::state::ActorTask::Recovering {
                    remaining: ticks.max(crate::knockdown::GET_UP_DURATION) - 1,
                    idle_pose: None,
                },
            );
        } else {
            self.enter_get_up(id);
        }
    }
}

#[cfg(test)]
mod tests;
