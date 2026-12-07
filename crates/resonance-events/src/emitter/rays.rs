//! Clustered light shafts and a contracting flash with inward rays.
use super::{ParticleRandom, Source, Visit, particle};
use crate::{
    effect::{Fade, SpriteOrientation},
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
        let mut p = self.particle(color, 36);
        p.recipe = recipe;
        p.field_fog = false;
        p.size = [75.; 2];
        p.rgba[3] = 200;
        if recipe == crate::effect::STAR_SPRITE {
            p.rotation[2] = 45.;
        }
        p
    }
}

pub(super) fn awakening(
    Visit { src, rng, out }: Visit<'_, '_>,
    phase: &mut u8,
    size: &mut f32,
    variation: u32,
) {
    use crate::effect::{BillboardEffect, STAR_SPRITE};
    const CHARGE_LIMIT: f32 = 700.;
    const CHARGE_STEP: f32 = 50.;
    let mut star = src.glow(2, 5, 20. + variation as f32, 255, -48.);
    star.recipe = STAR_SPRITE;
    star.rotation[2] = 45.;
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

parameters! {
    ChargedRay {
        0 => palette: u16 => PALETTE_GROUP,
        1 => size: f32,
        2 => variation: u32 => AT_LEAST_ONE,
        3 => interval: u32 => AT_LEAST_ONE,
        [4, 5, 6] => direction: [f32; 3],
        7 => radius: f32,
        8 => radius_variation: u32 => AT_LEAST_ONE,
        9 => growth: f32 => hundredths,
    }
}
impl ChargedRay {
    pub fn emit(
        &mut self,
        Visit { src, rng, out }: Visit<'_, '_>,
        phase: &mut u8,
    ) -> Result<(), String> {
        let speed = src.speed;
        if src.clock.is_multiple_of(2) {
            return Ok(());
        }
        if *phase == 0 {
            self.direction = std::array::from_fn(|i| self.direction[i] - src.center[i]);
            *phase = 1;
        }
        if *phase <= 2 && speed <= 0. {
            return Err("charging ray needs positive particle speed".into());
        }
        if *phase == 1 && src.clock.is_multiple_of(self.interval) {
            let color = self.palette + (random(rng) % 4) as u16;
            let size = self.size + rng.sample(self.variation);
            let radial = screen_radial(self.direction, rng.sample(360));
            let radius = self.radius + rng.sample(self.radius_variation);
            let mut p = src.particle(color, (radius / speed) as u32 + 1);
            p.field_fog = false;
            p.size = [size; 2];
            p.position = std::array::from_fn(|i| src.center[i] + radial[i] * radius);
            p.velocity = radial.map(|v| -v * speed);
            out.push(p);
        } else if *phase == 2 {
            use crate::effect::{ELECTRIC_ARC_SPRITE, ORB_SPRITE};
            let (velocity, ticks) = super::travel(self.direction, speed);
            for (recipe, scale) in [(ORB_SPRITE, 1.), (ELECTRIC_ARC_SPRITE, 0.5)] {
                let mut p = src.particle(self.palette, ticks + 1);
                p.recipe = recipe;
                p.owner = Some(src.owner);
                p.field_fog = false;
                p.size = [self.size * scale; 2];
                p.size_delta = self.growth;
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
    use crate::effect::{ORB_SPRITE, SEAL_SPARK_SPRITE, STAR_SPRITE};

    let recipe = [STAR_SPRITE, SEAL_SPARK_SPRITE, ORB_SPRITE][random(rng) as usize % 3];
    let mut p = src.spray_spark(color, recipe);
    let speed = 9. + rng.sample(5);
    p.angular_velocity[2] = rng.signed(3.);
    p.velocity = screen_radial(src.camera.map(|v| -v), rng.sample(360)).map(|v| v * speed);
    out.push(p);
}

parameters! {
    SoftBurst {
        0 => count: u32 => COUNT,
        1 => lifetime: u32 => duration,
        2 => lifetime_variation: u32 => AT_LEAST_ONE,
        3 => size: f32,
        4 => size_variation: u32 => AT_LEAST_ONE,
        5 => speed_variation: u32 => AT_LEAST_ONE,
        6 => growth_variation: u32 => AT_LEAST_ONE,
    }
}
impl SoftBurst {
    pub fn emit(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        let speed = src.speed;
        for _ in 0..self.count {
            let bright = random(rng) % 3 != 2;
            let lifetime = self.lifetime + random(rng) % self.lifetime_variation;
            let size = self.size + rng.sample(self.size_variation);
            let speed = (speed + rng.sample(self.speed_variation)) / 100.;
            let growth = (random(rng) % self.growth_variation / 100) as f32;
            let radial = screen_radial(src.camera.map(|v| -v), rng.sample(360));
            let mut p = src.particle(if bright { 93 } else { 32 }, lifetime);
            p.recipe = crate::effect::GLOW_SPRITE;
            p.field_fog = false;
            p.blend = Some(if bright {
                crate::effect::Blend::Additive
            } else {
                crate::effect::Blend::Alpha
            });
            p.size = [size; 2];
            p.size_delta = growth;
            p.rgba[3] = 200;
            p.velocity = radial.map(|v| v * speed);
            out.push(p);
        }
    }
}

parameters! {
    Explosion {
        0 => palette: u16 => PALETTE_INDEX,
        1 => size: f32,
        2 => variation: u32 => NONNEGATIVE,
        3 => count: u32 => COUNT,
        4 => color_group: i32,
    }
}
impl Explosion {
    pub fn emit(&self, Visit { src, rng, out }: Visit<'_, '_>, actor: &crate::Actor) {
        use crate::effect::{SEAL_SPARK_SPRITE, STAR_SPRITE};
        let size = actor.heading + rng.sample(10);
        let mut glow = src.glow(self.palette, 181, size, 200, -2.);
        glow.field_fog = false;
        glow.size_delta = 10.;
        out.push(glow);
        for _ in 0..self.count {
            let star = random(rng).is_multiple_of(2);
            let color = if (1..=4).contains(&self.color_group) {
                rng.palette(104 + self.color_group)
            } else {
                self.palette
            };
            let size = self.size + rng.spread(self.variation) as f32;
            let mut p = src.glow(color, 61, size, 255, -5.);
            p.recipe = if star { STAR_SPRITE } else { SEAL_SPARK_SPRITE };
            p.field_fog = false;
            if star {
                p.rotation[2] = 45.;
            }
            p.angular_velocity[2] = rng.signed(3.);
            let direction = rng.tumble([1., 0., 0.]);
            p.velocity = direction.map(|v| v * actor.movement_speed());
            out.push(p);
        }
    }
}

pub(super) fn aura(Visit { src, rng, out }: Visit<'_, '_>, color: i32, offset: f32) {
    let center = src.center;
    let age = src.age;
    const GROWTH: f32 = 3.;
    const SPARK_THRESHOLD: f32 = 100.;

    let mut glow = src.particle(rng.palette(color), 6);
    glow.size = [age as f32 * GROWTH; 2];
    glow.rgba[3] = 70;
    glow.fade = Fade::Linear(-5.);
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

pub(super) fn crown(Visit { src, rng, out }: Visit<'_, '_>, color: u16, radius: f32, spread: f32) {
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

#[derive(Debug, Clone, Default)]
pub(crate) struct RisingOrbs {
    pub palette: i32,
    pub radius: f32,
    pub size: f32,
    pub variation: u32,
    pub speed_variation: u32,
    pub interval: u32,
    pub preserve_particles: bool,
    pub drifting: bool,
    pub alpha: u8,
    pub fade: f32,
    pub field_fog: bool,
    pub destination: Option<[f32; 3]>,
}
impl RisingOrbs {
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
    pub fn emit(&self, visit: Visit<'_, '_>, actor: &crate::Actor, phase: &mut u8) {
        if let Some(target) = self.destination
            && *phase != 0
        {
            if *phase == 1 {
                *phase = 2;
                visit.out.error = Self::release(visit.out, visit.src.owner, target).err();
            }
            return;
        }
        let Visit { src, rng, out } = visit;
        if !src.clock.is_multiple_of(self.interval) {
            return;
        }
        const MOTE_SPRITES: [u16; 3] = [
            crate::effect::ORB_SPRITE,
            crate::effect::TRAIL_GLOW_SPRITE,
            crate::effect::SEAL_SPARK_SPRITE,
        ];
        const WHITE_MOTE: usize = 2;
        let style = if self.drifting {
            random(rng) as usize % MOTE_SPRITES.len()
        } else {
            0
        };
        let color = if !self.drifting {
            self.palette as u16
        } else if self.palette >= 105 {
            rng.palette(self.palette)
        } else if style == WHITE_MOTE {
            u16::from(crate::effect::NEUTRAL_PALETTE)
        } else {
            self.palette as u16 + (random(rng) % 4) as u16
        };
        let size =
            (self.size + rng.sample(self.variation)) * if style == WHITE_MOTE { 1.2 } else { 1. };
        let rise = (actor.movement_speed() + rng.sample(self.speed_variation)) / 100.;
        let spin = if self.drifting { rng.signed(1.) } else { 0. };
        let angle = rng.sample(360);
        let (sin, cos) = angle.to_radians().sin_cos();
        let radius = if self.drifting {
            rng.spread(self.radius as u32) as f32
        } else {
            self.radius
        };
        let mut p = src.particle(color, 301);
        p.recipe = MOTE_SPRITES[style];
        p.field_fog = self.field_fog;
        p.rgba[3] = self.alpha;
        if self.destination.is_some() {
            p.owner = Some(src.owner);
        }
        p.position[0] += sin * radius;
        p.position[1] -= cos * radius;
        p.velocity[2] = rise;
        if self.drifting {
            p.controller =
                Some(super::scatter::Drift::Horizontal.controller([0., 0., 100.], rise, false));
            p.angular_velocity[2] = spin;
            p.rotation[2] = spin;
            super::inherit(&mut p, actor);
        } else {
            p.owner = Some(src.owner);
        }
        p.size = [size; 2];
        if self.fade != 0. {
            p.fade = Fade::Linear(self.fade);
        }
        out.push(p);
    }
}

parameters! {
    Bloom {
        0 => palette: u16 => PALETTE_INDEX,
        1 => lifetime: u32 => NONNEGATIVE,
        2 => count: u32 => COUNT,
        [3, 5] => size: [f32; 2],
        [4, 6] => variation: [u32; 2] => AT_LEAST_ONE,
    }
}
impl Bloom {
    pub fn emit(&self, Visit { src, rng, out }: Visit<'_, '_>, actor: &crate::Actor) {
        for _ in 0..self.count {
            let size = std::array::from_fn(|i| self.size[i] + rng.sample(self.variation[i]));
            let angle = 90. - rng.sample(360);
            let (sin, cos) = angle.to_radians().sin_cos();
            let mut p = src.streak(self.palette, self.lifetime + 1, size, [90., angle, 0.]);
            p.velocity = [sin * src.speed, 0., cos * src.speed];
            p.rgba[3] = 150;
            p.fade = Fade::Linear(-1.);
            super::inherit(&mut p, actor);
            out.push(p);
        }
    }
}

parameters! {
    Rising {
        0 => palette: i32 => PALETTE_INDEX,
        1 => radius: f32 => NONNEGATIVE,
        [2, 4] => size: [f32; 2],
        [3, 5] => variation: [u32; 2] => AT_LEAST_ONE,
        6 => alpha: u8 => BYTE,
        7 => rise: u32 => AT_LEAST_ONE,
        8 => interval: u32 => MAGNITUDE,
        9 => lifetime: u32 => duration,
    }
}
impl Rising {
    pub fn emit(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        if self.interval == 0 || !src.clock.is_multiple_of(self.interval) {
            return;
        }
        let size = std::array::from_fn(|i| self.size[i] + rng.sample(self.variation[i]));
        let speed = rng.sample(self.rise) / 100.;
        let angle = rng.sample(360);
        let (sin, cos) = angle.to_radians().sin_cos();
        let heading = src.camera[0].atan2(-src.camera[1]).to_degrees();
        let mut p = src.streak(self.palette as u16, self.lifetime, size, [90., 0., heading]);
        p.position[0] += sin * self.radius;
        p.position[1] -= cos * self.radius;
        p.position[2] += speed;
        p.velocity[2] = speed;
        p.rgba[3] = self.alpha;
        out.push(p);
    }
}

parameters! {
    Shafts {
        0 => palette: i32 => PALETTE,
        1 => interval: u32 => AT_LEAST_ONE,
        2 => radius: f32,
        [3, 5] => size: [f32; 2],
        [4, 6] => variation: [u32; 2] => AT_LEAST_ONE,
        7 => tilt: f32,
        8 => cluster: u32 => CLUSTER,
    }
}

impl Shafts {
    pub fn emit(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        const FADE_TICKS: u32 = 40;
        const PEAK_ALPHA: f32 = 50.;
        let size =
            |rng: &mut u32| std::array::from_fn(|i| self.size[i] + rng.sample(self.variation[i]));

        let first_color = rng.palette(self.palette);
        let first_size: [f32; 2] = size(rng);
        let angle = 180. - rng.sample(360);
        let (sin, cos) = angle.to_radians().sin_cos();
        let count = 1 + random(rng) % self.cluster;
        for index in 0..count {
            let (color, jitter, size) = if index == 0 {
                (first_color, 0., first_size)
            } else {
                let color = rng.palette(self.palette);
                let jitter =
                    (first_size[0] / 2.).trunc() - rng.sample((first_size[0] as u32).max(1));
                (color, jitter, size(rng))
            };
            let rotation = [90. + cos * self.tilt, -sin * self.tilt, 0.];
            let mut p = src.streak(color, 2 * FADE_TICKS + 2, size, rotation);
            p.anchor = VerticalAnchor::Top;
            p.position[0] += sin * self.radius + jitter;
            p.position[1] += cos * self.radius;
            p.fade = Fade::RiseFall {
                rise_ticks: FADE_TICKS,
                step: PEAK_ALPHA / FADE_TICKS as f32,
            };
            out.push(p);
        }
    }
}

parameters! {
    Convergence {
        0 => palette: i32 => PALETTE_INDEX,
        1 => size: f32,
        2 => growth: f32,
        3 => radius: u32 => AT_LEAST_ZERO,
        4 => spread: u32 => AT_LEAST_ONE,
    }
}

impl Convergence {
    pub fn emit(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        const RAYS: usize = 100;
        const SPEED: f32 = 20.;
        let mut flash = src.glow(self.palette as u16, 600, self.size, 100, 0.);
        flash.recipe = crate::effect::WORLD_GLOW_SPRITE;
        flash.size_delta = self.growth;
        out.push(flash);
        for _ in 0..RAYS {
            let color = rng.palette(108);
            let alpha = (25 + random(rng) % 25) as u8;
            let size = [5. + rng.sample(5), 50. + rng.sample(100)];
            let angle = rng.sample(360) - 90.;
            let (sin, cos) = angle.to_radians().sin_cos();
            let radius = (self.radius + random(rng) % self.spread) as f32;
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
