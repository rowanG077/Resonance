use crate::state::ActorTask;
use crate::{
    Actor, ActorId, Battle, Cue,
    RecoveryKind::{Hp, Tp},
    conditions::Cure::Physical,
};

ex_traits! {
    pub struct CommonRecoveryTraits {
        pub low_hp: bool = LOW_HP_RECOVERY,
        pub last_hit: bool = LAST_HIT_RECOVERY,
        pub self_cure: bool = SELF_CURE,
        /// Regenerate restores both HP and TP while idle.
        pub idle_hp_tp: bool = IDLE_HP_TP,
        pub idle_hp: bool = IDLE_HP,
        pub idle_tp: bool = IDLE_TP,
    }
}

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
    pub(crate) fn advance_common_flat_recovery(&mut self, index: usize, combat: bool) {
        let actor = &mut self.actors[index];
        if !combat || !actor.available() {
            return;
        }
        if actor.equipment.recovery.common.low_hp && actor.hp_percent() < 10 {
            actor.recover_flat_hp(1);
        }
        let state = &mut self.runtime[index].recovery;
        if actor.equipment.recovery.common.last_hit && state.last_hit_recovery > 0 {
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
    pub(crate) fn advance_common_ex_recovery(
        &mut self,
        index: usize,
        combat: bool,
        cues: &mut Vec<Cue>,
    ) {
        if !combat {
            return;
        }
        let id = ActorId(index as u8);
        let traits = self.actors[index].equipment.recovery.common;
        let state = &mut self.runtime[index].recovery;
        if due(
            &mut state.self_cure_updates,
            traits.self_cure,
            SELF_CURE_INTERVAL,
        ) {
            let ailments = self.actors[id].conditions.effective();
            // Thawing and condition removal do not depend on the notice or tint.
            self.apply_cure(id, Physical, cues);
            if Physical.eligible_base(ailments) {
                cues.push(Cue::SelfCured { actor: id });
                cues.push(self.actors[id].ex_skill_label(id));
            }
        }
        let actor = &self.actors[index];
        let idle = actor.available()
            && !actor.guard.active
            && actor.guard.recovery == 0
            && actor.movement.locomotion == crate::Locomotion::Idle
            && matches!(self.runtime[index].task(), ActorTask::None);
        let clock = &mut self.runtime[id].recovery.idle_updates;
        if due(clock, idle, IDLE_RECOVERY_INTERVAL) {
            let actor = &mut self.actors[id];
            if traits.idle_hp_tp {
                actor.recover_percentages(id, [Some(1); 2], false, cues);
            }
            let single = [traits.idle_hp.then_some(1), traits.idle_tp.then_some(1)];
            actor.recover_percentages(id, single, false, cues);
        }
    }
}

#[cfg(test)]
mod tests;
