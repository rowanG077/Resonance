//! Short-lived lights, release patterns and their native phase transitions.
use super::*;
use crate::{
    effect::{BillboardController, Blend, ORB_SPRITE, STAR_SPRITE, WORLD_GLOW_SPRITE},
    world::random,
};

parameters! {
    Crown {
        0 => palette: u16 => PALETTE_INDEX,
        1 => radius: f32,
        2 => spread: f32,
    }
}
parameters! {
    Glow {
        0 => palette: u16 => PALETTE_INDEX,
        1 => size: i32,
        9 => retire_with_emitter: bool => flag,
    }
    state { angle: f32, }
}
parameters! {
    TwinGlow {
        1 => size: i32,
        2 => satellite_size: i32,
        [3, 4] => angles: [f32; 2],
    }
}
parameters! {
    Portal {
        0 => palette: i32 => PALETTE_INDEX,
        1 => size: f32 => NONNEGATIVE,
        9 => alpha_blend: bool => flag,
    }
}
parameters! {
    Cardinal {
        0 => count: i32 => CARDINAL_COUNT,
    }
    state { angle: f32, }
}
parameters! {
    Inward {
        0 => palette: i32 => PALETTE,
        1 => radius: i32 => NONNEGATIVE,
        2 => count: i32 => COUNT,
        3 => curve: f32 => whole_degrees,
        4 => size: i32,
        8 => clear: i32,
        9 => blend: i32,
    }
}

pub(super) fn flash(visit: Visit<'_, '_>, sparks: bool, lifetime: u32) {
    let mut flash = visit.src.particle(33, lifetime);
    flash.field_fog = false;
    flash.size = [100.; 2];
    flash.size_delta = 40.;
    if sparks {
        flash.fade = Fade::Linear(0.);
        visit.out.push(flash.clone());
        visit.out.push(flash);
        rays::flash_sparks(visit);
    } else {
        flash.rgba = [10, 200, 200, 255];
        flash.blend = Some(Blend::Subtractive);
        visit.out.push(flash);
    }
}

impl Source {
    fn satellite(
        self,
        color: u16,
        diameter: i32,
        radius: i32,
        radial: [f32; 3],
    ) -> BillboardEffect {
        let mut p = self.glow(color, 61, diameter as f32, 160, -4.);
        p.position = std::array::from_fn(|i| self.center[i] + radial[i] * radius as f32);
        p
    }
}

impl Glow {
    pub fn emit(&mut self, Visit { src, rng, out }: Visit<'_, '_>) {
        out.push(src.glow(self.palette, 2, self.size as f32, 200, 0.));
        let (sin, cos) = (src.age as f32 * 5.).to_radians().sin_cos();
        let (a, b) = self.angle.to_radians().sin_cos();
        for radial in [[cos * b, sin, -cos * a], [sin * b, cos, sin * a]] {
            let color = 65 + (random(rng) % 39) as u16;
            let mut p = src.satellite(color, self.size / 10, self.size / 5, radial);
            p.owner = self.retire_with_emitter.then_some(src.owner);
            out.push(p);
        }
        self.angle += rng.sample(2);
    }
}

impl TwinGlow {
    pub fn emit(&mut self, visit: Visit<'_, '_>, phase: u8) {
        let Visit { src, rng, out } = visit;
        let mut publish = |mut p: BillboardEffect| {
            p.owner = Some(src.owner);
            p.field_fog = false;
            out.push(p);
        };
        publish(src.glow(50, 2, self.size as f32, 100, 0.));
        if phase != 0 {
            return;
        }
        let diameter = if self.satellite_size == 0 {
            self.size / 10
        } else {
            self.satellite_size
        };
        for (color, radial, sign) in [(35, [1., 0., 0.], 1.), (34, [0., 1., 0.], -1.)] {
            let radial = rotated(radial, [0., 0., 1.], self.angles[0] * sign);
            let radial = rotated(radial, [0., 1., 0.], self.angles[1] * sign);
            publish(src.satellite(color, diameter, self.size / 5, radial));
        }
        self.angles[0] += 5.;
        self.angles[1] += rng.sample(2);
    }
}

impl Portal {
    pub fn emit(&self, visit: Visit<'_, '_>, actor: &Actor) {
        let Visit { src, rng, out } = visit;
        let mut emit = |recipe, diameter, alpha, rotation| {
            let color = match self.palette {
                105..=108 => rng.palette(self.palette),
                color => color as u16,
            };
            let mut p = src.glow(color, 2, diameter, alpha, 0.);
            p.recipe = recipe;
            p.rotation = rotation;
            if recipe == WORLD_GLOW_SPRITE {
                p.orientation = SpriteOrientation::World;
            }
            p.blend = self.alpha_blend.then_some(Blend::Alpha);
            inherit(&mut p, actor);
            out.push(p);
        };
        emit(ORB_SPRITE, self.size - 30., 200, [0.; 3]);
        let tick = src.age as f32;
        for sign in [1., -1.] {
            emit(STAR_SPRITE, self.size + 5., 40, [0., 0., tick * 4. * sign]);
        }
        for axis in [2, 1] {
            for tilt in [-45., 45.] {
                let mut rotation = [if axis == 2 { 90. } else { 0. }, 0., 0.];
                rotation[axis] = tilt + tick * 3.;
                emit(WORLD_GLOW_SPRITE, self.size + 35., 40, rotation);
            }
        }
    }
}

impl Cardinal {
    pub fn emit(&mut self, visit: Visit<'_, '_>, heading: f32, phase: u8) {
        let Visit { src, rng, out } = visit;
        let center = src.center;
        const TURN_PER_BATCH: f32 = 30.;

        if phase == 0 && src.clock.is_multiple_of(2) {
            for (color, angle) in [(101, 0.), (77, 180.), (93, 90.), (32, 270.)]
                .into_iter()
                .take(self.count as usize)
            {
                let dark = color == 32;
                let color = color + if dark { 0 } else { (random(rng) % 4) as u16 };
                let mut mote = src.particle(color, 181);
                mote.field_fog = false;
                mote.rgba[3] = 200;
                mote.fade = Fade::tail(180);
                mote.blend = dark.then_some(crate::effect::Blend::Alpha);
                mote.size = [25.; 2];
                let mut orbit = Orbit::new(
                    center,
                    [0., 0., 1.],
                    50.,
                    0.,
                    angle + 3. - self.angle - heading,
                    3.,
                );
                orbit.rise = 8.;
                mote.controller = Some(BillboardController::Orbit(orbit));
                out.push(mote);
            }
            self.angle += TURN_PER_BATCH;
        }
    }
}

impl Inward {
    pub fn emit(&self, visit: Visit<'_, '_>, phase: &mut u8) -> Result<(), String> {
        let Visit { src, rng, out } = visit;
        let (center, owner, speed) = (src.center, src.owner, src.speed);
        const CONVERGE: u8 = 0;
        const WAIT: u8 = 1;
        const BURST: u8 = 2;
        const DONE: u8 = 3;

        if *phase == CONVERGE {
            if speed < 0. {
                return Err("inward effect needs nonnegative speed".into());
            }
            let duration = if speed == 0. {
                0
            } else {
                (self.radius as f32 / speed) as u32
            };
            let axis = normalized(src.camera);
            for index in 0..self.count {
                let mut mote = src.particle(rng.palette(self.palette), duration + 1);
                // The leading orb stays upright; its afterimages spin independently.
                random(rng);
                mote.owner = Some(owner);
                mote.owner_tail = crate::effect::OwnerTail::Fade(40);
                mote.recipe = crate::effect::ORB_SPRITE;
                mote.size = [self.size as f32; 2];
                mote.fade = Fade::Linear(0.);
                mote.blend = (self.blend == 1).then_some(crate::effect::Blend::Alpha);
                let mut orbit = Orbit::new(
                    center,
                    axis,
                    self.radius as f32,
                    -speed,
                    -index as f32 * 360. / self.count as f32 - self.curve,
                    -self.curve,
                );
                orbit.radial = [axis[1], -axis[0], -axis[2]];
                orbit.trail_palette = Some(self.palette);
                mote.controller = Some(BillboardController::Orbit(orbit));
                out.push(mote);
            }
            *phase = WAIT;
        } else if *phase == BURST {
            self.release(Visit { src, rng, out });
            *phase = DONE;
        }
        Ok(())
    }
    fn release(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        let color = self.palette;
        let blend = (self.blend == 1).then_some(Blend::Alpha);
        const SPARKS: usize = 250;
        const LIFETIME: u32 = 121;
        const SPARK_SIZE: f32 = 50.;
        const SPEED: f32 = 10.;
        const SPRITES: [u16; 3] = [
            crate::effect::ORB_SPRITE,
            crate::effect::SEAL_SPARK_SPRITE,
            crate::effect::TRAIL_GLOW_SPRITE,
        ];
        out.push_refraction(RefractionPulse {
            owner: Some(src.owner),
            orientation: SpriteOrientation::Camera,
            growth: 25.,
            ..RefractionPulse::ripple(src.center, out.tick, LIFETIME)
        });
        let mut glow = src.particle(if color < 105 { color as u16 } else { 33 }, LIFETIME);
        glow.owner = Some(src.owner);
        glow.blend = blend;
        glow.size_delta = 15.;
        out.push(glow);
        for _ in 0..SPARKS {
            let recipe = SPRITES[random(rng) as usize % SPRITES.len()];
            let mut spark = src.particle(rng.palette(color), LIFETIME);
            spark.owner = Some(src.owner);
            spark.field_fog = false;
            spark.blend = blend;
            spark.recipe = recipe;
            spark.angular_velocity[2] = rng.signed(3.);
            let direction = rng.tumble([1.; 3]);
            spark.velocity = normalized(direction).map(|v| v * SPEED);
            spark.size = [SPARK_SIZE; 2];
            out.push(spark);
        }
    }
}

pub(super) fn quake(visit: Visit<'_, '_>, phase: &mut u8) {
    let Visit { src, out, .. } = visit;
    let (tick, born, center) = (src.age, out.tick, src.center);
    const COLUMN: u8 = 1;
    const SHAKE: u8 = 2;
    const DONE: u8 = 3;
    const COLUMN_TICKS: u32 = 20;
    const SHAKE_TICKS: u32 = 120;
    if (COLUMN_TICKS - 1..COLUMN_TICKS + SHAKE_TICKS).contains(&tick) {
        out.shake = Some((COLUMN_TICKS + SHAKE_TICKS - tick - 1) as f32 / 10.);
    }
    if tick < COLUMN_TICKS {
        let mut p = particle(center, 30, 21);
        p.recipe = crate::effect::RING_SPRITE;
        p.orientation = SpriteOrientation::World;
        p.position[2] += (COLUMN_TICKS - tick) as f32 * 6.;
        p.size = [150.; 2];
        p.rgba[3] = (135 + 6 * tick) as u8;
        out.push(p);
        if tick + 1 == COLUMN_TICKS {
            out.push_refraction(RefractionPulse {
                rotation: [0., 0., 90.],
                size: 30.,
                growth: 20.,
                alpha: 192.,
                ..RefractionPulse::ripple([center[0], center[1], center[2] + 4.], born, 41)
            });
        }
        *phase = COLUMN;
    } else if tick <= COLUMN_TICKS + SHAKE_TICKS {
        *phase = if tick == COLUMN_TICKS + SHAKE_TICKS {
            DONE
        } else {
            SHAKE
        };
    }
}
