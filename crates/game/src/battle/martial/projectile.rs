//! Resolve projectile contacts and artwork against the selected skill's effect bank.
use super::Sound;
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result};
use resonance_battle::{ProjectileContactFeedback, ProjectileDefinition};
use resonance_content::{battle_action::ActionHit, battle_martial::ProjectileFeedback};
use std::sync::Arc;

pub(super) fn prepare(
    resources: &mut Resources<'_>,
    row: &resonance_content::battle_projectile::Projectile,
    hit: &ActionHit,
    feedback: Option<ProjectileFeedback>,
    recoil: &crate::battle::recoil::Parameters,
) -> Result<Arc<ProjectileDefinition>> {
    projectile_with_local(resources, row, hit, feedback, recoil, None)
}

pub(crate) fn projectile_with_local(
    resources: &mut Resources<'_>,
    row: &resonance_content::battle_projectile::Projectile,
    hit: &ActionHit,
    feedback: Option<ProjectileFeedback>,
    recoil: &crate::battle::recoil::Parameters,
    local: Option<&crate::battle::EffectResource>,
) -> Result<Arc<ProjectileDefinition>> {
    let mut rule = crate::battle::hit::authored(hit, recoil)?;
    if let Some(sound) = rule.sound {
        rule.sound = (resources.sound)(sound)?;
    }
    if let Some(member) = hit.effect {
        rule.effect = Some(
            resources
                .prepared
                .effect_member(&resources.techniques, member)?,
        );
    }
    let mut banks = vec![(0, &resources.common), (1, &resources.techniques)];
    if let Some(local) = local {
        banks.push((2, local));
    }
    let mut projectile = resources
        .prepared
        .projectile(resources.files, row, rule, &banks)?;
    let projectile_mut = Arc::make_mut(&mut projectile);
    projectile_mut
        .contact
        .as_mut()
        .context("martial projectile has no contact")?
        .cooldown = hit.cooldown;
    if let Some(feedback) = feedback {
        projectile_mut.effects.contact = Some(ProjectileContactFeedback {
            appearance: resources
                .prepared
                .effect_member(&resources.techniques, feedback.effect)?,
            on_guard: feedback.on_guard,
            sound: if feedback.sound == 0 {
                None
            } else {
                (resources.sound)(Sound::Cue(feedback.sound))?
            },
        });
    }
    Ok(projectile)
}
