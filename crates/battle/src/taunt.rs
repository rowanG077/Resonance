use crate::state::ActorTask;
use crate::{
    ActorId, Battle,
    Control::{Manual, SemiAuto},
    ControlInput, Cue,
    Locomotion::Action,
    PreparedBattle,
};
use anyhow::{Result, ensure};

pub const MAX_UNISON_GAUGE: i16 = 3200;
const SAVED_GAUGE_SCALE: i16 = 16;
const TAUNT_GAUGE_GAIN: i16 = 48;
const TAUNT_DURATION_TICKS: u32 = 90;

impl PreparedBattle {
    pub fn with_unison_gauge(
        mut self,
        saved: u8,
        unlocked: bool,
        initial_full: bool,
    ) -> Result<Self> {
        ensure!(
            i16::from(saved) <= MAX_UNISON_GAUGE / SAVED_GAUGE_SCALE,
            "invalid saved U.Attack gauge"
        );
        self.resources.unison_gauge = if initial_full {
            MAX_UNISON_GAUGE
        } else {
            i16::from(saved) * SAVED_GAUGE_SCALE
        };
        self.resources.unison_available = unlocked;
        Ok(self)
    }
}

impl Battle {
    pub fn unison_gauge(&self) -> i16 {
        self.unison_gauge
    }
    pub fn saved_unison_gauge(&self) -> u8 {
        (self.unison_gauge.clamp(0, MAX_UNISON_GAUGE) / SAVED_GAUGE_SCALE) as u8
    }

    fn taunt_ticks(&mut self, actor: ActorId, remaining: u32) {
        self.set_task(actor.index(), ActorTask::Taunt { remaining });
    }
    pub(crate) fn begin_taunt(&mut self, actor: ActorId, cues: &mut Vec<Cue>) {
        self.taunt_ticks(actor, TAUNT_DURATION_TICKS);
        if let Some(control) = self.controller_mut(actor) {
            control.run_ticks = 0;
        }
        let owner = &mut self.actors[actor];
        owner.guard.active = false;
        if owner.equipment.taunt_guard {
            owner.reaction.protection.armor(TAUNT_DURATION_TICKS);
        }
        owner.movement.locomotion = Action;
        owner.movement.restore_gravity();
        self.request_common(actor, crate::CommonPose::Taunt);
        cues.push(Cue::Taunted { actor });
    }

    pub(crate) fn advance_taunt(
        &mut self,
        actor: ActorId,
        remaining: u32,
        input: ControlInput,
        cues: &mut Vec<Cue>,
    ) -> bool {
        let i = actor.index();
        let owner = &self.actors[actor];
        let cancel = matches!(owner.control, Manual | SemiAuto)
            && owner.equipment.taunt_cancel
            && input.guard.held;
        if cancel {
            self.enter_player_guard(i);
            self.set_task(i, ActorTask::None);
            self.leave_locomotion(actor);
        } else if remaining <= 1 {
            if owner.side == crate::Side::Party {
                self.add_unison_gauge(TAUNT_GAUGE_GAIN, cues);
            }
            self.complete_taunt_recovery(actor, cues);
            self.actors[actor].movement.direction = self.actors[actor].facing_direction;
            self.enter_idle(actor);
            return true;
        } else {
            self.taunt_ticks(actor, remaining - 1);
        }
        let owner = &mut self.actors[actor];
        if let Some(ticks) = self.prepared.actor_setup[actor].turn_ticks() {
            crate::control::face(owner, owner.facing_direction, 180. / f32::from(ticks));
        }
        owner.movement.integrate(&mut owner.position);
        owner
            .movement
            .brake(owner.position[1], crate::Activity::Taunting);
        crate::movement::floor(owner);
        if !cancel {
            self.advance_hover(i, true);
        }
        true
    }

    pub(crate) fn add_unison_gauge(&mut self, amount: i16, cues: &mut Vec<Cue>) {
        if !self.prepared.unison_available {
            return;
        }
        let next = (i32::from(self.unison_gauge) + i32::from(amount))
            .clamp(0, i32::from(MAX_UNISON_GAUGE)) as i16;
        let crossed = self.unison_gauge < MAX_UNISON_GAUGE && next == MAX_UNISON_GAUGE;
        if crossed {
            cues.push(Cue::UnisonReady);
        }
        self.unison_gauge = next;
    }
}

#[cfg(test)]
mod tests;
