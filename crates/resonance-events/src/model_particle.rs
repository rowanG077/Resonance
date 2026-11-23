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

#[derive(Debug, Clone)]
pub struct ModelParticle {
    pub(crate) operation: Option<crate::Operation>,
    pub resource: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub orientation: crate::effect::SpriteOrientation,
    pub scale: [f32; 3],
    pub rgba: [u8; 4],
    pub blend: Blend,
    pub born: u32,
    remaining: Option<u32>,
    velocity: [f32; 3],
    angular_velocity: [f32; 3],
    scale_delta: [f32; 3],
    normalize_velocity: bool,
    speed: f32,
    gravity: f32,
    fade: Fade,
    alpha_delta: i32,
}
impl ModelParticle {
    pub fn new(resource: u32) -> Self {
        Self {
            operation: None,
            resource,
            position: [0.; 3],
            rotation: [0.; 3],
            orientation: crate::effect::SpriteOrientation::World,
            scale: [1.; 3],
            rgba: [NEUTRAL_TINT, NEUTRAL_TINT, NEUTRAL_TINT, 255],
            blend: Blend::Alpha,
            born: 0,
            remaining: None,
            velocity: [0.; 3],
            angular_velocity: [0.; 3],
            scale_delta: [0.; 3],
            normalize_velocity: false,
            speed: 0.,
            gravity: 0.,
            fade: Fade::Tail,
            alpha_delta: 0,
        }
    }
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
        let factor = if self.normalize_velocity {
            let length = self.velocity.iter().map(|v| v * v).sum::<f32>().sqrt();
            if length > 0. { self.speed / length } else { 0. }
        } else {
            1.
        };
        for axis in 0..3 {
            self.position[axis] += self.velocity[axis] * factor;
            self.rotation[axis] += self.angular_velocity[axis];
            self.scale[axis] += self.scale_delta[axis];
        }
        self.velocity[2] += self.gravity;
        self.scale.iter().all(|scale| *scale >= 0.)
    }
}

/// Validate commands before queuing them. Keep their native selector so
/// component, unit and destination are defined together at assignment.
#[derive(Debug, Clone)]
pub(crate) struct Property(Key, i32);

impl Property {
    fn decode(property: i32, value: i32) -> Result<Option<Self>, String> {
        let key = Key::try_from(property)
            .map_err(|_| format!("unsupported model-particle property {property}"))?;
        match key {
            // Particle shading uses its explicit tint; this flag does not change it.
            Key::Shading => return Ok(None),
            Key::Blend => {
                Blend::try_from(value)?;
            }
            _ => {}
        }
        Ok(Some(Self(key, value)))
    }

    pub(crate) fn apply(self, p: &mut ModelParticle) {
        use Key::*;
        let Self(key, value) = self;
        let axis = |first: Key| (key.raw() - first.raw()) as usize;
        let scaled = value as f32 / PERCENT;
        match key {
            PositionX | PositionY | PositionZ => p.position[axis(PositionX)] = value as f32,
            VelocityX | VelocityY | VelocityZ => p.velocity[axis(VelocityX)] = value as f32,
            VelocityXPercent | VelocityYPercent | VelocityZPercent => {
                p.velocity[axis(VelocityXPercent)] = scaled
            }
            RotationX | RotationY | RotationZ => p.rotation[axis(RotationX)] = scaled,
            SpinX | SpinY | SpinZ => p.angular_velocity[axis(SpinX)] = scaled,
            ScaleX | ScaleY | ScaleZ => p.scale[axis(ScaleX)] = scaled,
            GrowthX | GrowthY | GrowthZ => p.scale_delta[axis(GrowthX)] = scaled,
            Red | Green | Blue | Alpha => p.rgba[axis(Red)] = value as u8,
            Speed => p.speed = scaled,
            Motion => p.normalize_velocity = value & 1 != 0,
            Blend => p.blend = crate::effect::Blend::ALL[(value & 3) as usize],
            Lifetime => p.remaining = native_lifetime(value),
            GravityAndFade => {
                p.gravity = (f32::from(value & 4 != 0) - f32::from(value & 1 != 0)) * GRAVITY;
                p.fade = if value & 8 != 0 {
                    Fade::Proportional
                } else if value & 2 != 0 {
                    Fade::Linear
                } else {
                    Fade::Tail
                };
            }
            Shading => {}
        }
    }
}
impl crate::GameWorld {
    pub(crate) fn set_model_particle_property(
        &mut self,
        handle: i32,
        property: i32,
        value: i32,
    ) -> Result<(), String> {
        if let Some(particle) = self.model_particles.get(&handle)
            && let Some(change) = Property::decode(property, value)?
        {
            self.queue_effect_change(
                handle,
                particle.born,
                crate::effect::property::Change::Model(change),
            );
        }
        Ok(())
    }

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
    pub(crate) fn step_model_particles(&mut self) {
        self.model_particles
            .retain(|_, particle| particle.step(self.tick));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::{decode, scenario, script};
    use crate::{Actor, EventRuntime, GameWorld, ResourceKind, ResourceLibrary};
    use std::sync::Arc;
    use symphonia_script::NativeCall::*;

    #[test]
    fn native_lifetime_setter_retires_live_particles_and_keeps_other_owners() {
        let infinite = i32::from(i16::MAX);
        let particle = |lifetime| [9, lifetime, 10, 20, 30, 0, 0, 0, 100, 255, 0];
        let calls = script(&[
            (CreateModelParticle, &particle(infinite)),
            (CreateModelParticle, &particle(4)),
            (CreateModelParticle, &particle(infinite)),
            (YieldCommand, &[0, 2]),
            (SetModelParticleProperty, &[1, 450, 2]),
            (SetModelParticleProperty, &[2, 450, infinite]),
            (YieldCommand, &[0, 8]),
            (SetModelParticleProperty, &[2, 450, 0]),
        ]);
        let program = decode(scenario(&calls, &[])).unwrap();
        let mut world = GameWorld::default();
        world.insert_actor(1, Actor::new(9, [99.; 3]));
        let mut events = EventRuntime::with_state(
            program,
            Arc::new(ResourceLibrary {
                bindings: [(9, (ResourceKind::Model, 9))].into(),
                ..Default::default()
            }),
            world,
            Default::default(),
        )
        .unwrap();
        events.step().unwrap();
        assert_eq!(events.world.model_particles.len(), 3);
        assert_eq!(events.world.model_particles[&1].position, [10., 20., 30.]);
        for _ in 0..6 {
            events.step().unwrap();
        }
        assert!(!events.world.model_particles.contains_key(&1));
        assert!(events.world.model_particles.contains_key(&2)); // Outlives original finite4.
        assert!(events.world.model_particles.contains_key(&3));
        for _ in 0..6 {
            events.step().unwrap();
        }
        assert!(!events.world.model_particles.contains_key(&2)); // Explicit lifetime0 cleanup.
        assert_eq!(events.world.model_particles.len(), 1);
        assert_eq!(events.world.model_particles[&3].position, [10., 20., 30.]);
        assert_eq!(events.world.actors[&1].position, [99.; 3]);
        assert!(Property::decode(451, 0).is_err());
        let mut negative = ModelParticle::new(9);
        Property::decode(450, -1)
            .unwrap()
            .unwrap()
            .apply(&mut negative);
        assert!(!negative.step(1));
    }
}
