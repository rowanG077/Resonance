use crate::conditions::Condition;
use crate::{ActionDefinition, Actor, Side};
use resonance_content::menu_data::TpDiscount;

impl crate::Battle {
    pub(crate) fn pay_spell_cost(&mut self, actor: crate::ActorId, quote: u32) -> bool {
        let owner = &mut self.actors[actor.index()];
        let (cost, lucky) = commit_spell_cost(owner, quote, || self.random.next_u16() % 100);
        owner.tp -= cost as u16;
        self.settle_arte_payment(actor, cost);
        lucky
    }

    /// A committed arte consumes the pending benefit. Only a TP debit earns a roll.
    pub(crate) fn settle_arte_payment(&mut self, actor: crate::ActorId, paid: u32) {
        if self.actors[actor.index()].side != Side::Party {
            return;
        }
        let chance = self.actors[actor.index()].equipment.free_arte_chance;
        self.runtime[actor.index()].free_arte_pending =
            paid != 0 && chance != 0 && self.random.next_u16() % 100 < u16::from(chance);
    }

    pub fn free_arte_pending(&self, actor: crate::ActorId) -> bool {
        self.runtime
            .get(actor.index())
            .is_some_and(|r| r.free_arte_pending)
    }
}

fn technical(cost: u32) -> u32 {
    cost - cost / 8
}

fn discount(owner: &Actor) -> TpDiscount {
    let effective = owner.conditions.effective();
    if effective.contains(Condition::TpHalf) {
        TpDiscount::Half
    } else if effective.contains(Condition::TpThird) {
        TpDiscount::Third
    } else {
        TpDiscount::None
    }
}

fn martial_cost(owner: &Actor, raw: u16, guard_max_tp: Option<u16>) -> u32 {
    let party = owner.side == Side::Party;
    let discount = if party {
        discount(owner)
    } else {
        TpDiscount::None
    };
    discount.martial_cost(
        raw,
        guard_max_tp,
        party && owner.equipment.tp_cost_reduction,
        party && owner.equipment.damage.physical_arte_boost,
    )
}

/// Admission applies party skill and equipment modifiers to the prepared base cost.
pub(crate) fn catalogue_quote(owner: &Actor, raw: u16) -> u32 {
    martial_cost(owner, raw, None)
}

pub(crate) fn action_quote(owner: &Actor, key: crate::ActionKey, action: &ActionDefinition) -> u32 {
    match &action.execution {
        crate::ActionExecution::LeaveArena => 0,
        crate::ActionExecution::Attack(_) => catalogue_quote(owner, action.tp_cost),
        crate::ActionExecution::Casting(_) => spell_quote(
            owner,
            action.tp_cost,
            owner.casting_state.previous_spell == Some(key),
        ),
    }
}

fn spell_quote(owner: &Actor, raw: u16, repeated: bool) -> u32 {
    if owner.side != Side::Party {
        return u32::from(raw);
    }
    let cost = if owner.equipment.casting.reducer && repeated {
        u32::from(raw) * 75 / 100
    } else {
        u32::from(raw)
    };
    let cost = discount(owner).apply(cost);
    if owner.equipment.tp_cost_reduction {
        technical(cost)
    } else {
        cost
    }
}

pub(crate) fn initialize_random_clock(
    owner: &Actor,
    resuming: bool,
    mut duration: u32,
    mut roll: impl FnMut() -> u16,
) -> u32 {
    if owner.side != Side::Party || resuming {
        return duration;
    }
    let luck_bonus = owner.equipment.luck / 20;
    let short_chance = 5 + luck_bonus;
    let slow_chance = 10_u16.saturating_sub(luck_bonus);
    if owner.equipment.casting.quick && roll() < short_chance {
        duration = 1;
    }
    if owner.equipment.casting.random {
        if roll() < short_chance {
            duration = 1;
        } else if roll() < slow_chance {
            duration = duration.saturating_mul(2);
        }
    }
    duration
}

/// Quotes are deterministic. Only committing an admitted spell may waive its cost.
pub(crate) fn commit_spell_cost(
    owner: &Actor,
    quote: u32,
    roll: impl FnOnce() -> u16,
) -> (u32, bool) {
    let lucky = owner.side == Side::Party
        && owner.equipment.casting.lucky_magic
        && roll() < owner.equipment.luck / 10 + 5;
    (if lucky { 0 } else { quote }, lucky)
}

pub(crate) fn special_guard_debit(owner: &Actor, catalogue_raw: u16) -> u32 {
    martial_cost(owner, catalogue_raw, Some(owner.equipment.max_tp))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod cast_payment_tests;
