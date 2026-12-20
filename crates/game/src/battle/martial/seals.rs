//! Party and enemy seals share the selected martial track and its follow-ups.
use crate::battle::encounter::resources::Resources;
use crate::prelude::*;
use resonance_battle::{AttackEvent, AttackOrigin, SealDefinition};
use resonance_content::battle_martial::{Callbacks, Seal};

impl Resources<'_> {
    pub(in crate::battle) fn seal_events(
        &mut self,
        source: &Callbacks,
        events: &mut Vec<(u16, AttackEvent)>,
    ) -> Result<()> {
        let Some(seal) = source.seal else {
            return Ok(());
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
                at,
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
                    effect: self.prepared.effect_member(self.techniques, effect)?,
                    tint: tint()?,
                };
                events.push((at, AttackEvent::Seal(definition)));
                if let Some((next, shot)) = pinion {
                    let mut projectile = self.callback_projectile(shot)?;
                    Arc::make_mut(&mut projectile).effects.seal = Some(definition);
                    events.push((next, AttackEvent::projectile(projectile)));
                }
            }
            Seal::Drain {
                at,
                vital,
                percent,
                ex_bonus,
            } => {
                events.push((
                    at,
                    AttackEvent::Drain {
                        kind: vital,
                        percent,
                        ex_bonus,
                    },
                ));
            }
            Seal::RecoveryDown {
                at,
                duration,
                effects,
            } => {
                for (member, origin) in effects
                    .into_iter()
                    .zip([AttackOrigin::ActorRoot, AttackOrigin::TargetRoot])
                {
                    events.push((
                        0,
                        AttackEvent::InitializedEffect {
                            appearance: self.prepared.effect_member(self.techniques, member)?,
                            origin,
                        },
                    ));
                }
                events.push((
                    at,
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
                let marker = self.prepared.effect_member(self.techniques, marker)?;
                events.push((0, AttackEvent::MarkCycloneTarget(marker)));
                for (index, ((at, shot), member)) in
                    projectiles.into_iter().zip(effects).enumerate()
                {
                    events.push((
                        at,
                        AttackEvent::CycloneContact {
                            definition: self.callback_projectile(shot)?,
                            appearance: self.prepared.effect_member(self.techniques, member)?,
                            capture: (index == 0).then_some(capture),
                        },
                    ));
                }
            }
        }
        Ok(())
    }
}
