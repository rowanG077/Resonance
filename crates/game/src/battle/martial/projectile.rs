//! Resolve projectile contacts and artwork against the selected skill's effect bank.
use super::Sound;
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{ProjectileContactFeedback, ProjectileDefinition};
use resonance_content::{
    battle_action::ActionHit,
    battle_martial::{CallbackProjectile, ProjectileFeedback},
};
use std::{collections::BTreeMap, sync::Arc};

pub(super) fn callback(
    resources: &mut Resources<'_>,
    shot: CallbackProjectile,
    hits: &BTreeMap<u8, ActionHit>,
) -> Result<Arc<ProjectileDefinition>> {
    let row = resources.projectiles.member(shot.member)?;
    prepare(resources, row, shot.hit_rule(hits)?, None, resources.recoil)
}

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
    let rule =
        resources
            .prepared
            .native_hit(hit, recoil, resources.sound, Some(&resources.techniques))?;
    let mut banks = vec![(0, &resources.common), (1, &resources.techniques)];
    if let Some(local) = local {
        banks.push((2, local));
    }
    let mut projectile =
        resources
            .prepared
            .projectile(resources.files, row, rule, hit.cooldown, &banks)?;
    if let Some(feedback) = feedback {
        Arc::make_mut(&mut projectile).effects.contact = Some(ProjectileContactFeedback {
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
