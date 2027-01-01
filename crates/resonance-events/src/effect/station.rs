//! Pedestal lights follow sampled arcs, then the player receives a final glow.
use super::{
    Batch, BillboardEffect, Fade, NEUTRAL_TINT,
    emission::{ArcPath, ParticleRandom, normalized, sprite},
};
use crate::{Actor, Operation, world::random};
use std::collections::BTreeMap;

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

scene_state! {
#[derive(Debug, Clone)]
pub(crate) struct Transfer {
    station: i32 = station,
    player: i32 = player,
    // Let the interaction start before launching its lights.
    born: u32 = tick + 2,
    lights: Vec<Light>,
    pub operation: Operation = operation,
}
pub fn new(station: i32, player: i32, operation: Operation, tick: u32) -> Self;
}
impl Transfer {
    pub fn update(
        &mut self,
        actors: &BTreeMap<i32, Actor>,
        clock: u32,
        rng: &mut u32,
        slots: &mut Batch<'_>,
    ) -> Result<(), String> {
        if !self.operation.is_pending() || slots.tick < self.born {
            return Ok(());
        }
        let (Ok(station), Ok(player)) = (
            crate::authored::actors::resolve(actors, self.station),
            crate::authored::actors::resolve(actors, self.player),
        ) else {
            return self.operation.complete(None);
        };
        let mut target = actors[&player].position;
        target[2] += PLAYER_HEIGHT;
        let [r, g, b] = actors[&station].script_tint;
        let age = slots.tick - self.born;
        if age >= TRANSFER_TICKS + AFTERGLOW_TICKS {
            return self.operation.complete(None);
        }
        if age == 0 {
            let mut source = actors[&station].position;
            source[2] += (clock as f32).to_radians().sin() * 10. + 150.;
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
                    let speed = 2.33 + rng.sample(16) / 64.;
                    Light {
                        path: ArcPath::new(source, delta, speed, |i, direction| {
                            (launch[i] - direction) * speed * CURVATURE
                        }),
                        position: source,
                        active: true,
                    }
                })
                .collect();
            slots.emit(self.glow(source, [r, g, b, 128], 12., -4.))?;
        } else {
            for light in self.lights.iter_mut().filter(|light| light.active) {
                random(rng);
                if age == 2 {
                    random(rng);
                }
                light.position = light.path.at(age.min(light.path.duration));
                // Even a zero-width trail occupies its place among blended lights.
                let mut trail = sprite(super::ORB_SPRITE, 0., TRANSFER_TICKS + 1);
                trail.position = light.position;
                trail.operation = Some(self.operation.clone());
                trail.rgba[3] = 255;
                trail.fade = Fade::Linear(-10.);
                slots.emit(trail)?;
                light.active = age < TRANSFER_TICKS
                    && ((light.position[0] - target[0]).powi(2)
                        + (light.position[1] - target[1]).powi(2))
                    .sqrt()
                        >= ARRIVAL_RADIUS;
            }
        }
        Ok(())
    }

    pub fn draw(
        &self,
        actors: &BTreeMap<i32, Actor>,
        clock: u32,
        rng: &mut u32,
        slots: &mut Batch<'_>,
    ) -> Result<(), String> {
        if !self.operation.is_pending() || self.lights.is_empty() {
            return Ok(());
        }
        let station = crate::authored::actors::resolve(actors, self.station)?;
        let [r, g, b] = actors[&station].script_tint;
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
                    sprite.rotation[2] = if index % 2 == 0 { -4. } else { 4. } * clock as f32;
                }
                slots.emit(sprite)?;
            }
            if clock.is_multiple_of(4) {
                for (speed, rgba) in [
                    (-0.02, [NEUTRAL_TINT, NEUTRAL_TINT, NEUTRAL_TINT, 128]),
                    (-3., [r, g, b, 128]),
                ] {
                    let mut halo = sprite(super::STATION_HALO_SPRITE, 96., 31);
                    halo.position = light.position;
                    halo.operation = Some(self.operation.clone());
                    halo.fade = Fade::Linear(0.);
                    halo.rgba = rgba;
                    halo.rotation[2] = random(rng) as f32;
                    halo.velocity[2] = speed;
                    slots.emit(halo)?;
                }
            }
        }
        if slots.tick - self.born == TRANSFER_TICKS {
            let player = crate::authored::actors::resolve(actors, self.player)?;
            let mut target = actors[&player].position;
            target[2] += PLAYER_HEIGHT;
            slots.emit(self.glow(target, [r, g, b, 255], 12., -8.))?;
            slots.emit(self.glow(target, [255, 255, 255, 128], 6., -4.))?;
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
