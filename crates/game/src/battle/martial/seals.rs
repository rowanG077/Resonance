//! Party and enemy seals share the selected martial track and its follow-ups.
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result};
use resonance_battle::{AttackEvent, AttackOrigin, SealDefinition};
use resonance_content::battle_martial::{Callbacks, Seal};
use std::sync::Arc;

impl Resources<'_> {
    pub(in crate::battle) fn seal_events(
        &mut self,
        source: &Callbacks,
        events: &mut Vec<(u16, AttackEvent)>,
    ) -> Result<()> {
        let Some(seal) = source.seal else {
            return Ok(());
        };
        let hits = &source.callback_hits;
        let release = |index: usize| {
            source
                .launches
                .get(index)
                .map(|launch| launch.at)
                .context("missing seal release")
        };
        let tint = || -> Result<[u8; 3]> {
            let [r, g, b, _] = self
                .feedback
                .tints
                .as_ref()
                .context("missing seal feedback colors")?
                .actors
                .debuff;
            Ok([r, g, b])
        };
        match seal {
            Seal::Stat {
                condition,
                percent,
                duration,
                effect,
                chance,
                pinion,
            } => {
                let definition = SealDefinition {
                    condition,
                    percent,
                    duration,
                    chance,
                    effect: self.prepared.effect_member(&self.techniques, effect)?,
                    tint: tint()?,
                };
                events.push((release(0)?, AttackEvent::Seal(definition)));
                if let Some(shot) = pinion {
                    let mut projectile = self.callback_projectile(shot, hits)?;
                    Arc::make_mut(&mut projectile).effects.seal = Some(definition);
                    events.push((release(1)?, AttackEvent::projectile(projectile)));
                }
            }
            Seal::Drain {
                vital,
                percent,
                ex_bonus,
            } => {
                events.push((
                    release(0)?,
                    AttackEvent::Drain {
                        kind: vital,
                        percent,
                        ex_bonus,
                    },
                ));
            }
            Seal::RecoveryDown { duration, effects } => {
                for (member, origin) in effects
                    .into_iter()
                    .zip([AttackOrigin::ActorRoot, AttackOrigin::TargetRoot])
                {
                    events.push((
                        0,
                        AttackEvent::InitializedEffect {
                            appearance: self.prepared.effect_member(&self.techniques, member)?,
                            origin,
                        },
                    ));
                }
                events.push((
                    release(0)?,
                    AttackEvent::RecoveryDown {
                        color: tint()?,
                        duration,
                    },
                ));
            }
            Seal::Cyclone {
                marker,
                capture,
                projectiles,
                effects,
            } => {
                let marker = self.prepared.effect_member(&self.techniques, marker)?;
                events.push((0, AttackEvent::MarkCycloneTarget(marker)));
                for (index, (shot, member)) in projectiles.into_iter().zip(effects).enumerate() {
                    events.push((
                        release(index)?,
                        AttackEvent::CycloneContact {
                            definition: self.callback_projectile(shot, hits)?,
                            appearance: self.prepared.effect_member(&self.techniques, member)?,
                            capture: (index == 0).then_some(capture),
                        },
                    ));
                }
            }
        }
        Ok(())
    }
}
