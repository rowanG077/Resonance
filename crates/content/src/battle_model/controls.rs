//! Editable appearance controls, independent of the source release's storage.
use anyhow::{Result, ensure};
use serde::Serialize;
use std::num::NonZeroU16;

#[symphonia_script::asset(omit_none, strict, Default, PartialEq)]
pub struct AttachmentAnimation {
    pub primary: Option<AttachmentTextureAnimation>,
    pub independent: Option<AttachmentTextureAnimation>,
    pub effect_every_ticks: Option<NonZeroU16>,
}

impl AttachmentAnimation {
    pub fn is_empty(&self) -> bool {
        self.primary.is_none() && self.independent.is_none() && self.effect_every_ticks.is_none()
    }

    /// Resolve once while admitting a field or battle attachment. The runtime
    /// sees an explicit atlas order, including for a sequential source atlas.
    pub fn bind(
        controls: Option<&Self>,
        scene: &crate::ScenePart,
        independent: bool,
    ) -> Result<Option<AttachmentTextureAnimation>> {
        let Some(mut channel) = controls
            .and_then(|c| c.texture_for_layer(scene, independent))
            .cloned()
        else {
            return Ok(None);
        };
        if let AttachmentTextureAnimation::Atlas { rows, frames, .. } = &mut channel
            && frames.is_empty()
        {
            frames.extend(0..*rows);
        }
        let texture = channel.validate()?;
        ensure!(
            texture < scene.textures.len(),
            "weapon texture animation binding is missing"
        );
        Ok(Some(channel))
    }

    /// Shared rig layers inherit controls unless they only draw a constant-color outline.
    fn texture_for_layer(
        &self,
        scene: &crate::ScenePart,
        independent: bool,
    ) -> Option<&AttachmentTextureAnimation> {
        if independent {
            self.independent.as_ref()
        } else if scene.outline_color.is_some()
            && scene
                .materials
                .iter()
                .all(|material| scene.outline_color_for(material).is_some())
        {
            None
        } else {
            self.primary.as_ref()
        }
    }
}

#[symphonia_script::asset(sparse(frames), kind, strict, PartialEq)]
pub enum AttachmentTextureAnimation {
    Scroll {
        #[serde(default, skip_serializing_if = "zero")]
        texture: u16,
        /// Thousandths of one texture repeat per simulation tick.
        step_milli_uv: [i16; 2],
        #[serde(default, skip_serializing_if = "origin")]
        offset_milli_uv: [i16; 2],
    },
    Atlas {
        #[serde(default, skip_serializing_if = "zero")]
        texture: u16,
        rows: u8,
        ticks_per_frame: NonZeroU16,
        /// When omitted, visit every row in order, starting at zero.
        frames: Vec<u8>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponTextureFrame {
    pub texture: usize,
    pub offset: [f32; 2],
    /// Unwrapped milli-UV position for interpolating between combat updates.
    pub scroll_position: Option<[i64; 2]>,
}

#[cfg(any(test, feature = "test-support"))]
impl AttachmentTextureAnimation {
    pub fn scroll(texture: u16, offset_milli_uv: [i16; 2], step_milli_uv: [i16; 2]) -> Self {
        Self::Scroll {
            texture,
            offset_milli_uv,
            step_milli_uv,
        }
    }

    pub fn atlas(texture: u16, rows: u8, ticks: u16, frames: impl IntoIterator<Item = u8>) -> Self {
        Self::Atlas {
            texture,
            rows,
            ticks_per_frame: NonZeroU16::new(ticks).unwrap(),
            frames: frames.into_iter().collect(),
        }
    }
}

impl AttachmentTextureAnimation {
    /// Check a prepared channel, including ones supplied directly by gameplay.
    pub fn validate(&self) -> Result<usize> {
        let texture = match self {
            Self::Scroll {
                texture,
                step_milli_uv,
                offset_milli_uv,
            } => {
                requirements!("invalid weapon texture scroll" =>
                    offset_milli_uv.iter().all(|v| (-999..=999).contains(v)),
                    step_milli_uv.iter().all(|v| (-1000..=1000).contains(v))
                );
                texture
            }
            Self::Atlas {
                texture,
                rows,
                frames,
                ..
            } => {
                requirements!("invalid weapon texture atlas" =>
                    *rows > 0, !frames.is_empty(), frames.iter().all(|row| row < rows)
                );
                texture
            }
        };
        Ok(usize::from(*texture))
    }

    /// The field interpolates between ticks. Battle records integer positions
    /// and applies interpolation to the published pair of frames.
    pub fn sample(&self, age: u64, fraction: f32) -> WeaponTextureFrame {
        match *self {
            Self::Scroll {
                texture,
                offset_milli_uv: initial,
                step_milli_uv: step,
            } => {
                let position = std::array::from_fn(|i| {
                    i64::from(initial[i]) + age as i64 * i64::from(step[i])
                });
                WeaponTextureFrame {
                    texture: usize::from(texture),
                    offset: std::array::from_fn(|i| {
                        (position[i] % 1000) as f32 / 1000. + f32::from(step[i]) * fraction / 1000.
                    }),
                    scroll_position: Some(position),
                }
            }
            Self::Atlas {
                texture,
                rows,
                ticks_per_frame,
                ref frames,
            } => {
                let frame = age / u64::from(ticks_per_frame.get());
                let row = frames[(frame % frames.len() as u64) as usize];
                WeaponTextureFrame {
                    texture: usize::from(texture),
                    offset: [0., f32::from(row) / f32::from(rows)],
                    scroll_position: None,
                }
            }
        }
    }
}

/// Prepared ribbon endpoints follow the explicit joint order in the document.
#[derive(Debug, Clone, PartialEq, Serialize, symphonia_script::AssetSchema)]
pub struct Trail {
    pub bones: Vec<u16>,
    pub material: TrailMaterial,
}

/// Blade ribbon appearance; history and visibility belong to combat.
#[symphonia_script::asset(sparse(smooth, fixed_variant), omit_none, strict, Copy, PartialEq)]
pub struct TrailMaterial {
    /// Sample curves densely with continuous UVs. An untextured, two-point
    /// blade uses a soft gradient with a glint at the second endpoint.
    pub smooth: bool,
    /// Keep the authored color and palette during arte highlights and enchantments.
    pub fixed_variant: bool,
    pub texture: Option<TrailTexture>,
    #[serde(default, skip_serializing_if = "zero")]
    pub palette: u8,
    #[initial(true)]
    pub additive: bool,
    /// Linear RGB multipliers; 1.0 is full intensity, values above 1.0 brighten.
    pub color: [f32; 3],
    /// Pixel rectangle [left, top, width, height] in the selected texture.
    #[serde(default, rename = "rectangle", skip_serializing_if = "empty_rectangle")]
    pub uv: [i16; 4],
}

#[symphonia_script::asset(Copy, PartialEq, Eq)]
#[serde(tag = "source", rename_all = "snake_case", deny_unknown_fields)]
pub enum TrailTexture {
    Common {
        #[serde(default, skip_serializing_if = "zero")]
        slot: u8,
    },
    Enemy {
        #[serde(default, skip_serializing_if = "zero")]
        slot: u8,
    },
}

fn zero<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}
fn origin(value: &[i16; 2]) -> bool {
    *value == [0; 2]
}
fn empty_rectangle(value: &[i16; 4]) -> bool {
    *value == [0; 4]
}

#[cfg(test)]
mod layer_tests {
    use super::*;

    #[test]
    fn constant_color_outlines_skip_only_inherited_texture_controls() {
        let mut scene: crate::ScenePart = serde_json::from_value(serde_json::json!({
            "mesh":"outline.glb", "outline_color":[0,0,0,127],
            "materials":[{"draw_order":0}]
        }))
        .unwrap();
        let scroll = AttachmentTextureAnimation::scroll(0, [0; 2], [0, 20]);
        let controls = AttachmentAnimation {
            primary: Some(scroll.clone()),
            independent: Some(scroll.clone()),
            ..Default::default()
        };
        assert!(controls.texture_for_layer(&scene, false).is_none());
        assert_eq!(controls.texture_for_layer(&scene, true), Some(&scroll));
        scene.outline_color = None;
        assert_eq!(controls.texture_for_layer(&scene, false), Some(&scroll));
    }
}
