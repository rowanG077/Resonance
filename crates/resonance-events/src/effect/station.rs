//! Pedestal lights follow sampled arcs, then the player receives a final glow.
use super::{
    BillboardEffect, DrawSlots, Fade, NEUTRAL_TINT,
    emission::{ArcPath, normalized, sprite},
};
use crate::{GameWorld, Operation};

const LIGHTS: usize = 7;
const TRANSFER_TICKS: u32 = 60;
const AFTERGLOW_TICKS: u32 = 30;
const PLAYER_HEIGHT: f32 = 100.;
const ARRIVAL_RADIUS: f32 = 8.;
const CURVATURE: f32 = 8.;
const FAN_TILT: f32 = 61.;

#[derive(Debug, Clone)]
struct Light {
    path: ArcPath,
    position: [f32; 3],
    active: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Transfer {
    station: i32,
    player: i32,
    born: u32,
    lights: Vec<Light>,
    pub operation: Operation,
}
impl Transfer {
    pub fn new(station: i32, player: i32, operation: Operation, tick: u32) -> Self {
        Self {
            station,
            player,
            // Let the interaction start before launching its lights.
            born: tick + 2,
            lights: Vec::new(),
            operation,
        }
    }

    pub fn update(&mut self, world: &mut GameWorld, slots: &mut DrawSlots) -> Result<(), String> {
        if !self.operation.is_pending() || world.tick < self.born {
            return Ok(());
        }
        let (Ok(station), Ok(player)) = (world.actor_id(self.station), world.actor_id(self.player))
        else {
            return self.operation.complete(None);
        };
        let mut target = world.actors[&player].position;
        target[2] += PLAYER_HEIGHT;
        let [r, g, b] = world.actors[&station].script_tint;
        let age = world.tick - self.born;
        if age >= TRANSFER_TICKS + AFTERGLOW_TICKS {
            return self.operation.complete(None);
        }
        if age == 0 {
            let mut source = world.actors[&station].position;
            source[2] += (world.effect_tick as f32).to_radians().sin() * 10. + 150.;
            let delta: [f32; 3] = std::array::from_fn(|i| target[i] - source[i]);
            let away = normalized([-delta[0], -delta[1], 0.]);
            let (fan, forward) = FAN_TILT.to_radians().sin_cos();
            self.lights = (0..LIGHTS)
                .map(|index| {
                    let angle =
                        (index as f32 - (LIGHTS - 1) as f32 / 2.) * std::f32::consts::FRAC_PI_4;
                    let (sin, cos) = angle.sin_cos();
                    let launch = [
                        away[0] * forward - away[1] * fan * sin,
                        away[1] * forward + away[0] * fan * sin,
                        fan * cos,
                    ];
                    let speed = 2.33 + (world.random() & 15) as f32 / 64.;
                    Light {
                        path: ArcPath::new(source, delta, speed, |i, direction| {
                            (launch[i] - direction) * speed * CURVATURE
                        }),
                        position: source,
                        active: true,
                    }
                })
                .collect();
            slots.emit(world, self.glow(source, [r, g, b, 128], 12., -4.))?;
        } else {
            for light in self.lights.iter_mut().filter(|light| light.active) {
                world.random();
                if age == 2 {
                    world.random();
                }
                light.position = light.path.at(age.min(light.path.duration));
                // Even a zero-width trail occupies its place among blended lights.
                let mut trail = sprite(super::ORB_SPRITE, 0., TRANSFER_TICKS + 1);
                trail.position = light.position;
                trail.operation = Some(self.operation.clone());
                trail.rgba[3] = 255;
                trail.fade = Fade::Linear(-10.);
                slots.emit(world, trail)?;
                light.active = age < TRANSFER_TICKS
                    && ((light.position[0] - target[0]).powi(2)
                        + (light.position[1] - target[1]).powi(2))
                    .sqrt()
                        >= ARRIVAL_RADIUS;
            }
        }
        Ok(())
    }

    pub fn draw(&self, world: &mut GameWorld, slots: &mut DrawSlots) -> Result<(), String> {
        if !self.operation.is_pending() || self.lights.is_empty() {
            return Ok(());
        }
        let station = world.actor_id(self.station)?;
        let [r, g, b] = world.actors[&station].script_tint;
        for (index, light) in self
            .lights
            .iter()
            .enumerate()
            .filter(|(_, light)| light.active)
        {
            for (image, size, alpha, fade) in [
                (super::STAR_SPRITE, 80., 128, -8.),
                (super::CAMERA_DISC_SPRITE, 48., 64, -4.),
            ] {
                let mut sprite = sprite(image, size, 2);
                sprite.position = light.position;
                sprite.operation = Some(self.operation.clone());
                sprite.palette = Some(0);
                sprite.rgba[3] = alpha;
                sprite.fade = Fade::Linear(fade);
                if image == super::STAR_SPRITE {
                    sprite.rotation[2] =
                        if index % 2 == 0 { -4. } else { 4. } * world.effect_tick as f32;
                }
                slots.emit(world, sprite)?;
            }
            if world.effect_tick.is_multiple_of(4) {
                for (speed, rgba) in [
                    (-0.02, [NEUTRAL_TINT, NEUTRAL_TINT, NEUTRAL_TINT, 128]),
                    (-3., [r, g, b, 128]),
                ] {
                    let mut halo = sprite(super::STATION_HALO_SPRITE, 96., 31);
                    halo.position = light.position;
                    halo.operation = Some(self.operation.clone());
                    halo.fade = Fade::Linear(0.);
                    halo.rgba = rgba;
                    halo.rotation[2] = world.random() as f32;
                    halo.velocity[2] = speed;
                    slots.emit(world, halo)?;
                }
            }
        }
        if world.tick - self.born == TRANSFER_TICKS {
            let player = world.actor_id(self.player)?;
            let mut target = world.actors[&player].position;
            target[2] += PLAYER_HEIGHT;
            slots.emit(world, self.glow(target, [r, g, b, 255], 12., -8.))?;
            slots.emit(world, self.glow(target, [255, 255, 255, 128], 6., -4.))?;
        }
        Ok(())
    }

    fn glow(&self, position: [f32; 3], rgba: [u8; 4], growth: f32, fade: f32) -> BillboardEffect {
        let mut p = sprite(super::STATION_GLOW_SPRITE, 12., AFTERGLOW_TICKS + 1);
        p.operation = Some(self.operation.clone());
        p.position = position;
        p.rgba = rgba;
        p.size_delta = growth;
        p.fade = Fade::Linear(fade);
        p
    }
}
