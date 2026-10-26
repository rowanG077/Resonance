//! Cooked battle scenery and its presentation dependencies.
use crate::model_preview::PreviewPart;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub mod document;

/// An arena with each layer's attachment bound to its primary model.
pub type Stage = document::Definition<document::Layer<u16>>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Fog {
    pub color: [u8; 4],
    /// Depth beyond the camera's horizontal distance from its target.
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct TextureAnimation {
    /// Per-model image selector. Authored channels may have no material consumer.
    pub texture: usize,
    pub interval: u8,
    pub motion: TextureMotion,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TextureMotion {
    Scroll { velocity: [f32; 2] },
    Atlas { frames: u8 },
}

impl TextureAnimation {
    pub fn offset(&self, tick: u64) -> [f32; 2] {
        let step = tick / u64::from(self.interval);
        match self.motion {
            TextureMotion::Scroll { velocity } => velocity.map(|v| v * step as f32),
            TextureMotion::Atlas { frames } => {
                [0., (step % u64::from(frames)) as f32 / f32::from(frames)]
            }
        }
    }
}

impl Stage {
    /// Validate the resource structure independently of runtime presentation support.
    pub fn validate(&self) -> Result<()> {
        self.validate_content(|path| crate::validate_asset_path(path))
    }

    /// Named preparation validates current references without a cook-time inventory.
    pub fn validate_content(&self, mut require: impl FnMut(&str) -> Result<()>) -> Result<()> {
        self.validate_layers()?;
        ensure!(
            self.light_position
                .iter()
                .chain(&self.chain_acceleration)
                .chain(&self.translation)
                .chain([&self.yaw_degrees, &self.camera_pitch_offset])
                .all(|v| v.is_finite()),
            "invalid battle stage transform"
        );
        if let Some(fog) = &self.fog {
            ensure!(
                fog.start.is_finite() && fog.end.is_finite() && fog.end > fog.start,
                "invalid stage fog range"
            );
        }
        for (slot, layer) in self.layers.iter().enumerate() {
            ensure!(
                layer.joint.is_none_or(|bone| slot != 0
                    && usize::from(bone) < self.layers[0].model.scene.bone_names.len()),
                "missing or invalid stage scenery attachment"
            );
            ensure!(
                layer.minimum_alpha.is_none() || self.fade_step > 0,
                "invalid stage scenery fading"
            );
            ensure!(
                layer
                    .animation_rate
                    .is_none_or(|rate| layer.model.animation.is_some()
                        && rate.is_finite()
                        && rate >= 0.),
                "missing or invalid stage animation rate"
            );
            let mut textures = BTreeSet::new();
            for animation in &layer.texture_animations {
                ensure!(
                    textures.insert(animation.texture) && animation.interval > 0,
                    "invalid stage texture animation target or interval"
                );
                ensure!(
                    match animation.motion {
                        TextureMotion::Scroll { velocity } =>
                            velocity.iter().all(|v| v.is_finite()),
                        TextureMotion::Atlas { frames } => frames > 0,
                    },
                    "invalid stage texture motion"
                );
            }
            let layer = &layer.model;
            let scene = &layer.scene;
            ensure!(
                scene.autoplay == layer.animation.is_some()
                    && scene.texture_animations.is_empty()
                    && layer.attached_to.is_none()
                    && layer.uv_offsets.is_empty()
                    && scene.secondary_motion.is_empty(),
                "unsupported animated battle stage layer {slot}"
            );
            ensure!(
                scene.translation.iter().all(|v| v.is_finite())
                    && scene.materials.iter().all(|m| m
                        .color
                        .iter()
                        .chain(&m.multiply)
                        .all(|b| b.texture < scene.textures.len())),
                "invalid battle stage layer {slot}"
            );
            layer.selected_clip()?;
            ensure!(
                scene.clips.len() == usize::from(layer.animation.is_some()),
                "unexpected stage animation clips"
            );
            for clip in &scene.clips {
                require(&clip.motion)?;
            }
            require(&scene.mesh)?;
            for texture in &scene.textures {
                require(texture)?;
            }
        }
        if let Some(effects) = &self.effects {
            require(effects)?;
        }
        ensure!(
            self.recurring_interval
                .is_none_or(|interval| interval > 0 && self.effects.is_some()),
            "invalid recurring stage effect"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_texture_clocks_match_recorded_steps_and_atlas_wrap() {
        let scroll = TextureAnimation {
            texture: 0,
            interval: 2,
            motion: TextureMotion::Scroll {
                velocity: [0.55, -0.6],
            },
        };
        for (tick, expected) in [
            (0, [0., 0.]),
            (1, [0., 0.]),
            (2, [0.55, -0.6]),
            (3, [0.55, -0.6]),
            (4, [1.1, -1.2]),
        ] {
            assert_eq!(scroll.offset(tick), expected);
        }
        let atlas = TextureAnimation {
            texture: 1,
            interval: 20,
            motion: TextureMotion::Atlas { frames: 16 },
        };
        for (tick, vertical) in [
            (0, 0.),
            (19, 0.),
            (20, 0.0625),
            (80, 0.25),
            (300, 0.9375),
            (320, 0.),
        ] {
            assert_eq!(atlas.offset(tick), [0., vertical]);
        }
    }
}
