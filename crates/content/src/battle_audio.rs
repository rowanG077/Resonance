//! Native audio selections and shared battle spatial controls.
pub mod document;
use anyhow::Result;
use std::collections::BTreeSet;

#[symphonia_script::asset(strict, Default)]
pub struct Selection {
    #[asset_schema(as = "BTreeSet<crate::sound::EffectKey>")]
    pub sounds: BTreeSet<crate::sound::Key>,
    #[asset_schema(as = "BTreeSet<crate::sound::RecordedKey>")]
    pub streams: BTreeSet<crate::sound::Key>,
    #[serde(default)]
    pub voices: BTreeSet<crate::sound::Key>,
    pub music: BTreeSet<crate::music::Key>,
}

pub fn spatial_controls(controls: [f32; 5]) -> Result<[f32; 5]> {
    let [origin, divisor, center, low, high] = controls;
    requirements!("invalid battle spatial controls" =>
        controls.iter().all(|v| v.is_finite()),
        origin > 0.,
        divisor > 0.,
        low >= 0., low <= center,
        center <= high,
        high <= 127.
    );
    Ok(controls)
}
