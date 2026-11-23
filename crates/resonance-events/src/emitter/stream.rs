//! Particle births for continuous sprays. Motion and fading use ordinary billboards.
use super::{Template, normalized, particle};
use crate::{
    Actor,
    effect::{BillboardEffect, Fade, SpriteOrientation},
    world::random,
};
use symphonia_constants::EmitterRecipe;

// The sprite is the editable birth template. Timing and spread are shared
// by the different shapes; per-pattern state stays in the corresponding arm.
#[derive(Debug, Clone)]
pub(super) struct Stream {
    pub shape: Shape,
    pub sprite: Template,
    pub interval: u32,
    pub variation: u32,
    pub radius: u32,
}

#[derive(Debug, Clone)]
pub(super) enum Shape {
    Splash {
        angle: u32,
        rise: f32,
        speed: f32,
        filled: bool,
    },
    Stars {
        filled: bool,
        radius: f32,
        speed_variation: u32,
    },
    TargetedStars([f32; 3]),
    Rain,
    ConvergingShafts,
    Spiral,
    PlanarLights(f32),
    RisingCircle {
        radius: f32,
        jitter: u32,
    },
    Lightning,
    Flame {
        size: u32,
        tint: [u8; 3],
        cleanup: bool,
    },
    Embers,
    Smoke(Puffs),
}

#[derive(Default, Debug, Clone)]
pub(super) struct Puffs {
    pub emitted: u32,
    pub limit: u32,
    pub count: u32,
    pub radius: [u32; 2],
    pub height_step: f32,
    pub alpha_variation: Option<u32>,
}

impl Stream {
    pub(super) fn new(kind: EmitterRecipe) -> Self {
        use EmitterRecipe::*;
        let mut sprite = Template::new(1, None);
        let shape = match kind {
            Splash | FilledSplash => {
                sprite.fade = Some(0.);
                Shape::Splash {
                    angle: 1,
                    rise: 0.,
                    speed: 0.,
                    filled: kind == FilledSplash,
                }
            }
            FilledStars | Stars => Shape::Stars {
                filled: kind == FilledStars,
                radius: 0.,
                speed_variation: 0,
            },
            TargetedStars => {
                sprite.alpha = 150;
                Shape::TargetedStars([0.; 3])
            }
            Rain => Shape::Rain,
            ConvergingShafts => Shape::ConvergingShafts,
            Spiral => Shape::Spiral,
            PlanarLights => {
                sprite.world = true;
                Shape::PlanarLights(0.)
            }
            RisingCircle => Shape::RisingCircle {
                radius: 0.,
                jitter: 0,
            },
            Lightning => Shape::Lightning,
            Flame => Shape::Flame {
                size: 0,
                tint: [0; 3],
                cleanup: false,
            },
            Embers => Shape::Embers,
            RisingSmoke | Smoke => {
                sprite.palette = 33;
                if kind == Smoke {
                    sprite.lifetime = 301;
                    sprite.fade = Some(0.);
                }
                Shape::Smoke(Puffs {
                    count: 1,
                    alpha_variation: (kind == RisingSmoke).then_some(0),
                    ..Default::default()
                })
            }
            _ => unreachable!(),
        };
        Self {
            shape,
            sprite,
            interval: 1,
            variation: 0,
            radius: 0,
        }
    }

    fn due(&self, clock: u32, rng: &mut u32) -> bool {
        use Shape::*;
        let period = match self.shape {
            ConvergingShafts => 2,
            TargetedStars(_) => 3,
            Flame { .. } => 4,
            Spiral | Lightning => 5,
            Embers => return clock % 4 >= 2,
            RisingCircle { jitter, .. } => (self.interval + spread(rng, jitter)).max(1),
            _ => self.interval,
        };
        clock.is_multiple_of(period)
    }

    pub(super) fn particles(&mut self, visit: super::Visit<'_>, actor: &Actor) {
        use Shape::*;
        let super::Visit { src, rng, out } = visit;
        if !self.due(src.clock, rng) {
            return;
        }
        let speed = src.speed / 100.;
        let start = || src.stamp(&self.sprite);
        let diameter = |rng: &mut u32| self.sprite.diameter + spread(rng, self.variation) as f32;
        let scatter = |p: &mut BillboardEffect, rng: &mut u32, angle: f32| {
            let (sin, cos) = angle.to_radians().sin_cos();
            let radius = spread(rng, self.radius) as f32;
            p.position[0] += cos * radius;
            p.position[1] += sin * radius;
        };
        match &mut self.shape {
            ConvergingShafts => {
                const START_RADIUS: f32 = 650.;
                const ACCELERATION: f32 = 0.02;
                let size = [
                    (5 + random(rng) % 4) as f32,
                    (100 + random(rng) % 50) as f32,
                ];
                let angle = (10 + random(rng) % 160) as f32;
                let (sin, cos) = angle.to_radians().sin_cos();
                let radial = [cos, 0., sin];
                let mut p = src.streak(46, 301, size, [90., 90. - angle, 0.]);
                p.field_fog = false;
                p.rgba[3] = 150;
                p.fade = Fade::Linear(-1.);
                p.position = std::array::from_fn(|i| src.center[i] + radial[i] * START_RADIUS);
                p.velocity = radial.map(|v| -v * (3. + ACCELERATION));
                p.controller = Some(crate::effect::BillboardController::Accelerate {
                    multiplier: 1.,
                    delta: radial.map(|v| -v * ACCELERATION),
                });
                out.push(p);
            }
            Spiral => {
                let color = 33 + (random(rng) % 28) as u16;
                let mut p = src.glow(color, 601, (45 + random(rng) % 45) as f32, 150, 0.);
                p.field_fog = false;
                // This scene effect spirals around a fixed focus; the emitter
                // chooses the initial bearing and height.
                const FOCUS: [f32; 2] = [130., 335.];
                let angle = (src.center[1] + 150. - FOCUS[1])
                    .atan2(src.center[0] - FOCUS[0])
                    .to_degrees();
                let origin = [FOCUS[0], FOCUS[1], src.center[2] + 5.];
                let mut orbit = super::Orbit::new(origin, [0., 0., 1.], 150., 1., angle + 15., 15.);
                orbit.rise = 5.;
                p.controller = Some(crate::effect::BillboardController::Orbit(orbit));
                out.push(p);
            }
            PlanarLights(spin) => {
                let mut p = start();
                let images = crate::effect::PLANE_LIGHT_SPRITES;
                p.recipe = images[random(rng) as usize % images.len()];
                p.palette = Some(77 + (random(rng) % 3) as u16);
                p.size = [diameter(rng); 2];
                p.rotation[2] = (random(rng) % 360) as f32;
                p.angular_velocity[2] = super::signed(rng, *spin);
                let angle = (random(rng) % 360) as f32;
                scatter(&mut p, rng, angle);
                out.push(p);
            }
            RisingCircle { radius, .. } => {
                let mut p = src.particle(super::palette(108, rng), 76);
                p.recipe = crate::effect::RISING_LIGHT_SPRITE;
                p.size = [diameter(rng); 2];
                p.rgba[3] = 150;
                p.velocity[2] = src.speed;
                p.angular_velocity[2] = super::signed(rng, 2.);
                let (sin, cos) = ((random(rng) % 360) as f32).to_radians().sin_cos();
                p.position[0] += cos * *radius;
                p.position[1] += sin * *radius;
                out.push(p);
            }
            Lightning => {
                let mut p = start();
                p.recipe = crate::effect::LIGHTNING_BOLT_SPRITE;
                p.size = [(96 + random(rng) % 32) as f32, 1024.];
                p.rotation[1] = if random(rng).is_multiple_of(2) {
                    0.
                } else {
                    180.
                };
                let angle = (random(rng) % 360) as f32;
                scatter(&mut p, rng, angle);
                out.push(p);
            }
            Flame { size, tint, .. } => {
                if *size == 0 {
                    *size = 60;
                }
                let mut p = src.particle(self.sprite.palette, (*size).max(60) + 1);
                p.owner = Some(src.owner);
                p.recipe = crate::effect::GLOW_SPRITE;
                p.blend = Some(
                    actor
                        .particle_blend()
                        .unwrap_or(crate::effect::Blend::Additive),
                );
                p.size = [(*size + random(rng) % 16) as f32; 2];
                p.size_delta = -1.;
                p.velocity = [
                    (random(rng) % 16) as f32 / 32.,
                    0.,
                    2. + (random(rng) % 16) as f32 / 16.,
                ];
                p.angular_velocity[2] = -3.;
                p.fade = Fade::Linear(0.);
                out.push_tinted(p, tint.map(|v| (v != 0).then_some(v)));
            }
            Embers => {
                let color = if random(rng).is_multiple_of(2) {
                    80
                } else {
                    104
                };
                let mut p = src.particle(color, 301);
                p.field_fog = false;
                p.size = [diameter(rng); 2];
                p.fade = Fade::Linear(-2.);
                p.velocity[2] = ((random(rng) % 500 + 100) / 100) as f32;
                let angle = random(rng) as f32 % 360.;
                scatter(&mut p, rng, angle);
                out.push(p);
            }
            Splash {
                angle,
                rise,
                speed,
                filled,
            } => {
                for angle in (*angle..=360).step_by(*angle as usize) {
                    let mut p = start();
                    p.recipe = crate::effect::STATION_GLOW_SPRITE;
                    p.gravity = -0.98;
                    let distance = if *filled {
                        p.size = [diameter(rng); 2];
                        spread(rng, self.radius)
                    } else {
                        self.radius
                    } as f32;
                    let (sin, cos) = (angle as f32).to_radians().sin_cos();
                    p.position[0] += cos * distance;
                    p.position[1] += sin * distance;
                    let [vx, vy] = if self.radius == 0 {
                        std::array::from_fn(|_| {
                            *speed - spread(rng, (*speed * 2. + 1.) as u32) as f32
                        })
                    } else {
                        [cos * *speed, sin * *speed]
                    };
                    p.velocity = [vx, vy, *rise + (random(rng) % 5) as f32];
                    super::inherit(&mut p, actor);
                    out.push(p);
                }
            }
            Stars {
                filled,
                radius,
                speed_variation,
            } => {
                let mut p = start();
                let image = random(rng) % 3;
                p.recipe = if *filled {
                    [
                        crate::effect::ORB_SPRITE,
                        crate::effect::TRAIL_GLOW_SPRITE,
                        crate::effect::SEAL_SPARK_SPRITE,
                    ]
                } else {
                    [
                        crate::effect::ORB_SPRITE,
                        crate::effect::SEAL_SPARK_SPRITE,
                        crate::effect::SEAL_STAR_SPRITE,
                    ]
                }[image as usize];
                p.size = [diameter(rng); 2];
                p.velocity[2] = speed + spread(rng, *speed_variation) as f32 / 100.;
                if *filled || image != 0 {
                    p.angular_velocity[2] = super::signed(rng, if *filled { 5. } else { 2. });
                }
                let (sin, cos) = (random(rng) as f32 % 360.).to_radians().sin_cos();
                for (axis, direction) in [sin, -cos, 0.].into_iter().enumerate() {
                    let distance = if *filled {
                        spread(rng, *radius as u32) as f32
                    } else {
                        *radius
                    };
                    p.position[axis] += direction * distance;
                }
                out.push(p);
            }
            TargetedStars(target) => {
                let mut p = start();
                let image = random(rng) % 3;
                p.recipe = if image == 0 {
                    crate::effect::ORB_SPRITE
                } else {
                    crate::effect::SEAL_SPARK_SPRITE
                };
                p.palette = Some(self.sprite.palette + (random(rng) % 4) as u16);
                let size = diameter(rng);
                p.size = [size * if image == 1 { 1.2 } else { 1. }; 2];
                let direction = std::array::from_fn(|i| {
                    target[i] - src.center[i] + self.radius as f32
                        - spread(rng, self.radius.saturating_mul(2)) as f32
                });
                p.velocity = normalized(direction).map(|v| v * speed);
                p.angular_velocity[2] = super::signed(rng, 3.);
                out.push(p);
            }
            Rain => {
                let yaw = 30. - (random(rng) % 60) as f32;
                let tilt = 25. - (random(rng) % 50) as f32;
                random(rng);
                let alpha = 100 + random(rng) % 50;
                let width = 10 + random(rng) % 10;
                let height = 200 + random(rng) % 300;
                let speed = 30. + (random(rng) % 20) as f32;
                let (sy, cy) = yaw.to_radians().sin_cos();
                let (st, ct) = tilt.to_radians().sin_cos();
                let direction = [-sy, st * cy, -ct * cy];
                let mut p = particle(
                    std::array::from_fn(|i| src.center[i] - direction[i] * 1000.),
                    src.born,
                    33,
                    121,
                );
                p.recipe = crate::effect::GLOW_SPRITE;
                p.orientation = SpriteOrientation::World;
                p.anchor = resonance_content::effect::VerticalAnchor::Bottom;
                p.rotation = [90., yaw, 0.];
                p.velocity = direction.map(|v| v * speed);
                p.size = [width as f32, height as f32];
                p.rgba[3] = alpha as u8;
                out.push(p);
            }
            Smoke(smoke) => {
                // Rising smoke counts down remaining births. The stationary
                // atlas uses a cumulative limit that can be reset at phase 0.
                let rising = smoke.alpha_variation.is_some();
                let count = if rising {
                    smoke.limit.min(1)
                } else {
                    smoke.count.min(smoke.limit.saturating_sub(smoke.emitted))
                };
                for _ in 0..count {
                    let mut p = start();
                    if rising {
                        p.recipe = crate::effect::GLOW_SPRITE;
                    } else {
                        // Stationary puffs use a fixed crop of the smoke atlas.
                        p.recipe = crate::effect::SMOKE_SPRITE;
                        p.uv = Some([0., 64., 63., 127.].map(|v| v / 256.));
                        const GRAY_INTENSITY: u32 = 175;
                        const GRAY_VARIATION: u32 = 100;
                        const TINT_SCALE: u32 = 3;
                        p.rgba[..3].fill(
                            ((GRAY_INTENSITY - random(rng) % GRAY_VARIATION) / TINT_SCALE) as u8,
                        );
                    }
                    for (axis, &radius) in smoke.radius.iter().enumerate() {
                        if !rising || radius != 0 {
                            p.position[axis] +=
                                radius as f32 - spread(rng, radius.saturating_mul(2)) as f32;
                        }
                    }
                    p.position[2] += smoke.emitted as f32 * smoke.height_step;
                    p.size_delta = 1. + (random(rng) % 2) as f32;
                    let alpha = spread(rng, smoke.alpha_variation.unwrap_or(0));
                    p.rgba[3] = p.rgba[3].wrapping_add(alpha as u8);
                    p.size = [diameter(rng); 2];
                    if rising {
                        p.velocity[2] = speed;
                        smoke.limit -= 1;
                    } else {
                        let direction = [
                            50. - (random(rng) % 100) as f32,
                            50. - (random(rng) % 100) as f32,
                            (random(rng) % 100) as f32,
                        ];
                        p.velocity = normalized(direction).map(|v| v * speed);
                    }
                    out.push(p);
                    smoke.emitted += 1;
                }
            }
        }
    }
}

pub(super) fn spread(rng: &mut u32, range: u32) -> u32 {
    // Zero leaves the sample unbounded instead of suppressing its variation.
    let sample = random(rng);
    sample.checked_rem(range).unwrap_or(sample)
}
