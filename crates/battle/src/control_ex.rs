//! Charge, guard latches, and completed-taunt recovery.
use crate::{ActorId, Battle, Cue, Ex};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChargeLevel {
    #[default]
    None,
    Normal,
    Strong,
}
impl ChargeLevel {
    pub fn charged(self) -> bool {
        self != Self::None
    }
}

/// Live skill counters retained across equipment refresh.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ControlExState {
    pub charge: ChargeLevel,
    pub charge_hold: u8,
    pub charge_remaining: u32,
    pub guard_hold: u8,
    pub guard_ready: bool,
    pub counter_active: bool,
    pub double_jump_used: bool,
}
impl ControlExState {
    pub(crate) fn recover(&mut self) {
        // Reset ordinary recovery latches while retaining charge.
        self.guard_hold = 0;
        self.guard_ready = false;
        self.counter_active = false;
        self.double_jump_used = false;
    }
    pub(crate) fn advance_charge(&mut self) {
        if self.charge_remaining != 0 {
            self.charge_remaining = self.charge_remaining.saturating_sub(1);
            if self.charge_remaining == 0 {
                self.charge = ChargeLevel::None;
            }
        }
    }
}

impl Battle {
    /// Timed guard continues charging during local hit-stop.
    pub(crate) fn advance_guard_ex(&mut self, actor: ActorId) {
        let owner = &mut self.actors[actor];
        let state = &mut owner.control_ex_state;
        if owner.equipment.ex.has(Ex::TimedGuard) && !state.guard_ready {
            state.guard_hold = state.guard_hold.wrapping_add(1).min(180);
            if state.guard_hold == 180 {
                state.guard_ready = true;
                self.cues.push(Cue::GuardReady { actor });
            }
        }
    }

    pub(crate) fn activate_counter(&mut self, actor: ActorId) {
        let owner = &mut self.actors[actor];
        if owner.has_ex(Ex::Counter) && owner.guard.can_counter() {
            owner.control_ex_state.counter_active = true;
            // Replace the preceding mode without its ordinary refusal.
            owner.reaction.protection.protect_transition(15);
            self.cues.push(Cue::Countered { actor });
            self.request_timed_hold(10, None);
        }
    }

    /// Run during grounded, flying and fixed-height idle after recovery departure.
    pub(crate) fn advance_attack_charge(&mut self, actor: ActorId) {
        let owner = &mut self.actors[actor];
        let skills = owner.equipment.ex;
        if !skills.has(Ex::Charge) {
            return;
        }
        let state = &mut owner.control_ex_state;
        if !self.cast_inputs[owner.control_slot.index()].attack_held {
            state.charge_hold = 0;
        } else if !state.charge.charged() {
            state.charge_hold = state.charge_hold.wrapping_add(1);
            if state.charge_hold < 90 {
                return;
            }
            state.charge_hold = 0;
            if !skills.has(Ex::LuckyCharge) || self.random.next_u16() & 1 != 0 {
                state.charge = if skills.has(Ex::LuckyCharge) {
                    ChargeLevel::Strong
                } else {
                    ChargeLevel::Normal
                };
                state.charge_remaining = 300;
            }
            self.cues.push(Cue::Charged {
                actor,
                level: state.charge,
            });
        }
    }

    pub(crate) fn complete_taunt_recovery(&mut self, actor: ActorId) {
        use crate::RecoveryKind::{Hp, Tp};
        let owner = &mut self.actors[actor];
        let skills = owner.equipment.ex;
        // Each enabled trait restores its own amount without a Lucky Healing roll.
        if skills.has(Ex::TauntVitals) {
            self.cues.push(owner.recover_percent(actor, Hp, 2, false));
            self.cues.push(owner.recover_percent(actor, Tp, 1, false));
        }
        if skills.has(Ex::TauntHp) {
            self.cues.push(owner.recover_percent(actor, Hp, 8, false));
        }
    }
}

#[cfg(test)]
mod tests;
