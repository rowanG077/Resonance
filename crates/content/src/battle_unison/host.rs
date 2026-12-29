//! Authored placement and presentation for the shared team-attack sequence.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Host {
    pub placement: [[f32; 3]; 4],
    pub minimum_distance: f32,
    pub short_weapon_penalty: f32,
    pub restore_height: f32,
    pub windup_rate: f32,
    pub windup_color: [u8; 3],
    /// Extra time when a selected arte extends the current phase.
    pub entry_recovery: u16,
    pub combination_recovery: u16,
    pub prelude: Prelude,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Prelude {
    pub duration: u16,
    pub first_x: f32,
    /// Signed offset from the first performer to the second.
    pub spacing: f32,
    /// Reflect only the prelude positions, preserving the two attack roles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirrored_scenes: Vec<crate::battle_scene::document::Key>,
    pub camera_eye: [f32; 3],
    pub camera_target: [f32; 3],
    pub color: [u8; 3],
}

impl Host {
    /// Both entry and combination placements face the target in the arena plane.
    pub fn valid_direction(&[x, y, z]: &[f32; 3]) -> bool {
        x.is_finite() && y == 0. && z.is_finite() && x.hypot(z) > 0.
    }

    pub fn validate(&self) -> Result<()> {
        let prelude = &self.prelude;
        ensure!(
            self.placement.iter().all(Self::valid_direction),
            "invalid Unison host placement"
        );
        ensure!(
            prelude
                .camera_eye
                .iter()
                .chain(&prelude.camera_target)
                .chain([
                    &self.minimum_distance,
                    &self.short_weapon_penalty,
                    &self.restore_height,
                    &self.windup_rate,
                    &prelude.first_x,
                    &prelude.spacing,
                ])
                .all(|value| value.is_finite())
                && self.minimum_distance > 0.
                && self.short_weapon_penalty >= 0.
                && self.restore_height >= 0.
                && self.windup_rate > 0.
                && prelude.spacing != 0.
                && prelude.camera_eye != prelude.camera_target,
            "invalid Unison host metadata"
        );
        Ok(())
    }
}
