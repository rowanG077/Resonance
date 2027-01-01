//! A trail either spends a fixed update count or flies at a fixed speed.
//! All variants keep their first computed velocity until a script restart.
use super::*;
use crate::{
    effect::{Blend, ELECTRIC_ARC_SPRITE, ORB_SPRITE},
    model_particle::ModelParticle,
};
use symphonia_constants::EmitterRecipe::*;

impl super::Emitter {
    pub(super) fn move_emitter(&mut self, visit: Visit<'_, '_>, actor: &mut Actor) {
        let src = visit.src;
        let target = self.vector(4);
        let delta = || std::array::from_fn(|i| target[i] - src.center[i]);
        let updates = match self.recipe {
            Ray => {
                let velocity = self
                    .velocity
                    .get_or_insert_with(|| normalized(delta()).map(|v| v * src.speed));
                ray(visit, self.args[0] as u16, self.args[1] as f32);
                actor.position = translated(src.center, *velocity);
                self.phase = 1;
                return;
            }
            LinearTrail | Fireball if self.phase >= 2 => return,
            Fireball if self.args[1] == 0 => return,
            LinearTrail => &mut self.args[2],
            ModelTrail | Charge | Fireball => &mut self.args[1],
            _ => unreachable!("not a straight path"),
        };
        let velocity = *self
            .velocity
            .get_or_insert_with(|| delta().map(|d| d / (*updates).max(1) as f32));
        // Sprite trails draw at the old location. Model trails include the final
        // move even when the last visible sample was already published.
        if *updates >= 0 {
            *updates -= 1;
            let from = match self.recipe {
                LinearTrail | ModelTrail => src.center,
                _ => actor.position,
            };
            actor.position = translated(from, velocity);
        }
        let remaining = *updates;
        let finished = match self.recipe {
            LinearTrail => {
                let [color, diameter, _, rate, ..] = self.args;
                let mut p = src.glow(color as u16, 61, diameter as f32, 255, rate as f32);
                p.size_delta = -0.75;
                visit.out.push(p);
                remaining < 0
            }
            ModelTrail if self.phase < 2 => {
                if let Some(resource) = actor.resource {
                    visit.out.push_model(ModelParticle::streak(
                        resource,
                        actor.position,
                        velocity[1].atan2(velocity[0]).to_degrees(),
                    ));
                }
                remaining <= 0
            }
            Fireball => {
                fireball(visit, actor.position, self.args[0] as f32);
                remaining == 0
            }
            Charge if self.phase < 2 => {
                let [palette, _, travelling, radius, ..] = self.args;
                charge(
                    visit,
                    actor.position,
                    palette as u16,
                    radius,
                    travelling != 0,
                );
                travelling != 0 && remaining <= 0
            }
            _ => return,
        };
        self.phase = if finished { 2 } else { 1 };
    }
}

fn translated(position: [f32; 3], velocity: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| position[i] + velocity[i])
}

fn ray(Visit { src, rng, out }: Visit<'_, '_>, color: u16, size: f32) {
    let mut glow = src.glow(color, 61, size, 255, -10.);
    glow.field_fog = false;
    glow.size_delta = -0.75;
    glow.blend = Some(Blend::Additive);
    out.push(glow.clone());
    glow.recipe = ELECTRIC_ARC_SPRITE;
    glow.size = [size * 0.75; 2];
    glow.position = src.center.map(|v| v + 15. - rng.sample(30));
    glow.angular_velocity[2] = rng.signed(100.);
    out.push(glow);
}

fn fireball(Visit { rng, out, .. }: Visit<'_, '_>, position: [f32; 3], size: f32) {
    out.push(BillboardEffect {
        recipe: crate::effect::STATION_GLOW_SPRITE,
        lifetime: 2,
        position,
        size: [size * 0.4; 2],
        rgba: [63, 32, 16, 255],
        ..Default::default()
    });
    for _ in 0..2 {
        let green = rng.pick([16, 32]);
        let position = position.map(|v| v + 10. - rng.sample(21));
        let diameter = size + rng.sample(16);
        let angle = rng.sample(360);
        out.push(BillboardEffect {
            recipe: crate::effect::GLOW_SPRITE,
            blend: Some(Blend::Additive),
            lifetime: 59,
            position,
            size: [diameter; 2],
            rotation: [0., 0., angle],
            rgba: [63, green, 16, 175],
            fade: Fade::Linear(-15.),
            ..Default::default()
        });
    }
}

fn charge(visit: Visit<'_, '_>, position: [f32; 3], color: u16, radius: i32, travelling: bool) {
    let Visit { src, rng, out } = visit;
    let even = src.clock.is_multiple_of(2);
    let spin = if even { -3. } else { 3. };
    let mut layer = |recipe, size: i32, life, alpha, spin, palette| {
        let mut p = crate::effect::emission::electric(rng, recipe, size as f32, life, alpha, spin);
        p.palette = palette;
        p.owner = (!travelling).then_some(src.owner);
        p.position = position;
        out.push(p);
    };
    layer(ORB_SPRITE, radius, 2, 255, spin, None);
    layer(ORB_SPRITE, radius * 2, 4, 224, 0., Some(color));
    if even {
        layer(
            ELECTRIC_ARC_SPRITE,
            radius / 2 * 5,
            9,
            224,
            spin,
            Some(color),
        );
    }
}

impl super::Emitter {
    fn afterimages(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        const PARTICLES: usize = 20;
        for _ in 0..PARTICLES {
            let direction = std::array::from_fn(|_| 50. - rng.sample(100));
            let mut p = src.light(
                ORB_SPRITE,
                self.args[0] as u16,
                61,
                self.args[2] as f32,
                200,
            );
            p.velocity = normalized(direction).map(|v| v * 3.);
            out.push(p);
        }
    }

    pub(super) fn flight(
        &mut self,
        Visit { src, rng, out }: Visit<'_, '_>,
        actor: &mut Actor,
    ) -> Result<(), String> {
        let charging = self.recipe == ChargedTrail;
        let afterimages = self.recipe == TravelWithAfterimages;
        if self.phase >= 3 {
            return Ok(());
        }
        if charging && self.phase == 0 {
            let mut glow = src.particle(rng.palette(108), 87);
            glow.size = [10. + rng.sample(10); 2];
            glow.angular_velocity[2] = rng.signed(3.);
            glow.blend = Some(Blend::Subtractive);
            let dir = rng.tumble([1.; 3]);
            glow.position = std::array::from_fn(|i| src.center[i] + dir[i] * 100.);
            glow.velocity = normalized(dir).map(|v| -v * 2.);
            out.push(glow);
            return Ok(());
        }
        if src.speed <= 0. {
            return Err(if charging {
                "charged trail needs positive flight speed"
            } else {
                "travelling effect needs positive speed"
            }
            .into());
        }
        let launching = self.velocity.is_none();
        let target = self.vector(4);
        let velocity = *self.velocity.get_or_insert_with(|| {
            let delta = std::array::from_fn(|i| target[i] - src.center[i]);
            let (velocity, remaining) = travel(delta, src.speed);
            self.remaining = remaining;
            self.angle = delta[0].atan2(-delta[1]).to_degrees();
            velocity
        });
        let arrived = self.remaining == 0;
        let [color, size, _, fade, ..] = self.args;
        let glow = if charging {
            let mut p = src.glow(rng.palette(108), 61, size as f32, 255, fade as f32);
            p.size_delta = -10.;
            p.blend = Some(Blend::Subtractive);
            p
        } else {
            if launching && afterimages {
                self.afterimages(Visit { src, rng, out });
            }
            let color = if !afterimages && (105..=108).contains(&color) {
                rng.palette(color)
            } else {
                color as u16
            };
            let mut p = src.glow(color, 61, size as f32, 255, fade as f32);
            p.position = actor.position;
            p.size_delta = -0.75;
            p
        };
        let from = glow.position;
        out.push(glow);
        if !arrived {
            actor.position = translated(from, velocity);
        }
        if !charging {
            if afterimages
                && self.remaining.is_multiple_of(3)
                && let Some(resource) = actor.resource
            {
                out.push_model(ModelParticle::afterimage(
                    resource,
                    actor.position,
                    self.angle,
                ));
            }
            if arrived {
                if afterimages {
                    self.afterimages(Visit { src, rng, out });
                } else if let Some(texture) = self.assets.textures[0] {
                    out.push(arrival_flash(actor.position, -self.angle, texture));
                }
            }
        }
        self.remaining = self.remaining.saturating_sub(1);
        self.phase = if arrived {
            3
        } else if charging {
            2
        } else {
            1
        };
        Ok(())
    }
}
