//! Resolve a projectile and its effect banks in one preparation step.
use super::EffectBanks;
use crate::prelude::*;
use resonance_battle::{
    EffectAppearance, HitShape, ProjectileContact, ProjectileDefinition, ProjectileEffects,
};
use resonance_content::battle_projectile;
use symphonia_constants::CommonEffect;

impl EffectBanks {
    /// Bank keys come from the projectile catalogue; values belong to this encounter.
    pub fn projectile(
        &mut self,
        files: &Files,
        row: &battle_projectile::Projectile,
        hit: resonance_battle::HitRule,
        banks: &[(u8, resonance_battle::ResourceId)],
    ) -> Result<Arc<ProjectileDefinition>> {
        if let Some(reason) = &row.bindings.unsupported_reason {
            anyhow::bail!("{reason}");
        }
        let mut effect =
            |battle_projectile::Effect { bank, member }| -> Result<Option<EffectAppearance>> {
                if member == 0 {
                    return Ok(None);
                }
                let binding = banks
                    .iter()
                    .find_map(|&(key, binding)| (key == bank).then_some(binding))
                    .filter(|binding| {
                        self.0
                            .get(binding)
                            .is_some_and(|bank| bank.source.is_some())
                    })
                    .with_context(|| {
                        format!("projectile effect {member} has no prepared bank {bank}")
                    })?;
                Ok(Some(self.effect_member(binding, u16::from(member))?))
            };
        let bindings = &row.bindings;
        let trail = effect(bindings.trail_effect)?;
        let birth = effect(bindings.birth_effect)?;
        let trail = match trail {
            Some(appearance) => Some((
                appearance,
                bindings
                    .trail_interval
                    .context("missing projectile trail interval")?,
            )),
            None => None,
        };
        let ground = effect(bindings.ground_effect)?;
        let clash = if row.contact.clashes {
            let member = u8::try_from(CommonEffect::Impact.raw())?;
            let artwork = effect(battle_projectile::Effect { bank: 0, member });
            files
                .diagnostics()
                .attempt("projectile clash artwork", artwork)?
                .flatten()
        } else {
            None
        };
        let effects = ProjectileEffects {
            trail,
            ground,
            clash,
            ..Default::default()
        };
        let definition =
            ProjectileDefinition::from_document(row, bindings.spawn_offset, hit, birth, effects);
        definition.validate()?;
        Ok(Arc::new(definition))
    }
}

/// A stationary hit volume; each callback supplies its placement and visuals.
pub(super) fn stationary_contact(
    resources: &mut super::encounter::resources::Resources<'_>,
    hit: &resonance_content::battle_action::ActionHit,
    lifetime: u32,
    shape: HitShape,
    [radius, height]: [f32; 2],
) -> anyhow::Result<ProjectileDefinition> {
    let hit = resources.prepared.native_hit(
        hit,
        &resources.rules.recoil,
        resources.sound,
        Some(resources.techniques),
    )?;
    Ok(ProjectileDefinition {
        lifetime: Some(lifetime),
        contact: Some(ProjectileContact {
            hit,
            radius,
            height,
            shape,
            survives_contact: true,
            ..Default::default()
        }),
        ..Default::default()
    })
}
