//! Short-lived lights, release patterns and their native phase transitions.
use super::*;
use crate::{
    effect::{BillboardController, Blend, ORB_SPRITE, STAR_SPRITE, WORLD_GLOW_SPRITE},
    world::random,
};

pub(super) fn flash(visit: Visit<'_, '_>, sparks: bool, lifetime: u32) {
    let mut flash = visit.src.light(ORB_SPRITE, 33, lifetime, 100., 255);
    flash.field_fog = false;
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
impl super::Emitter {
    pub(super) fn glow(&mut self, Visit { src, rng, out }: Visit<'_, '_>) {
        let [palette, size, ..] = self.args;
        out.push(src.glow(palette as u16, 2, size as f32, 200, 0.));
        let (sin, cos) = (src.age as f32 * 5.).to_radians().sin_cos();
        let (a, b) = self.angle.to_radians().sin_cos();
        for radial in [[cos * b, sin, -cos * a], [sin * b, cos, sin * a]] {
            let color = 65 + (random(rng) % 39) as u16;
            let mut p = src.satellite(color, size / 10, size / 5, radial);
            p.owner = (self.args[9] != 0).then_some(src.owner);
            out.push(p);
        }
        self.angle += rng.sample(2);
    }

    pub(super) fn twin_glow(&mut self, visit: Visit<'_, '_>) {
        let [_, size, satellite_size, ..] = self.args;
        let Visit { src, rng, out } = visit;
        let mut publish = |mut p: BillboardEffect| {
            p.owner = Some(src.owner);
            p.field_fog = false;
            out.push(p);
        };
        publish(src.glow(50, 2, size as f32, 100, 0.));
        if self.phase != 0 {
            return;
        }
        let diameter = if satellite_size == 0 {
            size / 10
        } else {
            satellite_size
        };
        for (color, radial, sign) in [(35, [1., 0., 0.], 1.), (34, [0., 1., 0.], -1.)] {
            let radial = rotated(radial, [0., 0., 1.], self.args[3] as f32 * sign);
            let radial = rotated(radial, [0., 1., 0.], self.args[4] as f32 * sign);
            publish(src.satellite(color, diameter, size / 5, radial));
        }
        self.args[3] = (self.args[3] as f32 + 5.) as i32;
        self.args[4] = (self.args[4] as f32 + rng.sample(2)) as i32;
    }

    pub(super) fn portal(&self, visit: Visit<'_, '_>, actor: &Actor) {
        let palette = self.args[0];
        let size = self.args[1] as f32;
        let Visit { src, rng, out } = visit;
        let mut emit = |recipe, diameter, alpha, rotation| {
            let color = match palette {
                105..=108 => rng.palette(palette),
                color => color as u16,
            };
            let mut p = src.glow(color, 2, diameter, alpha, 0.);
            p.recipe = recipe;
            p.rotation = rotation;
            if recipe == WORLD_GLOW_SPRITE {
                p.orientation = SpriteOrientation::World;
            }
            p.blend = (self.args[9] != 0).then_some(Blend::Alpha);
            inherit(&mut p, actor);
            out.push(p);
        };
        emit(ORB_SPRITE, size - 30., 200, [0.; 3]);
        let tick = src.age as f32;
        for sign in [1., -1.] {
            emit(STAR_SPRITE, size + 5., 40, [0., 0., tick * 4. * sign]);
        }
        for axis in [2, 1] {
            for tilt in [-45., 45.] {
                let mut rotation = [if axis == 2 { 90. } else { 0. }, 0., 0.];
                rotation[axis] = tilt + tick * 3.;
                emit(WORLD_GLOW_SPRITE, size + 35., 40, rotation);
            }
        }
    }

    pub(super) fn cardinal(&mut self, visit: Visit<'_, '_>, heading: f32) {
        let Visit { src, rng, out } = visit;
        let center = src.center;
        const TURN_PER_BATCH: f32 = 30.;

        if self.phase == 0 && src.clock.is_multiple_of(2) {
            for (color, angle) in [(101, 0.), (77, 180.), (93, 90.), (32, 270.)]
                .into_iter()
                .take(self.args[0] as usize)
            {
                let dark = color == 32;
                let color = color + if dark { 0 } else { (random(rng) % 4) as u16 };
                let mut mote = src.light(ORB_SPRITE, color, 181, 25., 200);
                mote.field_fog = false;
                mote.fade = Fade::tail(180);
                mote.blend = dark.then_some(crate::effect::Blend::Alpha);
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

    pub(super) fn inward(&mut self, visit: Visit<'_, '_>) -> Result<(), String> {
        let [palette, radius, count, curve, size, ..] = self.args;
        let curve = curve as f32;
        let Visit { src, rng, out } = visit;
        let (center, owner, speed) = (src.center, src.owner, src.speed);
        const CONVERGE: u8 = 0;
        const WAIT: u8 = 1;
        const BURST: u8 = 2;
        const DONE: u8 = 3;

        if self.phase == CONVERGE {
            if speed < 0. {
                return Err("inward effect needs nonnegative speed".into());
            }
            let duration = if speed == 0. {
                0
            } else {
                (radius as f32 / speed) as u32
            };
            let axis = normalized(src.camera);
            for index in 0..count {
                let mut mote = src.glow(rng.palette(palette), duration + 1, size as f32, 255, 0.);
                // The leading orb stays upright; its afterimages spin independently.
                random(rng);
                mote.owner = Some(owner);
                mote.owner_tail = crate::effect::OwnerTail::Fade(40);
                mote.blend = (self.args[9] == 1).then_some(crate::effect::Blend::Alpha);
                let mut orbit = Orbit::new(
                    center,
                    axis,
                    radius as f32,
                    -speed,
                    -index as f32 * 360. / count as f32 - curve,
                    -curve,
                );
                orbit.radial = [axis[1], -axis[0], -axis[2]];
                orbit.trail_palette = Some(palette);
                mote.controller = Some(BillboardController::Orbit(orbit));
                out.push(mote);
            }
            self.phase = WAIT;
        } else if self.phase == BURST {
            self.release_inward(Visit { src, rng, out });
            self.phase = DONE;
        }
        Ok(())
    }
    fn release_inward(&self, Visit { src, rng, out }: Visit<'_, '_>) {
        let color = self.args[0];
        let blend = (self.args[9] == 1).then_some(Blend::Alpha);
        const SPARKS: usize = 250;
        const LIFETIME: u32 = 121;
        const SPARK_SIZE: f32 = 50.;
        const SPEED: f32 = 10.;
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
            let recipe = rng.pick(crate::effect::TRAIL_SPRITES);
            let mut spark = src.light(recipe, rng.palette(color), LIFETIME, SPARK_SIZE, 255);
            spark.owner = Some(src.owner);
            spark.field_fog = false;
            spark.blend = blend;
            spark.angular_velocity[2] = rng.signed(3.);
            let direction = rng.tumble([1.; 3]);
            spark.velocity = normalized(direction).map(|v| v * SPEED);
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
        let mut p = src.light(
            crate::effect::RING_SPRITE,
            30,
            21,
            150.,
            (135 + 6 * tick) as u8,
        );
        p.orientation = SpriteOrientation::World;
        p.position[2] += (COLUMN_TICKS - tick) as f32 * 6.;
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
