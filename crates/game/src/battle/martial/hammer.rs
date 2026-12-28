//! Roll a separate projectile for each repeated hammer.
use super::{PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{AttackEvent, HammerProjectile, HammerRing};
use resonance_content::battle_martial::{Attack, Hammer, HammerPattern, ProjectileFeedback};
use std::sync::Arc;

impl Technique<'_> {
    pub(super) fn prepare_hammer(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
        mut source: Attack,
        hammer: Hammer,
    ) -> Result<PreparedAttack> {
        let recoil = resources.recoil;
        let mut row = resources.projectiles.member(hammer.member)?.clone();
        let feedback = Some(ProjectileFeedback {
            effect: hammer.impact_effect,
            sound: hammer.impact_sound,
            on_guard: true,
        });
        let (odds, ring, opening) = match &hammer.pattern {
            HammerPattern::Volley {
                odds,
                offset,
                forward,
                jitter,
            } => {
                row.bindings.spawn_offset = *offset;
                row.velocity[2] = *forward;
                row.motion.velocity_jitter = [*jitter; 3];
                (*odds, None, None)
            }
            HammerPattern::Ring {
                odds,
                count,
                jitter_range,
                offset,
                step,
                radians,
                speed,
                speed_jitter,
                lift,
                lift_jitter,
                opening_member,
                opening_hit,
            } => {
                row.bindings.spawn_offset = *offset;
                let opening = resources.projectiles.member(*opening_member)?;
                let opening =
                    super::projectile::prepare(resources, opening, opening_hit, None, recoil)?;
                (
                    *odds,
                    Some(HammerRing {
                        count: *count,
                        angle_step: step * radians,
                        speed: *speed,
                        speed_jitter: *speed_jitter,
                        lift: *lift,
                        lift_jitter: *lift_jitter,
                        jitter_range: *jitter_range,
                    }),
                    Some(opening),
                )
            }
        };
        let mut choice = |index: usize| {
            row.bindings.birth_effect.member = hammer.birth_effects[index];
            super::projectile::prepare(resources, &row, &hammer.hits[index], feedback, recoil)
        };
        let shots = Arc::new(HammerProjectile {
            odds,
            choices: [choice(0)?, choice(1)?, choice(2)?],
            ring,
        });
        let launches = std::mem::take(&mut source.launches);
        let mut definition = self.prepare_authored_attack(resources, model, source)?;
        if let Some(opening) = opening {
            let [start, rain] = launches.as_slice() else {
                anyhow::bail!("missing Hammer Rain launches");
            };
            definition.events.extend([
                (start.at, AttackEvent::projectile(opening)),
                (rain.at, AttackEvent::HammerProjectile(shots)),
            ]);
        } else {
            definition.events.extend(
                launches
                    .into_iter()
                    .map(|launch| (launch.at, AttackEvent::HammerProjectile(Arc::clone(&shots)))),
            );
        }
        definition.events.sort_by_key(|(at, _)| *at);
        Ok(definition)
    }
}
