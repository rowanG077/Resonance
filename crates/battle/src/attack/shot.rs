//! Relative projectile placement is resolved from the actor at release.
use crate::{ProjectileDefinition, action::ActionTick};
use anyhow::Result;
use resonance_content::requirements;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct ProjectileShot {
    pub definition: Arc<ProjectileDefinition>,
    /// Actor-local offset of the emission origin, before the template's offset.
    pub offset: [f32; 3],
    pub heading_offset: f32,
    pub scatter: Option<ProjectileScatter>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectileScatter {
    /// Independent signed grid positions along world X and Z.
    pub position_range: u16,
    pub position_step: f32,
    /// Signed actor-local X velocity added to the projectile template.
    pub lateral_range: u16,
    pub lateral_step: f32,
}

impl ProjectileShot {
    pub(super) fn validate(&self) -> Result<()> {
        self.definition.validate_independent_launch()?;
        requirements!("invalid projectile placement" =>
            self.offset.iter().all(|value| value.is_finite()), self.heading_offset.is_finite()
        );
        if let Some(scatter) = self.scatter {
            requirements!("invalid projectile scatter" =>
                scatter.position_range > 0, scatter.lateral_range > 0,
                scatter.position_step.is_finite(), scatter.lateral_step.is_finite(),
                self.definition.motion.velocity_jitter == [0.; 3]
            );
        }
        Ok(())
    }

    pub(super) fn emit(&self, tick: &mut ActionTick<'_>) -> Result<()> {
        let owner = tick.battle.actor(tick.sequence.actor)?;
        let mut launch = crate::projectile::Launch::from(owner.heading + self.heading_offset);
        let offset = crate::geometry::rotate(self.offset, owner.heading);
        let mut position = std::array::from_fn(|axis| owner.position[axis] + offset[axis]);
        if let Some(scatter) = self.scatter {
            let [x, z, lateral] = tick.projectile_samples(
                #[cfg(any(test, feature = "test-support"))]
                |inputs, key| inputs.scatter(key, scatter),
            )?;
            let sample =
                |value: u16, range: u16| (i32::from(value as i16) % i32::from(range)) as f32;
            position[0] += scatter.position_step * sample(x, scatter.position_range);
            position[2] += scatter.position_step * sample(z, scatter.position_range);
            let mut velocity = self.definition.velocity;
            velocity[0] += scatter.lateral_step * sample(lateral, scatter.lateral_range);
            launch.velocity = Some(velocity);
        }
        tick.emit(self.definition.clone(), position, launch)
    }
}
