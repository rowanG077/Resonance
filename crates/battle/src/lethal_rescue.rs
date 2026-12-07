//! Lethal-contact rescue preserves Hurt, Down, or Stun without entering death or ordinary
//! resurrection.
use crate::conditions::{Condition, ConditionLabel, ConditionSet};
use crate::{ActorId, Battle, Cue, Side};
use anyhow::Result;

ex_traits! {
    pub struct LethalRescueTraits {
        pub resurrect: bool = RESURRECT,
        pub angel_tear: bool = ANGEL_TEAR,
        /// Prepared capabilities in consumption priority order.
        pub equipment: [Option<RescueEquipment>; 3],
    }
}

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
    side: Side,
    traits: LethalRescueTraits,
    luck: u16,
    roll: impl FnOnce() -> u16,
) -> Option<RescueKind> {
    if armed {
        return Some(RescueKind::AngelTear);
    }
    if entry_conditions.contains(Condition::Revive) {
        return Some(RescueKind::Revive);
    }
    let party = side == Side::Party;
    let ring = party && traits.equipment.contains(&Some(RescueEquipment::Chance));
    if (ring || traits.resurrect) && roll() < (luck >> 4) + 2 {
        // The skill reward takes precedence even when equipment admitted the roll.
        return Some(if traits.resurrect {
            RescueKind::Resurrect
        } else {
            RescueKind::Ring
        });
    }
    if !party {
        return None;
    }
    traits
        .equipment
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
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let actor = self.actor(id)?;
        let traits = actor.equipment.recovery.lethal;
        let side = actor.side;
        let luck = actor.equipment.luck;
        let Some(kind) = select(
            self.runtime[id].angel_tear_armed,
            entry_conditions,
            side,
            traits,
            luck,
            || self.random.next_u16() % 100,
        ) else {
            return Ok(false);
        };
        self.request_timed_hold(45, Some(id));
        cues.push(Cue::Rescued { actor: id, kind });
        self.actors[id].reaction.protection.protect_transition(90);
        let (percent, label) = kind.recovery();
        self.recover_vitals(id, percent, false, false, cues)?;
        cues.push(self.actors[id].condition_label(id, label));
        match kind {
            RescueKind::AngelTear => self.runtime[id].angel_tear_armed = false,
            RescueKind::Revive => self.actors[id].conditions.consume_revive(),
            RescueKind::Doll(index) => {
                let capability = &mut self.actors[id].equipment.recovery.lethal.equipment[index];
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
