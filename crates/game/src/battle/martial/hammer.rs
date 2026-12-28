//! Roll a separate projectile for each repeated hammer.
use super::{PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{AttackEvent, HammerProjectile, HammerRing};
use resonance_content::battle_martial::{
    Attack, Hammer, HammerPattern, HammerShot, ProjectileFeedback,
};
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
        let (ring, opening) = match &hammer.pattern {
            HammerPattern::Volley {
                offset,
                forward,
                jitter,
            } => {
                row.bindings.spawn_offset = *offset;
                row.velocity[2] = *forward;
                row.motion.velocity_jitter = [*jitter; 3];
                (None, None)
            }
            HammerPattern::Ring {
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
        let mut prepare = |shot: HammerShot| {
            row.bindings.birth_effect.member = shot.birth_effect;
            super::projectile::prepare(resources, &row, &shot.hit, feedback, recoil)
        };
        let shots = Arc::new(HammerProjectile {
            fallback: prepare(hammer.fallback)?,
            variants: hammer
                .variants
                .into_iter()
                .map(|variant| variant.try_map(&mut prepare))
                .collect::<Result<_>>()?,
            ring,
        });
        let launches = std::mem::take(&mut source.launches);
        let mut definition = self.prepare_authored_attack(resources, model, source)?;
        if let Some(opening) = opening {
            let [start, rain] = launches.as_slice() else {
                anyhow::bail!("missing opening or ring launch");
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
