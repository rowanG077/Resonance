//! Clustered light shafts and a contracting flash with inward rays.
use super::{ParticleRandom, Source, Visit, particle};
use crate::{
    effect::{
        Blend, Fade, GLOW_SPRITE, MOTE_SPRITES, ORB_SPRITE, SEAL_SPARK_SPRITE, STAR_SPRITE,
        SpriteOrientation,
    },
    world::random,
};
use resonance_content::effect::{VerticalAnchor, sprite::STREAK_SPRITE};

impl Source {
    pub(super) fn streak(
        self,
        color: u16,
        lifetime: u32,
        size: [f32; 2],
        rotation: [f32; 3],
    ) -> crate::effect::BillboardEffect {
        let mut p = self.particle(color, lifetime);
        p.recipe = STREAK_SPRITE;
        p.orientation = SpriteOrientation::World;
        p.size = size;
        p.rotation = rotation;
        p
    }

    fn spray_spark(self, color: u16, recipe: u16) -> crate::effect::BillboardEffect {
        let mut p = self.light(recipe, color, 36, 75., 200);
        p.field_fog = false;
        p
    }
}

pub(super) fn awakening(
    Visit { src, rng, out }: Visit<'_, '_>,
    phase: &mut u8,
    size: &mut f32,
    variation: u32,
) {
    use crate::effect::BillboardEffect;
    const CHARGE_LIMIT: f32 = 700.;
    const CHARGE_STEP: f32 = 50.;
    let mut star = src.light(STAR_SPRITE, 2, 5, 20. + variation as f32, 255);
    star.fade = Fade::Linear(-48.);
    out.push(star);
    let born = out.tick;
    let spark = |position| {
        let mut p = BillboardEffect::rising_spark(
            position,
            8.,
            -(1. + variation as f32 / 32.),
            born,
            src.clock,
        );
        p.palette = Some(0);
        p.fade = Fade::Linear(-4.);
        p
    };
    if *phase == 1 {
        if *size < CHARGE_LIMIT {
            out.push(src.glow(26, 3, *size, 32, -9.));
            *size += CHARGE_STEP;
        } else {
            out.push(src.glow(26, 121, *size, 255, -2.));
            *phase = 2;
        }
        let spread = (*size as u32 / 2).max(1);
        for _ in 0..20 {
            let position =
                std::array::from_fn(|i| src.center[i] + rng.sample(spread) - (spread / 2) as f32);
            out.push(spark(position));
        }
    }
    if *phase >= 1 {
        let pulse = 80. + 20. * (src.clock as f32).to_radians().sin();
        out.push(src.glow(26, 2, pulse, 32, 0.));
        out.push(src.glow(2, 5, 50. + rng.sample(16), 143, 0.));
        if src.clock.is_multiple_of(4) {
            let mut position = src.center;
            for value in &mut position[..2] {
                *value += rng.sample(16) - 7.;
            }
            out.push(spark(position));
        }
    }
}

pub(super) fn flash_sparks(Visit { src, rng, out }: Visit<'_, '_>) {
    for _ in 0..8 {
        let angle = rng.sample(360);
        for offset in [0., 90., 270., 180.] {
            let mut spark = src.spray_spark(72, crate::effect::SEAL_SPARK_SPRITE);
            let speed = 9. + rng.sample(5);
            spark.velocity =
                screen_radial(src.camera.map(|v| -v), angle + offset).map(|v| v * speed);
            out.push(spark);
        }
    }
}

fn screen_radial(camera: [f32; 3], angle: f32) -> [f32; 3] {
    let axis = super::normalized(camera);
    let radial = super::normalized([-axis[1], axis[0], axis[2]]);
    super::rotated(radial, axis, angle)
}

impl super::Emitter {
    pub(super) fn charged_ray(
        &mut self,
        Visit { src, rng, out }: Visit<'_, '_>,
    ) -> Result<(), String> {
        let [color, _, _, interval, ..] = self.words();
        let mut direction = self.velocity.unwrap_or_else(|| self.vector(4));
        let speed = src.speed;
        if src.clock.is_multiple_of(2) {
            return Ok(());
        }
        if self.phase == 0 {
            direction = std::array::from_fn(|i| direction[i] - src.center[i]);
            self.velocity = Some(direction);
            self.phase = 1;
        }
        if self.phase <= 2 && speed <= 0. {
            return Err("charging ray needs positive particle speed".into());
        }
        if self.phase == 1 && src.clock.is_multiple_of(interval) {
            let color = color as u16 + (random(rng) % 4) as u16;
            let size = self.vary(1, rng);
            let radial = screen_radial(direction, rng.sample(360));
            let radius = self.vary(7, rng);
            let life = (radius / speed) as u32 + 1;
            let mut p = src.light(ORB_SPRITE, color, life, size, 255);
            p.field_fog = false;
            p.position = std::array::from_fn(|i| src.center[i] + radial[i] * radius);
            p.velocity = radial.map(|v| -v * speed);
            out.push(p);
        } else if self.phase == 2 {
            use crate::effect::ELECTRIC_ARC_SPRITE;
            let (velocity, ticks) = super::travel(direction, speed);
            for (recipe, scale) in [(ORB_SPRITE, 1.), (ELECTRIC_ARC_SPRITE, 0.5)] {
                let size = self.args[1] as f32 * scale;
                let mut p = src.light(recipe, color as u16, ticks + 1, size, 255);
                p.owner = Some(src.owner);
                p.field_fog = false;
                p.size_delta = self.args[9] as f32 / 100.;
                p.velocity = velocity;
                if recipe == ELECTRIC_ARC_SPRITE {
                    p.angular_velocity[2] = rng.signed(100.);
                }
                out.push(p);
            }
        }
        Ok(())
    }
}

pub(super) fn impact_spheres(
    center: [f32; 3],
    texture: (u32, u8),
    rng: &mut u32,
    out: &mut crate::effect::Batch<'_>,
) {
    for _ in 0..5 {
        let mut p = particle(center, 33, 31);
        p.texture = Some(texture);
        p.uv = Some([0., 0., 254. / 256., 254. / 256.]);
        p.size = [0.; 2];
        p.size_delta = 25.;
        p.blend = Some(crate::effect::Blend::Additive);
        p.rotation = std::array::from_fn(|_| rng.sample(360));
        out.push(p);
    }
    let mut glow = particle(center, 33, 31);
    glow.size = [0.; 2];
    glow.size_delta = 50.;
    out.push(glow);
}

pub(super) fn spray(Visit { src, rng, out }: Visit<'_, '_>, color: u16) {
    let recipe = rng.pick([STAR_SPRITE, SEAL_SPARK_SPRITE, ORB_SPRITE]);
    let mut p = src.spray_spark(color, recipe);
    let speed = 9. + rng.sample(5);
    p.angular_velocity[2] = rng.signed(3.);
    p.velocity = screen_radial(src.camera.map(|v| -v), rng.sample(360)).map(|v| v * speed);
    out.push(p);
}

impl super::Emitter {
    pub(super) fn soft_burst(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        let [
            count,
            duration,
            life_range,
            _,
            _,
            speed_range,
            growth_range,
            ..,
        ] = self.words();
        for _ in 0..count {
            let bright = random(rng) % 3 != 2;
            let lifetime = duration + 1 + random(rng) % life_range;
            let size = self.vary(3, rng);
            let speed = (src.speed + rng.sample(speed_range)) / 100.;
            let growth = (random(rng) % growth_range / 100) as f32;
            let radial = screen_radial(src.camera.map(|v| -v), rng.sample(360));
            let (color, blend) = if bright {
                (93, Blend::Additive)
            } else {
                (32, Blend::Alpha)
            };
            let mut p = src.light(GLOW_SPRITE, color, lifetime, size, 200);
            p.field_fog = false;
            p.blend = Some(blend);
            p.size_delta = growth;
            p.velocity = radial.map(|v| v * speed);
            out.push(p);
        }
    }

    pub(super) fn explosion(&self, Visit { src, rng, out }: Visit<'_, '_>, actor: &crate::Actor) {
        let [palette, _, _, count, color_group, ..] = self.args;
        let size = actor.heading + rng.sample(10);
        let mut glow = src.glow(palette as u16, 181, size, 200, -2.);
        glow.field_fog = false;
        glow.size_delta = 10.;
        out.push(glow);
        for _ in 0..count {
            let image = rng.pick([STAR_SPRITE, SEAL_SPARK_SPRITE]);
            let color = if (1..=4).contains(&color_group) {
                rng.palette(104 + color_group)
            } else {
                palette as u16
            };
            let mut p = src.light(image, color, 61, self.vary(1, rng), 255);
            p.fade = Fade::Linear(-5.);
            p.field_fog = false;
            p.angular_velocity[2] = rng.signed(3.);
            let direction = rng.tumble([1., 0., 0.]);
            p.velocity = direction.map(|v| v * src.speed);
            out.push(p);
        }
    }
}

pub(super) fn aura(Visit { src, rng, out }: Visit<'_, '_>, color: i32, offset: f32) {
    let center = src.center;
    let age = src.age;
    const GROWTH: f32 = 3.;
    const SPARK_THRESHOLD: f32 = 100.;

    let mut glow = src.glow(rng.palette(color), 6, age as f32 * GROWTH, 70, -5.);
    glow.controller = Some(crate::effect::BillboardController::CameraOffset {
        emitter: None,
        center,
        distance: offset,
    });
    let sparks = glow.size[0] > SPARK_THRESHOLD;
    out.push(glow);
    if !sparks {
        return;
    }
    let size = (25 + random(rng) % (age * 3 / 40).max(1)) as f32;
    let angle = rng.sample(360);
    let axis = super::normalized(src.camera);
    let direction = super::rotated([axis[1], -axis[0], -axis[2]], axis, -angle);
    let mut spark = src.particle(0, 63);
    let horizontal = super::normalized([src.camera[0], src.camera[1], 0.]);
    spark.position = std::array::from_fn(|i| center[i] - horizontal[i] * offset);
    spark.palette = None;
    spark.size = [size; 2];
    spark.rgba = [63, 63, 63, 255];
    spark.velocity = direction.map(|v| v * age as f32 * 0.024);
    spark.fade = Fade::Tail { after: 31 };
    out.push(spark);
}

impl super::Emitter {
    pub(super) fn crown(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        let color = self.args[0] as u16;
        let [_, radius, spread, ..] = self.floats();
        const SPOKES: u32 = 72;
        let variation = spread as u32 / 2;
        for spoke in 1..=SPOKES {
            let size = [8. + rng.sample(5), 100. + rng.sample(100)];
            let (sin, cos) = (spoke as f32 * 360. / SPOKES as f32).to_radians().sin_cos();
            let direction = [
                cos * (spread + rng.spread(variation) as f32),
                sin * (spread + rng.spread(variation) as f32),
                100.,
            ];
            let speed = 20. + rng.sample(20);
            let mut p = src.particle(color, 301);
            p.recipe = STREAK_SPRITE;
            p.velocity = super::normalized(direction).map(|v| v * speed);
            p.position[0] += cos * radius;
            p.position[1] += sin * radius;
            p.rotation = [-direction[1], 0., -direction[0]];
            p.size = size;
            p.rgba[3] = 30;
            p.fade = Fade::Linear(-2.);
            out.push(p);
        }
    }
}
impl super::Emitter {
    fn release(
        out: &mut crate::effect::Batch<'_>,
        owner: i32,
        target: [f32; 3],
    ) -> Result<(), String> {
        use super::scatter::Drift::{Horizontal, Spatial};
        let tick = out.tick;
        for p in out.owned(owner) {
            let Some(crate::effect::BillboardController::Drift {
                speed,
                motion: Horizontal | Spatial,
                ..
            }) = &p.controller
            else {
                continue;
            };
            if *speed <= 0. {
                return Err("light convergence needs positive speed".into());
            }
            let delta = std::array::from_fn(|i| target[i] - p.position[i]);
            let (velocity, ticks) = super::travel(delta, *speed);
            p.velocity = velocity;
            p.rgba[3] = p.alpha(tick).clamp(0., 255.) as u8;
            p.born = tick;
            p.lifetime = ticks + 1;
            if matches!(p.fade, Fade::Tail { .. }) {
                p.fade = Fade::tail(p.lifetime);
            }
            p.controller = None;
        }
        Ok(())
    }
    pub(super) fn orbs(&mut self, visit: Visit<'_, '_>, actor: &crate::Actor) {
        use super::EmitterRecipe::{DestinationOrbs, RisingOrbs};
        let drifting = self.recipe != RisingOrbs;
        let destination = (self.recipe == DestinationOrbs)
            .then_some(self.assets.rising_light_destination)
            .flatten();
        let [
            palette,
            radius,
            _,
            _,
            fog,
            speed_range,
            alpha,
            rate,
            interval,
            _,
        ] = self.args;
        if let Some(target) = destination
            && self.phase != 0
        {
            if self.phase == 1 {
                self.phase = 2;
                visit.out.error = Self::release(visit.out, visit.src.owner, target).err();
            }
            return;
        }
        let Visit { src, rng, out } = visit;
        if !src.clock.is_multiple_of(interval as u32) {
            return;
        }
        let image = if drifting {
            rng.pick(MOTE_SPRITES)
        } else {
            ORB_SPRITE
        };
        let white = image == SEAL_SPARK_SPRITE;
        let color = if !drifting {
            palette as u16
        } else if palette >= 105 {
            rng.palette(palette)
        } else if white {
            u16::from(crate::effect::NEUTRAL_PALETTE)
        } else {
            palette as u16 + (random(rng) % 4) as u16
        };
        let size = self.vary(2, rng) * if white { 1.2 } else { 1. };
        let rise = (src.speed + rng.sample(speed_range as u32)) / 100.;
        let spin = if drifting { rng.signed(1.) } else { 0. };
        let angle = rng.sample(360);
        let (sin, cos) = angle.to_radians().sin_cos();
        let radius = radius as f32;
        let radius = if drifting {
            rng.spread(radius as u32) as f32
        } else {
            radius
        };
        let (alpha, fade) = if destination.is_some() {
            (alpha as u8, super::native::fixed_fade(rate))
        } else {
            (255, -1.)
        };
        let mut p = src.light(image, color, 301, size, alpha);
        p.field_fog = destination.is_none() || fog != 0;
        p.owner = (destination.is_some() || !drifting).then_some(src.owner);
        p.position[0] += sin * radius;
        p.position[1] -= cos * radius;
        p.velocity[2] = rise;
        if drifting {
            p.controller =
                Some(super::scatter::Drift::Horizontal.controller([0., 0., 100.], rise, false));
            p.angular_velocity[2] = spin;
            p.rotation[2] = spin;
            super::inherit(&mut p, actor);
        }
        if fade != 0. {
            p.fade = Fade::Linear(fade);
        }
        out.push(p);
    }
}

impl super::Emitter {
    // Stripe sizes interleave each dimension with its independent variation.
    fn streak_size(&self, start: usize, rng: &mut u32) -> [f32; 2] {
        [self.vary(start, rng), self.vary(start + 2, rng)]
    }

    pub(super) fn bloom(&self, Visit { src, rng, out }: Visit<'_, '_>, actor: &crate::Actor) {
        let [palette, lifetime, count, ..] = self.words();
        for _ in 0..count {
            let size = self.streak_size(3, rng);
            let angle = 90. - rng.sample(360);
            let (sin, cos) = angle.to_radians().sin_cos();
            let mut p = src.streak(palette as u16, lifetime + 1, size, [90., angle, 0.]);
            p.velocity = [sin * src.speed, 0., cos * src.speed];
            p.rgba[3] = 150;
            p.fade = Fade::Linear(-1.);
            super::inherit(&mut p, actor);
            out.push(p);
        }
    }

    pub(super) fn rising(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        let [palette, _, _, _, _, _, alpha, rise, interval, duration] = self.words();
        let radius = self.args[1] as f32;
        if interval == 0 || !src.clock.is_multiple_of(interval) {
            return;
        }
        let size = self.streak_size(2, rng);
        let speed = rng.sample(rise) / 100.;
        let angle = rng.sample(360);
        let (sin, cos) = angle.to_radians().sin_cos();
        let heading = src.camera[0].atan2(-src.camera[1]).to_degrees();
        let mut p = src.streak(palette as u16, duration + 1, size, [90., 0., heading]);
        p.position[0] += sin * radius;
        p.position[1] -= cos * radius;
        p.position[2] += speed;
        p.velocity[2] = speed;
        p.rgba[3] = alpha as u8;
        out.push(p);
    }

    pub(super) fn shafts(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        let [palette, interval, _, _, _, _, _, _, cluster, _] = self.args;
        if !src.clock.is_multiple_of(interval as u32) {
            return;
        }
        let [_, _, radius, _, _, _, _, tilt, ..] = self.floats();
        const FADE_TICKS: u32 = 40;
        const PEAK_ALPHA: f32 = 50.;
        let size = |rng: &mut u32| self.streak_size(3, rng);

        let first_color = rng.palette(palette);
        let first_size: [f32; 2] = size(rng);
        let angle = 180. - rng.sample(360);
        let (sin, cos) = angle.to_radians().sin_cos();
        let count = 1 + random(rng) % cluster as u32;
        for index in 0..count {
            let (color, jitter, size) = if index == 0 {
                (first_color, 0., first_size)
            } else {
                let color = rng.palette(palette);
                let jitter =
                    (first_size[0] / 2.).trunc() - rng.sample((first_size[0] as u32).max(1));
                (color, jitter, size(rng))
            };
            let rotation = [90. + cos * tilt, -sin * tilt, 0.];
            let mut p = src.streak(color, 2 * FADE_TICKS + 2, size, rotation);
            p.anchor = VerticalAnchor::Top;
            p.position[0] += sin * radius + jitter;
            p.position[1] += cos * radius;
            p.fade = Fade::RiseFall {
                rise_ticks: FADE_TICKS,
                step: PEAK_ALPHA / FADE_TICKS as f32,
            };
            out.push(p);
        }
    }

    pub(super) fn convergence(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        let [palette, _, _, radius, spread, ..] = self.words();
        let [_, size, growth, ..] = self.floats();
        const RAYS: usize = 100;
        const SPEED: f32 = 20.;
        let mut flash = src.glow(palette as u16, 600, size, 100, 0.);
        flash.recipe = crate::effect::WORLD_GLOW_SPRITE;
        flash.size_delta = growth;
        out.push(flash);
        for _ in 0..RAYS {
            let color = rng.palette(108);
            let alpha = (25 + random(rng) % 25) as u8;
            let size = [5. + rng.sample(5), 50. + rng.sample(100)];
            let angle = rng.sample(360) - 90.;
            let (sin, cos) = angle.to_radians().sin_cos();
            let radius = (radius + random(rng) % spread) as f32;
            let mut p = src.streak(color, 1, size, [90., angle, 0.]);
            p.anchor = VerticalAnchor::Bottom;
            p.position[0] -= sin * radius;
            p.position[2] -= cos * radius;
            let path: [f32; 3] = std::array::from_fn(|i| src.center[i] - p.position[i]);
            let (velocity, ticks) = super::travel(path, SPEED);
            p.lifetime = ticks + 1;
            p.velocity = velocity;
            p.rgba[3] = alpha;
            p.fade = Fade::Linear(0.);
            out.push(p);
        }
    }
}
