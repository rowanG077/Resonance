//! Particle births for continuous sprays. Motion and fading use ordinary billboards.
use super::{ParticleRandom, Visit, fire, inherit, normalized, once, particle, patterns, rays};
use crate::{
    Actor,
    effect::{BillboardController, BillboardEffect, Fade, SpriteOrientation},
    world::random,
};
use symphonia_constants::EmitterRecipe;

// Sprays have no per-particle simulation here. Keep their ten live script
// arguments in native order and destructure the relevant words at birth.
// The smoke atlas alone needs a cumulative counter across visits.
#[derive(Debug, Clone)]
pub(super) struct Stream {
    pub recipe: EmitterRecipe,
    pub args: [i32; 10],
    pub emitted: u32,
}

fn fade(rate: i32, units: i32) -> f32 {
    rate.wrapping_mul(units) as i16 as f32 / units as f32
}

impl Stream {
    pub(super) fn property(&mut self, slot: usize, value: Option<i32>) -> Result<i32, String> {
        use super::native::*;
        use EmitterRecipe::*;
        // Validation, narrowing and the few non-invertible reads are the
        // same during construction and when updating a running stream.
        let field = &mut self.args[slot];
        let mut previous = *field;
        let rule: Rule = match (self.recipe, slot) {
            (Aura | AttachedTrail | TwinTrail, 0) => PALETTE,
            (Aura | AttachedTrail, 1) | (AttachedTrail, 3 | 6) | (TwinTrail, 1..=2) => FLOAT,
            (AttachedTrail, 2) | (SparkFlash, 0) => NONNEGATIVE,
            (AttachedTrail, 4) => ALPHA,
            (AttachedTrail, 5) => BOOL,
            (AttachedTrail, 7) => POSITIVE,
            (AttachedTrail, 8) => |v| match v {
                0 | 1 => Ok(v),
                _ => Err("invalid sprite orientation".into()),
            },
            (TwinTrail, 3) => |v| Ok(ALPHA(v / 16)? * 16),
            (TwinTrail, 4) => SIGNED_SHORT,
            (Awakening | Fire | FireWithSmoke, 0) => SIZE,
            (RadialSpray, 0)
            | (Lightning | Splash | FilledSplash | Stars | FilledStars, 0)
            | (Flame, 1) => PALETTE_INDEX,
            (TargetedStars, 0) => PALETTE_GROUP,
            (PlanarLights, 6)
            | (Splash | FilledSplash, 3..=4)
            | (Stars | FilledStars, 8)
            | (Smoke, 1) => POSITIVE,
            (PlanarLights, 4)
            | (Splash | FilledSplash | FilledStars, 6)
            | (Smoke | RisingSmoke, 7) => ALPHA,
            (Stars, 6) | (Flame, 9) => BOOL,
            (PlanarLights, 5) | (FilledStars, 7) => {
                let units = if self.recipe == PlanarLights { 16 } else { 1 };
                previous = fade(previous, units) as i32;
                Ok
            }
            (Smoke, 9) => SIGNED_SHORT,
            (Flame, 2..=4) => |v| Ok(i32::from(v as u8)),
            (PlanarLights, 2 | 7)
            | (Stars | FilledStars, 2)
            | (TargetedStars, 2 | 4..=6)
            | (RisingCircle, 0..=1)
            | (Embers, 1)
            | (Splash | FilledSplash, 5 | 7..=8)
            | (Smoke | RisingSmoke, 4..=5) => FLOAT,
            (Stars | FilledStars, 1) => SIZE,
            (PlanarLights, 0..=1 | 3)
            | (Stars, 3 | 5 | 7)
            | (FilledStars, 3..=5)
            | (TargetedStars, 1 | 3 | 7)
            | (RisingCircle, 2..=4)
            | (Embers, 0 | 2)
            | (Lightning, 1..=2)
            | (Flame, 0)
            | (Splash | FilledSplash, 1..=2 | 9)
            | (Smoke | RisingSmoke, 0 | 2..=3 | 6)
            | (RisingSmoke, 1 | 8) => NONNEGATIVE,
            _ => return Ok(0),
        };
        if let Some(v) = value {
            *field = rule(v)?;
        }
        Ok(previous)
    }

    fn due(&self, clock: u32, rng: &mut u32) -> bool {
        use EmitterRecipe::*;
        let a = self.args.map(|v| v as u32);
        let period = match self.recipe {
            Fire => 4,
            FireWithSmoke => 8,
            ConvergingShafts => 2,
            TargetedStars => 3,
            Flame => 4,
            Spiral | Lightning => 5,
            Embers => return clock % 4 >= 2,
            RisingCircle => (a[3] + rng.spread(a[4])).max(1),
            PlanarLights => a[6],
            Splash | FilledSplash => a[3],
            Stars | FilledStars => a[8],
            _ => 1,
        };
        clock.is_multiple_of(period)
    }

    pub(super) fn particles(
        &mut self,
        visit: Visit<'_, '_>,
        actor: &Actor,
        phase: &mut u8,
        first: u32,
    ) {
        use EmitterRecipe::*;
        if !self.due(visit.src.clock, visit.rng) {
            return;
        }
        match self.recipe {
            Quake => return patterns::quake(visit, phase),
            RadialSpray => return rays::spray(visit, self.args[0] as u16),
            Aura => return rays::aura(visit, self.args[0], self.args[1] as f32),
            Flash | SparkFlash => {
                return once(phase, || {
                    let sparks = self.recipe == SparkFlash;
                    let lifetime = if sparks { self.args[0] as u32 + 1 } else { 11 };
                    patterns::flash(visit, sparks, lifetime)
                });
            }
            Awakening => {
                let mut size = self.args[0] as f32;
                rays::awakening(visit, phase, &mut size, first % 4);
                self.args[0] = size as i32;
                return;
            }
            _ => {}
        }
        let Visit { src, rng, out } = visit;
        let speed = src.speed / 100.;
        let start = |palette: i32, duration: i32| src.particle(palette as u16, duration as u32 + 1);
        let diameter =
            |rng: &mut u32, size: i32, range: i32| size as f32 + rng.spread(range as u32) as f32;
        let scatter = |p: &mut BillboardEffect, rng: &mut u32, angle: f32, radius: i32| {
            let (sin, cos) = angle.to_radians().sin_cos();
            let radius = rng.spread(radius as u32) as f32;
            p.position[0] += cos * radius;
            p.position[1] += sin * radius;
        };
        match self.recipe {
            Fire | FireWithSmoke => {
                let smoke = self.recipe == FireWithSmoke;
                let layers = fire::sprites(src.center, out.tick, self.args[0] as f32, smoke, rng);
                for p in layers.into_iter().take(if smoke { 1 } else { 2 }) {
                    out.push(p);
                }
            }
            TwinTrail => {
                if src.age > 0 && *phase < 2 {
                    let [color, radius, size, alpha, fade, ..] = self.args;
                    let (sin, cos) = (src.age as f32 * src.speed / 100.).to_radians().sin_cos();
                    for side in [1., -1.] {
                        let mut p = src.glow(
                            rng.palette(color),
                            61,
                            size as f32,
                            (alpha / 16) as u8,
                            fade as f32 / 16.,
                        );
                        p.position[0] += radius as f32 * cos;
                        p.position[1] += radius as f32 * sin * side;
                        out.push(p);
                    }
                }
            }
            AttachedTrail => {
                *phase = (*phase).max(1);
                let [
                    color,
                    offset,
                    duration,
                    size,
                    alpha,
                    fade,
                    delta,
                    interval,
                    world,
                    _,
                ] = self.args;
                if src.clock.is_multiple_of(interval as u32) {
                    let mut p = start(i32::from(rng.palette(color)), duration);
                    p.size = [size as f32; 2];
                    p.rgba[3] = alpha as u8;
                    p.size_delta = delta as f32;
                    if fade == 0 {
                        p.fade = Fade::Linear(0.);
                    }
                    if world != 0 {
                        p.orientation = SpriteOrientation::World;
                        p.rotation = std::array::from_fn(|_| rng.sample(360));
                    }
                    p.controller = Some(BillboardController::CameraOffset {
                        emitter: Some((src.owner, actor.instance)),
                        center: src.center,
                        distance: offset as f32,
                    });
                    inherit(&mut p, actor);
                    p.step();
                    out.push(p);
                }
            }
            ConvergingShafts => {
                const START_RADIUS: f32 = 650.;
                const ACCELERATION: f32 = 0.02;
                let size = [5. + rng.sample(4), 100. + rng.sample(50)];
                let angle = 10. + rng.sample(160);
                let (sin, cos) = angle.to_radians().sin_cos();
                let radial = [cos, 0., sin];
                let mut p = src.streak(46, 301, size, [90., 90. - angle, 0.]);
                p.field_fog = false;
                p.rgba[3] = 150;
                p.fade = Fade::Linear(-1.);
                p.position = std::array::from_fn(|i| src.center[i] + radial[i] * START_RADIUS);
                p.velocity = radial.map(|v| -v * (3. + ACCELERATION));
                p.controller = Some(BillboardController::Accelerate {
                    multiplier: 1.,
                    delta: radial.map(|v| -v * ACCELERATION),
                });
                out.push(p);
            }
            Spiral => {
                let color = 33 + (random(rng) % 28) as u16;
                let mut p = src.glow(color, 601, 45. + rng.sample(45), 150, 0.);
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
                p.controller = Some(BillboardController::Orbit(orbit));
                out.push(p);
            }
            PlanarLights => {
                let [radius, duration, size, variation, alpha, rate, _, spin, ..] = self.args;
                let mut p = start(0, duration);
                p.orientation = SpriteOrientation::World;
                p.rgba[3] = alpha as u8;
                if rate != 0 {
                    p.fade = Fade::Linear(fade(rate, 16));
                }
                let images = crate::effect::PLANE_LIGHT_SPRITES;
                p.recipe = images[random(rng) as usize % images.len()];
                p.palette = Some(77 + (random(rng) % 3) as u16);
                p.size = [diameter(rng, size, variation); 2];
                p.rotation[2] = rng.sample(360);
                p.angular_velocity[2] = rng.signed(spin as f32);
                let angle = rng.sample(360);
                scatter(&mut p, rng, angle, radius);
                out.push(p);
            }
            RisingCircle => {
                let [radius, size, variation, ..] = self.args;
                let mut p = src.particle(rng.palette(108), 76);
                p.recipe = crate::effect::RISING_LIGHT_SPRITE;
                p.size = [diameter(rng, size, variation); 2];
                p.rgba[3] = 150;
                p.velocity[2] = src.speed;
                p.angular_velocity[2] = rng.signed(2.);
                let (sin, cos) = rng.sample(360).to_radians().sin_cos();
                p.position[0] += cos * radius as f32;
                p.position[1] += sin * radius as f32;
                out.push(p);
            }
            Lightning => {
                let [palette, duration, radius, ..] = self.args;
                let mut p = start(palette, duration);
                p.recipe = crate::effect::LIGHTNING_BOLT_SPRITE;
                p.size = [96. + rng.sample(32), 1024.];
                p.rotation[1] = if random(rng).is_multiple_of(2) {
                    0.
                } else {
                    180.
                };
                let angle = rng.sample(360);
                scatter(&mut p, rng, angle, radius);
                out.push(p);
            }
            Flame => {
                if self.args[0] == 0 {
                    self.args[0] = 60;
                }
                let [size, palette, red, green, blue, ..] = self.args;
                let tint = [red, green, blue].map(|v| v as u8);
                let mut p = start(palette, size.max(60));
                p.owner = Some(src.owner);
                p.recipe = crate::effect::GLOW_SPRITE;
                p.blend = Some(
                    actor
                        .particle_blend()
                        .unwrap_or(crate::effect::Blend::Additive),
                );
                p.size = [(size as u32 + random(rng) % 16) as f32; 2];
                p.size_delta = -1.;
                p.velocity = [rng.sample(16) / 32., 0., 2. + rng.sample(16) / 16.];
                p.angular_velocity[2] = -3.;
                p.fade = Fade::Linear(0.);
                out.push_tinted(p, tint);
            }
            Embers => {
                let [radius, size, variation, ..] = self.args;
                let color = if random(rng).is_multiple_of(2) {
                    80
                } else {
                    104
                };
                let mut p = src.particle(color, 301);
                p.field_fog = false;
                p.size = [diameter(rng, size, variation); 2];
                p.fade = Fade::Linear(-2.);
                p.velocity[2] = ((random(rng) % 500 + 100) / 100) as f32;
                let angle = random(rng) as f32 % 360.;
                scatter(&mut p, rng, angle, radius);
                out.push(p);
            }
            Splash | FilledSplash => {
                let [
                    palette,
                    radius,
                    duration,
                    _,
                    angle,
                    size,
                    alpha,
                    rise,
                    speed,
                    variation,
                ] = self.args;
                let radius = radius as u32;
                let speed = speed as f32;
                for angle in (angle..=360).step_by(angle as usize) {
                    let mut p = start(palette, duration);
                    p.size = [size as f32; 2];
                    p.rgba[3] = alpha as u8;
                    p.fade = Fade::Linear(0.);
                    p.recipe = crate::effect::STATION_GLOW_SPRITE;
                    p.gravity = -0.98;
                    let distance = if self.recipe == FilledSplash {
                        p.size = [diameter(rng, size, variation); 2];
                        rng.spread(radius)
                    } else {
                        radius
                    } as f32;
                    let (sin, cos) = (angle as f32).to_radians().sin_cos();
                    p.position[0] += cos * distance;
                    p.position[1] += sin * distance;
                    let [vx, vy] = if radius == 0 {
                        std::array::from_fn(|_| speed - rng.spread((speed * 2. + 1.) as u32) as f32)
                    } else {
                        [cos * speed, sin * speed]
                    };
                    p.velocity = [vx, vy, rise as f32 + rng.sample(5)];
                    super::inherit(&mut p, actor);
                    out.push(p);
                }
            }
            Stars | FilledStars => {
                let [
                    palette,
                    radius,
                    size,
                    variation,
                    mode,
                    speed_variation,
                    opacity,
                    tail,
                    ..,
                ] = self.args;
                let filled = self.recipe == FilledStars;
                let mut p = start(palette, if filled { mode } else { tail });
                p.rgba[3] = if filled {
                    opacity as u8
                } else {
                    speed_variation.min(255) as u8
                };
                if filled && tail != 0 {
                    p.fade = Fade::Linear(fade(tail, 1));
                }
                if !filled && opacity == 0 {
                    p.fade = Fade::Linear(0.);
                }
                let radius = radius as f32;
                let image = random(rng) % 3;
                p.recipe = if filled {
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
                p.size = [diameter(rng, size, variation); 2];
                p.velocity[2] = speed + rng.spread(speed_variation as u32) as f32 / 100.;
                if filled || image != 0 {
                    p.angular_velocity[2] = rng.signed(if filled { 5. } else { 2. });
                }
                let (sin, cos) = (random(rng) as f32 % 360.).to_radians().sin_cos();
                for (axis, direction) in [sin, -cos, 0.].into_iter().enumerate() {
                    let distance = if filled {
                        rng.spread(radius as u32) as f32
                    } else {
                        radius
                    };
                    p.position[axis] += direction * distance;
                }
                out.push(p);
            }
            TargetedStars => {
                let [palette, radius, size, duration, x, y, z, variation, ..] = self.args;
                let target = [x, y, z].map(|v| v as f32);
                let radius = radius as u32;
                let mut p = start(palette, duration);
                p.rgba[3] = 150;
                let image = random(rng) % 3;
                p.recipe = if image == 0 {
                    crate::effect::ORB_SPRITE
                } else {
                    crate::effect::SEAL_SPARK_SPRITE
                };
                p.palette = Some(palette as u16 + (random(rng) % 4) as u16);
                let size = diameter(rng, size, variation);
                p.size = [size * if image == 1 { 1.2 } else { 1. }; 2];
                let direction = std::array::from_fn(|i| {
                    target[i] - src.center[i] + radius as f32
                        - rng.spread(radius.saturating_mul(2)) as f32
                });
                p.velocity = normalized(direction).map(|v| v * speed);
                p.angular_velocity[2] = rng.signed(3.);
                out.push(p);
            }
            Rain => {
                let yaw = 30. - rng.sample(60);
                let tilt = 25. - rng.sample(50);
                random(rng);
                let alpha = 100 + random(rng) % 50;
                let width = 10 + random(rng) % 10;
                let height = 200 + random(rng) % 300;
                let speed = 30. + rng.sample(20);
                let (sy, cy) = yaw.to_radians().sin_cos();
                let (st, ct) = tilt.to_radians().sin_cos();
                let direction = [-sy, st * cy, -ct * cy];
                let mut p = particle(
                    std::array::from_fn(|i| src.center[i] - direction[i] * 1000.),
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
            Smoke | RisingSmoke => {
                let [
                    limit,
                    batch,
                    x,
                    y,
                    step,
                    size,
                    variation,
                    alpha,
                    alpha_variation,
                    rate,
                ] = self.args;
                let limit = limit as u32;
                // Rising smoke counts down remaining births. The stationary
                // atlas uses a cumulative limit that can be reset at phase 0.
                let rising = self.recipe == RisingSmoke;
                let count = if rising {
                    limit.min(1)
                } else {
                    (batch as u32).min(limit.saturating_sub(self.emitted))
                };
                for _ in 0..count {
                    let mut p = start(33, if rising { batch } else { 300 });
                    p.rgba[3] = alpha as u8;
                    if rising {
                        p.recipe = crate::effect::GLOW_SPRITE;
                    } else {
                        // Stationary puffs use a fixed crop of the smoke atlas.
                        p.recipe = crate::effect::SMOKE_SPRITE;
                        p.fade = Fade::Linear(rate as f32);
                        p.uv = Some([0., 64., 63., 127.].map(|v| v / 256.));
                        const GRAY_INTENSITY: u32 = 175;
                        const GRAY_VARIATION: u32 = 100;
                        const TINT_SCALE: u32 = 3;
                        p.rgba[..3].fill(
                            ((GRAY_INTENSITY - random(rng) % GRAY_VARIATION) / TINT_SCALE) as u8,
                        );
                    }
                    for (axis, radius) in [x as u32, y as u32].into_iter().enumerate() {
                        if !rising || radius != 0 {
                            p.position[axis] +=
                                radius as f32 - rng.spread(radius.saturating_mul(2)) as f32;
                        }
                    }
                    p.position[2] += self.emitted as f32 * step as f32;
                    p.size_delta = 1. + rng.sample(2);
                    let alpha = rng.spread(alpha_variation as u32);
                    p.rgba[3] = p.rgba[3].wrapping_add(alpha as u8);
                    p.size = [diameter(rng, size, variation); 2];
                    if rising {
                        p.velocity[2] = speed;
                        self.args[0] -= 1;
                    } else {
                        let direction = [
                            50. - rng.sample(100),
                            50. - rng.sample(100),
                            rng.sample(100),
                        ];
                        p.velocity = normalized(direction).map(|v| v * speed);
                    }
                    out.push(p);
                    self.emitted += 1;
                }
            }
            _ => unreachable!("non-stream recipe"),
        }
    }
}
