//! Prepare the selected track. Only mechanics that need a runtime choice
//! or a landing wait extend the ordinary authored timeline.
use super::{ActionDefinition, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::ModelDefinition;
use resonance_content::{battle_martial::Attack, battle_rules::SpecialGuard};

impl Technique {
    pub(in crate::battle) fn prepare(
        self,
        resources: &mut Resources<'_>,
        model: Option<&ModelDefinition>,
        mut track: Attack,
        guard: Option<&SpecialGuard>,
        tp_cost: u16,
    ) -> Result<ActionDefinition> {
        let attack = if let Some(guard) = guard {
            self.prepare_guard(resources, model, guard, track)?
        } else if let Some(hammer) = track.hammer.take() {
            self.prepare_hammer(resources, model, tp_cost, track, hammer)?
        } else if let Some(steal) = track.steal.take() {
            self.prepare_steal(resources, model, tp_cost, track, steal)?
        } else if let Some(fang) = track.fierce_fang.take() {
            self.prepare_fierce_fang(resources, model, track, fang)?
        } else if let Some(landing) = track.landing.take() {
            self.prepare_landing(resources, model, tp_cost, track, landing)?
        } else {
            self.prepare_authored_attack(resources, model, track)?
        };
        Ok(super::attack_definition(attack, tp_cost))
    }
}
