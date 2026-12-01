//! Stealing keeps authored contacts and exchanges its tail on acquisition.
use super::{PreparedAttack, Sound, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{AttackEvent, StealDefinition};
use resonance_content::battle_martial::{Attack, Steal};
use std::sync::Arc;
use symphonia_constants::BattleStream;

impl Technique {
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
        let recoil = resources.recoil;
        let mut row = resources.projectiles.member(recipe.bonus_member)?.clone();
        row.bindings.birth_effect.member = recipe.bonus_effect;
        row.bindings.spawn_offset = recipe.bonus_offset;
        row.velocity[2] = recipe.bonus_forward_speed;
        row.motion.velocity_jitter = recipe.bonus_velocity_jitter;
        let projectile =
            super::projectile::prepare(resources, &row, &recipe.bonus_hit, None, recoil)?;
        let source = resources.source()?;
        let success_voice = resources.voices.absolute(
            source.clone(),
            Some(Sound::from(BattleStream::ColetteStealSuccess)),
            &mut resources.sound,
        )?;
        let failure_voice = resources.voices.absolute(
            source,
            Some(Sound::from(BattleStream::ColetteStealFailure)),
            &mut resources.sound,
        )?;
        let mut definition = self.prepare_authored_attack(resources, model, timeline)?;
        definition.events.extend([
            (recipe.bonus_at, AttackEvent::StealBonus(projectile)),
            (
                recipe.attempt_at,
                AttackEvent::Steal(Arc::new(StealDefinition {
                    success: Arc::new(super::attack_definition(success, tp_cost)),
                    success_voice,
                    failure_voice,
                    gald: recipe.gald,
                })),
            ),
        ]);
        definition.events.sort_by_key(|(at, _)| *at);
        Ok(definition)
    }
}
