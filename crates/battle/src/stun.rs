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
    if target.hp == 0 || hit.suppresses_reaction() || target.time_stop != 0 || hit.blocked() {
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
        // The command's entry visit precedes the ordinary stun countdown.
        self.begin_stun(id, cues, 1);
    }

    pub(crate) fn enter_stun(&mut self, id: ActorId, cues: &mut Vec<Cue>) {
        self.begin_stun(id, cues, 0);
    }

    fn begin_stun(&mut self, id: ActorId, cues: &mut Vec<Cue>, extra: u32) {
        self.interrupt_actor(id, cues);
        let actor = &mut self.actors[id];

        actor.reaction.protection = Default::default();
        actor.reaction.armor.threshold = 0;
        let remaining = duration(&actor.conditions) + extra;
        self.set_task(
            id.index(),
            ActorTask::Stunned {
                remaining,
                struggle_ticks: 0,
            },
        );
    }

    pub(crate) fn enter_sleep(&mut self, id: ActorId, cues: &mut Vec<Cue>) {
        match self.runtime[id].task() {
            ActorTask::Sleeping => return,
            ActorTask::Hurt { .. } => {}
            _ => self.begin_hurt(id, 0, cues),
        }
        self.set_task(id.index(), ActorTask::Sleeping);
    }

    pub(crate) fn advance_sleep(&mut self, id: ActorId) -> bool {
        if self.actors[id].conditions.sleeping() {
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
        let actor = &mut self.actors[id];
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
            id.index(),
            ActorTask::Stunned {
                remaining,
                struggle_ticks,
            },
        );
        if remaining == 0 {
            self.interrupt_actor(id, cues);
            self.set_task(id.index(), ActorTask::AFTER_HIT);
            // Clear the birds now; commands and the idle pose resume next update.
            self.hold_pose(id);
        } else if remaining.is_multiple_of(40)
            && let Some(sound) = self.prepared.stun_sound
        {
            cues.push(Cue::sound(id, sound, self.actors[id].audio_position(), 1));
        }
        self.advance_incapacitated_body(id);
        true
    }

    fn advance_incapacitated_body(&mut self, id: ActorId) {
        if !self.actors[id].airborne() {
            self.request_common(id, crate::CommonPose::Stunned);
        }
        self.actors[id].advance_recoil(crate::Activity::Stunned);
    }
}

#[cfg(test)]
mod tests;
