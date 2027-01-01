//! Lethal-contact rescue preserves Hurt, Down, or Stun without entering death or ordinary
//! resurrection.
use crate::conditions::{Condition, ConditionLabel, ConditionSet};
use crate::prelude::*;

/// Slots are opaque to battle simulation; the host resolves consumed slots to its equipment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RescueEquipment {
    Chance,
    Consumable(u8),
    Consumed(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RescueKind {
    AngelTear,
    Revive,
    Resurrect,
    Ring,
    Doll(usize),
}

impl RescueKind {
    fn recovery(self) -> (i16, ConditionLabel) {
        use ConditionLabel::*;
        match self {
            Self::AngelTear => (25, ExSkillEffect),
            Self::Revive => (50, Revive),
            Self::Resurrect => (20, ExSkillEffect),
            Self::Ring => (30, EquipmentEffect),
            Self::Doll(_) => (50, EquipmentEffect),
        }
    }
}

fn select(
    armed: bool,
    entry_conditions: ConditionSet,
    actor: &Actor,
    roll: impl FnOnce() -> u16,
) -> Option<RescueKind> {
    if armed {
        return Some(RescueKind::AngelTear);
    }
    if entry_conditions.contains(Condition::Revive) {
        return Some(RescueKind::Revive);
    }
    let party = actor.side == Side::Party;
    let resurrect = actor.has_ex(Ex::Resurrect);
    let ring = party
        && actor
            .equipment
            .rescue
            .contains(&Some(RescueEquipment::Chance));
    if (ring || resurrect) && roll() < (actor.equipment.luck >> 4) + 2 {
        // The skill reward takes precedence even when equipment admitted the roll.
        return Some(if resurrect {
            RescueKind::Resurrect
        } else {
            RescueKind::Ring
        });
    }
    if !party {
        return None;
    }
    actor
        .equipment
        .rescue
        .iter()
        .position(|item| matches!(item, Some(RescueEquipment::Consumable(_))))
        .map(RescueKind::Doll)
}

impl Battle {
    pub fn angel_tear_armed(&self, actor: ActorId) -> Result<bool> {
        self.actor(actor)?;
        Ok(self.runtime[actor].angel_tear_armed)
    }

    pub(crate) fn try_lethal_rescue(
        &mut self,
        id: ActorId,
        entry_conditions: ConditionSet,
    ) -> Result<bool> {
        self.actor(id)?;
        let Some(kind) = select(
            self.runtime[id].angel_tear_armed,
            entry_conditions,
            &self.actors[id],
            || self.random.next_u16() % 100,
        ) else {
            return Ok(false);
        };
        self.request_timed_hold(45, Some(id));
        self.cues.push(Cue::Rescued { actor: id, kind });
        self.actors[id].reaction.protection.protect_transition(90);
        let (percent, label) = kind.recovery();
        self.recover_vitals(id, percent, false, false)?;
        self.cues.push(self.actors[id].condition_label(id, label));
        match kind {
            RescueKind::AngelTear => self.runtime[id].angel_tear_armed = false,
            RescueKind::Revive => self.actors[id].conditions.consume_revive(),
            RescueKind::Doll(index) => {
                let capability = &mut self.actors[id].equipment.rescue[index];
                let Some(RescueEquipment::Consumable(slot)) = *capability else {
                    unreachable!()
                };
                *capability = Some(RescueEquipment::Consumed(slot));
            }
            _ => {}
        }
        Ok(true)
    }
}

#[cfg(test)]
pub(crate) mod tests;
