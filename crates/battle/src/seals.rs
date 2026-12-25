//! Seal contacts share their chance, timed stat reduction, and target feedback.
use crate::{ActorId, Battle, ContactSource, Cue, EffectAppearance, conditions::Condition};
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
        let actor = &mut self.actors[target.index()];
        if !actor
            .conditions
            .apply_recovery_down(duration.for_caster(caster.prolong))
        {
            return Ok(());
        }
        let position = actor.condition_label_origin();
        cues.push(Cue::DeferredFlash {
            actor: target,
            color,
            fade_first: false,
        });
        cues.push(Cue::ConditionLabel {
            actor: target,
            position,
            kind: crate::conditions::ConditionLabel::RecoverDown,
        });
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
            let (action, contact) = match source {
                ContactSource::Melee { action, .. } => {
                    (action, crate::random_inputs::Contact::Attached)
                }
                ContactSource::Projectile(id) => (
                    self.projectiles[&id].action,
                    crate::random_inputs::Contact::Projectile(id.0),
                ),
                ContactSource::Weapon { .. } => {
                    anyhow::bail!("seal input requested by a detached weapon")
                }
            };
            inputs.seal(
                crate::random_inputs::Key {
                    clock: self.ledger.elapsed_ticks,
                    owner,
                    target,
                    action: action.0,
                    contact,
                },
                seal.condition,
                chance,
            )?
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
        let recipient = &mut self.actors[target.index()];
        recipient
            .conditions
            .apply_stat_condition(seal.condition, seal.percent, duration, false);
        let origin = recipient.effect_origin();
        let label_position = recipient.condition_label_origin();
        let effect = crate::EffectRequest {
            owner,
            target,
            appearance: seal.effect,
            origin,
            heading: 0.,
            scale: 1.,
            follow: Some(crate::EffectFollow::Center(target)),
            tint: Default::default(),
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
        cues.push(Cue::ConditionLabel {
            actor: target,
            kind: crate::conditions::ConditionLabel::StatusDown,
            position: label_position,
        });
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActionId, Side,
        random_inputs::{Contact, Key, RecordedInputs, Seal},
    };

    #[test]
    fn seal_attempt_consumes_one_draw_even_on_miss_or_guaranteed_success() {
        for (percentile, applied) in [(24, true), (25, false)] {
            let mut owner = crate::tests::actor(Side::Party);
            owner.equipment.luck = 0;
            let mut battle =
                crate::tests::prepared(vec![owner, crate::tests::actor(Side::Enemy)], 120)
                    .finish()
                    .unwrap();
            let action = ActionId(battle.next_action);
            battle
                .install_random_inputs(
                    10,
                    RecordedInputs {
                        seals: Some(vec![Seal {
                            key: Key {
                                clock: 2,
                                owner: ActorId(0),
                                target: ActorId(1),
                                action: 1,
                                contact: Contact::Attached,
                            },
                            condition: Condition::DefenseDown,
                            chance_percent: 25,
                            percentile,
                        }]),
                        ..Default::default()
                    },
                )
                .unwrap();
            battle.ledger.elapsed_ticks = 10;
            battle
                .verify_random_input_admission(ActorId(0), action)
                .unwrap();
            battle.ledger.elapsed_ticks = 12;
            let seal = SealDefinition {
                condition: Condition::DefenseDown,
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
                actor: ActorId(0),
                action,
            };
            let mut cues = Vec::new();
            let mut expected_rng = battle.random;
            assert!(
                !battle
                    .attempt_seal(ActorId(0), None, seal, source, &mut cues)
                    .unwrap()
            );
            expected_rng.next_u16();
            assert_eq!(battle.random, expected_rng);
            assert!(battle.finish_random_inputs().is_err());
            assert_eq!(
                battle
                    .attempt_seal(ActorId(0), Some(ActorId(1)), seal, source, &mut cues)
                    .unwrap(),
                applied
            );
            assert_eq!(
                battle.actors[1]
                    .conditions
                    .effective()
                    .contains(Condition::DefenseDown),
                applied
            );
            assert!(
                !battle.actors[0]
                    .conditions
                    .effective()
                    .contains(Condition::DefenseDown)
            );
            assert_eq!(
                cues.iter()
                    .filter(|cue| matches!(
                        cue,
                        Cue::ConditionLabel {
                            actor: ActorId(1),
                            ..
                        }
                    ))
                    .count(),
                usize::from(applied)
            );
            battle.finish_random_inputs().unwrap();
            assert!(
                battle
                    .attempt_seal(ActorId(0), Some(ActorId(1)), seal, source, &mut cues)
                    .is_err()
            );
            let absolute = SealDefinition {
                chance: None,
                ..seal
            };
            assert!(
                battle
                    .attempt_seal(ActorId(0), Some(ActorId(1)), absolute, source, &mut cues)
                    .unwrap()
            );
            expected_rng.next_u16();
            assert_eq!(battle.random, expected_rng);
        }
    }
}
