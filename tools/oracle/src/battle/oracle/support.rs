//! Observable support benefits. Timed magnitudes and damage mitigation need separate evidence.
use super::Event;
use anyhow::Result;
use resonance_battle::Ex;
use resonance_battle::{
    Actor, Element, GuardKind,
    conditions::{Condition, ConditionSet, MAGICAL_AILMENTS, PHYSICAL_AILMENTS},
};
use resonance_content::Required;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Terminal {
    #[default]
    Returned,
    SelfDefeated,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub(super) struct Observation {
    pub terminal: Terminal,
    #[serde(default)]
    pub time_stop: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct State {
    #[serde(serialize_with = "sorted_conditions")]
    pub conditions: ConditionSet,
    pub tp: u16,
    pub enchantment: Option<Element>,
    pub special_guard: bool,
}

fn sorted_conditions<S: Serializer>(
    conditions: &ConditionSet,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut names = serde_json::to_value(conditions).map_err(serde::ser::Error::custom)?;
    names
        .as_array_mut()
        .unwrap()
        .sort_by(|a, b| a.as_str().cmp(&b.as_str()));
    names.serialize(serializer)
}

impl State {
    pub fn observe(actor: &Actor) -> Self {
        Self {
            conditions: actor.conditions.base(),
            tp: actor.tp,
            enchantment: actor.elements.enchantment,
            special_guard: actor.guard.active && actor.guard.kind == GuardKind::Special,
        }
    }

    pub fn validate_initial(self, actor: &Actor) -> Result<()> {
        (self == Self::observe(actor))
            .require("support initial state differs from the prepared actor")?;
        (self.enchantment.is_none() && !self.special_guard)
            .require("initial enchantment or special guard needs its observed lifetime/input state")
    }

    pub fn changes(self, before: Self) -> Vec<Value> {
        let mut events = Vec::new();
        if self.conditions != before.conditions {
            events.push(json!({"kind":Event::ConditionChanged,
                "before":json!(before)["conditions"],"after":json!(self)["conditions"]}));
        }
        if self.tp > before.tp {
            events.push(json!({"kind":Event::TpRecovered,"amount":self.tp-before.tp}));
        }
        if self.enchantment != before.enchantment {
            events.push(json!({"kind":Event::EnchantmentChanged,"before":before.enchantment,"after":self.enchantment}));
        }
        if self.special_guard && !before.special_guard {
            events.push(json!({"kind":Event::SpecialGuardStarted}));
        }
        events
    }
}

pub(super) fn attributable(actor: &Actor) -> bool {
    let regeneration = actor.conditions.gear_regeneration();
    actor.conditions.periodic_effects().is_empty()
        && actor
            .conditions
            .active_effects()
            .iter()
            .all(|effect| effect.remaining.is_none())
        && regeneration.hp_percent == 0
        && regeneration.tp_percent == 0
        && ![
            Ex::LowHpRecovery,
            Ex::LastHitRecovery,
            Ex::SelfCure,
            Ex::IdleHpTp,
            Ex::IdleHp,
            Ex::IdleTp,
        ]
        .into_iter()
        .any(|effect| actor.has_ex(effect))
}

pub(super) fn beneficial(event: &Value) -> Result<bool> {
    Ok(match Event::from_row(event) {
        Some(Event::TimeStopStarted) => event["ticks"].as_u64().is_some_and(|ticks| ticks > 0),
        Some(Event::Recovered | Event::TpRecovered) => {
            event["amount"].as_u64().is_some_and(|amount| amount > 0)
        }
        Some(Event::ConditionChanged) => {
            let before: ConditionSet = serde_json::from_value(event["before"].clone())?;
            let after: ConditionSet = serde_json::from_value(event["after"].clone())?;
            let buffs = ConditionSet::of(&[
                Condition::AttackUp,
                Condition::DefenseUp,
                Condition::AccuracyUp,
                Condition::MagicAttackUp,
                Condition::MagicDefenseUp,
                Condition::PhysicalBarrier,
                Condition::MagicalBarrier,
                Condition::HolySong,
                Condition::Revive,
                Condition::Flare,
            ]);
            before
                .without(after)
                .intersects(PHYSICAL_AILMENTS.union(MAGICAL_AILMENTS))
                || after.without(before).intersects(buffs)
        }
        Some(Event::EnchantmentChanged) => {
            let before: Option<Element> = serde_json::from_value(event["before"].clone())?;
            let after: Option<Element> = serde_json::from_value(event["after"].clone())?;
            after.is_some() && before != after
        }
        Some(Event::SpecialGuardStarted | Event::Revived) => true,
        _ => false,
    })
}
