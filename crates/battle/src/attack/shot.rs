//! Resolve projectile placement once, at the launch tick.
use crate::prelude::*;
use crate::{ProjectileDefinition, action::Sequence};
use std::num::NonZeroU16;

/// Local adjustment and world constraints applied before the template's own offset.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProjectileShot {
    pub origin: super::AttackOrigin,
    pub offset: [f32; 3],
    pub heading: ShotHeading,
    pub height: Option<f32>,
    pub scatter: Option<ProjectileScatter>,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum ShotHeading {
    #[default]
    Facing,
    Turn(f32),
    Fixed(f32),
}

impl ShotHeading {
    fn resolve(self, facing: f32) -> f32 {
        match self {
            Self::Facing => facing,
            Self::Turn(angle) => facing + angle,
            Self::Fixed(angle) => angle,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(
    any(test, feature = "test-support"),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct ProjectileScatter {
    /// Independent signed grid positions along world X and Z.
    pub position_range: NonZeroU16,
    pub position_step: f32,
    /// Signed actor-local X velocity added to the projectile template.
    pub lateral_range: NonZeroU16,
    pub lateral_step: f32,
}

impl ProjectileShot {
    pub(super) fn validate(&self, definition: &ProjectileDefinition) -> Result<()> {
        definition.validate_independent_launch()?;
        (crate::action::finite(self.offset)
            && self.heading.resolve(0.).is_finite()
            && self.height.is_none_or(f32::is_finite))
        .require("invalid targeted projectile transform")?;
        if let Some(scatter) = self.scatter {
            (scatter.position_step.is_finite()
                && scatter.lateral_step.is_finite()
                && definition.motion.velocity_jitter == [0.; 3])
                .require("invalid projectile scatter")?;
        }
        Ok(())
    }

    pub(super) fn emit(
        &self,
        battle: &mut Battle,
        sequence: &mut Sequence,
        definition: &Arc<ProjectileDefinition>,
    ) -> Result<()> {
        let (mut position, _) =
            super::resolve_origin(self.origin, battle, sequence.actor, sequence.target)?;
        let facing = battle.actor(sequence.actor)?.heading;
        if self.offset != [0.; 3] {
            let offset = crate::geometry::rotate(self.offset, facing);
            position = std::array::from_fn(|axis| position[axis] + offset[axis]);
        }
        if let Some(height) = self.height {
            position[1] = height;
        }
        let mut launch = crate::projectile::Launch::from(self.heading.resolve(facing));
        if let Some(scatter) = self.scatter {
            let [x, z, lateral] = sequence.projectile_samples(
                battle,
                #[cfg(any(test, feature = "test-support"))]
                |inputs, key| inputs.scatter(key, scatter),
            )?;
            let sample = |value: u16, range: NonZeroU16| {
                (i32::from(value as i16) % i32::from(range.get())) as f32
            };
            position[0] += scatter.position_step * sample(x, scatter.position_range);
            position[2] += scatter.position_step * sample(z, scatter.position_range);
            let mut velocity = definition.velocity;
            velocity[0] += scatter.lateral_step * sample(lateral, scatter.lateral_range);
            launch.velocity = Some(velocity);
        }
        sequence.emit(battle, definition.clone(), position, launch)
    }
}
