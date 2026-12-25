//! Native audio selections and shared battle spatial controls.
use crate::prelude::*;
pub mod document;

#[symphonia_script::asset(strict, Copy)]
pub struct SpatialControls {
    pub origin_x: f32,
    pub pixels_per_pan_step: f32,
    pub center_pan: f32,
    pub min_pan: f32,
    pub max_pan: f32,
}

impl SpatialControls {
    fn validate(self) -> Result<()> {
        (self.origin_x.is_finite() && self.origin_x > 0.)
            .require("origin_x must be finite and positive")?;
        (self.pixels_per_pan_step.is_finite() && self.pixels_per_pan_step > 0.)
            .require("pixels_per_pan_step must be finite and positive")?;
        (0. <= self.min_pan
            && self.min_pan <= self.center_pan
            && self.center_pan <= self.max_pan
            && self.max_pan <= 127.)
            .require("expected 0 <= min_pan <= center_pan <= max_pan <= 127")
    }
}
