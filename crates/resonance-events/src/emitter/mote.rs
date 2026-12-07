//! A colored mote follows a sampled quadratic path for one flight.
use super::{ParticleRandom, arrival_flash, normalized, rays};
use crate::{Actor, effect::emission::ArcPath, world::random};
use symphonia_constants::EmitterRecipe::{self, *};

scene_state! {
#[derive(Debug, Clone)]
pub(super) struct Arcing {
    recipe: EmitterRecipe = recipe,
    args: [i32; 4],
    target: [f32; 3],
    launch: [f32; 3],
    texture: Option<(u32, u8)> = texture,
    pub path: Option<(ArcPath, u32)>,
}
pub(super) fn new(recipe: EmitterRecipe, texture: Option<(u32, u8)>) -> Self;
}

impl Arcing {
    pub(super) fn property(&mut self, slot: usize, value: Option<i32>) -> Result<i32, String> {
        use super::native::*;
        let rule: Rule = match (self.recipe, slot) {
            (_, 0) => Ok,
            (PaletteProjectile, 1) => PALETTE_INDEX,
            (Mote, 1) | (ColorChangingProjectile | ColorChangingProjectileWithImpact, 3) => FLOAT,
            (_, 1) | (PaletteProjectile, 2) => SIZE,
            (_, 4..=6) => return setting!(self.target[slot - 4], value),
            (_, 7..=9) if self.recipe != Mote => return setting!(self.launch[slot - 7], value),
            _ => return Ok(0),
        };
        setting!(self.args[slot], value, rule)
    }

    // The scenario can label an active flight; only zero requests a restart.
    pub(super) fn arc(
        &mut self,
        visit: super::Visit<'_, '_>,
        actor: &mut Actor,
        phase: &mut u8,
    ) -> Result<(), String> {
        let super::Visit { src, rng, out } = visit;

        let projectile = self.recipe != Mote;
        let done = match self.recipe {
            PaletteProjectile => 1,
            ColorChangingProjectileWithImpact => 3,
            _ => 2,
        };
        if projectile {
            if !matches!(self.recipe, WhiteProjectile | PaletteProjectile) && *phase >= done {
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
        let [curve, first, second, fade] = self.args;
        let (path, age) = self.path.get_or_insert_with(|| {
            let (origin, launch) = if projectile {
                (src.center, self.launch)
            } else {
                (
                    actor.position,
                    std::array::from_fn(|_| rng.sample(100) - rng.sample(100)),
                )
            };
            let delta = std::array::from_fn(|i| self.target[i] - origin[i]);
            let launch = normalized(launch).map(|v| v * src.speed);
            let curvature = if curve == 0 { 1. } else { curve as f32 / 100. };
            let path = ArcPath::new(origin, delta, src.speed, |i, v| {
                (launch[i] - v * src.speed) * curvature
            });
            (path, 0)
        });
        let emitting = *age < path.duration;
        *age += 1;
        actor.position = path.at(*age);
        if emitting {
            let (color, size, rate) = match self.recipe {
                Mote => (33 + (random(rng) % 32) as u16, first, -10.),
                WhiteProjectile => (33, first, -10.),
                VioletProjectile => (65, first, -10.),
                PaletteProjectile => (first as u16, second, -10.),
                _ => (rng.palette(108), first, fade as f32 / 16.),
            };
            let mut trail = src.glow(
                color,
                if projectile { 61 } else { 2 },
                size as f32,
                255,
                rate,
            );
            trail.position = actor.position;
            trail.field_fog = !projectile;
            out.push(trail);
        }
        if projectile {
            *phase = 1;
            if *age >= path.duration {
                match (self.recipe, self.texture) {
                    (WhiteProjectile, Some(texture)) if emitting => {
                        rays::impact_spheres(actor.position, texture, rng, out)
                    }
                    (ColorChangingProjectileWithImpact, Some(texture)) => out.push(arrival_flash(
                        actor.position,
                        path.impact_rotation(),
                        texture,
                    )),
                    _ => {}
                }
                *phase = done;
            }
        }
        Ok(())
    }
}
