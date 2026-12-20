//! Native audio selections and shared battle spatial controls.
use crate::prelude::*;
pub mod document;

pub fn spatial_controls(controls: [f32; 5]) -> Result<[f32; 5]> {
    let [origin, divisor, center, low, high] = controls;
    (controls.iter().all(|v| v.is_finite())
        && origin > 0.
        && divisor > 0.
        && low >= 0.
        && low <= center
        && center <= high
        && high <= 127.)
        .require("invalid battle spatial controls")?;
    Ok(controls)
}
