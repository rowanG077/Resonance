//! Prepare the selected track. Only mechanics that need a runtime choice
//! or a landing wait extend the ordinary authored timeline.
use super::{ActionDefinition, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{AttackEvent, ModelDefinition};
use resonance_content::battle_martial::Attack;
use std::sync::Arc;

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
            let mut entry = variants[0].clone();
            entry.events = vec![(
                0,
                AttackEvent::ChooseLucky {
                    variants: variants
                        .map(|attack| Arc::new(super::attack_definition(attack, tp_cost))),
                    minimum_uses: choice.minimum_uses,
                    luck_divisor: choice.luck_divisor.get(),
                },
            )];
            entry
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
