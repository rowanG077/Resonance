//! A colored mote follows a sampled quadratic path for one flight.
use super::{ProjectileColor, arrival_flash, normalized, palette, rays};
use crate::{Actor, effect::emission::ArcPath, world::random};

#[derive(Debug, Clone, Default)]
pub(crate) struct Mote {
    pub curvature: i32,
    pub size: f32,
    pub target: [f32; 3],
    pub(super) path: Option<(ArcPath, u32)>,
    pub(super) projectile: Option<Projectile>,
}

#[derive(Debug, Clone)]
pub(super) struct Projectile {
    pub color: ProjectileColor,
    pub completed_phase: Option<u8>,
    pub launch: [f32; 3],
    pub texture: Option<(u32, u8)>,
}

impl Mote {
    // The scenario can label an active flight; only zero requests a restart.
    pub fn emit(
        &mut self,
        visit: super::Visit<'_>,
        actor: &mut Actor,
        phase: &mut u8,
    ) -> Result<(), String> {
        let super::Visit { src, rng, out } = visit;

        let projectile = self.projectile.as_ref();
        if let Some(p) = projectile {
            if !matches!(p.color, ProjectileColor::White)
                && p.completed_phase.is_some_and(|done| *phase >= done)
            {
                return Ok(());
            }
            if src.speed <= 0. {
                return Err("projectile needs positive speed".into());
            }
        } else if self.path.is_none() {
            if src.speed <= 0. {
                return Err("travelling mote needs positive speed".into());
            }
            *phase = 1;
        }
        let (path, age) = self.path.get_or_insert_with(|| {
            let (origin, launch) = match projectile {
                Some(p) => (src.center, p.launch),
                None => (
                    actor.position,
                    std::array::from_fn(|_| {
                        (random(rng) % 100) as f32 - (random(rng) % 100) as f32
                    }),
                ),
            };
            let delta = std::array::from_fn(|i| self.target[i] - origin[i]);
            let launch = normalized(launch).map(|v| v * src.speed);
            let curvature = if self.curvature == 0 {
                1.
            } else {
                self.curvature as f32 / 100.
            };
            let path = ArcPath::new(origin, delta, src.speed, |i, v| {
                (launch[i] - v * src.speed) * curvature
            });
            (path, 0)
        });
        let emitting = *age < path.duration;
        *age += 1;
        actor.position = path.at(*age);
        if emitting {
            use ProjectileColor::*;
            let (color, fade) = match projectile.map(|p| &p.color) {
                None => (33 + (random(rng) % 32) as u16, -10.),
                Some(White) => (33, -10.),
                Some(Violet) => (65, -10.),
                Some(Selected(color)) => (*color, -10.),
                Some(Changing { fade }) => (palette(108, rng), *fade),
            };
            let lifetime = if projectile.is_some() { 61 } else { 2 };
            let mut trail = src.glow(color, lifetime, self.size, 255, fade);
            trail.position = actor.position;
            trail.field_fog = projectile.is_none();
            out.push(trail);
        }
        if let Some(p) = projectile {
            *phase = 1;
            if *age >= path.duration {
                if matches!(p.color, ProjectileColor::White) {
                    if emitting {
                        rays::impact_spheres(
                            actor.position,
                            src.born,
                            p.texture.unwrap(),
                            rng,
                            out,
                        );
                    }
                } else if let Some(texture) = p.texture {
                    out.push(arrival_flash(
                        actor.position,
                        src.born,
                        path.impact_rotation(),
                        texture,
                    ));
                }
                *phase = p.completed_phase.unwrap_or(1);
            }
        }
        Ok(())
    }
}
