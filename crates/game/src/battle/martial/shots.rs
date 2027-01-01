//! Martial projectiles share the authored timeline and elapsed launch track.
use crate::battle::encounter::resources::Resources;
use crate::prelude::*;
use resonance_battle::{AttackEvent, HitShape, ProjectileScatter, ProjectileShot, ShotHeading};
use resonance_content::battle_martial::{BurstProjectile, Callbacks, Fire, Salvo, Shockwave};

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
        salvo: &Salvo,
        events: &mut Vec<(u16, AttackEvent)>,
    ) -> Result<()> {
        let mut scatter = None;
        let mut projectile = match salvo.fire {
            Fire::Burst { effect } => {
                self.burst(salvo.projectile.member, effect, &salvo.projectile.hit)?
            }
            _ => self.callback_projectile(salvo.projectile)?,
        };
        let row = Arc::make_mut(&mut projectile);
        match salvo.fire {
            Fire::Rebound(child) => {
                row.effects.rebound_projectile = Some(self.burst(
                    child.projectile.member,
                    child.effect,
                    &child.projectile.hit,
                )?)
            }
            Fire::Scatter {
                position_range,
                position_step,
            } => {
                // The grid replaces the template offset and consumes its lateral jitter in tenths.
                scatter = Some(ProjectileScatter {
                    position_range,
                    position_step,
                    lateral_range: ((row.motion.velocity_jitter[0] * 10.) as u16)
                        .try_into()
                        .context("missing projectile scatter jitter")?,
                    lateral_step: 0.1,
                });
                row.offset = [0.; 3];
                row.motion.velocity_jitter = [0.; 3];
            }
            Fire::Sweep { forward, .. } => row.offset[2] += forward,
            Fire::Opening { lifetime } => row.lifetime = Some(lifetime),
            Fire::Volley | Fire::Burst { .. } => {}
        }
        let ground = matches!(salvo.fire, Fire::Sweep { ground: true, .. });
        for launch in &salvo.launches {
            let definition = Arc::clone(&projectile);
            let event = if matches!(salvo.fire, Fire::Opening { .. }) {
                AttackEvent::projectile(definition)
            } else {
                let shot = ProjectileShot {
                    origin: launch.origin.bind(false)?,
                    offset: launch.offset,
                    heading: ShotHeading::Turn(launch.heading),
                    scatter,
                    height: ground.then_some(0.),
                };
                AttackEvent::Projectile { definition, shot }
            };
            events.push((launch.at, event));
        }
        Ok(())
    }

    fn burst(
        &mut self,
        member: u16,
        birth: u8,
        hit: &resonance_content::battle_action::ActionHit,
    ) -> Result<Arc<resonance_battle::ProjectileDefinition>> {
        let mut row = self.rules.projectiles.member(member)?.clone();
        row.contact.bypass_guard = false;
        row.bindings.birth_effect.member = birth;
        self.martial_projectile(&row, hit, None, None)
    }

    pub(in crate::battle) fn contact_burst(
        &mut self,
        source: &Callbacks,
        events: &mut Vec<(u16, AttackEvent)>,
    ) -> Result<()> {
        let Some(burst) = &source.contact_burst else {
            return Ok(());
        };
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
            BurstProjectile::Resident { member, birth } => self.burst(member, birth, &burst.hit)?,
        };
        events.push((
            burst.at,
            AttackEvent::ContactBurst {
                definition,
                appearance: burst
                    .effect
                    .map(|effect| self.prepared.effect_member(self.techniques, effect))
                    .transpose()?,
            },
        ));
        Ok(())
    }
}
