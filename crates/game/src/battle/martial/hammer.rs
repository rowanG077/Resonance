//! Roll a separate projectile for each repeated hammer.
use crate::battle::encounter::resources::Resources;
use anyhow::Result;
use resonance_battle::{AttackEvent, HammerProjectile, HammerRing};
use resonance_content::battle_martial::{
    Hammer, HammerPattern, HammerShot, Launch, ProjectileFeedback,
};
use std::sync::Arc;

impl Resources<'_> {
    pub(super) fn hammer_events(
        &mut self,
        launches: &[Launch],
        hammer: Hammer,
        events: &mut Vec<(u16, AttackEvent)>,
    ) -> Result<()> {
        let recoil = self.recoil;
        let mut row = self.projectiles.member(hammer.member)?.clone();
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
                let opening = self.projectiles.member(*opening_member)?;
                let opening = super::projectile::prepare(self, opening, opening_hit, None, recoil)?;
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
            super::projectile::prepare(self, &row, &shot.hit, feedback, recoil)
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
        if let Some(opening) = opening {
            let [start, rain] = launches else {
                anyhow::bail!("missing opening or ring launch");
            };
            events.extend([
                (start.at, AttackEvent::projectile(opening)),
                (rain.at, AttackEvent::HammerProjectile(shots)),
            ]);
        } else {
            events.extend(
                launches
                    .iter()
                    .map(|launch| (launch.at, AttackEvent::HammerProjectile(Arc::clone(&shots)))),
            );
        }
        Ok(())
    }
}
