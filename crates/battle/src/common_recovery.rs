use crate::prelude::*;
use crate::{
    RecoveryKind::{Hp, Tp},
    conditions::Cure::Physical,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CommonRecoveryState {
    /// Consecutive idle combat updates toward the next recovery.
    pub idle_updates: u16,
    /// Combat updates toward the next Self Cure attempt.
    pub self_cure_updates: u16,
    /// Combat updates toward the next point of last-hit recovery.
    pub last_hit_updates: u8,
    pub last_hit_damage: i32,
    /// Remaining HP recovery from the most recent hit.
    pub last_hit_recovery: i32,
}

// At 60 combat updates per second, Self Cure checks every five seconds and
// idle recovery restores vitals every two seconds. Last-hit recovery restores
// one HP every two updates until its budget is exhausted.
const SELF_CURE_INTERVAL: u16 = 300;
const IDLE_RECOVERY_INTERVAL: u16 = 120;
const LAST_HIT_INTERVAL: u8 = 2;

impl CommonRecoveryState {
    pub(crate) fn record_hit(&mut self, damage: i32) {
        self.last_hit_damage = damage;
        self.last_hit_recovery = damage >> 1;
    }
}

impl Actor {
    /// Omit a disabled vital entirely. A live percentage rounded to zero still
    /// restores the minimum amount, in HP then TP order.
    pub(crate) fn recover_percentages(
        &mut self,
        id: ActorId,
        [hp, tp]: [Option<i32>; 2],
        floating: bool,
        cues: &mut Vec<Cue>,
    ) {
        for (kind, amount) in [(Hp, hp), (Tp, tp)] {
            if let Some(percent) = amount {
                cues.push(self.recover_percent(id, kind, percent, floating));
            }
        }
    }

    pub(crate) fn ex_skill_label(&self, actor: ActorId) -> Cue {
        Cue::ExSkillLabel {
            actor,
            position: self.condition_label_origin(),
        }
    }
}

fn due(clock: &mut u16, enabled: bool, interval: u16) -> bool {
    *clock = if enabled { *clock + 1 } else { 0 };
    let due = *clock == interval;
    if due {
        *clock = 0;
    }
    due
}

impl Battle {
    /// Flat recovery runs on combat updates, independent of HUD animation.
    pub(crate) fn advance_common_flat_recovery(&mut self, id: ActorId, combat: bool) {
        let actor = &mut self.actors[id];
        if !combat || !actor.available() {
            return;
        }
        if actor.has_ex(Ex::LowHpRecovery) && actor.hp_percent() < 10 {
            actor.recover_flat_hp(1);
        }
        let state = &mut self.runtime[id].recovery;
        if actor.has_ex(Ex::LastHitRecovery) && state.last_hit_recovery > 0 {
            state.last_hit_updates += 1;
            if state.last_hit_updates == LAST_HIT_INTERVAL {
                state.last_hit_updates = 0;
                actor.recover_flat_hp(1);
                state.last_hit_recovery -= 1;
            }
        } else {
            state.last_hit_updates = 0;
        }
    }

    /// Recover from current conditions and activity; display state is output only.
    pub(crate) fn advance_common_ex_recovery(&mut self, id: ActorId, combat: bool) {
        if !combat {
            return;
        }
        let ex = self.actors[id].equipment.ex;
        let state = &mut self.runtime[id].recovery;
        if due(
            &mut state.self_cure_updates,
            ex.has(Ex::SelfCure),
            SELF_CURE_INTERVAL,
        ) {
            let ailments = self.actors[id].conditions.effective();
            // Thawing and condition removal do not depend on the notice or tint.
            self.apply_cure(id, Physical);
            if Physical.eligible_base(ailments) {
                self.cues.push(Cue::SelfCured { actor: id });
                self.cues.push(self.actors[id].ex_skill_label(id));
            }
        }
        let actor = &self.actors[id];
        let idle = actor.available()
            && !actor.guard.active
            && actor.guard.recovery == 0
            && actor.movement.locomotion == crate::Locomotion::Idle
            && matches!(self.runtime[id].task(), ActorTask::None);
        let clock = &mut self.runtime[id].recovery.idle_updates;
        if due(clock, idle, IDLE_RECOVERY_INTERVAL) {
            let actor = &mut self.actors[id];
            if ex.has(Ex::IdleHpTp) {
                actor.recover_percentages(id, [Some(1); 2], false, &mut self.cues);
            }
            let single = [
                ex.has(Ex::IdleHp).then_some(1),
                ex.has(Ex::IdleTp).then_some(1),
            ];
            actor.recover_percentages(id, single, false, &mut self.cues);
        }
    }
}

#[cfg(test)]
mod tests;
