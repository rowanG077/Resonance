//! Resolve a projectile and its effect banks in one preparation step.
use super::{ActionResources, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{EffectAppearance, ProjectileDefinition, ProjectileEffects};
use resonance_content::{battle_projectile, prepared::Files};
use std::sync::Arc;
use symphonia_constants::CommonEffect;

impl ActionResources {
    /// Bank keys come from the projectile catalogue; values belong to this encounter.
    pub fn projectile(
        &mut self,
        files: &Files,
        row: &battle_projectile::Projectile,
        hit: resonance_battle::HitRule,
        banks: &[(u8, &EffectResource)],
    ) -> Result<Arc<ProjectileDefinition>> {
        if let Some(reason) = &row.bindings.unsupported_reason {
            anyhow::bail!("{reason}");
        }
        let mut effect = |source: battle_projectile::Effect| -> Result<Option<EffectAppearance>> {
            let battle_projectile::Effect { bank, member } = source;
            if member == 0 {
                return Ok(None);
            }
            let binding = banks
                .iter()
                .find_map(|&(key, binding)| (key == bank).then_some(binding))
                .filter(|binding| binding.bank.is_some())
                .with_context(|| {
                    format!("projectile effect {member} has no prepared bank {bank}")
                })?;
            Ok(Some(self.effect_member(binding, u16::from(member))?))
        };
        let bindings = &row.bindings;
        let trail = effect(bindings.trail_effect)?;
        let birth = effect(bindings.birth_effect)?;
        let effects = ProjectileEffects {
            trail: trail
                .map(|appearance| -> Result<_> {
                    Ok((
                        appearance,
                        bindings
                            .trail_interval
                            .context("missing projectile trail interval")?,
                    ))
                })
                .transpose()?,
            ground: effect(bindings.ground_effect)?,
            clash: if row.contact.clashes {
                files
                    .diagnostics()
                    .attempt(
                        "projectile clash artwork",
                        effect(battle_projectile::Effect {
                            bank: 0,
                            member: u8::try_from(CommonEffect::Impact.raw())?,
                        }),
                    )?
                    .flatten()
            } else {
                None
            },
            ..Default::default()
        };
        let definition = ProjectileDefinition::from_document(
            row,
            bindings.spawn_offset,
            hit,
            12,
            birth,
            effects,
        );
        definition.validate()?;
        Ok(Arc::new(definition))
    }
}
