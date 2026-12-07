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

impl Resources<'_> {
    pub(super) fn callback_projectile(
        &mut self,
        shot: CallbackProjectile,
        hits: &BTreeMap<u8, ActionHit>,
    ) -> Result<Arc<ProjectileDefinition>> {
        let row = self.rules.projectiles.member(shot.member)?;
        self.martial_projectile(row, shot.hit_rule(hits)?, None, None)
    }

    pub(in crate::battle) fn martial_projectile(
        &mut self,
        row: &resonance_content::battle_projectile::Projectile,
        hit: &ActionHit,
        feedback: Option<ProjectileFeedback>,
        local: Option<&crate::battle::EffectResource>,
    ) -> Result<Arc<ProjectileDefinition>> {
        let rule = self.prepared.native_hit(
            hit,
            &self.rules.recoil,
            self.sound,
            Some(&self.techniques),
        )?;
        let mut banks = vec![(0, &self.common), (1, &self.techniques)];
        if let Some(local) = local {
            banks.push((2, local));
        }
        let projectile = self.prepared.projectile(self.files, row, rule, &banks)?;
        self.with_projectile_feedback(projectile, feedback)
    }

    /// Both enemy and party projectiles use the technique bank for contact feedback.
    pub(in crate::battle) fn with_projectile_feedback(
        &mut self,
        mut projectile: Arc<ProjectileDefinition>,
        feedback: Option<ProjectileFeedback>,
    ) -> Result<Arc<ProjectileDefinition>> {
        if let Some(feedback) = feedback {
            Arc::make_mut(&mut projectile).effects.contact = Some(ProjectileContactFeedback {
                appearance: self
                    .prepared
                    .effect_member(&self.techniques, feedback.effect)?,
                on_guard: feedback.on_guard,
                sound: if feedback.sound == 0 {
                    None
                } else {
                    (self.sound)(Sound::Cue(feedback.sound))?
                },
            });
        }
        Ok(projectile)
    }
}
