//! Prepare the selected track. Only mechanics that need a runtime choice
//! or a landing wait extend the ordinary authored timeline.
use super::{ActionDefinition, PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{AttackEvent, ModelDefinition};
use resonance_content::battle_martial::Attack;
use std::sync::Arc;

/// Admission uses the first track's metadata until the actor selects a branch.
pub(super) fn entry_choice(
    variants: [PreparedAttack; 2],
    tp_cost: u16,
    choose: impl FnOnce([Arc<ActionDefinition>; 2]) -> AttackEvent,
) -> PreparedAttack {
    let mut entry = PreparedAttack {
        events: Vec::with_capacity(1),
        ..variants[0]
    };
    let variants = variants.map(|attack| Arc::new(super::attack_definition(attack, tp_cost)));
    entry.events.push((0, choose(variants)));
    entry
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
                self.prepare_authored_attack(resources, model, track)?,
                self.prepare_authored_attack(resources, model, self.alternate(choice.alternate)?)?,
            ];
            entry_choice(variants, tp_cost, |variants| AttackEvent::ChooseLucky {
                variants,
                minimum_uses: choice.minimum_uses,
                luck_divisor: choice.luck_divisor.get(),
            })
        } else if let Some(hammer) = track.hammer.take() {
            self.prepare_hammer(resources, model, track, hammer)?
        } else if let Some(steal) = track.steal.take() {
            self.prepare_steal(resources, model, tp_cost, track, steal)?
        } else if let Some(mut landing) = track.landing.take() {
            if let Some(&slot) = self.motions.get(&landing.pose.clip) {
                landing.pose.clip = slot;
            }
            self.prepare_landing(resources, model, tp_cost, track, landing)?
        } else {
            self.prepare_authored_attack(resources, model, track)?
        };
        Ok(super::attack_definition(attack, tp_cost))
    }
}
