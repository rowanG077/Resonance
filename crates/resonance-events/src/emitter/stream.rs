//! Dispatch one emitter visit. Recurring births use the field clock; the
//! emitter age advances independently while a spray waits for its next pulse.
use super::{ParticleRandom, Visit, fire, inherit, normalized, particle, patterns, rays};
use crate::prelude::*;
use crate::{
    effect::{
        BillboardController, BillboardEffect, Blend, Fade, GLOW_SPRITE, MOTE_SPRITES, ORB_SPRITE,
        PLANE_LIGHT_SPRITES, RISING_LIGHT_SPRITE, SEAL_SPARK_SPRITE, SEAL_STAR_SPRITE,
        SpriteOrientation,
    },
    world::random,
};
use symphonia_constants::EmitterRecipe;

impl super::Emitter {
    pub(super) fn step(&mut self, actor: &mut Actor, visit: Visit<'_, '_>) -> Result<(), String> {
        use EmitterRecipe::*;
        // Every visit consumes one draw, even when no particles are born.
        let first = crate::world::random(visit.rng);
        let src = visit.src;
        let rng = &mut *visit.rng;
        let out = &mut *visit.out;
        let due = |period| src.clock.is_multiple_of(period);
        let speed = src.speed / 100.;
        // Script durations count updates after the birth frame.
        let start = |image, palette, duration: i32, size, alpha: i32| {
            src.light(image, palette, duration as u32 + 1, size, alpha as u8)
        };
        let scatter = |p: &mut BillboardEffect, rng: &mut u32, radius: i32| {
            let (sin, cos) = rng.sample(360).to_radians().sin_cos();
            let radius = rng.spread(radius as u32) as f32;
            p.position[0] += cos * radius;
            p.position[1] += sin * radius;
        };
        // Script-triggered bursts fire once per reset to phase zero.
        let mut trigger = || {
            if self.phase != 0 {
                return false;
            }
            self.phase = 1;
            true
        };
        match self.recipe {
            Mote
            | VioletProjectile
            | PaletteProjectile
            | WhiteProjectile
            | ColorChangingProjectile
            | ColorChangingProjectileWithImpact => {
                return self.arc(visit, actor);
            }
            Travel | TravelWithAfterimages | ChargedTrail => self.flight(visit, actor)?,
            LinearTrail | ModelTrail | Ray | Charge | Fireball => self.move_emitter(visit, actor),
            ChargedRay => self.charged_ray(visit)?,
            Cylinder => self.cylinder(visit),
            Sheet | BurstSheet => self.sheet(visit),
            Burst => self.burst(visit),
            TwinGlow => self.twin_glow(visit),
            Orbiting | ExpandingOrbit => self.orbiting(visit)?,
            Gathering => self.gathering(visit),
            Seal => self.seal(visit),
            Column | ExpandingColumn => self.column(visit, actor),
            Contract => self.contract(visit, actor),
            Shafts => self.shafts(visit),
            Rising => self.rising(visit),
            RisingOrbs | DriftingOrbs | DestinationOrbs => self.orbs(visit, actor),
            Glow => self.glow(visit),
            Portal => self.portal(visit, actor),
            Scatter | Cloud => self.scatter(visit, actor),
            Cardinal => self.cardinal(visit, actor.heading),
            Inward => self.inward(visit)?,
            SoftBurst if trigger() => self.soft_burst(visit),
            Explosion if trigger() => self.explosion(visit, actor),
            Bloom if trigger() => self.bloom(visit, actor),
            Crown if trigger() => self.crown(visit),
            Convergence if trigger() => self.convergence(visit),
            Flash if trigger() => patterns::flash(visit, false, 11),
            SparkFlash if trigger() => patterns::flash(visit, true, self.args[0] as u32 + 1),
            Quake => patterns::quake(visit, &mut self.phase),
            RadialSpray => rays::spray(visit, self.args[0] as u16),
            Aura => rays::aura(visit, self.args[0], self.args[1] as f32),
            Awakening => {
                let mut size = self.args[0] as f32;
                rays::awakening(visit, &mut self.phase, &mut size, first % 4);
                self.args[0] = size as i32;
            }
            Fire | FireWithSmoke if due(if self.recipe == Fire { 4 } else { 8 }) => {
                let smoke = self.recipe == FireWithSmoke;
                let layers = fire::sprites(src.center, out.tick, self.args[0] as f32, smoke, rng);
                for p in layers.into_iter().take(if smoke { 1 } else { 2 }) {
                    out.push(p);
                }
            }
            TwinTrail if src.age > 0 && self.phase < 2 => {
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
            AttachedTrail => {
                self.phase = self.phase.max(1);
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
                    let color = rng.palette(color);
                    let mut p = start(ORB_SPRITE, color, duration, size as f32, alpha);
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
                    out.push(p);
                }
            }
            ConvergingShafts if due(2) => {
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
            Spiral if due(5) => {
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
            PlanarLights if due(self.args[6] as u32) => {
                let [radius, duration, _, _, alpha, rate, _, spin, ..] = self.args;
                let image = rng.pick(PLANE_LIGHT_SPRITES);
                let color = 77 + (random(rng) % 3) as u16;
                let mut p = start(image, color, duration, self.vary(2, rng), alpha);
                p.orientation = SpriteOrientation::World;
                if rate != 0 {
                    p.fade = Fade::Linear(super::native::fixed_fade(rate));
                }
                p.rotation[2] = rng.sample(360);
                p.angular_velocity[2] = rng.signed(spin as f32);
                scatter(&mut p, rng, radius);
                out.push(p);
            }
            RisingCircle if due((self.args[3] as u32 + rng.spread(self.args[4] as u32)).max(1)) => {
                let radius = self.args[0] as f32;
                let color = rng.palette(108);
                let mut p = src.light(RISING_LIGHT_SPRITE, color, 76, self.vary(1, rng), 150);
                p.velocity[2] = src.speed;
                p.angular_velocity[2] = rng.signed(2.);
                let (sin, cos) = rng.sample(360).to_radians().sin_cos();
                p.position[0] += cos * radius;
                p.position[1] += sin * radius;
                out.push(p);
            }
            Lightning if due(5) => {
                let [palette, duration, radius, ..] = self.args;
                let width = 96. + rng.sample(32);
                let mut p = start(
                    crate::effect::LIGHTNING_BOLT_SPRITE,
                    palette as u16,
                    duration,
                    width,
                    255,
                );
                p.size[1] = 1024.;
                p.rotation[1] = rng.pick([0., 180.]);
                scatter(&mut p, rng, radius);
                out.push(p);
            }
            Flame if due(4) => {
                if self.args[0] == 0 {
                    self.args[0] = 60;
                }
                let [size, palette, red, green, blue, ..] = self.args;
                let tint = [red, green, blue].map(|v| v as u8);
                let diameter = (size as u32 + random(rng) % 16) as f32;
                let mut p = start(GLOW_SPRITE, palette as u16, size.max(60), diameter, 255);
                p.owner = Some(src.owner);
                p.blend = Some(actor.particle_blend().unwrap_or(Blend::Additive));
                p.size_delta = -1.;
                p.velocity = [rng.sample(16) / 32., 0., 2. + rng.sample(16) / 16.];
                p.angular_velocity[2] = -3.;
                p.fade = Fade::Linear(0.);
                out.push_tinted(p, tint);
            }
            Embers if src.clock % 4 >= 2 => {
                let radius = self.args[0];
                let color = rng.pick([80, 104]);
                let mut p = src.glow(color, 301, self.vary(1, rng), 255, -2.);
                p.field_fog = false;
                p.velocity[2] = ((random(rng) % 500 + 100) / 100) as f32;
                scatter(&mut p, rng, radius);
                out.push(p);
            }
            Splash | FilledSplash if due(self.args[3] as u32) => {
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
                    let (size, distance) = if self.recipe == FilledSplash {
                        (
                            size as f32 + rng.spread(variation as u32) as f32,
                            rng.spread(radius) as f32,
                        )
                    } else {
                        (size as f32, radius as f32)
                    };
                    let mut p = start(
                        crate::effect::STATION_GLOW_SPRITE,
                        palette as u16,
                        duration,
                        size,
                        alpha,
                    );
                    p.fade = Fade::Linear(0.);
                    p.gravity = -0.98;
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
            Stars | FilledStars if due(self.args[8] as u32) => {
                let [palette, radius, _, _, mode, variation, opacity, tail, ..] = self.args;
                let filled = self.recipe == FilledStars;
                // The two native forms reuse the speed range and opacity
                // slots for different purposes. Keep sampling in sprite order.
                let (images, duration, alpha, fade) = if filled {
                    (
                        MOTE_SPRITES,
                        mode,
                        opacity,
                        (tail != 0).then_some(tail as f32),
                    )
                } else {
                    (
                        [ORB_SPRITE, SEAL_SPARK_SPRITE, SEAL_STAR_SPRITE],
                        tail,
                        variation.min(255),
                        (opacity == 0).then_some(0.),
                    )
                };
                let image = rng.pick(images);
                let mut p = start(image, palette as u16, duration, self.vary(2, rng), alpha);
                if let Some(rate) = fade {
                    p.fade = Fade::Linear(rate);
                }
                let radius = radius as f32;
                p.velocity[2] = speed + rng.spread(variation as u32) as f32 / 100.;
                if filled || image != ORB_SPRITE {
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
            TargetedStars if due(3) => {
                let [palette, radius, size, duration, _, _, _, variation, ..] = self.args;
                let target = self.vector(4);
                let radius = radius as u32;
                let (image, scale) = rng.pick([
                    (ORB_SPRITE, 1.),
                    (SEAL_SPARK_SPRITE, 1.2),
                    (SEAL_SPARK_SPRITE, 1.),
                ]);
                let color = palette as u16 + (random(rng) % 4) as u16;
                let size = (size as f32 + rng.spread(variation as u32) as f32) * scale;
                let mut p = start(image, color, duration, size, 150);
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
                p.recipe = GLOW_SPRITE;
                p.orientation = SpriteOrientation::World;
                p.anchor = resonance_content::effect::VerticalAnchor::Bottom;
                p.rotation = [90., yaw, 0.];
                p.velocity = direction.map(|v| v * speed);
                p.size = [width as f32, height as f32];
                p.rgba[3] = alpha as u8;
                out.push(p);
            }
            Smoke | RisingSmoke => {
                let [limit, batch, x, y, step, _, _, alpha, alpha_variation, rate] = self.args;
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
                    let (image, duration) = if rising {
                        (GLOW_SPRITE, batch)
                    } else {
                        (crate::effect::SMOKE_SPRITE, 300)
                    };
                    let mut p = start(image, 33, duration, 0., alpha);
                    if !rising {
                        // Stationary puffs use a fixed crop of the smoke atlas.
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
                    p.size = [self.vary(5, rng); 2];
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
            // Keep the dispatch exhaustive even when a phase or clock gate
            // suppresses the birth.
            SoftBurst | Explosion | Bloom | Crown | Convergence | Flash | SparkFlash | Fire
            | FireWithSmoke | TwinTrail | ConvergingShafts | Spiral | PlanarLights
            | RisingCircle | Lightning | Flame | Embers | Splash | FilledSplash | Stars
            | FilledStars | TargetedStars => {}
        }
        self.age = self.age.saturating_add(1);
        Ok(())
    }
}
