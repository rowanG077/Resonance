//! Prepare the selected track. Only mechanics that need a runtime choice
//! or a landing wait extend the ordinary authored timeline.
use super::{ActionDefinition, PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{AttackEntry, EntryCondition, ModelDefinition};
use resonance_content::battle_martial::Attack;
use std::sync::Arc;

/// The ordinary track remains playable when the entry condition fails.
pub(super) fn entry_choice(
    [mut primary, alternate]: [PreparedAttack; 2],
    tp_cost: u16,
    condition: EntryCondition,
) -> PreparedAttack {
    primary.entry = Some(AttackEntry {
        condition,
        alternate: Arc::new(super::attack_definition(alternate, tp_cost)),
    });
    primary
}

impl Technique<'_> {
    pub(in crate::battle) fn prepare(
        self,
        resources: &mut Resources<'_>,
        model: Option<&ModelDefinition>,
        mut track: Attack,
        tp_cost: u16,
    ) -> Result<ActionDefinition> {
        let attack = if let Some(choice) = track.lucky_alternate.take() {
            let variants = [
                self.prepare_authored_attack(resources, model, &mut track)?,
                self.prepare_authored_attack(
                    resources,
                    model,
                    &mut self.alternate(choice.alternate)?,
                )?,
            ];
            let condition = EntryCondition::Lucky {
                minimum_uses: choice.minimum_uses,
                luck_divisor: choice.luck_divisor,
            };
            entry_choice(variants, tp_cost, condition)
        } else if let Some(steal) = track.steal.take() {
            self.prepare_steal(resources, model, tp_cost, track, steal)?
        } else if let Some(mut landing) = track.landing.take() {
            if let Some(&slot) = self.motions.get(&landing.pose.clip) {
                landing.pose.clip = slot;
            }
            self.prepare_landing(resources, model, tp_cost, track, landing)?
        } else {
            self.prepare_authored_attack(resources, model, &mut track)?
        };
        Ok(super::attack_definition(attack, tp_cost))
    }
}
