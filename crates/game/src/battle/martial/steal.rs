//! Stealing keeps authored contacts and exchanges its tail on acquisition.
use super::{PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{AttackEvent, StealDefinition};
use resonance_content::battle_martial::{Attack, Steal};
use std::sync::Arc;

impl Technique<'_> {
    pub(super) fn prepare_steal(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
        tp_cost: u16,
        timeline: Attack,
        recipe: Steal,
    ) -> Result<PreparedAttack> {
        let mut success = timeline.clone();
        success.duration = recipe.success_duration;
        success.chain_at = None;
        success.events = recipe.success_events;
        let mut success = self.prepare_authored_attack(resources, model, success)?;
        success.events.retain(|(at, _)| *at >= recipe.attempt_at);
        let mut definition = self.prepare_authored_attack(resources, model, timeline)?;
        if let Some(bonus) = recipe.bonus {
            let recoil = resources.recoil;
            let mut row = resources.projectiles.member(bonus.member)?.clone();
            row.bindings.birth_effect.member = bonus.effect;
            row.bindings.spawn_offset = bonus.offset;
            row.velocity[2] = bonus.forward_speed;
            row.motion.velocity_jitter = bonus.velocity_jitter;
            let projectile = super::projectile::prepare(resources, &row, &bonus.hit, None, recoil)?;
            definition.events.push((
                bonus.at,
                AttackEvent::StealBonus {
                    odds: bonus.odds,
                    projectile,
                },
            ));
        }
        let source = crate::battle::model::ModelSource::Party(self.owner.clone());
        let success_voice = resources.voices.absolute(
            source.clone(),
            recipe.success_voice,
            &mut resources.sound,
        )?;
        let failure_voice =
            resources
                .voices
                .absolute(source, recipe.failure_voice, &mut resources.sound)?;
        definition.events.push((
            recipe.attempt_at,
            AttackEvent::Steal(Arc::new(StealDefinition {
                luck_divisor: recipe.luck_divisor,
                success: Arc::new(super::attack_definition(success, tp_cost)),
                success_voice,
                failure_voice,
                gald: recipe.gald,
            })),
        ));
        definition.events.sort_by_key(|(at, _)| *at);
        Ok(definition)
    }
}
