//! Martial projectiles share the authored timeline and elapsed launch track.
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result};
use resonance_battle::{AttackEvent, AttackOrigin, HitShape, ProjectileScatter, ProjectileShot};
use resonance_content::battle_martial::{BurstProjectile, Callbacks, Launch, Shockwave, Shots};
use std::sync::Arc;

impl Resources<'_> {
    pub(in crate::battle) fn shockwaves(
        &mut self,
        pulses: &[Shockwave],
        events: &mut Vec<(u16, AttackEvent)>,
    ) -> Result<()> {
        for pulse in pulses {
            let mut definition = super::stationary_contact(
                self,
                &pulse.hit,
                pulse.lifetime,
                HitShape::Box,
                [pulse.size; 2],
            )?;
            definition.offset = pulse.offset;
            definition.validate()?;
            events.push((pulse.at, AttackEvent::projectile(Arc::new(definition))));
        }
        Ok(())
    }

    pub(super) fn shot_events(
        &mut self,
        source: &Callbacks,
        shots: Shots,
        events: &mut Vec<(u16, AttackEvent)>,
    ) -> Result<()> {
        let mut projectile = |member: u16, rule: u8, burst| {
            let mut row = self.rules.projectiles.member(member)?.clone();
            let hit = source
                .callback_hits
                .get(&rule)
                .context("missing martial projectile hit")?;
            if let Some(effect) = burst {
                row.contact.bypass_guard = false;
                row.bindings.birth_effect.member = effect;
            }
            self.martial_projectile(&row, hit, None, None)
        };
        let shot = |definition, launch: &Launch, scatter| {
            (
                launch.at,
                AttackEvent::ProjectileShot(Arc::new(ProjectileShot {
                    definition,
                    offset: launch.offset,
                    heading_offset: launch.heading,
                    scatter,
                })),
            )
        };
        match shots {
            Shots::Volley { member, burst } => {
                let mut primary = projectile(member, 0, None)?;
                let mut secondary = None;
                if let Some(burst) = burst {
                    let child = projectile(burst.member, 1, Some(burst.effect))?;
                    if burst.rebound {
                        Arc::make_mut(&mut primary).effects.rebound_projectile = Some(child);
                    } else {
                        secondary = Some(child);
                    }
                }
                for launch in &source.launches {
                    let definition = if launch.secondary {
                        secondary.as_ref().context("missing secondary projectile")?
                    } else {
                        &primary
                    };
                    events.push(shot(Arc::clone(definition), launch, None));
                }
            }
            Shots::Sweep {
                member,
                forward,
                ground,
            } => {
                let mut definition = projectile(member, 0, None)?;
                Arc::make_mut(&mut definition).offset[2] += forward;
                events.extend(source.launches.iter().map(|launch| {
                    (
                        launch.at,
                        AttackEvent::ProjectileAt {
                            definition: Arc::clone(&definition),
                            origin: AttackOrigin::ActorRoot,
                            heading: None,
                            height: ground.then_some(0.),
                        },
                    )
                }));
            }
            Shots::Rain {
                opening,
                opening_lifetime,
                member,
                position_range,
                position_step,
            } => {
                let mut opening = projectile(opening, 0, None)?;
                Arc::make_mut(&mut opening).lifetime = Some(opening_lifetime);
                let mut rain = projectile(member, 1, None)?;
                let definition = Arc::make_mut(&mut rain);
                // Grid placement replaces the local offset. The scatter draw
                // also consumes the template's lateral jitter in tenths.
                let scatter = ProjectileScatter {
                    position_range,
                    position_step,
                    lateral_range: (definition.motion.velocity_jitter[0] * 10.) as u16,
                    lateral_step: 0.1,
                };
                definition.offset = [0.; 3];
                definition.motion.velocity_jitter = [0.; 3];
                for launch in &source.launches {
                    events.push(if launch.secondary {
                        shot(Arc::clone(&rain), launch, Some(scatter))
                    } else {
                        (launch.at, AttackEvent::projectile(Arc::clone(&opening)))
                    });
                }
            }
        }
        Ok(())
    }

    pub(in crate::battle) fn contact_burst(
        &mut self,
        source: &Callbacks,
        events: &mut Vec<(u16, AttackEvent)>,
    ) -> Result<()> {
        let Some(burst) = &source.contact_burst else {
            return Ok(());
        };
        let release = source
            .launches
            .first()
            .context("missing contact burst release")?;
        let definition = match burst.projectile {
            BurstProjectile::Cylinder {
                lifetime,
                radius,
                height,
            } => Arc::new(super::stationary_contact(
                self,
                &burst.hit,
                lifetime,
                HitShape::Cylinder,
                [radius, height],
            )?),
            BurstProjectile::Resident { member, birth } => {
                let mut row = self.rules.projectiles.member(member)?.clone();
                row.contact.bypass_guard = false;
                row.bindings.birth_effect.member = birth;
                self.martial_projectile(&row, &burst.hit, None, None)?
            }
        };
        events.push((
            release.at,
            AttackEvent::ContactBurst {
                definition,
                appearance: burst
                    .effect
                    .map(|effect| self.prepared.effect_member(&self.techniques, effect))
                    .transpose()?,
            },
        ));
        Ok(())
    }
}
