//! Fierce Demon Fang keeps its character track and selects its shockwave at entry.
use super::{PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result};
use resonance_battle::{AttackEvent, HitShape, ProjectileDefinition};
use std::sync::Arc;

impl Technique {
    pub(super) fn prepare_fierce_fang(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
        mut timeline: resonance_content::battle_martial::Attack,
        recipe: resonance_content::battle_martial::FierceFang,
    ) -> Result<PreparedAttack> {
        let recoil = resources.recoil;
        let launches = std::mem::take(&mut timeline.launches);
        if !self.elemental {
            let mut ordinary = self.prepare_authored_attack(resources, model, timeline)?;
            ordinary
                .events
                .extend(resources.fierce_fang_shockwaves(&recipe, &launches)?);
            ordinary.events.sort_by_key(|(at, _)| *at);
            return Ok(ordinary);
        }
        let mut earth = timeline;
        let element = resources
            .rule()?
            .element
            .context("missing elemental attack element")?;
        earth.effect = Some(recipe.earth_effect);
        for (_, event) in &mut earth.events {
            if let resonance_content::battle_normal::Event::Contact(contact) = event {
                contact.hit.element =
                    resonance_content::battle_action::HitElement::Element(element);
            }
        }
        let mut earth = self.prepare_authored_attack(resources, model, earth)?;
        let row = resources.projectiles.member(recipe.earth_projectile)?;
        let projectile = super::projectile::prepare(resources, row, &recipe.hits[1], None, recoil)?;
        for launch in launches.iter().filter(|launch| launch.secondary) {
            earth
                .events
                .push((launch.at, AttackEvent::Projectile(Arc::clone(&projectile))));
        }
        earth.events.sort_by_key(|(at, _)| *at);
        Ok(earth)
    }
}

impl Resources<'_> {
    pub(crate) fn fierce_fang_shockwaves(
        &self,
        recipe: &resonance_content::battle_martial::FierceFang,
        launches: &[resonance_content::battle_martial::Launch],
    ) -> Result<Vec<(u16, AttackEvent)>> {
        let recoil = self.recoil;
        launches
            .iter()
            .filter(|launch| !launch.secondary)
            .enumerate()
            .map(|(index, launch)| {
                let mut hit = recipe.hits[0];
                if index >= 2 {
                    hit.recoil = recipe.finisher_recoil;
                }
                Ok((
                    launch.at,
                    AttackEvent::Projectile(Arc::new(ProjectileDefinition {
                        offset: launch.offset,
                        ..super::stationary_contact(
                            &hit,
                            recoil,
                            recipe.lifetime,
                            HitShape::Box,
                            [recipe.size; 2],
                        )?
                    })),
                ))
            })
            .collect()
    }
}
