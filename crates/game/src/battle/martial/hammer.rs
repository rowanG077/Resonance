//! Pow Hammer shares the authored pose/voice timeline and one ballistic recipe.
use super::{PreparedAttack, Sound, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result};
use resonance_battle::{AttackEvent, ProjectileContactFeedback};
use resonance_content::battle_martial::HammerPattern;
use std::sync::Arc;
use symphonia_constants::ResidentProjectile;
use symphonia_constants::TechniqueEffect;
use symphonia_constants::TechniqueId;

impl Technique {
    pub(super) fn prepare_hammer(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
        tp_cost: u16,
        ice_hammer: bool,
    ) -> Result<PreparedAttack> {
        let mut source = resources
            .voices
            .party_table()
            .martial_attack(TechniqueId::PowHammer.raw(), self.character as u8)?
            .clone();
        let hammer = source
            .hammer
            .take()
            .context("missing Pow Hammer variants")?;
        let HammerPattern::Single { alternate_events } = &hammer.pattern else {
            anyhow::bail!("Pow Hammer has a different release pattern");
        };
        let recoil = resources.recoil;
        let row = resources
            .projectiles
            .resident(ResidentProjectile::Hammer)?
            .clone();
        let feedback = ProjectileContactFeedback {
            appearance: resources
                .prepared
                .effect_member(&resources.techniques, hammer.impact_effect)?,
            on_guard: true,
            sound: (resources.sound)(Sound::Cue(hammer.impact_sound))?,
        };
        let mut variants = Vec::new();
        for (index, hit) in hammer.hits.iter().enumerate() {
            if ice_hammer && index != 1 {
                continue;
            }
            let mut timeline = source.clone();
            if index != 0 {
                timeline.events.clone_from(alternate_events);
            }
            let mut definition = self.prepare_authored_attack(resources, model, timeline)?;
            if index != 0 && !ice_hammer {
                definition
                    .events
                    .retain(|(_, event)| !matches!(event, AttackEvent::Notice { .. }));
            }
            let mut row = row.clone();
            row.bindings.birth_effect.member = u8::try_from(TechniqueEffect::HAMMERS[index].raw())?;
            let mut projectile = resources.prepared.projectile(
                resources.files,
                &row,
                crate::battle::hit::authored(hit, recoil)?,
                &[(1, &resources.techniques)],
            )?;
            let projectile_data = Arc::make_mut(&mut projectile);
            projectile_data
                .contact
                .as_mut()
                .context("hammer has no contact")?
                .cooldown = hit.cooldown;
            projectile_data.effects.contact = Some(feedback);
            projectile_data.effects.spin_on_rebound = true;
            // Measured paid-entry to release interval, including the initial blend.
            const RELEASE_TICK: u16 = 25;
            definition
                .events
                .push((RELEASE_TICK, AttackEvent::Projectile(projectile)));
            definition.events.sort_by_key(|(at, _)| *at);
            if ice_hammer {
                return Ok(definition);
            }
            variants.push(definition);
        }
        let variants: [PreparedAttack; 3] = variants
            .try_into()
            .map_err(|_| anyhow::anyhow!("missing hammer variant"))?;
        let mut definition = variants[0].clone();
        definition.events = vec![(
            0,
            AttackEvent::ChooseHammer(
                variants.map(|attack| Arc::new(super::attack_definition(attack, tp_cost))),
            ),
        )];
        Ok(definition)
    }
}
