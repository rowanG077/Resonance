use crate::conditions::Condition;
use crate::state::ActorTask;
use crate::{Actor, ActorId, Battle, Control, Cue, HitResult};

const DURATION: u32 = 180;

pub(crate) fn duration(conditions: &crate::conditions::Conditions) -> u32 {
    if conditions.immunity().contains(Condition::ShortStun) {
        DURATION / 2
    } else {
        DURATION
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stun {
    pub chance_bonus: u8,
    pub resistance: u8,
}

pub(crate) fn roll(
    owner: &Actor,
    target: &Actor,
    chance: u8,
    hit: HitResult,
    draw: impl FnOnce(u16) -> anyhow::Result<u16>,
) -> anyhow::Result<bool> {
    if target.hp == 0
        || hit.suppresses_reaction()
        || target.time_stop != 0
        || matches!(hit.guard, crate::GuardResult::Blocked { .. })
    {
        return Ok(false);
    }
    let chance = chance_percent(owner, target, chance);
    Ok(draw(chance)? % 100 < chance && !target.conditions.immunity().contains(Condition::Stun))
}

fn chance_percent(owner: &Actor, target: &Actor, base: u8) -> u16 {
    let adjusted = (i16::from(base) + i16::from(owner.reaction.stun.chance_bonus)
        - i16::from(target.reaction.stun.resistance))
    .max(0) as u16;
    adjusted + if owner.equipment.stun_ex_bonus { 5 } else { 0 }
}

impl crate::PreparedBattle {
    pub fn with_stun_sound(mut self, sound: Option<crate::Sound>) -> Self {
        self.resources.stun_sound = sound;
        self
    }
}

impl Battle {
    pub(crate) fn enter_action_stun(&mut self, id: ActorId, cues: &mut Vec<Cue>) {
        self.enter_stun(id, cues);
        // The command's entry visit precedes the ordinary stun countdown.
        if let ActorTask::Stunned { remaining, .. } = self.runtime[id.index()].task() {
            self.set_task(
                id.index(),
                ActorTask::Stunned {
                    remaining: remaining + 1,
                    struggle_ticks: 0,
                },
            );
        }
    }

    pub(crate) fn enter_stun(&mut self, id: ActorId, cues: &mut Vec<Cue>) {
        let index = id.index();
        self.interrupt_actor(id, cues);
        let actor = &mut self.actors[index];

        actor.reaction.protection = Default::default();
        actor.reaction.armor.threshold = 0;
        let remaining = duration(&actor.conditions);
        self.set_task(
            index,
            ActorTask::Stunned {
                remaining,
                struggle_ticks: 0,
            },
        );
    }

    pub(crate) fn enter_sleep(&mut self, id: ActorId, cues: &mut Vec<Cue>) {
        let index = id.index();
        match self.runtime[index].task() {
            ActorTask::Sleeping => return,
            ActorTask::Hurt { .. } => {}
            _ => self.begin_hurt(id, 0, cues),
        }
        self.set_task(index, ActorTask::Sleeping);
    }

    pub(crate) fn advance_sleep(&mut self, id: ActorId) -> bool {
        if self.actors[id.index()].conditions.sleeping() {
            self.advance_incapacitated_body(id);
        } else {
            self.enter_idle(id);
        }
        true
    }

    pub(crate) fn advance_stun(
        &mut self,
        id: ActorId,
        remaining: u32,
        struggle_ticks: u8,
        struggle: bool,
        contacts: &crate::contact::Contacts,
        cues: &mut Vec<Cue>,
    ) -> bool {
        let index = id.index();
        let actor = &mut self.actors[index];
        let grounded = !actor.airborne();
        // A fresh direction accelerates this update and the next one.
        let struggle_ticks =
            if grounded && struggle && matches!(actor.control, Control::Manual | Control::SemiAuto)
            {
                2
            } else {
                struggle_ticks.saturating_sub(1)
            };
        let elapsed = u32::from(grounded) + u32::from(struggle_ticks != 0);
        let mut remaining = remaining.saturating_sub(elapsed);
        if remaining == 0 && self.pending_mystic_combo(id, contacts).is_some() {
            remaining = 1;
        }
        self.set_task(
            index,
            ActorTask::Stunned {
                remaining,
                struggle_ticks,
            },
        );
        if remaining == 0 {
            self.interrupt_actor(id, cues);
            self.set_task(
                index,
                ActorTask::Recovering {
                    remaining: 0,
                    after_hit: true,
                    idle_pose: None,
                },
            );
            // Clear the birds now; commands and the idle pose resume next update.
            if let Some(models) = &mut self.models {
                models.preserve_pose_through(id, self.update + 1);
            }
        } else if remaining.is_multiple_of(40)
            && let Some(sound) = self.prepared.stun_sound
        {
            cues.push(Cue::Sound {
                actor: id,
                sound,
                position: self.actors[index].audio_position(),
                priority: 1,
            });
        }
        self.advance_incapacitated_body(id);
        true
    }

    fn advance_incapacitated_body(&mut self, id: ActorId) {
        let actor = &mut self.actors[id.index()];
        if !actor.airborne() {
            self.model_requests.push(crate::ModelRequest::Common {
                actor: id,
                pose: crate::CommonPose::Stunned,
            });
        }
        actor
            .movement
            .integrate_along(&mut actor.position, actor.reaction.direction);
        actor
            .movement
            .brake(actor.position[1], crate::Activity::Stunned);
        crate::movement::floor(actor);
    }
}

#[cfg(test)]
mod tests;
