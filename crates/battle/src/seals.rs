//! Seal contacts share their chance, timed stat reduction, and target feedback.
use crate::{ActorId, Battle, ContactSource, Cue, EffectAppearance, conditions::Condition};
#[cfg(any(test, feature = "test-support"))]
use anyhow::Context;
use anyhow::{Result, ensure};
use resonance_content::{battle_conditions::Duration, battle_martial::SealChance};

#[derive(Debug, Clone, Copy)]
pub struct SealDefinition {
    pub condition: Condition,
    pub percent: i16,
    pub duration: Duration,
    pub effect: EffectAppearance,
    pub tint: [u8; 3],
    /// Absolute seals always pass the chance check after a successful strike.
    pub chance: Option<SealChance>,
}

impl SealDefinition {
    pub(crate) fn validate(self) -> Result<()> {
        ensure!(
            matches!(
                self.condition,
                Condition::DefenseDown | Condition::EvasionDown | Condition::AccuracyDown
            ) && self.duration.ticks > 0
                && self.chance.is_none_or(|chance| chance.luck_divisor > 0),
            "invalid seal condition"
        );
        Ok(())
    }
}

impl Battle {
    pub(crate) fn apply_recovery_down(
        &mut self,
        owner: ActorId,
        target: ActorId,
        color: [u8; 3],
        duration: Duration,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let caster = self.actor(owner)?.equipment.contact;
        if !self.actor(target)?.available() {
            return Ok(());
        }
        let actor = &mut self.actors[target];
        if !actor
            .conditions
            .apply_recovery_down(duration.for_caster(caster.prolong))
        {
            return Ok(());
        }
        cues.push(Cue::DeferredFlash {
            actor: target,
            color,
            fade_first: false,
        });
        cues.push(actor.condition_label(target, crate::conditions::ConditionLabel::RecoverDown));
        Ok(())
    }

    pub(crate) fn advance_projectile_seal(
        &mut self,
        id: crate::ProjectileId,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let projectile = self.projectiles.get_mut(&id).unwrap();
        let owner = projectile.frame.owner;
        if let Some((target, seal)) = projectile.take_seal() {
            self.attempt_seal(
                owner,
                Some(target),
                seal,
                ContactSource::Projectile(id),
                cues,
            )?;
        }
        Ok(())
    }

    /// The caller supplies the successful melee victim or the projectile's launch target.
    /// Released Pinion projectiles call this independently of their caster's action.
    /// Returns whether the chance check passed; immunity can still reject the stat change.
    pub(crate) fn attempt_seal(
        &mut self,
        owner: ActorId,
        target: Option<ActorId>,
        seal: SealDefinition,
        source: ContactSource,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let caster = &self.actor(owner)?.equipment;
        let chance = seal.chance.map(|roll| {
            roll.base_percent
                .saturating_add(caster.luck / roll.luck_divisor)
                .min(100)
        });
        let duration = seal.duration.for_caster(caster.contact.prolong);
        #[cfg(any(test, feature = "test-support"))]
        let observed = if let (Some(inputs), Some(target), Some(chance)) =
            (&mut self.random_inputs, target, chance)
        {
            let key = source
                .draw_key(self.ledger.elapsed_ticks, owner, target, |id| {
                    self.projectiles[&id].action
                })
                .context("seal input requested by a detached weapon")?;
            inputs.seal(key, seal.condition, chance)?
        } else {
            None
        };
        #[cfg(not(any(test, feature = "test-support")))]
        let observed: Option<u16> = None;
        // Steam draws even on a miss or an Absolute seal. Recorded inputs
        // already use the reverse percentile, with the highest rolls winning.
        let percentile = observed.unwrap_or_else(|| 99 - self.random.next_u16() % 100);
        let Some(target) = target else {
            return Ok(false);
        };
        if chance.is_some_and(|chance| percentile >= chance) {
            return Ok(false);
        }
        self.actor(target)?;
        let recipient = &mut self.actors[target];
        recipient
            .conditions
            .apply_stat_condition(seal.condition, seal.percent, duration, false);
        let effect = crate::EffectRequest {
            follow: Some(crate::EffectFollow::Center(target)),
            ..seal.effect.at(owner, target, recipient.effect_origin(), 0.)
        };
        if matches!(source, ContactSource::Melee { .. }) {
            cues.push(Cue::InitializedEffect(effect));
            cues.push(Cue::DeferredFlash {
                actor: target,
                color: seal.tint,
                fade_first: false,
            });
        } else {
            cues.push(Cue::Effect(effect));
            self.model_requests.push(crate::ModelRequest::Tint {
                actor: target,
                color: seal.tint,
            });
        }
        cues.push(recipient.condition_label(target, crate::conditions::ConditionLabel::StatusDown));
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActionId, Side,
        random_inputs::{Contact, Key, RecordedInputs, Seal},
        tests::{actor, count_cues, prepared},
    };

    #[test]
    fn seal_attempt_consumes_one_draw_even_on_miss_or_guaranteed_success() -> Result<()> {
        const OWNER: ActorId = ActorId(0);
        const TARGET: ActorId = ActorId(1);
        let key = Key {
            clock: 2,
            owner: OWNER,
            target: TARGET,
            action: 1,
            contact: Contact::Attached,
        };
        let condition = Condition::DefenseDown;
        for (percentile, applied) in [(24, true), (25, false)] {
            let mut owner = actor(Side::Party);
            owner.equipment.luck = 0;
            let mut battle = prepared([owner, actor(Side::Enemy)], 120).finish()?;
            let action = ActionId(battle.next_action);
            let recorded = Seal {
                key,
                condition,
                chance_percent: 25,
                percentile,
            };
            battle.install_random_inputs(
                10,
                RecordedInputs {
                    seals: Some(vec![recorded]),
                    ..Default::default()
                },
            )?;
            battle.ledger.elapsed_ticks = 10;
            battle.verify_random_input_admission(OWNER, action)?;
            battle.ledger.elapsed_ticks = 12;
            let seal = SealDefinition {
                condition,
                percent: -10,
                duration: Duration {
                    ticks: 900,
                    prolonged: 1350,
                },
                effect: EffectAppearance {
                    resource: crate::ResourceId(0),
                    member: 1,
                },
                tint: [255, 128, 128],
                chance: Some(SealChance {
                    base_percent: 25,
                    luck_divisor: 10,
                }),
            };
            let source = ContactSource::Melee {
                actor: OWNER,
                action,
            };
            let mut cues = Vec::new();
            let mut expected_rng = battle.random;
            let attempt = |battle: &mut Battle, recipient, seal, cues: &mut Vec<Cue>| {
                battle.attempt_seal(OWNER, recipient, seal, source, cues)
            };
            // A miss consumes ordinary randomness without taking the recorded strike.
            assert!(!attempt(&mut battle, None, seal, &mut cues)?);
            expected_rng.next_u16();
            resonance_content::observe!(
                battle.random => expected_rng,
                battle.finish_random_inputs().is_err(),
                attempt(&mut battle, Some(TARGET), seal, &mut cues)? => applied,
            );
            let sealed = |id: ActorId| battle.actors[id].conditions.effective().contains(condition);
            resonance_content::observe!(sealed(TARGET) => applied, !sealed(OWNER));
            let labels = count_cues!(cues, Cue::ConditionLabel { actor: TARGET, .. });
            assert_eq!(labels, usize::from(applied));
            battle.finish_random_inputs()?;
            assert!(attempt(&mut battle, Some(TARGET), seal, &mut cues).is_err());

            let absolute = SealDefinition {
                chance: None,
                ..seal
            };
            assert!(attempt(&mut battle, Some(TARGET), absolute, &mut cues)?);
            expected_rng.next_u16();
            assert_eq!(battle.random, expected_rng);
        }
        Ok(())
    }
}
