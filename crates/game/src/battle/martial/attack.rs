//! Prepare the selected track. Only mechanics that need a runtime choice
//! or a landing wait extend the ordinary authored timeline.
use super::{ActionDefinition, PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{AttackEntry, EntryCondition};
use resonance_content::action::TechniqueTrack as Attack;
use std::sync::Arc;

/// The ordinary track remains playable when the entry condition fails.
pub(super) fn entry_choice(
    [mut primary, alternate]: [PreparedAttack; 2],
    tp_cost: u16,
    condition: EntryCondition,
) -> PreparedAttack {
    primary.entry = Some(AttackEntry {
        condition,
        alternate: Arc::new(ActionDefinition::attack(alternate, tp_cost)),
    });
    primary
}

impl Technique<'_> {
    pub(in crate::battle) fn prepare(
        self,
        resources: &mut Resources<'_>,
        mut track: Attack,
        tp_cost: u16,
    ) -> Result<PreparedAttack> {
        if let Some(choice) = track.lucky_alternate.take() {
            let variants = [
                self.prepare_authored_attack(resources, &mut track)?,
                self.prepare_authored_attack(resources, &mut self.alternate()?)?,
            ];
            let condition = EntryCondition::Lucky {
                minimum_uses: choice.minimum_uses,
                luck_divisor: choice.luck_divisor,
            };
            Ok(entry_choice(variants, tp_cost, condition))
        } else if let Some(steal) = track.steal.take() {
            self.prepare_steal(resources, tp_cost, track, steal)
        } else if let Some(mut landing) = track.callbacks.landing.take() {
            if let Some(&slot) = self.motions.get(&landing.pose.clip) {
                landing.pose.clip = slot;
            }
            self.prepare_landing(resources, tp_cost, track, landing)
        } else {
            self.prepare_authored_attack(resources, &mut track)
        }
    }
}
