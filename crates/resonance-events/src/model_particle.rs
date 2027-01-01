//! Independent model particles, with no gameplay actor identity.
const POOL_CAPACITY: usize = 512;
const PERCENT: f32 = 100.;
const GRAVITY: f32 = 0.98;

use crate::effect::{Blend, NEUTRAL_TINT};
use symphonia_constants::ModelParticleProperty as Key;

fn native_lifetime(value: i32) -> Option<u32> {
    (value != i32::from(i16::MAX)).then_some(value.max(0) as u32)
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Fade {
    Tail,
    Linear,
    Proportional,
}

// Native model particles scale the vector by speed / length. Normalizing
// the vector first, as sprites do, changes single-precision trajectories.
fn model_delta(velocity: [f32; 3], speed: f32, normalized: bool) -> [f32; 3] {
    if !normalized {
        return velocity;
    }
    let length = crate::effect::emission::length(velocity);
    let factor = if length > 0. { speed / length } else { 0. };
    velocity.map(|axis| axis * factor)
}
crate::effect::particle! {
ModelParticle(pub(crate), World, [0.; 3], 0, model_delta) {
    pub resource: u32 = resource,
    pub scale: [f32; 3] = [1.; 3],
    pub rgba: [u8; 4] = [NEUTRAL_TINT, NEUTRAL_TINT, NEUTRAL_TINT, 255],
    pub blend: Blend = Blend::Alpha,
    remaining: Option<u32>,
    scale_delta: [f32; 3],
    gravity: f32,
    fade: Fade = Fade::Tail,
    alpha_delta: i32,
}
pub fn new(resource: u32) -> Self;
}
impl ModelParticle {
    pub(crate) fn afterimage(resource: u32, position: [f32; 3], heading: f32) -> Self {
        Self {
            position,
            rotation: [0., -90., heading],
            scale: [0.5, 0.5, 1.5],
            rgba: [16, 63, 63, 200],
            blend: Blend::Additive,
            remaining: Some(30),
            scale_delta: [0.01, 0.01, 0.],
            ..Self::new(resource)
        }
    }
    pub(crate) fn streak(resource: u32, position: [f32; 3], heading: f32) -> Self {
        Self {
            position,
            rotation: [0., 0., heading],
            scale: [1.5; 3],
            rgba: [32, 32, 126, 75],
            blend: Blend::Additive,
            remaining: Some(5),
            scale_delta: [0., 0., 0.3],
            ..Self::new(resource)
        }
    }
    pub(crate) fn scoped(resource: u32, operation: crate::Operation) -> Self {
        Self {
            operation: Some(operation),
            ..Self::new(resource)
        }
    }
    pub(crate) fn from_native(resource: u32, a: &[i32]) -> Self {
        Self {
            position: std::array::from_fn(|i| a[2 + i] as f32),
            rotation: std::array::from_fn(|i| a[5 + i] as f32),
            scale: [a[8] as f32 / PERCENT; 3],
            rgba: [NEUTRAL_TINT, NEUTRAL_TINT, NEUTRAL_TINT, a[9] as u8],
            remaining: native_lifetime(a[1]),
            alpha_delta: a[10],
            ..Self::new(resource)
        }
    }
    fn step(&mut self, tick: u32) -> bool {
        if let Some(operation) = &self.operation {
            return operation.is_pending();
        }
        // Present the birth pose before advancing motion or opacity.
        if tick <= self.born {
            return true;
        }
        if self.remaining == Some(0) {
            return false;
        }
        let alpha = i32::from(self.rgba[3]);
        let alpha = match self.fade {
            Fade::Linear => alpha.saturating_add(self.alpha_delta).min(255),
            Fade::Proportional => self
                .remaining
                .filter(|ticks| *ticks > 1)
                .map_or(alpha, |ticks| alpha - (alpha as u32 / ticks) as i32),
            Fade::Tail
                if self
                    .remaining
                    .is_some_and(|ticks| ticks < crate::effect::Fade::TAIL_UPDATES) =>
            {
                crate::effect::Fade::tail_alpha(alpha as f32, 1) as i32
            }
            Fade::Tail => alpha,
        };
        if alpha < 0 {
            return false;
        }
        self.rgba[3] = alpha as u8;
        if let Some(ticks) = &mut self.remaining {
            *ticks -= 1;
        }
        self.advance_motion();
        for (axis, change) in self.scale.iter_mut().zip(self.scale_delta) {
            *axis += change;
        }
        self.velocity[2] += self.gravity;
        self.scale.iter().all(|scale| *scale >= 0.)
    }

    pub(crate) fn edit(&mut self, key: Key, value: i32) {
        let axis = |first: Key| (key.raw() - first.raw()) as usize;
        let scaled = value as f32 / PERCENT;
        crate::effect::property::move_particle!(self, key: Key, value, Motion,
            PositionX | PositionY | PositionZ => self.position[axis(PositionX)] = value as f32,
            ScaleX | ScaleY | ScaleZ => self.scale[axis(ScaleX)] = scaled,
            GrowthX | GrowthY | GrowthZ => self.scale_delta[axis(GrowthX)] = scaled,
            Red | Green | Blue | Alpha => self.rgba[axis(Red)] = value as u8,
            Blend => self.blend = crate::effect::Blend::ALL[(value & 3) as usize],
            Lifetime => self.remaining = native_lifetime(value),
            GravityAndFade => {
                self.gravity = (f32::from(value & 4 != 0) - f32::from(value & 1 != 0)) * GRAVITY;
                self.fade = if value & 8 != 0 {
                    Fade::Proportional
                } else if value & 2 != 0 {
                    Fade::Linear
                } else {
                    Fade::Tail
                };
            }
            Shading => {}
        );
    }
}
impl crate::effect::Pool {
    pub(crate) fn emit_model_particle(
        &mut self,
        mut particle: ModelParticle,
        born: u32,
    ) -> Result<i32, String> {
        if self.model_particles.len() >= POOL_CAPACITY {
            return Ok(0);
        }
        let handle = self.allocate_effect()?;
        particle.born = born;
        self.model_particles.insert(handle, particle);
        Ok(handle)
    }
    pub(crate) fn step_model_particles(&mut self, tick: u32) {
        self.model_particles
            .retain(|_, particle| particle.step(tick));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Timeline, checkpoints, scene};
    use crate::{Actor, EventRuntime, ResourceKind};

    #[test]
    fn native_lifetime_setter_retires_live_particles_and_keeps_other_owners() {
        let infinite = i32::from(i16::MAX);
        let particle = |lifetime| [9, lifetime, 10, 20, 30, 0, 0, 0, 100, 255, 0];
        let mut events = scene! {
            spawn: 1 => Actor::new(9, [99.; 3]);
            assets: bindings = [(9, (ResourceKind::Model, 9))].into();
            main: repeat(life in [infinite, 4, infinite]; CreateModelParticle(..particle(life))),
                YieldCommand(0, 2),
                SetModelParticleProperty(1, 450, 2), SetModelParticleProperty(2, 450, infinite),
                YieldCommand(0, 8), SetModelParticleProperty(2, 450, 0);
            registry: &[];
        };
        let live = |e: &EventRuntime| {
            let pool = &e.world.effects;
            pool.model_particles.keys().copied().collect::<Vec<_>>()
        };
        checkpoints! { events;
            after(1): events.world.effects.model_particles.len() => 3,
                events.world.effects.model_particles[&1].position => [10., 20., 30.];
            // The second particle outlives its original four-tick lifetime.
            after(6): live(&events) => [2, 3];
            // Explicit lifetime zero retires it independently of the third.
            after(6): live(&events) => [3],
                events.world.effects.model_particles[&3].position => [10., 20., 30.],
                events.actor(1).position => [99.; 3];
        }
        let mut pool = crate::effect::Pool::default();
        let handle = pool.emit_model_particle(ModelParticle::new(9), 0).unwrap();
        assert!(pool.set_particle_property(0, true, handle, 451, 0).is_err());
        pool.set_particle_property(0, true, handle, 450, -1)
            .unwrap();
        assert!(!pool.model_particles.get_mut(&handle).unwrap().step(1));
    }
}
