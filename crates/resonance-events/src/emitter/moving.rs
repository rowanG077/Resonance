//! A trail either spends a fixed update count or flies at a fixed speed.
//! All variants keep their first computed velocity until a script restart.
use super::*;
use crate::{
    effect::{Blend, ELECTRIC_ARC_SPRITE, ORB_SPRITE},
    model_particle::ModelParticle,
    world::random,
};

#[derive(Debug, Clone)]
pub(super) struct Moving {
    pub target: [f32; 3],
    pub velocity: Option<[f32; 3]>,
    pub style: Style,
}

#[derive(Debug, Clone)]
pub(super) enum Style {
    Linear(Template, i32),
    Model(i32),
    Charge {
        palette: u16,
        radius: i32,
        updates: i32,
        travelling: bool,
    },
    Fireball {
        size: f32,
        updates: i32,
    },
    Ray {
        palette: u16,
        size: f32,
    },
    Flight(Flight),
}

#[derive(Debug, Clone)]
pub(super) struct Flight {
    pub remaining: u32,
    pub heading: f32,
    pub appearance: Appearance,
}

#[derive(Debug, Clone)]
pub(super) enum Appearance {
    Charged { size: f32, fade: f32 },
    Travel(Travel),
}

parameters! {
    Travel {
        0 => palette: i32 => PALETTE_INDEX,
        1 => size: i32,
        2 => burst_size: i32,
        3 => fade: i32,
    }
    state { texture: Option<(u32, u8)>, afterimages: bool, }
}
impl Travel {
    fn burst(&self, Visit { src, rng, out }: Visit<'_>) {
        const PARTICLES: usize = 20;
        for _ in 0..PARTICLES {
            let direction = std::array::from_fn(|_| 50. - (random(rng) % 100) as f32);
            let mut p = src.particle(self.palette as u16, 61);
            p.velocity = normalized(direction).map(|v| v * 3.);
            p.size = [self.burst_size as f32; 2];
            p.rgba[3] = 200;
            out.push(p);
        }
    }
}

impl Moving {
    pub fn new(style: Style) -> Self {
        Self {
            target: [0.; 3],
            velocity: None,
            style,
        }
    }

    pub fn step(
        &mut self,
        visit: Visit<'_>,
        actor: &mut Actor,
        phase: &mut u8,
    ) -> Result<(), String> {
        use Style::*;
        let src = visit.src;
        let delta = || std::array::from_fn(|i| self.target[i] - src.center[i]);
        let updates = match &mut self.style {
            Flight(flight) => {
                return flight.step(visit, actor, phase, self.target, &mut self.velocity);
            }
            Ray { palette, size } => {
                let velocity = self
                    .velocity
                    .get_or_insert_with(|| normalized(delta()).map(|v| v * src.speed));
                ray(visit, *palette, *size);
                actor.position = translated(src.center, *velocity);
                *phase = 1;
                return Ok(());
            }
            Linear(_, _) if *phase >= 2 => return Ok(()),
            Fireball { updates, .. } if *phase >= 2 || *updates == 0 => return Ok(()),
            Linear(_, n) | Model(n) | Charge { updates: n, .. } | Fireball { updates: n, .. } => n,
        };
        let velocity = *self
            .velocity
            .get_or_insert_with(|| delta().map(|d| d / (*updates).max(1) as f32));
        // Sprite trails draw at the old location. Model trails include the final
        // move even when the last visible sample was already published.
        let moves = *updates >= 0;
        if moves {
            *updates -= 1;
        }
        let remaining = *updates;
        if moves {
            let from = match self.style {
                Linear(..) | Model(_) => src.center,
                _ => actor.position,
            };
            actor.position = translated(from, velocity);
        }
        let finished = match &self.style {
            Linear(sprite, _) => {
                visit.out.push(src.stamp(sprite));
                remaining < 0
            }
            Model(_) if *phase < 2 => {
                if let Some(resource) = actor.resource {
                    visit.out.push_model(ModelParticle::streak(
                        resource,
                        actor.position,
                        velocity[1].atan2(velocity[0]).to_degrees(),
                    ));
                }
                remaining <= 0
            }
            Fireball { size, .. } => {
                fireball(visit, actor.position, *size);
                remaining == 0
            }
            Charge {
                palette,
                radius,
                travelling,
                ..
            } if *phase < 2 => {
                charge(visit, actor.position, *palette, *radius, *travelling);
                *travelling && remaining <= 0
            }
            _ => return Ok(()),
        };
        *phase = if finished { 2 } else { 1 };
        Ok(())
    }
}

fn translated(position: [f32; 3], velocity: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| position[i] + velocity[i])
}

fn ray(Visit { src, rng, out }: Visit<'_>, color: u16, size: f32) {
    let mut glow = src.glow(color, 61, size, 255, -10.);
    glow.field_fog = false;
    glow.size_delta = -0.75;
    glow.blend = Some(Blend::Additive);
    out.push(glow.clone());
    glow.recipe = ELECTRIC_ARC_SPRITE;
    glow.size = [size * 0.75; 2];
    glow.position = src.center.map(|v| v + 15. - (random(rng) % 30) as f32);
    glow.angular_velocity[2] = signed(rng, 100.);
    out.push(glow);
}

fn fireball(Visit { src, rng, out }: Visit<'_>, position: [f32; 3], size: f32) {
    out.push(BillboardEffect {
        recipe: crate::effect::STATION_GLOW_SPRITE,
        born: src.born,
        lifetime: 2,
        position,
        size: [size * 0.4; 2],
        rgba: [63, 32, 16, 255],
        ..Default::default()
    });
    for _ in 0..2 {
        let green = if random(rng).is_multiple_of(2) {
            16
        } else {
            32
        };
        let position = position.map(|v| v + 10. - (random(rng) % 21) as f32);
        let diameter = size + (random(rng) % 16) as f32;
        let angle = (random(rng) % 360) as f32;
        out.push(BillboardEffect {
            recipe: crate::effect::GLOW_SPRITE,
            blend: Some(Blend::Additive),
            born: src.born,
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

fn charge(visit: Visit<'_>, position: [f32; 3], color: u16, radius: i32, travelling: bool) {
    let Visit { src, rng, out } = visit;
    let even = src.clock.is_multiple_of(2);
    let spin = if even { -3. } else { 3. };
    let layers = [
        (ORB_SPRITE, radius, 2, 255, spin, None),
        (ORB_SPRITE, radius * 2, 4, 224, 0., Some(color)),
        (
            ELECTRIC_ARC_SPRITE,
            radius / 2 * 5,
            9,
            224,
            spin,
            Some(color),
        ),
    ];
    for (recipe, size, life, alpha, spin, palette) in
        layers.into_iter().take(if even { 3 } else { 2 })
    {
        let mut p = crate::effect::emission::electric(rng, recipe, size as f32, life, alpha, spin);
        p.palette = palette;
        p.owner = (!travelling).then_some(src.owner);
        p.born = src.born;
        p.position = position;
        out.push(p);
    }
}

impl Flight {
    pub fn style(appearance: Appearance) -> Style {
        Style::Flight(Self {
            remaining: 0,
            heading: 0.,
            appearance,
        })
    }
    fn step(
        &mut self,
        visit: Visit<'_>,
        actor: &mut Actor,
        phase: &mut u8,
        target: [f32; 3],
        velocity: &mut Option<[f32; 3]>,
    ) -> Result<(), String> {
        use Appearance::*;
        let Visit { src, rng, out } = visit;
        let charging = matches!(self.appearance, Charged { .. });
        if *phase >= 3 {
            return Ok(());
        }
        if charging && *phase == 0 {
            let mut glow = src.particle(palette(108, rng), 87);
            glow.size = [(10 + random(rng) % 10) as f32; 2];
            glow.angular_velocity[2] = signed(rng, 3.);
            glow.blend = Some(Blend::Subtractive);
            let dir = random_rotation([1.; 3], rng);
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
        let launching = velocity.is_none();
        let velocity = *velocity.get_or_insert_with(|| {
            let delta = std::array::from_fn(|i| target[i] - src.center[i]);
            let (velocity, remaining) = travel(delta, src.speed);
            self.remaining = remaining;
            self.heading = delta[0].atan2(-delta[1]).to_degrees();
            velocity
        });
        let arrived = self.remaining == 0;
        let glow = match &self.appearance {
            Charged { size, fade } => {
                let mut p = src.glow(palette(108, rng), 61, *size, 255, *fade);
                p.size_delta = -10.;
                p.blend = Some(Blend::Subtractive);
                p
            }
            Travel(trail) => {
                if launching && trail.afterimages {
                    trail.burst(Visit { src, rng, out });
                }
                let color = if !trail.afterimages && (105..=108).contains(&trail.palette) {
                    palette(trail.palette, rng)
                } else {
                    trail.palette as u16
                };
                let mut p = src.glow(color, 61, trail.size as f32, 255, trail.fade as f32);
                p.position = actor.position;
                p.size_delta = -0.75;
                p
            }
        };
        let from = glow.position;
        out.push(glow);
        if !arrived {
            actor.position = translated(from, velocity);
        }
        if let Travel(trail) = &self.appearance {
            if trail.afterimages
                && self.remaining.is_multiple_of(3)
                && let Some(resource) = actor.resource
            {
                out.push_model(ModelParticle::afterimage(
                    resource,
                    actor.position,
                    self.heading,
                ));
            }
            if arrived {
                if trail.afterimages {
                    trail.burst(Visit { src, rng, out });
                } else if let Some(texture) = trail.texture {
                    out.push(arrival_flash(
                        actor.position,
                        src.born,
                        -self.heading,
                        texture,
                    ));
                }
            }
        }
        self.remaining = self.remaining.saturating_sub(1);
        *phase = if arrived {
            3
        } else if charging {
            2
        } else {
            1
        };
        Ok(())
    }
}
