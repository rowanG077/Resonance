//! Stealing keeps authored contacts and exchanges its tail on acquisition.
use super::{PreparedAttack, Technique, authored::Continuation};
use crate::battle::encounter::resources::Resources;
use anyhow::{Result, ensure};
use resonance_battle::{AttackEvent, StealDefinition};
use resonance_content::{
    action::{TechniqueEvent, TechniqueTrack as Attack},
    battle_martial::Steal,
    sound,
};
use std::sync::Arc;

impl Technique<'_> {
    pub(super) fn prepare_steal(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
        tp_cost: u16,
        mut timeline: Attack,
        recipe: Steal<TechniqueEvent, sound::Key>,
    ) -> Result<PreparedAttack> {
        let mut tail = timeline.clone();
        let mut definition = self.prepare_track(resources, model, &mut timeline, None)?;
        let branch = Continuation::at_steal(recipe.attempt_at, &tail, &timeline)?;
        tail.duration = recipe.success_duration;
        tail.chain_at = None;
        tail.events = recipe.success_events;
        let mut success = self.prepare_track(resources, model, &mut tail, Some(branch))?;
        let end = definition.end_at.min(success.end_at);
        ensure!(
            recipe.attempt_at <= end,
            "steal attempt starts after the final tick {end}"
        );
        // A success rate change can move presentation cues relative to the main track.
        self.append_callbacks(resources, model, &mut timeline, &mut definition.events)?;
        let mut pending = Vec::new();
        self.append_callbacks(resources, model, &mut tail, &mut pending)?;
        if let Some(bonus) = recipe.bonus {
            ensure!(
                bonus.at <= end,
                "steal bonus starts after the final tick {end}"
            );
            let recoil = resources.recoil;
            let mut row = resources.projectiles.member(bonus.member)?.clone();
            row.bindings.birth_effect.member = bonus.effect;
            row.bindings.spawn_offset = bonus.offset;
            row.velocity[2] = bonus.forward_speed;
            row.motion.velocity_jitter = bonus.velocity_jitter;
            let projectile = super::projectile::prepare(resources, &row, &bonus.hit, None, recoil)?;
            let event = (
                bonus.at,
                AttackEvent::StealBonus {
                    odds: bonus.odds,
                    projectile,
                },
            );
            definition.events.push(event.clone());
            pending.push(event);
        }
        append_remaining(&mut success, pending, recipe.attempt_at);
        super::default_notice(&mut definition.events);
        let source = crate::battle::model::ModelSource::Party(self.owner.clone());
        let success_voice = resources.voices.absolute_keyed(
            source.clone(),
            recipe.success_voice.as_ref(),
            &mut resources.sound,
        )?;
        let failure_voice = resources.voices.absolute_keyed(
            source,
            recipe.failure_voice.as_ref(),
            &mut resources.sound,
        )?;
        definition.events.push((
            recipe.attempt_at,
            AttackEvent::Steal(Arc::new(StealDefinition {
                luck_divisor: recipe.luck_divisor,
                success: Arc::new(super::ActionDefinition::attack(success, tp_cost)),
                success_voice,
                failure_voice,
                gald: recipe.gald,
            })),
        ));
        definition.events.sort_by_key(|(at, _)| *at);
        Ok(definition)
    }
}

/// The attempt follows every main-track command on its tick. A successful
/// steal resumes immediately, so only later shared callbacks are pending.
fn append_remaining(
    success: &mut PreparedAttack,
    callbacks: Vec<(u16, AttackEvent)>,
    attempt: u16,
) {
    success
        .events
        .extend(callbacks.into_iter().filter(|(at, _)| *at > attempt));
    success.events.sort_by_key(|(at, _)| *at);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steal_keeps_success_armor_without_replaying_the_attempt_shockwave() {
        let shockwave = AttackEvent::projectile(Arc::new(Default::default()));
        let bonus = AttackEvent::StealBonus {
            odds: resonance_content::battle_martial::StealBonusOdds {
                minimum_uses: 0,
                base_percent: 100,
                luck_divisor: std::num::NonZeroU16::MIN,
                max_count: std::num::NonZeroU8::MIN,
            },
            projectile: Arc::default(),
        };
        let mut success = PreparedAttack::new(136);
        success.events = vec![
            (64, AttackEvent::ReactionArmor(60)),
            (83, AttackEvent::FaceTarget),
        ];
        append_remaining(
            &mut success,
            vec![
                (64, shockwave.clone()),
                (72, shockwave),
                (44, bonus.clone()),
                (64, bonus.clone()),
                (65, bonus),
            ],
            64,
        );
        assert!(matches!(
            success.events.as_slice(),
            [
                (64, AttackEvent::ReactionArmor(60)),
                (65, AttackEvent::StealBonus { .. }),
                (72, AttackEvent::Projectile(_)),
                (83, AttackEvent::FaceTarget),
            ]
        ));
    }
}
