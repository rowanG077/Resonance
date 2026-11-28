//! Seal follow-ups retain the character's authored pose and contact sequence.
use super::{PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result, bail};
use resonance_battle::{AttackEvent, RecoveryKind, SealDefinition, conditions::Condition};
use std::sync::Arc;
use symphonia_constants::ResidentProjectile;
use symphonia_constants::TechniqueEffect;
use symphonia_constants::TechniqueId;

// The prepared timeline includes the opening pose's four blend updates.
const FOLLOW_UP_TICK: u16 = 19;
const PINION_RELEASE_TICK: u16 = 44;
const STAT_REDUCTION_DURATION: u16 = 900;

impl Resources<'_> {
    pub(crate) fn seal(&mut self, catalogue: TechniqueId) -> Result<SealDefinition> {
        let (condition, effect) = match catalogue {
            TechniqueId::PowerSeal
            | TechniqueId::PowerSealPinion
            | TechniqueId::PowerSealAbsolute => {
                (Condition::DefenseDown, TechniqueEffect::DefenseDown)
            }
            TechniqueId::SerpentSeal
            | TechniqueId::SerpentSealPinion
            | TechniqueId::SSealAbsolute => (Condition::EvasionDown, TechniqueEffect::EvasionDown),
            TechniqueId::MirageSeal
            | TechniqueId::MirageSealPinion
            | TechniqueId::MSealAbsolute => {
                (Condition::AccuracyDown, TechniqueEffect::AccuracyDown)
            }
            _ => bail!("unsupported stat-reduction seal"),
        };
        self.seal_rule(
            condition,
            effect,
            matches!(
                catalogue,
                TechniqueId::PowerSealAbsolute
                    | TechniqueId::SSealAbsolute
                    | TechniqueId::MSealAbsolute
            ),
        )
    }
    fn seal_rule(
        &mut self,
        condition: Condition,
        effect: TechniqueEffect,
        guaranteed: bool,
    ) -> Result<SealDefinition> {
        let [red, green, blue, _] = self
            .tints
            .context("missing seal feedback colors")?
            .actors
            .debuff;
        Ok(SealDefinition {
            condition,
            duration: STAT_REDUCTION_DURATION,
            effect: self.technique_effect(effect)?,
            tint: [red, green, blue],
            guaranteed,
        })
    }
}

impl Technique {
    pub(super) fn prepare_seal(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
    ) -> Result<PreparedAttack> {
        let timeline = self.authored_timeline(resources.voices.party_table())?;
        let mut definition = self.prepare_authored_attack(resources, model, timeline.clone())?;
        match self.catalogue {
            TechniqueId::PyreSeal => {}
            TechniqueId::PowerSeal
            | TechniqueId::PowerSealPinion
            | TechniqueId::PowerSealAbsolute
            | TechniqueId::SerpentSeal
            | TechniqueId::SerpentSealPinion
            | TechniqueId::SSealAbsolute
            | TechniqueId::MirageSeal
            | TechniqueId::MirageSealPinion
            | TechniqueId::MSealAbsolute => {
                let seal = resources.seal(self.catalogue)?;
                definition
                    .events
                    .push((FOLLOW_UP_TICK, AttackEvent::Seal(seal)));
                if matches!(
                    self.catalogue,
                    TechniqueId::PowerSealPinion
                        | TechniqueId::SerpentSealPinion
                        | TechniqueId::MirageSealPinion
                ) {
                    let hit = timeline
                        .callback_hits
                        .get(&1)
                        .context("missing Pinion Seal projectile hit")?;
                    let recoil = resources.recoil;
                    let row = resources.projectiles.resident(ResidentProjectile::Pinion)?;
                    let mut projectile = resources.prepared.projectile(
                        resources.files,
                        row,
                        crate::battle::hit::authored(hit, recoil)?,
                        &[(1, &resources.techniques)],
                    )?;
                    let prepared = Arc::make_mut(&mut projectile);
                    prepared.effects.seal = Some(seal);
                    prepared
                        .contact
                        .as_mut()
                        .context("Pinion Seal projectile has no contact")?
                        .cooldown = hit.cooldown;
                    definition
                        .events
                        .push((PINION_RELEASE_TICK, AttackEvent::Projectile(projectile)));
                }
            }
            TechniqueId::LifeSeal | TechniqueId::SpiritSeal => {
                definition.events.push((
                    FOLLOW_UP_TICK,
                    AttackEvent::Drain {
                        kind: if self.catalogue == TechniqueId::LifeSeal {
                            RecoveryKind::Hp
                        } else {
                            RecoveryKind::Tp
                        },
                        percent: if self.catalogue == TechniqueId::LifeSeal {
                            10
                        } else {
                            3
                        },
                    },
                ));
            }
            _ => bail!("unsupported seal follow-up"),
        }
        definition.events.sort_by_key(|(at, _)| *at);
        Ok(definition)
    }
}
